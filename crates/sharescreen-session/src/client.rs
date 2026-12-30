//! client（Mac 端）session：TLS 1.3 mutual auth、Hello/Capabilities
//! 握手、reader／writer／watchdog 任務組裝。連線為 fire-and-forget：
//! `ss_session_connect` 立即回 handle，狀態由 `connecting` 推進。

use std::collections::HashSet;
use std::sync::Arc;

use tokio::net::TcpStream;
use tokio::time::timeout;

use rustls_pki_types::ServerName;
use sharescreen_protocol::codec as proto_codec;

use sharescreen_protocol::ControlMsg;

use crate::certs::sha256_hex;
use crate::error::Error;
use crate::framing::{self, Accum};
use crate::identity::Identity;
use crate::pipeline;
use crate::session::{spawn_checked, Phase, SessionInner, SessionLimits};
use crate::tls_config;

fn session_nonce() -> u64 {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut buf = [0u8; 8];
    SystemRandom::new()
        .fill(&mut buf)
        .expect("ring CSPRNG unavailable");
    u64::from_be_bytes(buf).max(1)
}

/// 建立連線 session。立即失敗（無身份／無信任對端／空位址）回錯誤；
/// 其餘成為 `connecting` 狀態，由 status 查詢進展。
pub fn connect(
    identity: Identity,
    trust_pins: HashSet<[u8; 32]>,
    address: &str,
    limits: SessionLimits,
) -> Result<Arc<SessionInner>, Error> {
    if trust_pins.is_empty() {
        return Err(Error::Trust("no trusted peer certificate".into()));
    }
    let address = address.trim().to_string();
    if address.is_empty() {
        return Err(Error::Transport("empty-address".into()));
    }
    let backend = limits.receive_target.as_ref().map(|t| t.2.clone());
    if let Some((w, h, _)) = &limits.receive_target {
        if limits.clipboard_only
            || trust_pins.len() != 1
            || crate::reverse::target(*w, *h).is_none()
        {
            return Err(Error::State("invalid-reverse-request".into()));
        }
    }
    let inner = SessionInner::new(
        identity.fingerprint_hex.clone(),
        session_nonce(),
        limits,
        backend,
        None,
    );
    let config = tls_config::client_config(trust_pins, &identity)?;
    spawn_checked(inner.clone(), run_connect(config, address, inner.clone()));
    Ok(inner)
}

async fn run_connect(config: rustls::ClientConfig, address: String, inner: Arc<SessionInner>) {
    let stage = std::sync::atomic::AtomicUsize::new(0);
    if let Err(e) = match timeout(
        inner.limits.handshake_timeout,
        connect_flow(config, &address, &inner, &stage),
    )
    .await
    {
        Ok(result) => result,
        Err(_) => Err(Error::Transport(format!(
            "handshake-timeout:{}",
            ["resolve", "tcp", "tls", "capabilities"]
                [stage.load(std::sync::atomic::Ordering::Relaxed)]
        ))),
    } {
        inner.teardown(Phase::Error {
            message: e.to_string(),
        });
    }
}

async fn connect_flow(
    config: rustls::ClientConfig,
    address: &str,
    inner: &Arc<SessionInner>,
    stage: &std::sync::atomic::AtomicUsize,
) -> Result<(), Error> {
    let hs = inner.limits.handshake_timeout;
    let addr = tokio::time::timeout(hs, tokio::net::lookup_host(address))
        .await
        .map_err(|_| Error::Transport("handshake-timeout:resolve".into()))?
        .map_err(|e| Error::Io(format!("resolve {address}: {e}")))?
        .next()
        .ok_or_else(|| Error::Transport("address-unresolved".into()))?;

    stage.store(1, std::sync::atomic::Ordering::Relaxed);
    let tcp = timeout(hs, TcpStream::connect(addr))
        .await
        .map_err(|_| Error::Transport("handshake-timeout:tcp".into()))?
        .map_err(|e| Error::Io(format!("tcp connect: {e}")))?;

    inner.diagnostics.set_endpoints(
        tcp.local_addr().map_err(|e| Error::Io(e.to_string()))?,
        addr,
    );
    let server_name = ServerName::try_from(format!("{}.ip.sharescreen", addr.ip()))
        .map_err(|_| Error::Transport("invalid server address".into()))?;
    let config = Arc::new(config);
    *inner.video.link.lock().unwrap() = Some(crate::video::VideoLink {
        config: config.clone(),
        address: addr,
    });
    tcp.set_nodelay(true)
        .map_err(|e| Error::Io(e.to_string()))?;
    let connector = tokio_rustls::TlsConnector::from(config);
    stage.store(2, std::sync::atomic::Ordering::Relaxed);
    let mut tls = timeout(hs, connector.connect(server_name, tcp))
        .await
        .map_err(|_| Error::Transport("handshake-timeout:tls".into()))?
        .map_err(|e| Error::Trust(format!("tls handshake: {e}")))?;

    // 對端葉憑證已被 verifier 釘選驗證；抓指紋供狀態顯示。
    stage.store(3, std::sync::atomic::Ordering::Relaxed);
    let peer_fp = peer_fingerprint_hex(&tls)?;
    *inner.peer_fingerprint.write().unwrap() = Some(peer_fp.clone());

    // 應用握手：client Hello → server Hello → Capabilities。
    let target = inner.limits.receive_target.as_ref().map(|t| (t.0, t.1));
    let local = if target.is_some() {
        sharescreen_protocol::roles::Offer::receiver(true, false, false)
    } else {
        sharescreen_protocol::roles::Offer::controller(inner.limits.clipboard_only)
    };
    let mut peer = None;
    let hello = inner.envelope_for(ControlMsg::Hello {
        roles: Some(local),
        input_target: target,
        network_diagnostics: true,
        public_id: inner.fingerprint_hex.clone(),
        app_version: env!("SHARESCREEN_APP_VERSION").to_string(),
        platform: Some(sharescreen_protocol::frames::local_platform().into()),
        display_name: crate::peer_names::local(),
        features: vec![
            sharescreen_protocol::frames::FEATURE_AGENT_LOCKED.into(),
            sharescreen_protocol::frames::FEATURE_LARGE_FILES.into(),
            sharescreen_protocol::frames::FEATURE_FILE_PASTE.into(),
        ],
    })?;
    framing::write_all_with_timeout(&mut tls, &hello, inner.limits.write_timeout)
        .await
        .map_err(|e| Error::Transport(format!("{e}")))?;

    let mut accum = Accum::default();
    let mut got_hello = false;
    loop {
        let body = accum
            .next_frame(
                &mut tls,
                inner.limits.heartbeat_timeout,
                inner.limits.frame_body_timeout,
            )
            .await
            .map_err(|e| Error::Transport(format!("{e}")))?
            .ok_or_else(|| Error::Transport("peer-closed".into()))?;
        let env = proto_codec::decode(&body).map_err(|e| Error::Protocol(format!("{e}")))?;
        inner
            .inbound_seq
            .lock()
            .unwrap()
            .accept(env.seq)
            .map_err(|e| Error::Protocol(format!("{e}")))?;
        if env.session_id != inner.nonce_get() || env.generation != inner.nonce_get() {
            return Err(Error::Protocol("handshake-session-mismatch".into()));
        }
        inner.mark_inbound();
        match env.payload {
            ControlMsg::Hello {
                public_id,
                app_version,
                roles,
                platform,
                display_name,
                features,
                ..
            } if !got_hello => {
                inner.peer_large_files.store(
                    features
                        .iter()
                        .any(|f| f == sharescreen_protocol::frames::FEATURE_LARGE_FILES),
                    std::sync::atomic::Ordering::SeqCst,
                );
                inner.peer_file_paste.store(
                    features
                        .iter()
                        .any(|f| f == sharescreen_protocol::frames::FEATURE_FILE_PASTE),
                    std::sync::atomic::Ordering::SeqCst,
                );
                *inner.peer_app_version.write().unwrap() =
                    Some(app_version.chars().take(40).collect());
                *inner.peer_platform.write().unwrap() =
                    sharescreen_protocol::frames::known_platform(platform.as_deref());
                *inner.peer_display_name.write().unwrap() = display_name
                    .as_deref()
                    .and_then(sharescreen_protocol::frames::display_name);
                if public_id != peer_fp {
                    return Err(Error::Trust("hello-fingerprint-mismatch".into()));
                }
                peer = roles;
                got_hello = true;
            }
            sharescreen_protocol::ControlMsg::Capabilities(caps) => {
                if !got_hello {
                    return Err(Error::Transport("capabilities-before-hello".into()));
                }
                let mut resolved = local.resolve(peer.unwrap_or_else(|| {
                    sharescreen_protocol::roles::Offer::receiver(
                        true,
                        caps.fullscreen_receiver,
                        caps.clipboard_text,
                    )
                }));
                resolved.send_video &= caps.fullscreen_receiver;
                inner.peer_jpeg.store(
                    resolved.send_video && caps.codecs == [sharescreen_protocol::CodecConfig::Jpeg],
                    std::sync::atomic::Ordering::SeqCst,
                );
                resolved.text &= caps.clipboard_text;
                if inner.limits.clipboard_only && (!resolved.text || peer.is_none()) {
                    return Err(Error::Protocol("clipboard-only-needs-updated-peer".into()));
                }
                if target.is_some() && !resolved.receive_input {
                    return Err(Error::Protocol("reverse-input-unavailable".into()));
                }
                if !resolved.receive_input
                    && !resolved.send_input
                    && (!resolved.text || resolved.send_video)
                {
                    return Err(Error::Protocol("no-compatible-input-role".into()));
                }
                inner
                    .roles
                    .set(resolved)
                    .map_err(|_| Error::Protocol("duplicate-role".into()))?;
                inner
                    .peer_video
                    .store(resolved.send_video, std::sync::atomic::Ordering::SeqCst);
                *inner.peer_video_caps.write().unwrap() = resolved.send_video.then(|| {
                    caps.video.clone().unwrap_or_else(|| {
                        sharescreen_protocol::VideoCapabilities::legacy(
                            crate::video::same_release(inner),
                            inner.peer_jpeg.load(std::sync::atomic::Ordering::SeqCst),
                        )
                    })
                });
                inner
                    .clipboard
                    .peer_supported
                    .store(resolved.text, std::sync::atomic::Ordering::SeqCst);
                if caps.network.as_ref().is_some_and(|n| !n.valid()) {
                    return Err(Error::Protocol("invalid-network-inventory".into()));
                }
                inner
                    .shared
                    .peer_supported
                    .store(caps.shared_input, std::sync::atomic::Ordering::SeqCst);
                inner
                    .diagnostics
                    .configure(caps.network_diagnostics, caps.network);
                if let Some((w, h)) = target {
                    inner.set_monitors(vec![crate::reverse::target(w, h).unwrap()]);
                } else {
                    inner.set_monitors(caps.monitors);
                }
                break;
            }
            ControlMsg::Heartbeat { .. } => continue,
            _ => return Err(Error::Transport("unexpected-frame-in-handshake".into())),
        }
    }
    {
        let mut st = inner.state.lock().unwrap();
        if matches!(*st, Phase::Connecting) {
            *st = Phase::Connected {
                peer_fingerprint: peer_fp.clone(),
            };
        }
    }
    let (read, write) = tokio::io::split(tls);
    pipeline::start(inner.clone(), read, write, true);
    Ok(())
}

type TlsClientS = tokio_rustls::client::TlsStream<TcpStream>;

/// peer leaf 憑證 SHA-256 hex（client 端）。
pub fn peer_fingerprint_hex(tls: &TlsClientS) -> Result<String, Error> {
    let (_, state) = tls.get_ref();
    let leaf = state
        .peer_certificates()
        .and_then(|s| s.first().cloned())
        .map(|c| sha256_hex(c.as_ref()))
        .ok_or_else(|| Error::Trust("tls peer certificate missing".into()))?;
    Ok(leaf)
}

pub type TlsClient = TlsClientS;
