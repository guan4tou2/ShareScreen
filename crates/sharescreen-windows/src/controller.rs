//! Windows explicitly opens a foreground-only pad when the paired Mac asks.
use sharescreen_session::{
    input::{ButtonName, InputPayload},
    session::{encode_client_send, Phase, SessionInner},
};
use std::{ffi::c_void, sync::Weak};

type SendEvent = unsafe extern "C" fn(*const c_void, i32, i32, i32) -> i32;
unsafe extern "C" {
    fn ss_control_pad(context: *const c_void, callback: SendEvent, width: i32, height: i32);
}

unsafe extern "C" fn send(context: *const c_void, kind: i32, a: i32, b: i32) -> i32 {
    let Some(session) = (unsafe { &*context.cast::<Weak<SessionInner>>() }).upgrade() else {
        return 0;
    };
    if session.is_breaking_down() {
        return 0;
    }
    let event = match kind {
        0 => InputPayload::ReleaseAll {
            returning_to_mac: false,
        },
        1 => InputPayload::Move {
            monitor: match session
                .monitors()
                .into_iter()
                .find(|m| m.x == 0 && m.y == 0)
                .or_else(|| session.monitors().into_iter().next())
            {
                Some(m) => m.id,
                None => return 0,
            },
            x: a.into(),
            y: b.into(),
        },
        2 => InputPayload::Button {
            button: if a == 0 {
                ButtonName::Left
            } else {
                ButtonName::Right
            },
            down: b != 0,
        },
        3 => InputPayload::Key {
            vk: a as u32,
            down: b != 0,
        },
        4 => InputPayload::Scroll {
            horizontal: a != 0,
            delta: b.into(),
        },
        5 => return 1,
        _ => return 0,
    };
    encode_client_send(&session, &event).is_ok() as i32
}

pub fn open(session: Weak<SessionInner>, width: u32, height: u32) {
    std::thread::spawn(move || {
        // The callback borrows the weak handle only while this message loop runs.
        unsafe {
            ss_control_pad(
                std::ptr::from_ref(&session).cast(),
                send,
                width as i32,
                height as i32,
            )
        };
        if let Some(session) = session.upgrade() {
            session.teardown(Phase::Disconnected {
                reason: Some("control-pad-closed".into()),
            });
        }
    });
}

use sharescreen_session::{
    host::lan,
    identity::Identity,
    pairing::{PairingClient, CONTROL_PORT, PAIR_PORT},
    session::SessionLimits,
    trust::TrustStore,
};
use std::{net::SocketAddr, path::Path, sync::Arc};

#[derive(Default)]
pub struct Outgoing {
    pair: Option<PairingClient>,
    session: Option<Arc<SessionInner>>,
    opened: bool,
    pub selected: String,
    message: String,
}
impl Outgoing {
    pub fn busy(&self) -> bool {
        self.pair.is_some() || self.session.is_some()
    }
    pub fn stop(&mut self) {
        if let Some(p) = self.pair.take() {
            p.cancel();
        }
        if let Some(s) = self.session.take() {
            s.teardown(Phase::Disconnected { reason: None });
        }
        self.opened = false;
        self.message.clear();
    }
    pub fn pair(&mut self, dir: &Path, ip: &str, code: &str) -> Result<(), String> {
        if self.busy() {
            return Err("請先結束目前連線".into());
        }
        let addr = SocketAddr::from((lan(ip.trim())?, PAIR_PORT));
        self.pair = Some(PairingClient::start(
            dir.into(),
            addr,
            code.into(),
            std::env::var("COMPUTERNAME").unwrap_or("Windows".into()),
        )?);
        self.message = "正在配對…".into();
        Ok(())
    }
    pub fn connect(
        &mut self,
        dir: &Path,
        identity: Identity,
        ip: &str,
        peer: &str,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("請先結束目前連線".into());
        }
        let addr = SocketAddr::from((lan(ip.trim())?, CONTROL_PORT));
        let trust = TrustStore::open(dir).map_err(|e| e.to_string())?;
        if !trust.is_trusted_hex(peer).unwrap_or(false) || peer == identity.fingerprint_hex {
            return Err("請先選擇已配對的另一台電腦".into());
        }
        let pin = sharescreen_session::trust::hex_to_32(peer).ok_or("配對資料無效")?;
        let fp = peer.to_owned();
        let limits = SessionLimits {
            environment_check: Some(Arc::new(move || {
                (!trust.is_trusted_hex(&fp).unwrap_or(false)).then(|| {
                    sharescreen_session::session::EnvironmentIssue::Other("revoked".into())
                })
            })),
            ..Default::default()
        };
        self.session = Some(
            sharescreen_session::client::connect(identity, [pin].into(), &addr.to_string(), limits)
                .map_err(|e| e.to_string())?,
        );
        self.selected = peer.into();
        self.message = "正在連線…".into();
        Ok(())
    }
    pub fn poll(&mut self) -> String {
        if let Some(pair) = &self.pair {
            let snap = pair.snapshot();
            self.message = snap.message;
            if let Some(fp) = snap.peer_fingerprint {
                self.selected = fp;
            }
            if matches!(snap.phase.as_str(), "complete" | "error") {
                self.pair = None;
            }
        }
        if let Some(s) = self.session.clone() {
            match s.phase() {
                Phase::Connected { .. } if !self.opened => {
                    let screens = s.monitors();
                    let primary = screens
                        .iter()
                        .find(|m| m.x == 0 && m.y == 0)
                        .or_else(|| screens.first());
                    if let Some(m) = primary.filter(|m| {
                        s.roles.get().is_some_and(|r| r.send_input)
                            && (1..=32768).contains(&m.width)
                            && (1..=32768).contains(&m.height)
                    }) {
                        self.opened = true;
                        self.message = "已連線，請點一下控制視窗。Esc 暫停，關閉視窗結束。".into();
                        open(Arc::downgrade(&s), m.width as u32, m.height as u32);
                    } else {
                        self.stop();
                        self.message = "對方未提供鍵鼠控制或螢幕尺寸無效".into();
                    }
                }
                Phase::Error { message } => {
                    self.stop();
                    self.message = format!("連線失敗，請確認位址與共享狀態 · {message}");
                }
                Phase::Disconnected { .. } => {
                    self.stop();
                    self.message = "控制已結束".into();
                }
                _ => {}
            }
        }
        self.message.clone()
    }
}
