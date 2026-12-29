//! Receiver grants: one explicit grant for one selected, trusted peer, or (0.15) peer standby,
//! which admits any trusted peer again and again, each time after the person allowed it or,
//! when they chose so, automatically.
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
/// How long an "allow" lets the same computer in: its next attempts arrive within seconds.
pub const APPROVAL_WINDOW: Duration = Duration::from_secs(60);
/// How long an unanswered request stays on screen.
pub const REQUEST_LIFETIME: Duration = Duration::from_secs(30);
pub struct Grant {
    /// The only peer admitted; None admits any trusted peer (standby).
    pub(crate) peer: Option<String>,
    used: AtomicBool,
    /// Standby grants admit again after each session ends.
    reusable: bool,
    /// Standby in "ask" mode: who was allowed until when, and the request waiting for an answer.
    ask: Option<Mutex<Approvals>>,
}
#[derive(Default)]
struct Approvals {
    allowed: Vec<(String, Instant)>,
    pending: Option<(String, Instant)>,
}
impl Grant {
    pub fn new(peer: String) -> Self {
        Self {
            peer: Some(peer),
            used: AtomicBool::new(false),
            reusable: false,
            ask: None,
        }
    }
    /// Any trusted peer, any number of times (one session at a time). With `ask`, each computer
    /// needs an "allow" first.
    pub fn standby(ask: bool) -> Self {
        Self {
            peer: None,
            used: AtomicBool::new(false),
            reusable: true,
            ask: ask.then(|| Mutex::new(Approvals::default())),
        }
    }
    /// This trusted peer may start a session now. In ask mode a peer that is not allowed yet is
    /// refused and left as the pending request, so the person can answer and the peer's next
    /// attempt gets in.
    pub(crate) fn admits(&self, peer: &str) -> bool {
        if self.peer.as_deref().is_some_and(|p| p != peer) {
            return false;
        }
        let Some(ask) = &self.ask else { return true };
        let mut ask = ask.lock().unwrap();
        let now = Instant::now();
        ask.allowed.retain(|(_, until)| *until > now);
        if ask.allowed.iter().any(|(p, _)| p == peer) {
            return true;
        }
        let keep = ask
            .pending
            .as_ref()
            .is_some_and(|(p, at)| p != peer && now.duration_since(*at) < REQUEST_LIFETIME);
        if !keep {
            ask.pending = Some((peer.to_owned(), now));
        }
        false
    }
    /// The computer waiting for an answer, if its request is still fresh.
    pub fn pending(&self) -> Option<String> {
        let ask = self.ask.as_ref()?.lock().unwrap();
        ask.pending
            .as_ref()
            .filter(|(_, at)| at.elapsed() < REQUEST_LIFETIME)
            .map(|(p, _)| p.clone())
    }
    /// Answers the pending request from `peer`. False when there is no such request.
    pub fn decide(&self, peer: &str, allow: bool) -> bool {
        let Some(ask) = &self.ask else { return false };
        let mut ask = ask.lock().unwrap();
        if ask.pending.as_ref().is_none_or(|(p, _)| p != peer) {
            return false;
        }
        ask.pending = None;
        if allow {
            ask.allowed.retain(|(p, _)| p != peer);
            ask.allowed
                .push((peer.to_owned(), Instant::now() + APPROVAL_WINDOW));
        }
        true
    }
    /// Ends every allowance as if the approval window had passed. For tests.
    #[doc(hidden)]
    pub fn expire_allowances(&self) {
        if let Some(ask) = &self.ask {
            ask.lock().unwrap().allowed.clear();
        }
    }
    pub(crate) fn take(&self) -> bool {
        self.reusable || !self.used.swap(true, Ordering::SeqCst)
    }
}
struct Receiver {
    frames: Option<Arc<Frames>>,
    /// Controller OS from its Hello ("macos" / "windows"); None until connected.
    platform: Arc<Mutex<Option<String>>>,
    queue: Arc<Queue>,
    stop: tokio::sync::watch::Sender<bool>,
    status: Arc<Mutex<String>>,
    /// None for standby, which waits until stopped.
    deadline: Option<Instant>,
    grant: Arc<Grant>,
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
/// Standby listens on each address given, at most 8, all private or link-local IPv4.
fn standby_addresses(list: &Value) -> Result<Vec<SocketAddr>, String> {
    let mut out = Vec::new();
    for ip in list.as_array().ok_or("沒有可用的網路介面")?.iter().take(8) {
        let address = SocketAddr::from((lan(ip.as_str().unwrap_or(""))?, CONTROL_PORT));
        if !out.contains(&address) {
            out.push(address);
        }
    }
    if out.is_empty() {
        return Err("沒有可用的網路介面".into());
    }
    Ok(out)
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
        "allow" | "deny" if v["peer"].is_string() => {
            let r = host.receiver.as_ref().ok_or("待機已停止")?;
            if !r
                .grant
                .decide(v["peer"].as_str().unwrap_or(""), v["op"] == "allow")
            {
                return Err("連線請求已過期".into());
            }
            Ok(json!({}))
        }
        "allow" | "deny" => {
            host.pair
                .as_ref()
                .ok_or("配對已結束")?
                .decide(v["request"].as_str().unwrap_or(""), v["op"] == "allow")?;
            Ok(json!({}))
        }
        "start" | "standby" => {
            *host = Host::default();
            let trust = trust()?;
            let standby = v["op"] == "standby";
            let grant = if standby {
                // Every explicit address this Mac offers, at most 8; never a wildcard.
                Arc::new(Grant::standby(v["approve"] != "auto"))
            } else {
                let peer = v["peer"].as_str().ok_or("請選取裝置")?;
                if !trust.is_trusted_hex(peer).unwrap_or(false) {
                    return Err("裝置尚未配對".into());
                }
                Arc::new(Grant::new(peer.to_owned()))
            };
            let size = |k: &str| {
                v[k].as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0)
            };
            let m = target(size("width"), size("height")).ok_or("主螢幕尺寸無效")?;
            let addresses: Vec<SocketAddr> = if standby {
                standby_addresses(&v["addresses"])?
            } else {
                vec![at(CONTROL_PORT)?]
            };
            let mut listeners = Vec::new();
            for address in &addresses {
                let listener = std::net::TcpListener::bind(address)
                    .map_err(|_| "無法開啟接收端，請確認所選介面")?;
                listener.set_nonblocking(true).map_err(|e| e.to_string())?;
                listeners.push(listener);
            }
            let queue = Arc::new(Queue::default());
            let (stop, rx) = tokio::sync::watch::channel(false);
            let status = Arc::new(Mutex::new(String::from("waiting")));
            let output = status.clone();
            let platform = Arc::new(Mutex::new(None));
            let reported = platform.clone();
            let grant_for_host = grant.clone();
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
                // Standby grants are never used up: a session that ended (or broke off while
                // connecting) puts the receiver back to waiting for the next one.
                if check.reusable && *s == "connected" && state["state"] != "connected" {
                    *s = "waiting".into()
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
                let listeners: Vec<_> = listeners
                    .into_iter()
                    .filter_map(|l| tokio::net::TcpListener::from_std(l).ok())
                    .collect();
                if !listeners.is_empty() {
                    let _ = server.run_with_listeners(listeners, rx).await;
                }
                *done.lock().unwrap() = "ended".into();
            });
            host.receiver = Some(Receiver {
                frames,
                platform,
                queue,
                stop,
                status,
                deadline: (!standby).then(|| Instant::now() + Duration::from_secs(120)),
                grant: grant_for_host,
            });
            Ok(
                json!({"addresses": addresses.iter().map(|a| a.ip().to_string()).collect::<Vec<_>>()}),
            )
        }
        "poll" => {
            if let Some(r) = &host.receiver {
                let phase = r.status.lock().unwrap().clone();
                if phase == "ended"
                    || (phase == "waiting" && r.deadline.is_some_and(|d| Instant::now() > d))
                {
                    host.receiver = None;
                    return Err("接收已結束或等待逾時".into());
                }
                let platform = r.platform.lock().unwrap().clone();
                return Ok(json!({
                    "phase": phase,
                    "standby": r.deadline.is_none(),
                    "request": r.grant.pending(),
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
/// 1080p60 H.264 (0.15): the viewer takes a frame up to 120 times a second.
pub const SMOOTH: crate::video::Profile = (1920, 1080, 60, false);
impl crate::video::VideoBackend for Frames {
    fn jpeg(&self) -> bool {
        true
    }
    /// JPEG, and ordered H.264 at 1080p up to 60 fps (0.15; was 30).
    fn capabilities(&self) -> sharescreen_protocol::VideoCapabilities {
        use sharescreen_protocol::frames::{RANGE_STUDIO, VIDEO_H264_INTER, VIDEO_JPEG};
        sharescreen_protocol::VideoCapabilities::new(
            &[VIDEO_JPEG, VIDEO_H264_INTER],
            (1920, 1080, 60),
            &[RANGE_STUDIO],
        )
    }
    fn prepare_profile(
        &self,
        m: &sharescreen_protocol::MonitorInfo,
        p: crate::video::Profile,
    ) -> Result<(), String> {
        if p != crate::video::JPEG && p != crate::video::STANDARD && p != SMOOTH {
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
    fn the_viewer_takes_1080p60_h264_and_nothing_larger() {
        use crate::video::VideoBackend;
        use sharescreen_protocol::frames::{VIDEO_H264_INTER, VIDEO_HEVC_INTER, VIDEO_JPEG};
        let caps = Frames::default().capabilities();
        assert!(caps.allows(VIDEO_H264_INTER, 1920, 1080, 60));
        assert!(caps.allows(VIDEO_JPEG, 1920, 1080, 24));
        assert!(!caps.allows(VIDEO_H264_INTER, 2560, 1440, 60));
        assert!(!caps.allows(VIDEO_HEVC_INTER, 1920, 1080, 30));
        let monitor = sharescreen_protocol::MonitorInfo {
            stable_id: None,
            connector: None,
            is_internal: None,
            id: "m".into(),
            name: "m".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 100,
        };
        let frames = Frames::default();
        assert!(frames.prepare_profile(&monitor, SMOOTH).is_ok());
        assert!(frames
            .prepare_profile(&monitor, (2560, 1440, 60, false))
            .is_err());
    }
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
    #[test]
    fn standby_admits_any_trusted_peer_again_after_an_allow() {
        let auto = Grant::standby(false);
        assert!(auto.admits("a") && auto.admits("b"));
        assert!(auto.take() && auto.take(), "standby is never used up");
        let ask = Grant::standby(true);
        assert!(!ask.admits("a"), "the first attempt waits for an answer");
        assert_eq!(ask.pending().as_deref(), Some("a"));
        // A second computer does not replace a fresh request.
        assert!(!ask.admits("b"));
        assert_eq!(ask.pending().as_deref(), Some("a"));
        assert!(
            !ask.decide("b", true),
            "only the pending request can be answered"
        );
        assert!(ask.decide("a", true));
        assert!(ask.pending().is_none());
        assert!(ask.admits("a"), "allowed for the next attempt");
        assert!(!ask.admits("b"));
        assert!(ask.decide("b", false));
        assert!(!ask.admits("b"), "a refusal does not let it in");
        let one = Grant::new("a".into());
        assert!(one.admits("a") && !one.admits("b"));
    }
    #[test]
    fn standby_addresses_are_explicit_private_and_bounded() {
        let many: Vec<String> = (1..20).map(|i| format!("10.0.0.{i}")).collect();
        assert_eq!(standby_addresses(&json!(many)).unwrap().len(), 8);
        assert_eq!(
            standby_addresses(&json!(["10.0.0.1", "10.0.0.1"]))
                .unwrap()
                .len(),
            1
        );
        for bad in [
            json!([]),
            json!(["0.0.0.0"]),
            json!(["8.8.8.8"]),
            json!("10.0.0.1"),
        ] {
            assert!(standby_addresses(&bad).is_err(), "{bad}");
        }
    }
}
