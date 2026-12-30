//! Windows Agent 端 server：TLS listener、mutual TLS 1.3、
//! 逐幀動態 trust 檢查、輸入管線（guard 後注入）、單一 active session。

use std::sync::atomic::Ordering;
use std::sync::Arc;

use tokio::net::{TcpListener, TcpStream};

use rustls_pki_types::CertificateDer;
use sharescreen_protocol::codec as proto_codec;
use sharescreen_protocol::{ControlMsg, MonitorInfo};

use crate::backend::InputBackend;
use crate::certs::sha256_hex;
use crate::error::Error;
use crate::framing::{self, Accum};
use crate::identity::Identity;
use crate::pipeline;
use crate::session::{Phase, SessionInner, SessionLimits};
use crate::tls_config;
use crate::trust::TrustStore;

/// Agent server。
pub struct AgentServer {
    pub video: Option<Arc<dyn crate::video::VideoBackend>>,
    pub identity: Identity,
    pub trust: Arc<TrustStore>,
    pub backend: Arc<dyn InputBackend>,
    /// 自端要對外宣告的顯示器清單。
    pub monitors: Vec<MonitorInfo>,
    pub limits: SessionLimits,
}

type TlsServerS = tokio_rustls::server::TlsStream<TcpStream>;

impl AgentServer {
    /// bind 一次 listener 後進入 loop。
    pub async fn run(
        self,
        bind_addr: std::net::SocketAddr,
        shutdown: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), Error> {
        let listener = TcpListener::bind(bind_addr)
            .await
            .map_err(|e| Error::Io(format!("bind {bind_addr}: {e}")))?;
        self.run_with_listeners(vec![listener], shutdown).await
    }

    /// listener loop；`shutdown` 收 true（Ctrl+C 等）→ 停止並釋放。
    /// 回傳前保證 active session 已 teardown（release all）。
    pub async fn run_at(
        self,
        listener: TcpListener,
        shutdown: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), Error> {
        self.run_with_listeners(vec![listener], shutdown).await
    }

    pub async fn run_on_addresses(
        self,
        addresses: &[std::net::SocketAddr],
        shutdown: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), Error> {
        if addresses.is_empty()
            || addresses.len() > 8
            || addresses.iter().any(|a| a.ip().is_unspecified())
        {
            return Err(Error::Transport(
                "specify 1..8 local listener addresses".into(),
            ));
        }
        let mut listeners = Vec::new();
        for address in addresses {
            listeners.push(
                TcpListener::bind(address)
                    .await
                    .map_err(|e| Error::Io(format!("bind {address}: {e}")))?,
            );
        }
        self.run_with_listeners(listeners, shutdown).await
    }

    pub async fn run_with_listeners(
        self,
        listeners: Vec<TcpListener>,
        mut shutdown: tokio::sync::watch::Receiver<bool>,
    ) -> Result<(), Error> {
        if listeners.is_empty() || listeners.len() > 8 {
            return Err(Error::Transport("1..8 listeners required".into()));
        }
        let pins = self.trust.pinned_leaf_fingerprints()?;
        if pins.is_empty() {
            return Err(Error::Trust("no trusted peer certificate".into()));
        }

        let active: Arc<tokio::sync::Mutex<Option<Arc<SessionInner>>>> = Arc::default();
        let backend = self.backend.clone();
        let limits = self.limits.clone();
        let server = Arc::new(self);
        let mut pending = tokio::task::JoinSet::new();
        let mut retry = tokio::time::interval(std::time::Duration::from_millis(500));
        loop {
            tokio::select! {
                _ = pending.join_next(), if !pending.is_empty() => {},
                _ = retry.tick() => {
                    let mut slot = active.lock().await;
                    if let Some(observer)=&limits.status_observer {observer(slot.as_ref().map(|session|session.status_json()).unwrap_or_else(|| "{\"state\":\"disconnected\"}".into()));}
                    if slot.as_ref().is_some_and(|s|s.video.failed_shutdown.load(Ordering::SeqCst)) {
                        if let Some(session)=slot.take(){release_session(&session);}
                        let _=backend.release_all();
                        return Err(Error::Backend("receiver could not close; Agent must restart".into()));
                    }
                    if slot.as_ref().is_some_and(|s| s.is_breaking_down()) && backend.release_all().is_ok() {
                        slot.take();
                    }
                }
                _ = shutdown.changed() => {
                    pending.abort_all();
                    if let Some(session) = active.lock().await.take() {
                        release_session(&session);
                    }
                    for _ in 0..6 {
                        if backend.release_all().is_ok() { return Ok(()); }
                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    }
                    return Err(Error::Backend("pending releases remain; use local keyboard to recover".into()));
                }
                accepted = async { futures_util::future::select_all(listeners.iter().map(|l| Box::pin(l.accept()))).await.0 } => {
                    let Ok((socket, _peer)) = accepted else { continue };
                    // A half-open TLS socket must not block the supervisor tick,
                    // other authenticated connections, or shutdown. Bound resource use.
                    if pending.len() >= 8 { drop(socket); continue; }
                    let server = server.clone();
                    let active = active.clone();
                    pending.spawn(async move {server.accept_connection(socket, active).await});
                }
            }
        }
    }
    async fn accept_connection(
        &self,
        socket: TcpStream,
        active: Arc<tokio::sync::Mutex<Option<Arc<SessionInner>>>>,
    ) -> Result<(), Error> {
        let pins = self.trust.pinned_leaf_fingerprints()?;
        let connector = tokio_rustls::TlsAcceptor::from(Arc::new(tls_config::server_config(
            pins,
            &self.identity,
        )?));
        let handshake_end = tokio::time::Instant::now() + self.limits.handshake_timeout;
        let mut tls = match tokio::time::timeout_at(handshake_end, connector.accept(socket)).await {
            Ok(Ok(tls)) => tls,
            _ => return Ok(()),
        };
        let Some(client_fp) = peer_fingerprint_hex(&tls) else {
            return Ok(());
        };
        if !self.trust.is_trusted_hex(&client_fp)? {
            return Ok(());
        }
        let mut frames = Accum::default();
        let first = match tokio::time::timeout_at(
            handshake_end,
            frames.next_frame(
                &mut tls,
                self.limits.heartbeat_timeout,
                self.limits.frame_body_timeout,
            ),
        )
        .await
        {
            Ok(Ok(Some(body))) => match proto_codec::decode(&body) {
                Ok(env) => env,
                Err(_) => return Ok(()),
            },
            _ => return Ok(()),
        };
        // A video link belongs to a session the person already allowed; accept_video binds it to
        // that session's peer, nonce and single-use grant. Asking again would refuse a share
        // started after the approval window and raise a new request on screen.
        if !matches!(first.payload, ControlMsg::VideoOpen { .. })
            && self
                .limits
                .receiver_grant
                .as_ref()
                .is_some_and(|g| !g.admits(&client_fp))
        {
            return Ok(());
        }
        if matches!(first.payload, ControlMsg::LinkProbe) {
            if self.limits.network_inventory.is_some()
                && first.seq == 1
                && first.session_id != 0
                && first.generation == first.session_id
            {
                let reply = sharescreen_protocol::Envelope {
                    protocol: sharescreen_protocol::PROTOCOL_CURRENT,
                    session_id: first.session_id,
                    generation: first.generation,
                    seq: 1,
                    payload: ControlMsg::LinkProbeAck {
                        public_id: self.identity.fingerprint_hex.clone(),
                        network: self
                            .limits
                            .network_inventory
                            .as_ref()
                            .map(|read| read())
                            .filter(|n| n.valid()),
                    },
                };
                if let Ok(bytes) = proto_codec::encode(&reply) {
                    let _ = framing::write_all_with_timeout(
                        &mut tls,
                        &bytes,
                        self.limits.write_timeout,
                    )
                    .await;
                }
            }
            return Ok(());
        }
        if matches!(first.payload, ControlMsg::VideoOpen { .. }) {
            let session = active
                .lock()
                .await
                .clone()
                .filter(|s| !s.is_breaking_down());
            if let Some(session) = session {
                let _ = crate::video::accept_video(session, tls, first, &client_fp).await;
            }
            return Ok(());
        }
        // Reserve exactly one session after TLS authentication. Do not hold
        // this lock across network IO; the supervisor must remain responsive.
        let mut slot = active.lock().await;
        if slot.as_ref().is_some_and(|s| {
            !s.is_breaking_down() || s.video.failed_shutdown.load(Ordering::SeqCst)
        }) {
            return Ok(());
        }
        if self.backend.release_all().is_err() {
            return Ok(());
        }
        if self
            .limits
            .receiver_grant
            .as_ref()
            .is_some_and(|g| !g.take())
        {
            return Ok(());
        }
        let inner = new_server_session(
            self.identity.fingerprint_hex.clone(),
            self.limits.clone(),
            self.backend.clone(),
            self.monitors.clone(),
            self.trust.clone(),
            self.video.clone(),
        );
        if let (Ok(local), Ok(peer)) = (tls.get_ref().0.local_addr(), tls.get_ref().0.peer_addr()) {
            inner.diagnostics.set_endpoints(local, peer);
        }
        *inner.peer_fingerprint.write().unwrap() = Some(client_fp);
        *slot = Some(inner.clone());
        drop(slot);
        match tokio::time::timeout_at(handshake_end, handshake(&mut tls, &inner, first)).await {
            Ok(Ok(())) => {
                let (read, write) = tokio::io::split(tls);
                pipeline::start(inner.clone(), read, write, false);
                if let Some(slot) = &inner.limits.workspace {
                    *slot.lock().unwrap() = Arc::downgrade(&inner);
                }
                if inner.roles.get().is_some_and(|r| r.send_input) {
                    if let (Some(open), Some(m)) =
                        (&inner.limits.open_controller, inner.monitors().first())
                    {
                        open(Arc::downgrade(&inner), m.width as u32, m.height as u32);
                    }
                }
            }
            Ok(Err(error)) => inner.teardown(Phase::Error {
                message: error.to_string(),
            }),
            Err(error) => inner.teardown(Phase::Error {
                message: error.to_string(),
            }),
        }
        Ok(())
    }
}

/// server 應用握手：等 client Hello → 回 Hello + Capabilities（帶 monitors）。
async fn handshake(
    tls: &mut TlsServerS,
    inner: &Arc<SessionInner>,
    env: sharescreen_protocol::Envelope,
) -> Result<(), Error> {
    let ControlMsg::Hello {
        roles,
        input_target,
        public_id,
        network_diagnostics,
        app_version,
        platform,
        display_name,
        features,
    } = env.payload
    else {
        return Err(Error::Protocol("hello expected".into()));
    };
    if inner.peer_fingerprint.read().unwrap().as_deref() != Some(public_id.as_str())
        || env.session_id == 0
        || env.generation != env.session_id
        || env.seq != 1
    {
        return Err(Error::Trust("hello-identity-or-session-mismatch".into()));
    }
    inner
        .inbound_seq
        .lock()
        .unwrap()
        .accept(env.seq)
        .map_err(|e| Error::Protocol(e.to_string()))?;
    *inner.peer_app_version.write().unwrap() = Some(app_version.chars().take(40).collect());
    *inner.peer_platform.write().unwrap() =
        sharescreen_protocol::frames::known_platform(platform.as_deref());
    *inner.peer_display_name.write().unwrap() = display_name
        .as_deref()
        .and_then(sharescreen_protocol::frames::display_name);
    *inner.nonce.write().unwrap() = env.session_id;
    inner.session_locked.store(true, Ordering::SeqCst);
    inner.peer_lock_aware.store(
        features
            .iter()
            .any(|f| f == sharescreen_protocol::frames::FEATURE_AGENT_LOCKED),
        Ordering::SeqCst,
    );
    inner.peer_large_files.store(
        features
            .iter()
            .any(|f| f == sharescreen_protocol::frames::FEATURE_LARGE_FILES),
        Ordering::SeqCst,
    );
    inner.peer_file_paste.store(
        features
            .iter()
            .any(|f| f == sharescreen_protocol::frames::FEATURE_FILE_PASTE),
        Ordering::SeqCst,
    );
    inner.hello_seen.store(true, Ordering::SeqCst);
    inner.mark_inbound();
    *inner.state.lock().unwrap() = Phase::Connected {
        peer_fingerprint: public_id,
    };
    inner.diagnostics.configure(
        network_diagnostics && inner.limits.network_inventory.is_some(),
        None,
    );
    let local = if let Some((w, h)) = input_target {
        if inner.limits.clipboard_only
            || inner.limits.open_controller.is_none()
            || roles
                != Some(sharescreen_protocol::roles::Offer::receiver(
                    true, false, false,
                ))
        {
            return Err(Error::Protocol("reverse-input-unavailable".into()));
        }
        inner.set_monitors(vec![crate::reverse::target(w, h)
            .ok_or_else(|| Error::Protocol("invalid-input-target".into()))?]);
        sharescreen_protocol::roles::Offer {
            send_input: true,
            ..Default::default()
        }
    } else {
        sharescreen_protocol::roles::Offer::receiver(
            !inner.limits.clipboard_only && inner.backend.is_some(),
            !inner.limits.clipboard_only && inner.video.backend.is_some(),
            inner.limits.clipboard.is_some(),
        )
    };
    if inner.limits.clipboard_only && roles.is_none() {
        return Err(Error::Protocol("clipboard-only-needs-updated-peer".into()));
    }
    let resolved = local
        .resolve(roles.unwrap_or_else(|| sharescreen_protocol::roles::Offer::controller(false)));
    if !resolved.receive_input && !resolved.send_input && !resolved.text {
        return Err(Error::Protocol("no-compatible-role".into()));
    }
    inner
        .roles
        .set(resolved)
        .map_err(|_| Error::Protocol("duplicate-role".into()))?;
    let caps = sharescreen_protocol::Capabilities {
        network_diagnostics: inner.diagnostics.enabled.load(Ordering::SeqCst),
        network: inner
            .limits
            .network_inventory
            .as_ref()
            .map(|read| read())
            .filter(|n| n.valid()),
        max_protocol: sharescreen_protocol::PROTOCOL_CURRENT,
        codecs: if resolved.receive_video {
            vec![if inner.video.backend.as_ref().is_some_and(|v| v.jpeg()) {
                sharescreen_protocol::CodecConfig::Jpeg
            } else {
                sharescreen_protocol::CodecConfig::H264
            }]
        } else {
            vec![]
        },
        fullscreen_receiver: resolved.receive_video,
        video: inner
            .video
            .backend
            .as_ref()
            .filter(|_| resolved.receive_video)
            .map(|backend| backend.capabilities()),
        virtual_display: false,
        accessibility_granted: false,
        screen_recording_granted: false,
        monitors: if resolved.receive_input {
            inner.monitors()
        } else {
            Vec::new()
        },
        clipboard_text: resolved.text,
        build: crate::build_info::BUILD.into(),
        // 0.15 takes no installer from the controller.
        update_receiver: false,
        shared_input: inner.limits.shared_input,
    };
    for msg in [
        ControlMsg::Hello {
            roles: Some(local),
            input_target: None,
            network_diagnostics: false,
            public_id: inner.fingerprint_hex.clone(),
            app_version: env!("SHARESCREEN_APP_VERSION").into(),
            platform: Some(sharescreen_protocol::frames::local_platform().into()),
            display_name: crate::peer_names::local(),
            features: vec![
                sharescreen_protocol::frames::FEATURE_LARGE_FILES.into(),
                sharescreen_protocol::frames::FEATURE_FILE_PASTE.into(),
            ],
        },
        ControlMsg::Capabilities(caps),
    ] {
        framing::write_all_with_timeout(tls, &inner.envelope_for(msg)?, inner.limits.write_timeout)
            .await
            .map_err(|e| Error::Transport(e.to_string()))?;
    }
    Ok(())
}

fn release_session(inner: &Arc<SessionInner>) {
    inner.teardown(Phase::Disconnected {
        reason: Some("agent-stopped".into()),
    });
}

fn new_server_session(
    fingerprint_hex: String,
    limits: SessionLimits,
    backend: Arc<dyn InputBackend>,
    monitors: Vec<MonitorInfo>,
    trust: Arc<TrustStore>,
    video: Option<Arc<dyn crate::video::VideoBackend>>,
) -> Arc<SessionInner> {
    let check: crate::session::TrustCheck = {
        let trust = trust.clone();
        Arc::new(move |fp: &[u8; 32]| {
            trust
                .pinned_leaf_fingerprints()
                .map(|pins| pins.contains(fp))
                .unwrap_or(false)
        })
    };
    let mut inner = SessionInner::new(fingerprint_hex, 0, limits, Some(backend), Some(check));
    Arc::get_mut(&mut inner).unwrap().video = crate::video::VideoHub::new(video);
    inner.set_monitors(monitors);
    inner
}

/// peer leaf 憑證指紋（server 端）。
fn peer_fingerprint_hex(tls: &TlsServerS) -> Option<String> {
    let (_, state) = tls.get_ref();
    state
        .peer_certificates()
        .and_then(|s| s.first().cloned())
        .map(|c| sha256_hex(c.as_ref()))
}

/// 公開 API（Rust 端供 CLI / 測試）：由 PE 檔內容列入信任。
pub fn certificate_der_from_pem(pem: &str) -> Result<CertificateDer<'static>, Error> {
    let der = crate::certs::parse_certificate_pem(pem)?;
    Ok(CertificateDer::from(der))
}
