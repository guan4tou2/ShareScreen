//! One explicit receiver grant, restricted to one selected, trusted peer.
use crate::{
    identity::Identity,
    pairing::{PairingPolicy, PairingServer, CONTROL_PORT, PAIR_PORT},
    reverse::{target, Queue},
    server::AgentServer,
    session::{runtime, SessionLimits},
    trust::TrustStore,
};
use serde_json::{json, Value};
use std::{
    ffi::{c_char, CStr},
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
pub struct Grant {
    pub(crate) peer: String,
    used: AtomicBool,
}
impl Grant {
    pub fn new(peer: String) -> Self {
        Self {
            peer,
            used: AtomicBool::new(false),
        }
    }
    pub(crate) fn take(&self) -> bool {
        !self.used.swap(true, Ordering::SeqCst)
    }
}
struct Receiver {
    frames: Option<Arc<Frames>>,
    /// Controller OS from its Hello ("macos" / "windows"); None until connected.
    platform: Arc<Mutex<Option<String>>>,
    queue: Arc<Queue>,
    stop: tokio::sync::watch::Sender<bool>,
    status: Arc<Mutex<String>>,
    deadline: Instant,
}
impl Drop for Receiver {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}
#[derive(Default)]
struct Host {
    pair: Option<PairingServer>,
    receiver: Option<Receiver>,
}
static HOST: Mutex<Host> = Mutex::new(Host {
    pair: None,
    receiver: None,
});
pub fn lan(s: &str) -> Result<Ipv4Addr, String> {
    s.parse::<Ipv4Addr>()
        .ok()
        .filter(|ip| ip.is_private() || ip.is_link_local())
        .ok_or("請選擇區網或直連 IPv4 位址".into())
}
fn action(dir: &Path, v: Value) -> Result<Value, String> {
    let mut host = HOST.lock().map_err(|_| "接收端無法使用")?;
    let at = |port| lan(v["address"].as_str().unwrap_or("")).map(|ip| SocketAddr::from((ip, port)));
    let trust = || TrustStore::open(dir).map_err(|e| e.to_string());
    let identity =
        || Identity::create_or_load(dir, crate::store::default_store()).map_err(|e| e.to_string());
    match v["op"].as_str().unwrap_or("") {
        "stop" => {
            *host = Host::default();
            Ok(json!({}))
        }
        "list" => Ok(json!({"peers":trust()?.list().map_err(|e|e.to_string())?})),
        "revoke" => {
            *host = Host::default();
            trust()?
                .revoke(v["peer"].as_str().ok_or("請選取裝置")?)
                .map_err(|e| e.to_string())?;
            Ok(json!({}))
        }
        "pair" => {
            *host = Host::default();
            let socket = at(PAIR_PORT)?;
            host.pair = Some(PairingServer::start(
                identity()?,
                trust()?,
                vec![socket],
                PairingPolicy::default(),
            )?);
            Ok(json!({}))
        }
        "allow" | "deny" => {
            host.pair
                .as_ref()
                .ok_or("配對已結束")?
                .decide(v["request"].as_str().unwrap_or(""), v["op"] == "allow")?;
            Ok(json!({}))
        }
        "start" => {
            *host = Host::default();
            let trust = trust()?;
            let peer = v["peer"].as_str().ok_or("請選取裝置")?;
            if !trust.is_trusted_hex(peer).unwrap_or(false) {
                return Err("裝置尚未配對".into());
            }
            let size = |k: &str| {
                v[k].as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0)
            };
            let m = target(size("width"), size("height")).ok_or("主螢幕尺寸無效")?;
            let listener = std::net::TcpListener::bind(at(CONTROL_PORT)?)
                .map_err(|_| "無法開啟接收端，請確認所選介面")?;
            listener.set_nonblocking(true).map_err(|e| e.to_string())?;
            let queue = Arc::new(Queue::default());
            let (stop, rx) = tokio::sync::watch::channel(false);
            let status = Arc::new(Mutex::new(String::from("waiting")));
            let output = status.clone();
            let platform = Arc::new(Mutex::new(None));
            let reported = platform.clone();
            let grant = Arc::new(Grant::new(peer.to_owned()));
            let check = grant.clone();
            let observer = move |text: String| {
                let state = serde_json::from_str::<Value>(&text).unwrap_or_default();
                if let Some(os) =
                    sharescreen_protocol::frames::known_platform(state["peer_platform"].as_str())
                {
                    *reported.lock().unwrap() = Some(os.to_owned());
                }
                let mut s = output.lock().unwrap();
                if state["state"] == "connected" && state["roles"]["receive_input"] == true {
                    *s = "connected".into()
                } else if check.used.load(Ordering::SeqCst) && state["state"] != "connecting" {
                    *s = "ended".into()
                }
            };
            let frames = (v["video"] == true).then(|| Arc::new(Frames::default()));
            let server = AgentServer {
                identity: identity()?,
                trust: Arc::new(trust),
                backend: queue.clone(),
                monitors: vec![m],
                video: frames
                    .clone()
                    .map(|f| f as Arc<dyn crate::video::VideoBackend>),
                limits: SessionLimits {
                    receiver_grant: Some(grant),
                    status_observer: Some(Arc::new(observer)),
                    ..Default::default()
                },
            };
            let done = status.clone();
            runtime::spawn(async move {
                if let Ok(l) = tokio::net::TcpListener::from_std(listener) {
                    let _ = server.run_at(l, rx).await;
                }
                *done.lock().unwrap() = "ended".into();
            });
            host.receiver = Some(Receiver {
                frames,
                platform,
                queue,
                stop,
                status,
                deadline: Instant::now() + Duration::from_secs(120),
            });
            Ok(json!({}))
        }
        "poll" => {
            if let Some(r) = &host.receiver {
                let phase = r.status.lock().unwrap().clone();
                if phase == "ended" || (phase == "waiting" && Instant::now() > r.deadline) {
                    host.receiver = None;
                    return Err("接收已結束或等待逾時".into());
                }
                let platform = r.platform.lock().unwrap().clone();
                return Ok(json!({
                    "phase": phase,
                    "peer_platform": platform,
                    "events": if phase == "connected" { r.queue.drain() } else { vec![] },
                }));
            }
            if let Some(p) = &host.pair {
                return Ok(json!(p.snapshot()));
            }
            Err("尚未開始".into())
        }
        _ => Err("未知操作".into()),
    }
}
/// # Safety
/// Both arguments must be live NUL-terminated strings. Free result via ss_session_string_free.
#[no_mangle]
pub unsafe extern "C" fn ss_host_action(dir: *const c_char, request: *const c_char) -> *mut c_char {
    crate::ffi::guard(
        || crate::ffi::to_c(json!({"error": "接收端發生內部錯誤，請停止後重新開始。"}).to_string()),
        || unsafe { host_action(dir, request) },
    )
}
unsafe fn host_action(dir: *const c_char, request: *const c_char) -> *mut c_char {
    if dir.is_null() || request.is_null() {
        return std::ptr::null_mut();
    }
    let result = (|| {
        let path = unsafe { CStr::from_ptr(dir) }
            .to_str()
            .map_err(|_| "路徑無效".to_owned())?;
        let data = unsafe { CStr::from_ptr(request) }.to_bytes();
        action(
            Path::new(path),
            serde_json::from_slice(data).unwrap_or_default(),
        )
    })();
    crate::ffi::to_c(
        result
            .unwrap_or_else(|error| json!({"error":error}))
            .to_string(),
    )
}
#[derive(Default)]
struct Slot {
    running: bool,
    latest: Option<crate::video::Packet>,
    delivered: Option<u64>,
    shown: Option<u64>,
}
#[derive(Default)]
struct Frames(Mutex<Slot>);
impl crate::video::VideoBackend for Frames {
    fn jpeg(&self) -> bool {
        true
    }
    fn prepare_profile(
        &self,
        m: &sharescreen_protocol::MonitorInfo,
        p: crate::video::Profile,
    ) -> Result<(), String> {
        if p != crate::video::JPEG && p != crate::video::STANDARD {
            return Err("unsupported format".into());
        }
        self.prepare(m)
    }
    fn prepare(&self, _: &sharescreen_protocol::MonitorInfo) -> Result<(), String> {
        *self.0.lock().unwrap() = Slot {
            running: true,
            ..Default::default()
        };
        Ok(())
    }
    fn accepts_next(&self) -> bool {
        self.0.lock().unwrap().latest.is_none()
    }
    fn submit(&self, p: &crate::video::Packet) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap();
        if !slot.running {
            return Err("closed".into());
        }
        slot.latest = Some(p.clone());
        Ok(())
    }
    fn presented(&self) -> Result<Option<u64>, String> {
        Ok(self.0.lock().unwrap().shown)
    }
    fn stop(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = Slot::default();
        Ok(())
    }
}
/// # Safety
/// dst must hold capacity bytes. A nonzero ack names the previous displayed frame.
#[no_mangle]
pub unsafe extern "C" fn ss_host_frame(dst: *mut u8, capacity: usize, ack: u64) -> i64 {
    crate::ffi::guard(|| -1, || unsafe { host_frame(dst, capacity, ack) })
}
unsafe fn host_frame(dst: *mut u8, capacity: usize, ack: u64) -> i64 {
    let host = HOST.lock().unwrap();
    let Some(frames) = host.receiver.as_ref().and_then(|r| r.frames.as_ref()) else {
        return -1;
    };
    let mut slot = frames.0.lock().unwrap();
    if !slot.running || dst.is_null() {
        return -1;
    }
    if slot.delivered == Some(ack) {
        slot.shown = Some(ack)
    }
    let Some(p) = slot.latest.take() else {
        return 0;
    };
    if p.data.len() > capacity {
        return -1;
    }
    unsafe { std::ptr::copy_nonoverlapping(p.data.as_ptr(), dst, p.data.len()) }
    slot.delivered = Some(p.id);
    ((p.id << 24) | p.data.len() as u64) as i64
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_links_and_one_use() {
        for ip in ["0.0.0.0", "127.0.0.1", "8.8.8.8", "::1", ""] {
            assert!(lan(ip).is_err());
        }
        for ip in ["10.0.0.4", "192.168.5.1", "169.254.1.2"] {
            assert!(lan(ip).is_ok());
        }
        let grant = Grant::new("test".into());
        assert!(grant.take());
        assert!(!grant.take());
    }
}
