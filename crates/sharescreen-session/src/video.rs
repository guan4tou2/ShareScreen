//! Independent authenticated H.264 transport. Ordered IP streams require explicit bilateral opt-in.
use crate::{
    error::Error,
    session::{Phase, SessionInner},
};
use serde::Serialize;
use sharescreen_protocol::{ControlMsg, MonitorInfo};
use std::{
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::watch,
};

pub const MAX_FRAME_ID: u64 = (i64::MAX as u64) / 333333;
pub const MAX_VIDEO: usize = 6 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"SSVIDEO1";
#[derive(Clone)]
pub struct VideoLink {
    pub config: Arc<rustls::ClientConfig>,
    pub address: SocketAddr,
}
#[derive(Clone, Debug)]
pub struct Packet {
    pub id: u64,
    pub data: Vec<u8>,
}
/// Real native receiver and recorder tests cross this same interface.
pub type Profile = (u32, u32, u32, bool);
pub const STANDARD: Profile = (1920, 1080, 30, false);
pub const JPEG: Profile = (1920, 1080, 24, false);
fn check_frame(bytes: &[u8], p: Profile) -> Result<(), String> {
    if p != JPEG {
        return validate_packet(bytes, p.3);
    }
    if bytes.len() > MAX_VIDEO
        || bytes.len() < 16
        || !bytes.starts_with(&[255, 216, 255])
        || !bytes.ends_with(&[255, 217])
    {
        return Err("invalid JPEG".into());
    }
    Ok(())
}
/// A size and rate some receiver can take. Whether this receiver takes a size other than the
/// three 16:9 ones depends on its declared `any_aspect`, checked with the codec.
pub fn valid_profile((w, h, fps, hevc): Profile) -> bool {
    use sharescreen_protocol::frames::{free_size, standard_size};
    (w, h, fps, hevc) == JPEG || (standard_size(w, h) || free_size(w, h)) && matches!(fps, 30 | 60)
}
pub trait VideoBackend: Send + Sync + 'static {
    fn jpeg(&self) -> bool {
        false
    }
    /// What this receiver decodes, declared to the sender in Capabilities.
    fn capabilities(&self) -> sharescreen_protocol::VideoCapabilities {
        sharescreen_protocol::VideoCapabilities::legacy(true, self.jpeg())
    }
    fn prepare_profile(&self, monitor: &MonitorInfo, profile: Profile) -> Result<(), String> {
        if profile != STANDARD {
            return Err("unsupported video profile".into());
        }
        self.prepare(monitor)
    }
    /// Like `prepare_profile`, for a picture in 0–255 when `full_range` (0.15). Only a receiver
    /// that declares `full` in its capabilities is asked for it.
    fn prepare_stream(
        &self,
        monitor: &MonitorInfo,
        profile: Profile,
        full_range: bool,
    ) -> Result<(), String> {
        if full_range {
            return Err("full color range unsupported".into());
        }
        self.prepare_profile(monitor, profile)
    }
    /// Like `prepare_stream`, for an HEVC 4:4:4 picture when `chroma444` (0.15). Only a
    /// receiver that declares `hevc_444` is asked for it.
    fn prepare_picture(
        &self,
        monitor: &MonitorInfo,
        profile: Profile,
        full_range: bool,
        chroma444: bool,
    ) -> Result<(), String> {
        if chroma444 {
            return Err("4:4:4 video unsupported".into());
        }
        self.prepare_stream(monitor, profile, full_range)
    }
    fn prepare(&self, monitor: &MonitorInfo) -> Result<(), String>;
    fn accepts_next(&self) -> bool {
        true
    }
    fn submit(&self, packet: &Packet) -> Result<(), String>;
    /// Only returns a frame ID after its pixels have actually been painted.
    fn presented(&self) -> Result<Option<u64>, String>;
    /// True once after the receiver lost its reference frames (for example a new decoder),
    /// so the sender should send a key frame now instead of at the next scheduled one.
    fn take_refresh(&self) -> bool {
        false
    }
    fn stop(&self) -> Result<(), String>;
    fn stats(&self) -> Option<sharescreen_protocol::VideoStats> {
        None
    }
    /// The receiver can draw the sender's cursor on top of the video.
    fn supports_cursor(&self) -> bool {
        false
    }
    /// Cursor hot spot in encoded pixels. Must never block on painting.
    fn cursor(&self, _x: i32, _y: i32, _visible: bool) {}
    /// Premultiplied BGRA rows from the top; already validated by the hub.
    fn cursor_image(&self, _width: u32, _height: u32, _hot_x: u32, _hot_y: u32, _bgra: &[u8]) {}
}
/// Largest cursor picture edge. 48×48 BGRA is 12.3 KiB as base64, inside the 16 KiB control frame.
pub const MAX_CURSOR_EDGE: u32 = 48;
/// Encoded stream size; cursor positions are in these pixels.
pub const STREAM_WIDTH: i32 = 1920;
pub const STREAM_HEIGHT: i32 = 1080;
#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub phase: String,
    pub stream_id: u64,
    pub monitor: Option<String>,
    pub error: Option<String>,
    /// The peer receiver draws the cursor itself; the sender should not bake it into the video.
    #[serde(default)]
    pub cursor_overlay: bool,
    pub inter: bool,
}
type Ordered = tokio::sync::mpsc::Sender<Arc<Packet>>;
struct State {
    ordered: Option<(Ordered, Option<tokio::sync::mpsc::Receiver<Arc<Packet>>>)>,
    profile: Profile,
    status: Status,
    grant: Option<String>,
    last_frame: u64,
    started: std::time::Instant,
}
impl State {
    fn mark_ready(&mut self) {
        // Receiver setup can block on display creation and decoder initialization.
        // The sender cannot send a frame until we issue the ready grant.
        self.started = std::time::Instant::now();
        self.status.phase = "ready".into();
    }

    // Decide under the same lock as the presentation query. A successful
    // presentation on the deadline tick wins over the timeout.
    fn observe_frame(&mut self, frame: Option<u64>) -> Result<Option<u64>, String> {
        if self.status.phase != "ready" {
            return Ok(None);
        }
        if frame.is_some() {
            self.status.phase = "presented".into();
        } else if self.started.elapsed() >= Duration::from_secs(8) {
            return Err("first-frame-timeout".into());
        }
        Ok(frame)
    }
}
pub struct VideoHub {
    pub failed_shutdown: AtomicBool,
    /// Sender side: the receiver asked for a key frame on this stream id (0 = none).
    refresh: std::sync::atomic::AtomicU64,
    state: Mutex<State>,
    pub backend: Option<Arc<dyn VideoBackend>>,
    pub link: Mutex<Option<VideoLink>>,
    latest: watch::Sender<Option<Arc<Packet>>>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}
impl VideoHub {
    pub fn new(backend: Option<Arc<dyn VideoBackend>>) -> Self {
        let (latest, _) = watch::channel(None);
        Self {
            failed_shutdown: AtomicBool::new(false),
            refresh: std::sync::atomic::AtomicU64::new(0),
            state: Mutex::new(State {
                ordered: None,
                profile: STANDARD,
                status: Status {
                    phase: "off".into(),
                    stream_id: 0,
                    monitor: None,
                    error: None,
                    cursor_overlay: false,
                    inter: false,
                },
                grant: None,
                last_frame: 0,
                started: std::time::Instant::now(),
            }),
            backend,
            link: Mutex::new(None),
            latest,
            tasks: Mutex::new(vec![]),
        }
    }
    pub fn status(&self) -> Status {
        self.state.lock().unwrap().status.clone()
    }
    /// Sender side: true once after the receiver of `stream` asked for a key frame.
    pub fn take_refresh(&self, stream: u64) -> bool {
        stream != 0
            && self
                .refresh
                .compare_exchange(stream, 0, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
    }
    pub fn receiver_stats(&self) -> Option<sharescreen_protocol::VideoStats> {
        let state = self.state.lock().unwrap();
        if state.status.phase != "active" {
            return None;
        }
        let mut stats = self.backend.as_ref()?.stats()?;
        stats.stream_id = state.status.stream_id;
        stats.valid().then_some(stats)
    }
    /// Receiver side: the backend, if this stream is current, open and able to draw a cursor.
    fn cursor_backend(&self, stream_id: u64) -> Option<Arc<dyn VideoBackend>> {
        let st = self.state.lock().unwrap();
        if st.status.stream_id != stream_id
            || !matches!(st.status.phase.as_str(), "ready" | "presented" | "active")
        {
            return None;
        }
        self.backend
            .clone()
            .filter(|backend| backend.supports_cursor())
    }
    /// Sender side: the stream that accepts cursor messages, if the receiver draws the cursor.
    fn cursor_stream(&self) -> Option<u64> {
        let st = self.state.lock().unwrap();
        (st.status.cursor_overlay
            && matches!(st.status.phase.as_str(), "ready" | "presented" | "active"))
        .then_some(st.status.stream_id)
    }
    pub fn blocked_monitor(&self) -> Option<String> {
        let st = self.state.lock().unwrap();
        (!matches!(st.status.phase.as_str(), "off" | "error"))
            .then(|| st.status.monitor.clone())
            .flatten()
    }
    pub fn stop(&self, error: Option<String>) -> Result<(), String> {
        self.stop_for(None, error).map(|_| ())
    }
    fn stop_for(&self, id: Option<u64>, error: Option<String>) -> Result<bool, String> {
        let mut state = self.state.lock().unwrap();
        if id.is_some_and(|id| id != state.status.stream_id) {
            return Ok(false);
        }
        state.ordered = None;
        state.grant = None;
        state.last_frame = 0;
        state.status.phase = if error.is_some() { "error" } else { "off" }.into();
        state.status.error = error;
        for task in self.tasks.lock().unwrap().drain(..) {
            task.abort();
        }
        self.latest.send_replace(None);
        let result = self.backend.as_ref().map_or(Ok(()), |b| b.stop());
        if let Err(e) = &result {
            self.failed_shutdown.store(true, Ordering::SeqCst);
            state.status.phase = "error".into();
            state.status.error = Some(e.clone());
        }
        result.map(|_| true)
    }
    fn task(&self, task: tokio::task::JoinHandle<()>) {
        let state = self.state.lock().unwrap();
        if matches!(state.status.phase.as_str(), "off" | "error" | "stopping") {
            task.abort();
            return;
        }
        self.tasks.lock().unwrap().push(task);
    }
    pub fn begin(&self, monitor: String, id: u64) -> Result<(), String> {
        self.begin_profile(monitor, id, STANDARD)
    }
    fn begin_profile(&self, monitor: String, id: u64, profile: Profile) -> Result<(), String> {
        if !valid_profile(profile) {
            return Err("invalid video profile".into());
        }
        let mut st = self.state.lock().unwrap();
        if !matches!(st.status.phase.as_str(), "off" | "error") || id == 0 {
            return Err("stream already active".into());
        }
        st.profile = profile;
        st.status = Status {
            phase: "preparing".into(),
            stream_id: id,
            monitor: Some(monitor),
            error: None,
            cursor_overlay: false,
            inter: false,
        };
        st.started = std::time::Instant::now();
        st.last_frame = 0;
        Ok(())
    }
    pub fn submit(&self, id: u64, data: Vec<u8>) -> Result<(), String> {
        let stream = self.state.lock().unwrap().status.stream_id;
        self.submit_for(stream, id, data)
    }
    pub fn has_room(&self, stream: u64) -> bool {
        let st = self.state.lock().unwrap();
        st.status.stream_id == stream
            && st.ordered.as_ref().is_none_or(|(tx, _)| tx.capacity() >= 2)
    }
    pub fn submit_for(&self, stream: u64, id: u64, data: Vec<u8>) -> Result<(), String> {
        let (profile, inter, last) = {
            let st = self.state.lock().unwrap();
            (st.profile, st.status.inter, st.last_frame)
        };
        check_sequence(&data, profile, inter, last, id)?;
        let mut st = self.state.lock().unwrap();
        if !matches!(st.status.phase.as_str(), "ready" | "presented" | "active")
            || st.status.stream_id != stream
            || last != st.last_frame
            || id <= st.last_frame
            || id > MAX_FRAME_ID
        {
            return Err("stale frame or stream not ready".into());
        }
        // Publish under the same lock as stop_for so an old callback cannot refill a reset slot.
        let packet = Arc::new(Packet { id, data });
        if let Some((tx, _)) = &st.ordered {
            tx.try_send(packet)
                .map_err(|_| "ordered video queue full")?;
        } else {
            self.latest.send_replace(Some(packet));
        }
        st.last_frame = id;
        Ok(())
    }
}

pub fn random_id() -> u64 {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).expect("CSPRNG");
    u64::from_le_bytes(bytes).max(1)
}
fn grant() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("CSPRNG");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
// Require a complete refresh first. Ordered TLS carries every subsequent access unit.
fn check_sequence(
    data: &[u8],
    profile: Profile,
    inter: bool,
    last: u64,
    id: u64,
) -> Result<(), String> {
    if !inter {
        return check_frame(data, profile);
    }
    if profile == JPEG
        || last.checked_add(1) != Some(id)
        || data.len() > MAX_VIDEO
        || !data.starts_with(&[0, 0, 0, 1])
    {
        return Err("invalid ordered video sequence".into());
    }
    let mut refresh = false;
    let mut predicted = false;
    let mut params = 0;
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i..i + 3] != [0, 0, 1] {
            i += 1;
            continue;
        }
        i += 3;
        let h = *data.get(i).ok_or("missing NAL header")?;
        if h & 128 != 0 || i + if profile.3 { 2 } else { 1 } >= data.len() {
            return Err("invalid NAL header".into());
        }
        if profile.3 {
            match (h >> 1) & 63 {
                32 => params |= 1,
                33 => params |= 2,
                34 => params |= 4,
                19 | 20 => refresh = true,
                0 | 1 => predicted = true,
                35..=40 => (),
                _ => return Err("unsupported HEVC NAL".into()),
            }
        } else {
            match h & 31 {
                7 => params |= 1,
                8 => params |= 2,
                5 => refresh = true,
                1 => predicted = true,
                6 | 9 | 12 => (),
                _ => return Err("unsupported AVC NAL".into()),
            }
        }
    }
    if refresh && !predicted && params == if profile.3 { 7 } else { 3 }
        || predicted && !refresh && last != 0
    {
        Ok(())
    } else {
        Err("missing refresh or mixed video slices".into())
    }
}
pub fn validate_idr(data: &[u8]) -> Result<(), String> {
    if data.len() > MAX_VIDEO || data.len() < 15 || !data.starts_with(&[0, 0, 0, 1]) {
        return Err("invalid video size/Annex B".into());
    }
    let mut sps = false;
    let mut pps = false;
    let mut idr = false;
    let mut i = 0;
    while i + 4 < data.len() {
        if data[i..i + 4] == [0, 0, 0, 1] {
            match data[i + 4] & 31 {
                7 => sps = true,
                8 => pps = true,
                5 => idr = true,
                1 => return Err("dependent video frame rejected".into()),
                _ => {}
            }
            i += 4;
        } else {
            i += 1;
        }
    }
    if sps && pps && idr {
        Ok(())
    } else {
        Err("each frame requires SPS/PPS/IDR".into())
    }
}

fn validate_packet(data: &[u8], hevc: bool) -> Result<(), String> {
    if !hevc {
        return validate_idr(data);
    }
    if !(24..=MAX_VIDEO).contains(&data.len()) || !data.starts_with(&[0, 0, 0, 1]) {
        return Err("invalid HEVC packet".into());
    }
    let mut found = 0;
    for unit in data.windows(6).filter(|unit| unit[..4] == [0, 0, 0, 1]) {
        match (unit[4] >> 1) & 63 {
            32 => found |= 1,
            33 => found |= 2,
            34 => found |= 4,
            19 | 20 => found |= 8,
            0..=31 => return Err("dependent HEVC frame".into()),
            _ => {}
        }
    }
    if found != 15 {
        return Err("missing HEVC VPS/SPS/PPS/IDR".into());
    }
    Ok(())
}
/// Receiver window dimensions may differ from the encoded image.
/// Selection is explicit: an internal laptop panel is a valid target too.
fn valid_target(info: &MonitorInfo) -> bool {
    (1..=32768).contains(&info.width)
        && (1..=32768).contains(&info.height)
        && info.x >= i64::from(i32::MIN)
        && info.y >= i64::from(i32::MIN)
        && info
            .x
            .checked_add(info.width)
            .is_some_and(|v| v <= i64::from(i32::MAX))
        && info
            .y
            .checked_add(info.height)
            .is_some_and(|v| v <= i64::from(i32::MAX))
}

pub fn prepare(inner: &Arc<SessionInner>, monitor: String) -> Result<u64, Error> {
    prepare_profile(inner, monitor, STANDARD)
}
pub fn prepare_profile(
    inner: &Arc<SessionInner>,
    monitor: String,
    profile: Profile,
) -> Result<u64, Error> {
    prepare_mode(inner, monitor, profile, false)
}
/// The `VideoCapabilities` name of a stream; 4:4:4 is an ordered HEVC stream.
pub fn picture_codec(profile: Profile, inter: bool, chroma444: bool) -> &'static str {
    if chroma444 && inter && profile.3 {
        sharescreen_protocol::frames::VIDEO_HEVC_444
    } else {
        codec_name(profile, inter)
    }
}
/// The `VideoCapabilities` name of a stream with this profile and frame mode.
pub fn codec_name(profile: Profile, inter: bool) -> &'static str {
    use sharescreen_protocol::frames::*;
    match (profile == JPEG && !inter, inter, profile.3) {
        (true, ..) => VIDEO_JPEG,
        (_, true, true) => VIDEO_HEVC_INTER,
        (_, true, false) => VIDEO_H264_INTER,
        _ => VIDEO_H264_INTRA,
    }
}
/// The peer declared (or, before 0.15, implied) that it receives this format at this size.
pub fn peer_allows(inner: &SessionInner, profile: Profile, inter: bool) -> bool {
    inner
        .peer_video_caps
        .read()
        .unwrap()
        .as_ref()
        .is_some_and(|c| c.allows(codec_name(profile, inter), profile.0, profile.1, profile.2))
}
pub fn same_release(inner: &SessionInner) -> bool {
    inner
        .peer_app_version
        .read()
        .unwrap()
        .as_deref()
        .is_some_and(|s| s.strip_suffix("-dev").unwrap_or(s) == env!("SHARESCREEN_APP_VERSION"))
}
pub fn prepare_mode(
    inner: &Arc<SessionInner>,
    monitor: String,
    profile: Profile,
    inter: bool,
) -> Result<u64, Error> {
    prepare_stream(inner, monitor, profile, inter, false)
}
/// `full_range` asks for a 0–255 picture; only a peer that declared `full` gets it.
pub fn prepare_stream(
    inner: &Arc<SessionInner>,
    monitor: String,
    profile: Profile,
    inter: bool,
    full_range: bool,
) -> Result<u64, Error> {
    prepare_picture(inner, monitor, profile, inter, full_range, false)
}
/// Also `chroma444`: an ordered HEVC 4:4:4 picture, only for a peer that declared `hevc_444`.
pub fn prepare_picture(
    inner: &Arc<SessionInner>,
    monitor: String,
    profile: Profile,
    inter: bool,
    full_range: bool,
    chroma444: bool,
) -> Result<u64, Error> {
    if chroma444 && !(inter && profile.3) {
        return Err(Error::State("4:4:4 requires ordered HEVC".into()));
    }
    if chroma444
        && !inner
            .peer_video_caps
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|c| {
                c.allows(
                    sharescreen_protocol::frames::VIDEO_HEVC_444,
                    profile.0,
                    profile.1,
                    profile.2,
                )
            })
    {
        return Err(Error::State("peer cannot receive 4:4:4 video".into()));
    }
    if inter && profile == JPEG {
        return Err(Error::State("JPEG requires independent frames".into()));
    }
    if !matches!(inner.phase(), Phase::Connected { .. }) {
        return Err(Error::State("not connected".into()));
    }
    let viewer = inner.peer_jpeg.load(Ordering::SeqCst);
    // A JPEG viewer also takes ordered H.264 at the sizes and rates it declared.
    if (profile == JPEG) != viewer && !(viewer && inter && !profile.3 && profile != JPEG) {
        return Err(Error::State("codec mismatch".into()));
    }
    if !inner.peer_video.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(Error::State("peer has no video receiver".into()));
    }
    if !peer_allows(inner, profile, inter) {
        return Err(Error::State("peer cannot receive this video format".into()));
    }
    if full_range
        && !inner
            .peer_video_caps
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|c| c.full_range())
    {
        return Err(Error::State("peer cannot receive full color range".into()));
    }
    let info = inner
        .monitors()
        .into_iter()
        .find(|m| m.id == monitor)
        .ok_or_else(|| Error::Input("unknown stream monitor".into()))?;
    if !valid_target(&info) {
        return Err(Error::Input("unsupported stream target geometry".into()));
    }
    let id = random_id();
    inner
        .video
        .begin_profile(monitor.clone(), id, profile)
        .map_err(Error::State)?;
    inner.video.state.lock().unwrap().status.inter = inter;
    inner.try_enqueue(ControlMsg::StreamPrepare {
        inter,
        profile: (profile != STANDARD).then_some(profile),
        stream_id: id,
        monitor,
        color_range: full_range.then(|| sharescreen_protocol::frames::RANGE_FULL.to_string()),
        chroma: chroma444.then(|| sharescreen_protocol::frames::CHROMA_444.to_string()),
    })?;
    Ok(id)
}

pub fn control(inner: &Arc<SessionInner>, msg: ControlMsg, client: bool) -> Result<(), String> {
    match msg {
        ControlMsg::StreamPrepare {
            inter,
            stream_id,
            monitor,
            profile,
            color_range,
            chroma,
        } if !client => {
            let Some(backend) = &inner.video.backend else {
                return Err("video receiver unsupported".into());
            };
            let info = inner
                .monitors()
                .into_iter()
                .find(|m| m.id == monitor)
                .ok_or("unknown stream monitor")?;
            if !valid_target(&info) {
                return Err("unsupported stream target geometry".into());
            }
            let spec = profile.unwrap_or(STANDARD);
            let full_range = match color_range.as_deref() {
                None | Some(sharescreen_protocol::frames::RANGE_STUDIO) => false,
                Some(sharescreen_protocol::frames::RANGE_FULL)
                    if backend.capabilities().full_range() =>
                {
                    true
                }
                Some(_) => return Err("stream color range unsupported".into()),
            };
            let chroma444 = match chroma.as_deref() {
                None => false,
                Some(sharescreen_protocol::frames::CHROMA_444) => true,
                Some(_) => return Err("stream chroma unsupported".into()),
            };
            // This receiver judges by what it decodes, not by the sender's release.
            if !backend.capabilities().allows(
                picture_codec(spec, inter, chroma444),
                spec.0,
                spec.1,
                spec.2,
            ) || chroma444 && !(inter && spec.3)
            {
                return Err("stream format unsupported".into());
            }
            if (inter && spec == JPEG)
                || ((spec == JPEG) != backend.jpeg()
                    && !(backend.jpeg() && inter && !spec.3 && spec != JPEG))
            {
                return Err("codec mismatch".into());
            }
            inner.video.begin_profile(monitor, stream_id, spec)?;
            if let Err(e) = backend.prepare_picture(&info, spec, full_range, chroma444) {
                return stream_error(inner, stream_id, e);
            }
            let token = grant();
            {
                let mut st = inner.video.state.lock().unwrap();
                if inner.is_breaking_down()
                    || st.status.stream_id != stream_id
                    || st.status.phase != "preparing"
                {
                    return Err("stream preparation cancelled".into());
                }
                st.status.inter = inter;
                st.grant = Some(token.clone());
                st.mark_ready();
            }
            inner
                .try_enqueue(ControlMsg::StreamReady {
                    inter,
                    profile,
                    stream_id,
                    grant: token,
                    cursor_overlay: backend.supports_cursor(),
                })
                .map_err(|e| e.to_string())?;
            let session = inner.clone();
            inner.video.task(crate::session::runtime::spawn(async move {
                receiver_watch(session, stream_id).await;
            }));
        }
        ControlMsg::StreamReady {
            inter,
            profile,
            stream_id,
            grant,
            cursor_overlay,
        } if client => {
            {
                let mut st = inner.video.state.lock().unwrap();
                if st.status.stream_id != stream_id || st.status.phase != "preparing" {
                    return Ok(());
                }
                if profile.unwrap_or(STANDARD) != st.profile || inter != st.status.inter {
                    return Err("video profile not acknowledged".into());
                }
                if crate::trust::hex_to_32(&grant).is_none() {
                    return Err("invalid video grant".into());
                }
                st.mark_ready();
                st.status.cursor_overlay = cursor_overlay;
                if inter {
                    let (tx, rx) = tokio::sync::mpsc::channel(3);
                    st.ordered = Some((tx, Some(rx)));
                }
            }
            let session = inner.clone();
            inner.video.task(crate::session::runtime::spawn(async move {
                if let Err(e) = send_video(session.clone(), stream_id, grant).await {
                    let _ = stream_error(&session, stream_id, e);
                }
            }));
        }
        ControlMsg::StreamPresented {
            stream_id,
            refresh: true,
            ..
        } if client => {
            let st = inner.video.state.lock().unwrap();
            if st.status.stream_id == stream_id && st.status.phase == "active" {
                inner.video.refresh.store(stream_id, Ordering::SeqCst);
            }
        }
        ControlMsg::StreamPresented {
            stream_id,
            frame_id,
            ..
        } if client => {
            let mut st = inner.video.state.lock().unwrap();
            if st.status.stream_id != stream_id
                || st.status.phase != "ready"
                || frame_id == 0
                || frame_id > st.last_frame
            {
                return Ok(());
            }
            st.status.phase = "presented".into();
            drop(st);
            inner
                .try_enqueue(ControlMsg::StreamCommit { stream_id })
                .map_err(|e| e.to_string())?;
        }
        ControlMsg::StreamCommit { stream_id } if !client => {
            let mut st = inner.video.state.lock().unwrap();
            if st.status.stream_id != stream_id
                || matches!(st.status.phase.as_str(), "off" | "error" | "stopping")
            {
                return Ok(());
            }
            if st.status.phase != "presented" {
                return Err("stream commit before presentation".into());
            }
            st.status.phase = "active".into();
            drop(st);
            inner
                .try_enqueue(ControlMsg::StreamCommitted { stream_id })
                .map_err(|e| e.to_string())?;
        }
        ControlMsg::StreamCommitted { stream_id } if client => {
            let mut st = inner.video.state.lock().unwrap();
            if st.status.stream_id != stream_id || st.status.phase != "presented" {
                return Ok(());
            }
            st.status.phase = "active".into();
        }
        ControlMsg::StreamCursor {
            stream_id,
            x,
            y,
            visible,
        } if !client => {
            let Some(backend) = inner.video.cursor_backend(stream_id) else {
                return Ok(());
            };
            // A little outside the picture is valid: the hot spot may sit on the edge.
            let margin = MAX_CURSOR_EDGE as i32;
            if !(-margin..=STREAM_WIDTH + margin).contains(&x)
                || !(-margin..=STREAM_HEIGHT + margin).contains(&y)
            {
                return Err("cursor position outside the stream".into());
            }
            backend.cursor(x, y, visible);
        }
        ControlMsg::StreamCursorImage {
            stream_id,
            width,
            height,
            hot_x,
            hot_y,
            bgra,
        } if !client => {
            if !(1..=MAX_CURSOR_EDGE).contains(&width)
                || !(1..=MAX_CURSOR_EDGE).contains(&height)
                || hot_x >= width
                || hot_y >= height
                || bgra.len() != (width * height * 4) as usize
            {
                return Err("invalid cursor image".into());
            }
            let Some(backend) = inner.video.cursor_backend(stream_id) else {
                return Ok(());
            };
            backend.cursor_image(width, height, hot_x, hot_y, &bgra);
        }
        ControlMsg::StreamStop { stream_id } => {
            if inner.video.status().stream_id != stream_id {
                return Ok(());
            }
            inner.video.stop(None)?;
            if !client {
                inner
                    .try_enqueue(ControlMsg::StreamStopped { stream_id })
                    .map_err(|e| e.to_string())?;
            }
        }
        ControlMsg::StreamStopped { stream_id } if client => {
            if inner.video.status().stream_id != stream_id {
                return Ok(());
            }
            inner.video.stop(None)?;
        }
        ControlMsg::StreamFailed { stream_id, reason } => {
            if inner.video.status().stream_id != stream_id {
                return Ok(());
            }
            inner.video.stop(Some(reason))?;
        }
        _ => return Err("unexpected stream message".into()),
    }
    Ok(())
}
fn stream_error(inner: &Arc<SessionInner>, id: u64, error: String) -> Result<(), String> {
    if inner.video.status().stream_id != id {
        return Ok(());
    }
    if !inner.video.stop_for(Some(id), Some(error.clone()))? {
        return Ok(());
    }
    if !inner.is_breaking_down() {
        inner
            .try_enqueue(ControlMsg::StreamFailed {
                stream_id: id,
                reason: error,
            })
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
/// Sender side. Returns false when nothing was sent: no overlay negotiated, no
/// open stream, or the control queue is full. A dropped cursor update is
/// harmless, so unlike input it never tears the session down.
pub fn send_cursor(inner: &Arc<SessionInner>, x: i32, y: i32, visible: bool) -> bool {
    let Some(stream_id) = inner.video.cursor_stream() else {
        return false;
    };
    let margin = MAX_CURSOR_EDGE as i32;
    inner.enqueue_droppable(ControlMsg::StreamCursor {
        stream_id,
        x: x.clamp(-margin, STREAM_WIDTH + margin),
        y: y.clamp(-margin, STREAM_HEIGHT + margin),
        visible,
    })
}
/// Sender side. `bgra` is premultiplied, rows from the top. Returns false when not sent.
pub fn send_cursor_image(
    inner: &Arc<SessionInner>,
    width: u32,
    height: u32,
    hot_x: u32,
    hot_y: u32,
    bgra: &[u8],
) -> bool {
    if !(1..=MAX_CURSOR_EDGE).contains(&width)
        || !(1..=MAX_CURSOR_EDGE).contains(&height)
        || hot_x >= width
        || hot_y >= height
        || bgra.len() != (width * height * 4) as usize
    {
        return false;
    }
    let Some(stream_id) = inner.video.cursor_stream() else {
        return false;
    };
    inner.enqueue_droppable(ControlMsg::StreamCursorImage {
        stream_id,
        width,
        height,
        hot_x,
        hot_y,
        bgra: bgra.to_vec(),
    })
}
pub fn stop(inner: &Arc<SessionInner>) -> Result<(), String> {
    let status = inner.video.status();
    if matches!(status.phase.as_str(), "off" | "error") {
        return Ok(());
    }
    inner.video.stop(None)?;
    inner.video.state.lock().unwrap().status.phase = "stopping".into();
    inner
        .try_enqueue(ControlMsg::StreamStop {
            stream_id: status.stream_id,
        })
        .map_err(|e| e.to_string())
}
async fn receiver_watch(inner: Arc<SessionInner>, id: u64) {
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    let mut last_refresh: Option<std::time::Instant> = None;
    loop {
        tick.tick().await;
        if inner.is_breaking_down() {
            break;
        }
        let (presented, refresh) = {
            let mut state = inner.video.state.lock().unwrap();
            if state.status.stream_id != id
                || matches!(state.status.phase.as_str(), "off" | "error" | "stopping")
            {
                break;
            }
            let backend = inner.video.backend.as_ref().unwrap();
            // Ask again at most every 250 ms: one key frame is on its way meanwhile.
            let refresh = state.status.phase == "active"
                && last_refresh.is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
                && backend.take_refresh();
            let presented = inner
                .video
                .backend
                .as_ref()
                .unwrap()
                .presented()
                .and_then(|frame| state.observe_frame(frame));
            (presented, refresh.then_some(state.last_frame.max(1)))
        };
        if let Some(frame) = refresh {
            last_refresh = Some(std::time::Instant::now());
            if inner
                .try_enqueue(ControlMsg::StreamPresented {
                    stream_id: id,
                    frame_id: frame,
                    refresh: true,
                })
                .is_err()
            {
                break;
            }
        }
        match presented {
            Ok(Some(frame)) => {
                if inner
                    .try_enqueue(ControlMsg::StreamPresented {
                        stream_id: id,
                        frame_id: frame,
                        refresh: false,
                    })
                    .is_err()
                {
                    break;
                }
            }
            Err(e) => {
                let _ = stream_error(&inner, id, e);
                break;
            }
            _ => {}
        }
    }
}
async fn send_video(inner: Arc<SessionInner>, id: u64, token: String) -> Result<(), String> {
    let link = inner
        .video
        .link
        .lock()
        .unwrap()
        .clone()
        .ok_or("video endpoint unavailable")?;
    let socket = if link.address.is_ipv4() {
        tokio::net::TcpSocket::new_v4()
    } else {
        tokio::net::TcpSocket::new_v6()
    }
    .map_err(|e| e.to_string())?;
    // A small send buffer keeps queued video short on a slow link and makes a full link visible
    // as slow writes, which the controller uses to lower the bitrate.
    let _ = socket.set_send_buffer_size(VIDEO_SEND_BUFFER);
    let tcp = tokio::time::timeout(Duration::from_secs(5), socket.connect(link.address))
        .await
        .map_err(|_| "video connect timeout")?
        .map_err(|e| e.to_string())?;
    tcp.set_nodelay(true).map_err(|e| e.to_string())?;
    let name =
        rustls_pki_types::ServerName::try_from(format!("{}.ip.sharescreen", link.address.ip()))
            .map_err(|e| e.to_string())?;
    let mut tls = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_rustls::TlsConnector::from(link.config).connect(name, tcp),
    )
    .await
    .map_err(|_| "video TLS timeout")?
    .map_err(|e| e.to_string())?;
    if crate::client::peer_fingerprint_hex(&tls).map_err(|e| e.to_string())?
        != inner
            .peer_fingerprint
            .read()
            .unwrap()
            .clone()
            .unwrap_or_default()
    {
        return Err("video peer differs from control peer".into());
    }
    let env = sharescreen_protocol::Envelope {
        protocol: sharescreen_protocol::PROTOCOL_CURRENT,
        session_id: inner.nonce_get(),
        generation: inner.nonce_get(),
        seq: 1,
        payload: ControlMsg::VideoOpen {
            stream_id: id,
            grant: token,
        },
    };
    let hello = sharescreen_protocol::codec::encode(&env).map_err(|e| e.to_string())?;
    crate::framing::write_all_with_timeout(&mut tls, &hello, Duration::from_secs(2))
        .await
        .map_err(|e| e.to_string())?;
    let ordered = {
        let mut st = inner.video.state.lock().unwrap();
        if st.status.stream_id != id {
            return Ok(());
        }
        st.ordered.as_mut().and_then(|(_, rx)| rx.take())
    };
    if let Some(mut rx) = ordered {
        let fps = inner.video.state.lock().unwrap().profile.2;
        let mut pacer = Pacer::default();
        loop {
            match tokio::time::timeout(Duration::from_secs(1), rx.recv()).await {
                Ok(Some(packet)) => {
                    inner.diagnostics.record_send(id, packet.id);
                    let started = std::time::Instant::now();
                    let pace = pacer.plan(packet.data.len(), fps);
                    write_paced(&mut tls, id, Some(&packet), pace).await?;
                    inner.diagnostics.record_video(packet.data.len());
                    inner.diagnostics.record_video_write(started.elapsed());
                }
                Ok(None) => return Ok(()),
                Err(_) => write_packet(&mut tls, id, None).await?,
            }
        }
    }
    let mut latest = inner.video.latest.subscribe();
    let initial = latest.borrow_and_update().clone();
    if let Some(packet) = initial {
        // Measured like every later frame, or a stream whose only frame is this one never
        // reports a queueing delay.
        inner.diagnostics.record_send(id, packet.id);
        let started = std::time::Instant::now();
        write_packet(&mut tls, id, Some(&packet)).await?;
        inner.diagnostics.record_video(packet.data.len());
        inner.diagnostics.record_video_write(started.elapsed());
    }
    let mut heartbeat = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            result=latest.changed()=>{result.map_err(|_|"video queue closed")?;let packet=latest.borrow_and_update().clone();
                if let Some(packet)=packet {inner.diagnostics.record_send(id,packet.id);let started=std::time::Instant::now();write_packet(&mut tls,id,Some(&packet)).await?;inner.diagnostics.record_video(packet.data.len());inner.diagnostics.record_video_write(started.elapsed());}
            }
            _=heartbeat.tick()=>{write_packet(&mut tls,id,None).await?;}
        }
    }
}
pub async fn accept_video(
    inner: Arc<SessionInner>,
    mut tls: tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    env: sharescreen_protocol::Envelope,
    peer: &str,
) -> Result<(), String> {
    let ControlMsg::VideoOpen { stream_id, grant } = env.payload else {
        return Err("video-open required".into());
    };
    if env.seq != 1
        || env.session_id != inner.nonce_get()
        || env.generation != inner.nonce_get()
        || inner.peer_fingerprint.read().unwrap().as_deref() != Some(peer)
    {
        return Err("video binding mismatch".into());
    }
    {
        let mut st = inner.video.state.lock().unwrap();
        if st.status.stream_id != stream_id
            || st.status.phase != "ready"
            || st
                .grant
                .as_ref()
                .is_none_or(|token| !crate::identity::ct_hex_eq(token, &grant))
        {
            return Err("video grant mismatch".into());
        }
        st.grant = None; // single use
    }
    let session = inner.clone();
    inner.video.task(crate::session::runtime::spawn(async move {
        let mut last = 0;
        loop {
            if session.is_breaking_down()
                || session.video.status().stream_id != stream_id
                || matches!(
                    session.video.status().phase.as_str(),
                    "off" | "error" | "stopping"
                )
            {
                break;
            }
            let profile = session.video.state.lock().unwrap().profile;
            let result = read_packet(
                &mut tls,
                stream_id,
                last,
                profile,
                session.video.status().inter,
            )
            .await;
            match result {
                Ok(Some(packet)) => {
                    last = packet.id;
                    session.diagnostics.record_arrival(stream_id, packet.id);
                    // Never overwrite a pending reference frame. Yield outside all session locks.
                    if session.video.status().inter {
                        // Allow a transient device stall without losing the reference chain.
                        // Bound the wait below the two-second transport write timeout.
                        let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
                        while !session.video.backend.as_ref().unwrap().accepts_next() {
                            if session.is_breaking_down()
                                || session.video.status().stream_id != stream_id
                                || matches!(
                                    session.video.status().phase.as_str(),
                                    "off" | "error" | "stopping"
                                )
                            {
                                return;
                            }
                            if tokio::time::Instant::now() >= deadline {
                                let _ = stream_error(
                                    &session,
                                    stream_id,
                                    "decode queue stalled".into(),
                                );
                                return;
                            }
                            tokio::time::sleep(Duration::from_millis(1)).await;
                        }
                    }
                    let outcome = {
                        let state = session.video.state.lock().unwrap();
                        if session.is_breaking_down()
                            || state.status.stream_id != stream_id
                            || matches!(state.status.phase.as_str(), "off" | "error" | "stopping")
                        {
                            break;
                        }
                        session.video.backend.as_ref().unwrap().submit(&packet)
                    };
                    if let Err(e) = outcome {
                        let _ = stream_error(&session, stream_id, e);
                        break;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = stream_error(&session, stream_id, e);
                    break;
                }
            }
        }
    }));
    Ok(())
}
/// Bytes the kernel may hold for the video socket: about 250 ms at the 1080p60 H.264 bitrate.
pub const VIDEO_SEND_BUFFER: u32 = 512 * 1024;

/// Spreads a frame much larger than usual (a key frame, a full-screen change) over about one
/// frame time instead of handing it to the socket at once, so it does not arrive at a Wi-Fi
/// access point as one burst. Ordinary frames go out whole and add no delay.
#[derive(Debug, Default)]
pub struct Pacer {
    /// Moving average of frame sizes in bytes (1/8 weight for each new frame).
    average: f64,
}
impl Pacer {
    pub const CHUNK: usize = 64 * 1024;
    /// Frames up to this size always go out whole.
    pub const SMALL: usize = 128 * 1024;
    /// Longest pause between two chunks.
    pub const MAX_GAP: Duration = Duration::from_millis(4);
    /// Chunk size and pause between chunks for a frame of `len` bytes at `fps`.
    pub fn plan(&mut self, len: usize, fps: u32) -> (usize, Duration) {
        let typical = self.average;
        self.average = if typical == 0.0 {
            len as f64
        } else {
            typical + (len as f64 - typical) / 8.0
        };
        if len <= Self::SMALL || typical == 0.0 || (len as f64) <= typical * 4.0 {
            return (len.max(1), Duration::ZERO);
        }
        let chunks = len.div_ceil(Self::CHUNK) as u32;
        let frame = Duration::from_secs(1) / fps.clamp(1, 240);
        (Self::CHUNK, (frame / chunks).min(Self::MAX_GAP))
    }
}

async fn write_packet<W: tokio::io::AsyncWrite + Unpin>(
    writer: &mut W,
    stream: u64,
    packet: Option<&Packet>,
) -> Result<(), String> {
    write_paced(writer, stream, packet, (usize::MAX, Duration::ZERO)).await
}
/// Writes one packet; the payload after the first TLS record goes out in `pace.0`-byte chunks
/// with `pace.1` between them (see `Pacer`). The wire format does not change.
async fn write_paced<W: tokio::io::AsyncWrite + Unpin>(
    writer: &mut W,
    stream: u64,
    packet: Option<&Packet>,
    pace: (usize, Duration),
) -> Result<(), String> {
    let id = packet.map_or(0, |p| p.id);
    let data = packet.map_or(&[][..], |p| p.data.as_slice());
    // Submit header and first payload bytes in one TLS record. Avoid
    // duplicating multi-megabyte frames and keep the same wire format.
    let prefix = data.len().min(16384 - 28);
    let mut header = Vec::with_capacity(28 + prefix);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&stream.to_le_bytes());
    header.extend_from_slice(&id.to_le_bytes());
    header.extend_from_slice(&(data.len() as u32).to_le_bytes());
    header.extend_from_slice(&data[..prefix]);
    tokio::time::timeout(Duration::from_secs(2), async {
        writer.write_all(&header).await?;
        let mut rest = &data[prefix..];
        while !rest.is_empty() {
            let (chunk, tail) = rest.split_at(rest.len().min(pace.0.max(1)));
            writer.write_all(chunk).await?;
            rest = tail;
            if !rest.is_empty() && !pace.1.is_zero() {
                writer.flush().await?;
                tokio::time::sleep(pace.1).await;
            }
        }
        writer.flush().await
    })
    .await
    .map_err(|_| "video write timeout")?
    .map_err(|e: std::io::Error| e.to_string())
}
async fn read_packet<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut R,
    stream: u64,
    last: u64,
    profile: Profile,
    inter: bool,
) -> Result<Option<Packet>, String> {
    let mut header = [0; 28];
    tokio::time::timeout(Duration::from_secs(3), reader.read_exact(&mut header))
        .await
        .map_err(|_| "video idle timeout")?
        .map_err(|e| e.to_string())?;
    if &header[..8] != MAGIC || u64::from_le_bytes(header[8..16].try_into().unwrap()) != stream {
        return Err("invalid video stream header".into());
    }
    let id = u64::from_le_bytes(header[16..24].try_into().unwrap());
    let len = u32::from_le_bytes(header[24..].try_into().unwrap()) as usize;
    if len == 0 && id == 0 {
        return Ok(None);
    }
    if len > MAX_VIDEO || id <= last || id > MAX_FRAME_ID {
        return Err("video size/replay rejected".into());
    }
    let mut data = vec![0; len];
    tokio::time::timeout(Duration::from_secs(2), reader.read_exact(&mut data))
        .await
        .map_err(|_| "video body timeout")?
        .map_err(|e| e.to_string())?;
    check_sequence(&data, profile, inter, last, id)?;
    Ok(Some(Packet { id, data }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn idr() -> Vec<u8> {
        vec![
            0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 1, 0, 0, 0, 1, 0x65, 1,
        ]
    }
    #[test]
    fn receiver_setup_does_not_consume_the_first_frame_budget() {
        let hub = VideoHub::new(None);
        hub.begin("panel".into(), 1).unwrap();
        let mut state = hub.state.lock().unwrap();
        state.started -= Duration::from_secs(10);
        state.mark_ready();
        assert_eq!(state.observe_frame(None), Ok(None));
        state.started -= Duration::from_secs(8);
        assert!(state.observe_frame(None).is_err());
    }
    #[test]
    fn old_sender_cannot_publish_into_retried_stream() {
        let hub = VideoHub::new(None);
        hub.begin("panel".into(), 1).unwrap();
        hub.state.lock().unwrap().mark_ready();
        hub.submit_for(1, 1, idr()).unwrap();
        hub.stop(None).unwrap();
        hub.begin("panel".into(), 2).unwrap();
        hub.state.lock().unwrap().mark_ready();
        assert!(hub.submit_for(1, 2, idr()).is_err());
        assert!(hub.latest.borrow().is_none());
        hub.submit_for(2, 1, idr()).unwrap();
    }
    #[test]
    fn first_frame_on_timeout_tick_wins_once() {
        let hub = VideoHub::new(None);
        hub.begin("panel".into(), 1).unwrap();
        let mut state = hub.state.lock().unwrap();
        state.status.phase = "ready".into();
        assert_eq!(state.observe_frame(None), Ok(None));
        state.started -= Duration::from_secs(9);
        assert_eq!(state.observe_frame(None), Err("first-frame-timeout".into()));
        assert_eq!(state.observe_frame(Some(7)), Ok(Some(7)));
        assert_eq!(state.status.phase, "presented");
        assert_eq!(state.observe_frame(Some(7)), Ok(None));
        assert_eq!(state.observe_frame(None), Ok(None));
    }
    #[test]
    fn independent_frames_and_latest_slot_are_bounded() {
        assert!(validate_idr(&idr()).is_ok());
        let mut dependent = idr();
        dependent[16] = 0x61;
        assert!(validate_idr(&dependent).is_err());
        assert!(validate_idr(&vec![0; MAX_VIDEO + 1]).is_err());
        let hub = VideoHub::new(None);
        hub.begin("Dell".into(), 1).unwrap();
        hub.state.lock().unwrap().status.phase = "ready".into();
        for id in 1..=200 {
            hub.submit(id, idr()).unwrap();
        }
        assert_eq!(hub.latest.borrow().as_ref().unwrap().id, 200);
        assert!(hub.submit(199, idr()).is_err());
        assert!(hub.submit(MAX_FRAME_ID + 1, idr()).is_err());
        assert_eq!(hub.blocked_monitor().as_deref(), Some("Dell"));
        hub.stop(None).unwrap();
        assert!(hub.latest.borrow().is_none());
        assert!(hub.blocked_monitor().is_none());
    }
    #[test]
    fn selected_receiver_accepts_internal_panels_and_scaled_high_resolution_targets() {
        let mut info = MonitorInfo {
            id: "selected".into(),
            name: "Any brand".into(),
            x: -3840,
            y: 0,
            width: 3840,
            height: 2160,
            scale: 150,
            stable_id: None,
            connector: None,
            is_internal: Some(false),
        };
        assert!(valid_target(&info));
        info.is_internal = Some(true);
        info.width = 1920;
        info.height = 1200;
        assert!(valid_target(&info));
        info.is_internal = None;
        info.width = 1080;
        info.height = 1920;
        assert!(valid_target(&info));
        info.width = 0;
        assert!(!valid_target(&info));
        info.width = 32769;
        assert!(!valid_target(&info));
        info.width = 1920;
        info.x = i64::MAX;
        assert!(!valid_target(&info));
        info.x = i64::from(i32::MAX);
        assert!(!valid_target(&info));
    }
    #[test]
    fn ip_requires_refresh_and_continuity() {
        let p = [0, 0, 0, 1, 0x41, 0x88];
        let key = [
            0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 1, 0, 0, 0, 1, 0x65, 0x88,
        ];
        assert!(check_sequence(&key, STANDARD, true, 0, 1).is_ok());
        assert!(check_sequence(&p, STANDARD, true, 0, 1).is_err());
        assert!(check_sequence(&p, STANDARD, true, 1, 2).is_ok());
        assert!(check_sequence(&p, STANDARD, true, 1, 3).is_err());
        assert!(check_sequence(&p, STANDARD, false, 1, 2).is_err());
        let hevc = (1920, 1080, 60, true);
        let key: Vec<u8> = [32, 33, 34, 19]
            .into_iter()
            .flat_map(|v| [0, 0, 0, 1, v << 1, 1, 128])
            .collect();
        assert!(check_sequence(&key, hevc, true, 0, 1).is_ok());
        assert!(check_sequence(&[0, 0, 0, 1, 2, 1, 128], hevc, true, 1, 2).is_ok());
        assert!(check_sequence(
            &[key.as_slice(), &[0, 0, 1, 2, 1, 128]].concat(),
            hevc,
            true,
            1,
            2
        )
        .is_err());
    }
    #[tokio::test]
    async fn packet_prefix_preserves_payload_and_heartbeat() {
        for size in [105, 16355, 16356, 16357, 80000] {
            let mut data = idr();
            data.resize(size, 7);
            let packet = Packet { id: 1, data };
            let mut wire = Vec::new();
            write_packet(&mut wire, 1, None).await.unwrap();
            write_packet(&mut wire, 1, Some(&packet)).await.unwrap();
            let mut input = &wire[..];
            assert!(read_packet(&mut input, 1, 0, STANDARD, false)
                .await
                .unwrap()
                .is_none());
            let received = read_packet(&mut input, 1, 0, STANDARD, false)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(received.data, packet.data);
            assert!(input.is_empty());
        }
    }
    #[tokio::test]
    async fn paced_writes_keep_the_wire_format() {
        let mut data = idr();
        data.resize(200_000, 7);
        let packet = Packet { id: 1, data };
        let mut whole = Vec::new();
        write_packet(&mut whole, 1, Some(&packet)).await.unwrap();
        let mut paced = Vec::new();
        write_paced(
            &mut paced,
            1,
            Some(&packet),
            (Pacer::CHUNK, Duration::from_millis(1)),
        )
        .await
        .unwrap();
        assert_eq!(paced, whole);
        let mut input = &paced[..];
        let received = read_packet(&mut input, 1, 0, STANDARD, false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(received.data, packet.data);
    }
    #[tokio::test]
    async fn binary_framing_rejects_replay_binding_and_oversize() {
        for variant in ["valid", "replay", "binding", "oversize"] {
            let (mut tx, mut rx) = tokio::io::duplex(256);
            let variant = variant.to_string();
            let stream = if variant == "binding" { 2 } else { 1 };
            let mut data = Vec::new();
            data.extend_from_slice(MAGIC);
            data.extend_from_slice(&(stream as u64).to_le_bytes());
            data.extend_from_slice(&1u64.to_le_bytes());
            let length = if variant == "oversize" {
                MAX_VIDEO + 1
            } else {
                idr().len()
            };
            data.extend_from_slice(&(length as u32).to_le_bytes());
            data.extend_from_slice(&idr());
            tx.write_all(&data).await.unwrap();
            let result = read_packet(
                &mut rx,
                1,
                if variant == "replay" { 1 } else { 0 },
                STANDARD,
                false,
            )
            .await;
            assert_eq!(result.is_ok(), variant == "valid");
        }
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    #[test]
    fn profiles_and_hevc_access_units() {
        assert!(valid_profile(STANDARD));
        assert!(valid_profile((3840, 2160, 60, true)));
        assert!(valid_profile((3840, 1080, 60, true)));
        // Pacing: ordinary frames whole; a frame 4x the usual size spread over one frame time.
        let mut pacer = Pacer::default();
        assert_eq!(pacer.plan(300_000, 60), (300_000, Duration::ZERO));
        for _ in 0..20 {
            assert_eq!(pacer.plan(40_000, 60).1, Duration::ZERO);
        }
        let (chunk, gap) = pacer.plan(1_000_000, 60);
        assert_eq!(chunk, Pacer::CHUNK);
        assert!(gap > Duration::ZERO && gap <= Pacer::MAX_GAP);
        assert!(gap * 1_000_000usize.div_ceil(Pacer::CHUNK) as u32 <= Duration::from_millis(17));
        assert_eq!(
            pacer.plan(100_000, 60).1,
            Duration::ZERO,
            "under 128 KiB stays whole"
        );
        assert_eq!(Pacer::default().plan(5_000_000, 0).1, Duration::ZERO);
        assert!(valid_profile((1920, 1200, 60, false)));
        assert!(!valid_profile((5120, 1440, 60, true)));
        assert!(!valid_profile((1918, 1080, 60, true)));
        assert!(!valid_profile((1920, 1080, 120, false)));
        let packet = |kind| {
            [32u8, 33, 34, kind]
                .into_iter()
                .flat_map(|n| [0, 0, 0, 1, n << 1, 1])
                .collect::<Vec<_>>()
        };
        assert!(validate_packet(&packet(19), true).is_ok());
        assert!(validate_packet(&packet(1), true).is_err());
        assert!(validate_packet(&packet(19)[6..], true).is_err());
    }
}

/// Task 6.1: malformed video packets and SSVIDEO1 headers are refused without a panic and
/// without allocating from an unchecked length.
#[cfg(test)]
mod malformed_tests {
    use super::*;
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }
    fn avc_idr() -> Vec<u8> {
        let mut v = Vec::new();
        for nal in [0x67u8, 0x68, 0x65] {
            v.extend_from_slice(&[0, 0, 0, 1, nal, 1, 2, 3]);
        }
        v
    }
    fn hevc_idr() -> Vec<u8> {
        let mut v = Vec::new();
        for kind in [32u8, 33, 34, 19] {
            v.extend_from_slice(&[0, 0, 0, 1, kind << 1, 1, 2, 3]);
        }
        v
    }
    fn header(stream: u64, id: u64, len: u32) -> Vec<u8> {
        let mut h = MAGIC.to_vec();
        h.extend_from_slice(&stream.to_le_bytes());
        h.extend_from_slice(&id.to_le_bytes());
        h.extend_from_slice(&len.to_le_bytes());
        h
    }

    #[test]
    fn truncated_and_mutated_access_units_never_panic() {
        assert!(validate_packet(&avc_idr(), false).is_ok());
        assert!(validate_packet(&hevc_idr(), true).is_ok());
        let profiles = [STANDARD, (1920, 1080, 60, true), JPEG];
        let mut rng = Rng(0x0015_51DE);
        for round in 0..30_000 {
            let mut data = if round % 2 == 0 {
                avc_idr()
            } else {
                hevc_idr()
            };
            match round % 3 {
                0 => data.truncate(rng.below(data.len())),
                1 => {
                    for _ in 0..1 + rng.below(3) {
                        let at = rng.below(data.len());
                        data[at] = rng.next() as u8;
                    }
                }
                _ => {
                    let n = rng.below(48);
                    data = (0..n).map(|_| [0u8, 1, 0x65, 0x26][rng.below(4)]).collect();
                }
            }
            let profile = profiles[rng.below(profiles.len())];
            let _ = validate_packet(&data, profile.3);
            let _ = validate_idr(&data);
            let _ = check_frame(&data, profile);
            let last = [0, 1, 41, u64::MAX - 1, u64::MAX][rng.below(5)];
            let id = last.wrapping_add([0, 1, 2][rng.below(3)]);
            let _ = check_sequence(&data, profile, rng.below(2) == 0, last, id);
        }
        // A start code with no NAL header after it.
        assert!(check_sequence(&[0, 0, 0, 1], STANDARD, true, 1, 2).is_err());
        assert!(check_sequence(&[0, 0, 0, 1, 0x40], (1920, 1080, 60, true), true, 1, 2).is_err());
        // Forbidden-zero bit set.
        assert!(check_sequence(&[0, 0, 0, 1, 0xE5, 1, 2], STANDARD, true, 0, 1).is_err());
    }

    #[test]
    fn ordered_streams_refuse_gaps_replays_and_overflow() {
        let predicted = [0, 0, 0, 1, 0x41, 1, 2, 3];
        assert!(check_sequence(&avc_idr(), STANDARD, true, 0, 1).is_ok());
        assert!(check_sequence(&predicted, STANDARD, true, 1, 2).is_ok());
        for (last, id) in [(1, 1), (1, 3), (5, 4), (u64::MAX, 0), (u64::MAX, u64::MAX)] {
            assert!(
                check_sequence(&predicted, STANDARD, true, last, id).is_err(),
                "{last} {id}"
            );
        }
        // A predicted frame before any refresh, and a refresh missing its parameter sets.
        assert!(check_sequence(&predicted, STANDARD, true, 0, 1).is_err());
        assert!(check_sequence(&[0, 0, 0, 1, 0x65, 1, 2, 3], STANDARD, true, 0, 1).is_err());
        // Oversized units are refused before they are walked.
        let mut huge = vec![0u8; MAX_VIDEO + 1];
        huge[..4].copy_from_slice(&[0, 0, 0, 1]);
        assert!(check_sequence(&huge, STANDARD, true, 1, 2).is_err());
        assert!(validate_packet(&huge, false).is_err() && validate_packet(&huge, true).is_err());
    }

    #[tokio::test]
    async fn stream_headers_are_checked_before_the_body_is_allocated() {
        let read = |bytes: Vec<u8>, last: u64| async move {
            let mut reader = bytes.as_slice();
            read_packet(&mut reader, 7, last, STANDARD, false).await
        };
        let body = avc_idr();
        let mut ok = header(7, 1, body.len() as u32);
        ok.extend_from_slice(&body);
        assert_eq!(read(ok.clone(), 0).await.unwrap().unwrap().id, 1);
        // End of stream marker.
        assert!(read(header(7, 0, 0), 0).await.unwrap().is_none());
        // Wrong magic, wrong stream, replayed or out-of-range ids, oversized lengths: no body read.
        let mut wrong = ok.clone();
        wrong[7] = b'2';
        assert!(read(wrong, 0).await.is_err());
        assert!(read(header(8, 1, 10), 0).await.is_err());
        assert!(read(header(7, 1, 10), 1).await.is_err());
        assert!(read(header(7, MAX_FRAME_ID + 1, 10), 0).await.is_err());
        assert!(read(header(7, 2, u32::MAX), 1).await.is_err());
        assert!(read(header(7, 2, MAX_VIDEO as u32 + 1), 1).await.is_err());
        // A body shorter than its declared length, and a cut header.
        assert!(read(ok[..ok.len() - 1].to_vec(), 0).await.is_err());
        assert!(read(ok[..20].to_vec(), 0).await.is_err());
    }
}
