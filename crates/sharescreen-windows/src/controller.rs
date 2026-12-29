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

/// C++ calls this on the pad's UI thread; a panic must not unwind into C++.
unsafe extern "C" fn send(context: *const c_void, kind: i32, a: i32, b: i32) -> i32 {
    sharescreen_session::ffi::guard(|| 0, || unsafe { send_event(context, kind, a, b) })
}

unsafe fn send_event(context: *const c_void, kind: i32, a: i32, b: i32) -> i32 {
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

type Search = (
    std::sync::mpsc::Receiver<Option<std::net::Ipv4Addr>>,
    std::path::PathBuf,
    Identity,
    Arc<std::sync::atomic::AtomicBool>,
    std::time::Instant,
);
#[derive(Default)]
pub struct Outgoing {
    search: Option<Search>,
    video_epoch: Arc<std::sync::atomic::AtomicU64>,
    pair: Option<PairingClient>,
    session: Option<Arc<SessionInner>>,
    opened: bool,
    pub selected: String,
    message: String,
}
impl Outgoing {
    pub fn telemetry(&self) -> Option<serde_json::Value> {
        self.session
            .as_ref()
            .filter(|s| !s.is_breaking_down())
            .map(|s| s.diagnostics.snapshot())
    }
    pub fn control_open(&self) -> bool {
        self.opened
    }
    pub fn busy(&self) -> bool {
        self.search.is_some() || self.pair.is_some() || self.session.is_some()
    }
    pub fn stop(&mut self) {
        if let Some((_, _, _, cancel, _)) = self.search.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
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

        let trust = TrustStore::open(dir).map_err(|e| e.to_string())?;
        if !trust.is_trusted_hex(peer).unwrap_or(false) || peer == identity.fingerprint_hex {
            return Err("請先選擇已配對的另一台電腦".into());
        }
        if ip.trim().is_empty() {
            let (tx, rx) = std::sync::mpsc::channel();
            let fp = peer.to_owned();
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker = cancel.clone();
            std::thread::spawn(move || {
                let _ = tx.send(crate::discovery::browse::find(&fp, &worker));
            });
            self.selected = peer.into();
            self.message = "正在自動尋找已配對裝置，優先使用有線網路…".into();
            self.search = Some((rx, dir.into(), identity, cancel, std::time::Instant::now()));
            return Ok(());
        }
        let addr = SocketAddr::from((lan(ip.trim())?, CONTROL_PORT));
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
        if let Some((rx, dir, identity, cancel, start)) = self.search.take() {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    let left = crate::discovery::browse::WAIT_SECS
                        .saturating_sub(start.elapsed().as_secs());
                    self.message=format!("尋找已配對裝置中，剩餘 {left} 秒。請在對方按「開始共享」，可按「停止共享」取消。");
                    self.search = Some((rx, dir, identity, cancel, start))
                }
                Ok(Some(ip)) => {
                    let peer = self.selected.clone();
                    if let Err(e) = self.connect(&dir, identity, &ip.to_string(), &peer) {
                        self.message = e;
                    }
                }
                _ => {
                    self.message =
                        "找不到裝置。請確認對方已開始共享，再重試或手動輸入 IPv4。".into()
                }
            }
        }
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
                    if self.can_share() && !s.roles.get().is_some_and(|r| r.send_input) {
                        self.opened = true;
                        self.message = "已連線，請到「螢幕」選擇要傳送的 Windows 桌面".into();
                        return self.message.clone();
                    }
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
                    self.message = format!("連線失敗，請確認位址與共享狀態：{message}");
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

struct DeskPad {
    session: Weak<SessionInner>,
    epoch: u64,
    landing: Option<[i32; 2]>,
}
unsafe extern "C" {
    fn ss_desk_pad(context: *mut c_void, callback: SendEvent, edges: *const i32, count: i32);
}
/// C++ calls this on the pad's UI thread; a panic must not unwind into C++.
unsafe extern "C" fn desk_send(context: *const c_void, kind: i32, a: i32, b: i32) -> i32 {
    sharescreen_session::ffi::guard(|| 0, || unsafe { desk_event(context, kind, a, b) })
}

unsafe fn desk_event(context: *const c_void, kind: i32, a: i32, b: i32) -> i32 {
    // Synchronous callback on the pad's single UI thread.
    let pad = unsafe { &mut *context.cast_mut().cast::<DeskPad>() };
    let Some(s) = pad.session.upgrade() else {
        return 0;
    };
    if s.is_breaking_down() || !s.desk.active(pad.epoch) {
        return 0;
    }
    if kind == 6 {
        s.desk.accept(pad.epoch)
    }
    match kind {
        11 => 1,
        8 => match s.desk.take_pause(pad.epoch) {
            None => 1,
            Some(point) => {
                pad.landing = point;
                if point.is_some() {
                    3
                } else {
                    2
                }
            }
        },
        9 | 10 => pad.landing.map_or(0, |pt| pt[(kind - 9) as usize]),
        _ => s
            .try_enqueue(sharescreen_protocol::ControlMsg::DeskEvent {
                epoch: pad.epoch,
                data: [kind, a, b],
            })
            .is_ok() as i32,
    }
}
pub fn open_desk(session: Weak<SessionInner>, epoch: u64, edges: Vec<[i32; 7]>) {
    std::thread::spawn(move || {
        let mut pad = DeskPad {
            session,
            epoch,
            landing: None,
        };
        unsafe {
            ss_desk_pad(
                std::ptr::from_mut(&mut pad).cast(),
                desk_send,
                edges.as_ptr().cast(),
                edges.len() as i32,
            )
        };
        if let Some(s) = pad.session.upgrade() {
            s.desk.close(epoch);
            let _ = s.try_enqueue(sharescreen_protocol::ControlMsg::DeskEvent {
                epoch,
                data: [7, 0, 0],
            });
        }
    });
}

use sharescreen_session::video;
unsafe extern "C" {
    fn ss_avc_open() -> *mut c_void;
    fn ss_avc_close(handle: *mut c_void);
    fn ss_avc_bitrate(handle: *mut c_void, bits_per_second: u32) -> u32;
    fn ss_avc_report(handle: *mut c_void, hardware: *mut i32, dxgi: *mut u64, gdi: *mut u64);
    fn ss_capture(
        encoder: *mut c_void,
        id: *const u16,
        width: i32,
        height: i32,
        dst: *mut u8,
        max: u32,
    ) -> i32;
}
struct Encoder(*mut c_void);
impl Encoder {
    /// Hardware or software encoder, and frames captured by DXGI and by GDI so far.
    fn report(&self) -> Option<(bool, u64, u64)> {
        if self.0.is_null() {
            return None;
        }
        let (mut hardware, mut dxgi, mut gdi) = (0, 0, 0);
        unsafe { ss_avc_report(self.0, &mut hardware, &mut dxgi, &mut gdi) };
        Some((hardware != 0, dxgi, gdi))
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        if let Some((hardware, dxgi, gdi)) = self.report() {
            crate::stall::note(&format!(
                "share ended encoder={} dxgi_frames={dxgi} gdi_frames={gdi}",
                if hardware { "hardware" } else { "software" }
            ));
        }
        unsafe { ss_avc_close(self.0) }
    }
}
pub fn source_key(m: &sharescreen_protocol::MonitorInfo) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(m).unwrap().hash(&mut h);
    format!("{:016x}", h.finish())
}
impl Outgoing {
    pub fn can_share(&self) -> bool {
        self.session.as_ref().is_some_and(|s| {
            matches!(s.phase(), Phase::Connected { .. })
                && s.peer_jpeg.load(std::sync::atomic::Ordering::SeqCst)
        })
    }
    pub fn sending(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| !matches!(s.video.status().phase.as_str(), "off" | "error"))
    }
    pub fn video_error(&self) -> Option<String> {
        self.session.as_ref()?.video.status().error
    }
    pub fn stop_video(&self) -> Result<(), String> {
        self.video_epoch
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        video::stop(self.session.as_ref().ok_or("尚未連線")?)
    }
    pub fn start_video(&self, key: &str) -> Result<(), String> {
        if !self.can_share() || self.sending() {
            return Err("目前無法開始分享".into());
        }
        let s = self.session.clone().ok_or("尚未連線")?;
        let m = crate::detect_monitors()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|m| {
                source_key(m) == key
                    && (1..=32768).contains(&m.width)
                    && (1..=32768).contains(&m.height)
            })
            .ok_or("螢幕已變更")?;
        // The Mac declares what it decodes: H.264 when it can, JPEG otherwise.
        let peer_avc = video::peer_allows(&s, video::STANDARD, true);
        if !peer_avc && !video::peer_allows(&s, video::JPEG, false) {
            return Err("對方的 ShareScreen 不支援接收這台電腦的畫面，請更新對方".into());
        }
        let generation = self
            .video_epoch
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let epoch = self.video_epoch.clone();
        let (started, ready) = std::sync::mpsc::sync_channel(0);
        std::thread::spawn(move || {
            let mut encoder = Encoder(if peer_avc {
                unsafe { ss_avc_open() }
            } else {
                std::ptr::null_mut()
            });
            let avc = !encoder.0.is_null();
            crate::stall::note(&format!(
                "share started encoder={}",
                match encoder.report() {
                    Some((true, ..)) => "hardware",
                    Some((false, ..)) => "software",
                    None => "jpeg",
                }
            ));
            let result = video::prepare_mode(
                &s,
                "primary".into(),
                if avc { video::STANDARD } else { video::JPEG },
                avc,
            );
            let mut id = match result {
                Ok(id) => id,
                Err(e) => {
                    let _ = started.send(Err(e.to_string()));
                    return;
                }
            };
            if started.send(Ok(())).is_err() {
                let _ = video::stop(&s);
                return;
            }
            use std::time::{Duration, Instant};
            let matches_source = || {
                crate::guardian::desktop_available()
                    && crate::detect_monitors().is_ok_and(|ms| ms.contains(&m))
            };
            let name: Vec<u16> = m.id.encode_utf16().chain([0]).collect();
            let mut data = vec![0; video::MAX_VIDEO];
            let mut previous = Vec::new();
            let mut last_update = Instant::now();
            let mut frame = 0;
            let mut start = Instant::now();
            let mut buffered = 0;
            // Bitrate follows how long each second waited for room on the link.
            let mut rate = crate::share_rate::ShareRate::new(10_000_000);
            let (mut second, mut sent, mut waited_ms) = (Instant::now(), 0u32, 0u32);
            while !s.is_breaking_down()
                && epoch.load(std::sync::atomic::Ordering::SeqCst) == generation
            {
                let now = Instant::now();
                let status = s.video.status();
                if status.stream_id != id {
                    return;
                }
                match status.phase.as_str() {
                    "preparing" if start.elapsed() < Duration::from_secs(12) => {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                    "ready" | "active" | "presented" => {}
                    "preparing" => break,
                    _ => return,
                }
                if !matches_source() {
                    break;
                }
                if second.elapsed() >= Duration::from_secs(1) {
                    let before = rate.current();
                    let next = rate.next(sent, waited_ms);
                    if next != before && !encoder.0.is_null() {
                        unsafe { ss_avc_bitrate(encoder.0, next) };
                    }
                    (second, sent, waited_ms) = (Instant::now(), 0, 0);
                }
                if !s.video.has_room(id) {
                    std::thread::sleep(Duration::from_millis(2));
                    waited_ms += 2;
                    continue;
                }
                let n = unsafe {
                    ss_capture(
                        encoder.0,
                        name.as_ptr(),
                        m.width as i32,
                        m.height as i32,
                        data.as_mut_ptr(),
                        data.len() as u32,
                    )
                };
                if n == 0 || n > data.len() as i32 || !matches_source() {
                    break;
                }
                if !encoder.0.is_null() {
                    if n == -2 && buffered < 4 {
                        buffered += 1;
                        std::thread::sleep(Duration::from_millis(33));
                        continue;
                    }
                    buffered = 0;
                    if n > 0
                        && s.video
                            .submit_for(id, frame + 1, data[..n as usize].to_vec())
                            .is_ok()
                    {
                        frame += 1;
                        sent += 1;
                        std::thread::sleep(
                            Duration::from_micros(33333).saturating_sub(now.elapsed()),
                        );
                        continue;
                    }
                    // Switch only a failed encoder on the same live share, never a user stop.
                    if s.video.status().stream_id != id
                        || !matches!(
                            s.video.status().phase.as_str(),
                            "ready" | "active" | "presented"
                        )
                    {
                        return;
                    }
                    encoder = Encoder(std::ptr::null_mut());
                    if video::stop(&s).is_err() {
                        return;
                    }
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while s.video.status().phase == "stopping" && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    if s.video.status().phase != "off"
                        || s.video.status().stream_id != id
                        || !matches_source()
                    {
                        return;
                    }
                    if epoch.load(std::sync::atomic::Ordering::SeqCst) != generation {
                        return;
                    }
                    let Ok(new_id) = video::prepare_profile(&s, "primary".into(), video::JPEG)
                    else {
                        return;
                    };
                    id = new_id;
                    frame = 0;
                    start = Instant::now();
                    continue;
                }
                if n < 0 {
                    break;
                }
                // Encoder fallback only. Repeated identical
                // frames only need an occasional refresh; never retain a frame across sessions.
                let encoded = &data[..n as usize];
                if encoded == previous && last_update.elapsed() < Duration::from_secs(1) {
                    std::thread::sleep(Duration::from_micros(41667).saturating_sub(now.elapsed()));
                    continue;
                }
                previous.clear();
                previous.extend_from_slice(encoded);
                last_update = Instant::now();
                frame += 1;
                if s.video
                    .submit_for(id, frame, data[..n as usize].to_vec())
                    .is_err()
                {
                    break;
                }
                std::thread::sleep(Duration::from_micros(41667).saturating_sub(now.elapsed()));
            }
            if s.video.status().stream_id == id {
                let _ = video::stop(&s);
            }
        });
        ready.recv().map_err(|_| "無法啟動編碼器".to_string())?
    }
}

/// Captures and encodes the main screen for `seconds` the way a share does, in memory only
/// (no frame is kept or sent), and reports what ran: for checking a computer's encoder.
pub fn probe_share(seconds: u64) -> Result<serde_json::Value, String> {
    use std::time::{Duration, Instant};
    let m = crate::detect_monitors()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|m| m.x == 0 && m.y == 0)
        .ok_or("找不到主螢幕")?;
    let encoder = Encoder(unsafe { ss_avc_open() });
    if encoder.0.is_null() {
        return Err("無法建立 H.264 編碼器".into());
    }
    let name: Vec<u16> = m.id.encode_utf16().chain([0]).collect();
    let mut data = vec![0; video::MAX_VIDEO];
    let (mut frames, mut held, mut failed, mut bytes, mut largest, mut key_frames) =
        (0u64, 0u64, 0u64, 0u64, 0usize, 0u64);
    let mut slowest = Duration::ZERO;
    let mut busy = Duration::ZERO;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(seconds) {
        let now = Instant::now();
        let n = unsafe {
            ss_capture(
                encoder.0,
                name.as_ptr(),
                m.width as i32,
                m.height as i32,
                data.as_mut_ptr(),
                data.len() as u32,
            )
        };
        let spent = now.elapsed();
        busy += spent;
        slowest = slowest.max(spent);
        match n {
            -2 => held += 1,
            n if n > 0 && n as usize <= data.len() => {
                frames += 1;
                bytes += n as u64;
                largest = largest.max(n as usize);
                if annex_b_types(&data[..n as usize]).contains(&5) {
                    key_frames += 1;
                }
            }
            _ => failed += 1,
        }
        std::thread::sleep(Duration::from_micros(33333).saturating_sub(spent));
    }
    let (hardware, dxgi, gdi) = encoder.report().unwrap_or_default();
    let elapsed = started.elapsed().as_secs_f64();
    let attempts = (frames + held + failed).max(1);
    Ok(serde_json::json!({
        "monitor": format!("{}x{}", m.width, m.height),
        "encoder": if hardware { "hardware" } else { "software" },
        "dxgi_frames": dxgi,
        "gdi_frames": gdi,
        "frames": frames,
        "held": held,
        "failed": failed,
        "key_frames": key_frames,
        "fps": (frames as f64 / elapsed * 10.0).round() / 10.0,
        "mbps": (bytes as f64 * 8.0 / elapsed / 1e5).round() / 10.0,
        "largest_kib": largest / 1024,
        "average_ms": (busy.as_secs_f64() * 1000.0 / attempts as f64 * 10.0).round() / 10.0,
        "slowest_ms": slowest.as_millis() as u64,
    }))
}

/// NAL unit types in an Annex B access unit.
fn annex_b_types(data: &[u8]) -> Vec<u8> {
    let mut types = Vec::new();
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            types.push(data[i + 3] & 31);
            i += 3;
        } else {
            i += 1;
        }
    }
    types
}
