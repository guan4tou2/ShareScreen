//! 控制與輸入訊息型別。
//!
//! 所有訊息帶 `session_id` + `generation` + `seq`：
//! - `generation` 對應一次模式切換；過期回复由核心 reducer 忽略。
//! - `seq` 單調遞增；違序回 `ProtocolError::Sequence`（防重放）。
//!
//! 向後相容策略：`protocol` (major,minor) 不同時拒絕；未知 variant 觸發
//! `ProtocolError::UnknownType`。

use crate::NetworkInventory;
use serde::{Deserialize, Serialize};

/// 協定點（major,minor）。
pub type ProtoVersion = (u16, u16);

/// 目前實作的協定版本。
pub const PROTOCOL_CURRENT: ProtoVersion = (0, 1);

/// Recent successful pointer handling, no positions or input contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputStats {
    pub samples: u32,
    pub mean_us: u32,
    pub max_us: u32,
}
impl InputStats {
    pub fn valid(&self) -> bool {
        (1..=512).contains(&self.samples) && self.mean_us <= self.max_us && self.max_us <= 2_000_000
    }
}

/// 信封。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    /// 協定版本（檢查用）。
    pub protocol: ProtoVersion,
    /// session（配對協商）。
    pub session_id: u64,
    /// 模式 generation。
    pub generation: u64,
    /// 單調序號。
    pub seq: u64,
    /// 負載。
    #[serde(flatten)]
    pub payload: ControlMsg,
}

/// A controller that handles `ControlMsg::AgentLocked` instead of a disconnect.
pub const FEATURE_AGENT_LOCKED: &str = "agent-locked";
/// The sender accepts files up to 256 MiB, streamed to disk (0.15). Without it a peer takes
/// files up to 16 MiB. Both ends list it in their Hello.
pub const FEATURE_LARGE_FILES: &str = "large-files";
/// The sender copies and pastes files through the clipboard (0.15): a copy only announces
/// names and sizes (`ClipboardFiles`), and the files move when someone pastes. Both ends list
/// it in their Hello; otherwise files move only with the older send and save buttons.
pub const FEATURE_FILE_PASTE: &str = "file-paste";

/// One copied file, as announced in `ControlMsg::ClipboardFiles`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasteFile {
    pub name: String,
    pub size: u64,
}

/// 控制訊息本體。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "body", rename_all = "kebab-case")]
pub enum ControlMsg {
    WorkspaceLayout {
        revision: u64,
        layout: String,
    },
    WorkspaceEdit {
        revision: u64,
        positions: Vec<[i32; 2]>,
    },
    WorkspaceAccess {
        enabled: bool,
    },
    WorkspaceRequest {
        action: u8,
    },
    DeskGrant {
        epoch: u64,
        edges: Vec<(String, i32, i32, i32)>,
    },
    DeskEvent {
        epoch: u64,
        data: [i32; 3],
    },
    DeskPause {
        epoch: u64,
        landing: Option<(String, i32, i32)>,
    },
    /// 開場：雙端交換公開指紋 ID 與能力。
    Hello {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        roles: Option<crate::roles::Offer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input_target: Option<(u32, u32)>,
        #[serde(default)]
        network_diagnostics: bool,
        /// 對端公開 ID（可顯示給使用者確認固定憑證指紋）。
        public_id: String,
        /// 應用層版本（顯示用）。
        app_version: String,
        /// Sender operating system ("macos" or "windows"). Absent from peers
        /// before 0.14.11; the UI then names the peer without assuming its OS.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        platform: Option<String>,
        /// The sender's computer name for the other side's device list. Absent from peers before
        /// 0.15; receivers pass it through [`display_name`] before showing or saving it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        display_name: Option<String>,
        /// Optional messages the sender understands, such as `FEATURE_AGENT_LOCKED`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        features: Vec<String>,
    },
    /// Hello 回覆：提供能力集。
    Capabilities(Capabilities),
    /// 請求切換對端到 Dell-Mac-Receiver 角色（Mac → Windows）。
    PrepareMode(PrepareMode),
    /// 對端就緒（Windows Agent 收到 prepare 後）。
    Ready {
        /// 進行中的 generation。
        generation: u64,
    },
    /// 提交拓撲切換（首幀確認後）。
    CommitMode(CommitMode),
    /// 回滾（任何階段的補償）。
    Abort {
        /// 進行中的 generation。
        generation: u64,
        /// 英文 token 原因。
        reason: String,
    },
    /// 心跳。
    Heartbeat {
        /// 送出的 monotonically increasing 毫秒時間（發送端本機時間）。
        t_ms: u64,
    },
    LinkProbe,
    LinkProbeAck {
        public_id: String,
        #[serde(default)]
        network: Option<NetworkInventory>,
    },
    LinkPing {
        token: u64,
    },
    LinkPong {
        token: u64,
        network: Option<NetworkInventory>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        video_stats: Option<VideoStats>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input_stats: Option<InputStats>,
        /// When recent video frames arrived (0.15): lets the sender measure queueing delay.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        video_arrivals: Option<VideoArrivals>,
    },
    /// Mac → Windows 的輸入（僅在活的連線與授權 surface 上）。
    Input(InputEvent),
    /// 立即釋放所有遠端按鍵／滑鼠。
    ReleaseAll {
        /// 進行中的 generation。
        generation: u64,
        /// Normal ownership return, not an emergency release. Older receivers ignore it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        returning_to_mac: bool,
    },
    StreamPrepare {
        inter: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<(u32, u32, u32, bool)>,
        stream_id: u64,
        monitor: String,
        /// `full` when the picture uses 0–255 (0.15). Sent only to receivers that declared
        /// `full` in their Capabilities; absent means 16–235.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_range: Option<String>,
        /// `444` for an HEVC 4:4:4 picture (0.15). Sent only to receivers that declared
        /// `hevc_444`; absent means 4:2:0.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chroma: Option<String>,
    },
    StreamReady {
        inter: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<(u32, u32, u32, bool)>,
        stream_id: u64,
        grant: String,
        /// The receiver draws the Mac cursor itself from `StreamCursor` messages.
        /// Absent from older receivers; the sender then keeps the cursor in the video.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cursor_overlay: bool,
    },
    /// Mac cursor position on the stream, in encoded pixels (Mac → Windows).
    /// Only sent after `StreamReady` announced `cursor_overlay`.
    StreamCursor {
        stream_id: u64,
        x: i32,
        y: i32,
        visible: bool,
    },
    /// Mac cursor picture, premultiplied BGRA rows from the top (Mac → Windows).
    StreamCursorImage {
        stream_id: u64,
        width: u32,
        height: u32,
        hot_x: u32,
        hot_y: u32,
        #[serde(with = "serde_bytes_base64")]
        bgra: Vec<u8>,
    },
    StreamPresented {
        stream_id: u64,
        frame_id: u64,
        /// The receiver needs a key frame now (0.15). Sent while the stream is active, where
        /// older controllers ignore this message entirely.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        refresh: bool,
    },
    StreamCommit {
        stream_id: u64,
    },
    StreamCommitted {
        stream_id: u64,
    },
    StreamStop {
        stream_id: u64,
    },
    StreamStopped {
        stream_id: u64,
    },
    StreamFailed {
        stream_id: u64,
        reason: String,
    },
    VideoOpen {
        stream_id: u64,
        grant: String,
    },
    /// Controller → agent: switch plain-text clipboard sharing on or off.
    /// Only sent to an agent that announced `clipboard_text`.
    ClipboardState {
        enabled: bool,
    },
    /// Either direction, only while sharing is on: one piece of UTF-8 text.
    /// `index` counts from 0 to `count - 1`; pieces of one `transfer` arrive in order.
    ClipboardChunk {
        transfer: u64,
        index: u16,
        count: u16,
        #[serde(with = "serde_bytes_base64")]
        data: Vec<u8>,
    },
    AttachmentMode {
        images: bool,
    },
    /// Either direction, only between ends whose Hello lists `FEATURE_FILE_PASTE` and while
    /// sharing is on: the sender's clipboard now holds these files (none: it no longer does).
    /// With `push` the files follow at once, in this order, for a paste on the receiver.
    ClipboardFiles {
        transfer: u64,
        files: Vec<PasteFile>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        push: bool,
    },
    /// Someone pastes the announced `transfer`: send its files, in the announced order.
    FilePasteRequest {
        transfer: u64,
    },
    /// The receiver put every file of `transfer` on its clipboard.
    FilePasteReady {
        transfer: u64,
    },
    /// Either end gives up on `transfer`; nothing is pasted.
    FilePasteFailed {
        transfer: u64,
        reason: String,
    },
    AttachmentChunk {
        transfer: u64,
        index: u16,
        count: u16,
        #[serde(with = "serde_bytes_base64")]
        data: Vec<u8>,
    },
    /// Controller → agent, only to an agent whose Capabilities set `update_receiver`: the
    /// controller carries a newer agent installer. These three messages keep their shape in
    /// every later release, because a newer controller updates an older agent with them.
    UpdateOffer {
        version: String,
        build: String,
        size: u64,
        /// Lower-case hex SHA-256 of the installer.
        sha256: String,
    },
    /// Agent → controller: send the offered installer.
    UpdateRequest {
        build: String,
    },
    /// Controller → agent: one piece of the installer, in order.
    UpdateChunk {
        index: u32,
        count: u32,
        #[serde(with = "serde_bytes_base64")]
        data: Vec<u8>,
    },
    /// Controller → agent, only to an agent whose Capabilities set `shared_input`: whether the
    /// agent's own mouse and keyboard drive the controller's pointer, and whether that pointer
    /// is on the agent now. Repeated at least once a second while active; an agent that hears
    /// nothing for three seconds gives its input back to itself.
    SharedPointer {
        active: bool,
        on_peer: bool,
    },
    /// Agent → controller: physical input of the agent computer, for the shared pointer.
    SharedInput(SharedInput),
    /// Agent → controller, only to a controller whose Hello lists `FEATURE_AGENT_LOCKED`: the
    /// agent computer was locked or unlocked. While locked the agent ignores input and the
    /// controller stops control and screens; the clipboard and updates keep working.
    AgentLocked {
        locked: bool,
    },
    /// 錯誤報告。
    Error {
        /// 英文 token（限制含機密）。
        code: String,
        /// 人類可讀（不含機密訊息）。
        message: String,
    },
}

/// Arrival time of each recent video frame, in microseconds on the receiver's monotonic clock
/// since the first frame of the stream: `[frame id, microseconds]`. The sender subtracts its
/// own send times; the unknown clock offset is constant and cancels out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoArrivals {
    pub stream_id: u64,
    pub frames: Vec<[u64; 2]>,
}
impl VideoArrivals {
    /// Most frames one report carries: a second and a half at 60 fps.
    pub const LIMIT: usize = 90;
    /// Latest arrival time accepted: a week of streaming, far below any arithmetic overflow.
    pub const MAX_US: u64 = 7 * 24 * 3600 * 1_000_000;
    pub fn valid(&self) -> bool {
        self.stream_id != 0
            && self.frames.len() <= Self::LIMIT
            && self.frames.iter().all(|[_, us]| *us <= Self::MAX_US)
    }
}

/// Numeric-only rolling native receiver measurements; no screen or input content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoStats {
    pub stream_id: u64,
    pub received_fps_milli: u32,
    pub painted_fps_milli: u32,
    pub decode_us: u32,
    pub convert_us: u32,
    pub paint_us: u32,
    pub width: u32,
    pub height: u32,
    pub overwritten_fps_milli: u32,
    /// Cursor overlay (0.8.2): updates received and painted per second, and the
    /// time from receiving an update to painting it. Zero from older receivers.
    #[serde(default)]
    pub cursor_received_hz_milli: u32,
    #[serde(default)]
    pub cursor_painted_hz_milli: u32,
    #[serde(default)]
    pub cursor_latency_us: u32,
    #[serde(default)]
    pub cursor_latency_max_us: u32,
    /// True only after the receiver has presented a decoded GPU surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_presenting: Option<bool>,
}
impl VideoStats {
    pub fn valid(&self) -> bool {
        self.stream_id != 0
            && (1..=32768).contains(&self.width)
            && (1..=32768).contains(&self.height)
            && self.received_fps_milli <= 1_000_000
            && self.painted_fps_milli <= 1_000_000
            && self.overwritten_fps_milli <= 1_000_000
            && self.decode_us <= 5_000_000
            && self.convert_us <= 5_000_000
            && self.paint_us <= 5_000_000
            && self.cursor_received_hz_milli <= 10_000_000
            && self.cursor_painted_hz_milli <= 10_000_000
            && self.cursor_latency_us <= 60_000_000
            && self.cursor_latency_max_us <= 60_000_000
    }
}

/// 能力協商。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    #[serde(default)]
    pub network_diagnostics: bool,
    #[serde(default)]
    pub network: Option<NetworkInventory>,
    /// 支援 protocol 主.minor 最大值。
    pub max_protocol: ProtoVersion,
    /// 支援視訊 codec 列表（空 = 純控制）。
    pub codecs: Vec<CodecConfig>,
    /// 是否可全螢幕 receiver。
    pub fullscreen_receiver: bool,
    /// 是否支援虛擬顯示器（Mac 端僅有 CGVirtualDisplay feature gate 下為 true）。
    pub virtual_display: bool,
    ///Mac 端是否已具備「輔助使用」權限。
    pub accessibility_granted: bool,
    /// Mac 端是否已具備「螢幕錄製」權限。
    pub screen_recording_granted: bool,
    /// 對端顯示器清單（Windows Agent 提供；缺省為空，向後相容）。
    #[serde(default)]
    pub monitors: Vec<MonitorInfo>,
    /// The agent can share plain-text clipboard content (0.9.1). Absent from older agents.
    #[serde(default)]
    pub clipboard_text: bool,
    /// The agent's build identifier, `<commit time>-<commit>`; empty when unknown.
    #[serde(default)]
    pub build: String,
    /// The agent installs updates a controller offers (UpdateOffer). Absent from older agents.
    #[serde(default)]
    pub update_receiver: bool,
    /// The agent can hand its own mouse and keyboard to the controller (SharedPointer).
    #[serde(default)]
    pub shared_input: bool,
    /// What this receiver decodes (0.15). Absent from older agents: the controller derives it
    /// with `VideoCapabilities::legacy`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoCapabilities>,
}

/// Video formats, named as in `VideoCapabilities::codecs`.
pub const VIDEO_JPEG: &str = "jpeg";
/// H.264 where every frame is a key frame (the compatibility format).
pub const VIDEO_H264_INTRA: &str = "h264_intra";
/// Ordered low-latency H.264 with predicted frames.
pub const VIDEO_H264_INTER: &str = "h264_inter";
/// Ordered low-latency HEVC 4:2:0.
pub const VIDEO_HEVC_INTER: &str = "hevc_inter";
/// Ordered low-latency HEVC 4:4:4 (sharp text over a wired link).
pub const VIDEO_HEVC_444: &str = "hevc_444";
/// Color ranges: 16–235 and 0–255.
pub const RANGE_STUDIO: &str = "studio";
pub const RANGE_FULL: &str = "full";
/// `StreamPrepare.chroma` for a 4:4:4 picture.
pub const CHROMA_444: &str = "444";

/// What a video receiver can decode and show. A sender picks the best format both support
/// instead of requiring the same release on both ends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoCapabilities {
    #[serde(default)]
    pub codecs: Vec<String>,
    #[serde(default)]
    pub max_width: u32,
    #[serde(default)]
    pub max_height: u32,
    #[serde(default)]
    pub max_fps: u32,
    #[serde(default)]
    pub color_ranges: Vec<String>,
    /// The receiver takes any size inside `max_width` × `max_height` (0.15), not only
    /// 1920×1080, 2560×1440 and 3840×2160, so the picture can match a 16:10, ultrawide or
    /// portrait screen. Sizes must still pass `free_size`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any_aspect: bool,
}

/// The three 16:9 sizes every receiver takes.
pub fn standard_size(width: u32, height: u32) -> bool {
    matches!((width, height), (1920, 1080) | (2560, 1440) | (3840, 2160))
}
/// A size a receiver with `any_aspect` takes: width a multiple of 16 (decoders pad the width
/// to 16 and a receiver checks it exactly), height a multiple of 8, both from 480 to 4096,
/// and no more pixels than 3840 × 2160.
pub fn free_size(width: u32, height: u32) -> bool {
    (480..=4096).contains(&width)
        && (480..=4096).contains(&height)
        && width.is_multiple_of(16)
        && height.is_multiple_of(8)
        && u64::from(width) * u64::from(height) <= 3840 * 2160
}

impl VideoCapabilities {
    pub fn new(codecs: &[&str], max: (u32, u32, u32), ranges: &[&str]) -> Self {
        Self {
            codecs: codecs.iter().map(|c| c.to_string()).collect(),
            max_width: max.0,
            max_height: max.1,
            max_fps: max.2,
            color_ranges: ranges.iter().map(|r| r.to_string()).collect(),
            any_aspect: false,
        }
    }
    /// The same list, also taking any size that passes `free_size`.
    pub fn with_any_aspect(mut self) -> Self {
        self.any_aspect = true;
        self
    }
    pub fn supports(&self, codec: &str) -> bool {
        self.codecs.iter().any(|c| c == codec)
    }
    /// The format at this size and rate fits what the receiver declared.
    pub fn allows(&self, codec: &str, width: u32, height: u32, fps: u32) -> bool {
        self.supports(codec)
            && width <= self.max_width
            && height <= self.max_height
            && fps <= self.max_fps
            && (standard_size(width, height) || self.any_aspect && free_size(width, height))
    }
    pub fn full_range(&self) -> bool {
        self.color_ranges.iter().any(|r| r == RANGE_FULL)
    }
    /// What a receiver from before 0.15 accepts. Ordered (inter) streams needed the same release
    /// on both ends, so a different release gets only the formats that never checked it.
    pub fn legacy(same_release: bool, jpeg_viewer: bool) -> Self {
        match (jpeg_viewer, same_release) {
            (true, true) => Self::new(
                &[VIDEO_JPEG, VIDEO_H264_INTER],
                (1920, 1080, 30),
                &[RANGE_STUDIO],
            ),
            (true, false) => Self::new(&[VIDEO_JPEG], (1920, 1080, 24), &[RANGE_STUDIO]),
            (false, true) => Self::new(
                &[VIDEO_H264_INTRA, VIDEO_H264_INTER, VIDEO_HEVC_INTER],
                (3840, 2160, 60),
                &[RANGE_STUDIO],
            ),
            (false, false) => Self::new(&[VIDEO_H264_INTRA], (3840, 2160, 60), &[RANGE_STUDIO]),
        }
    }
    /// Formats both lists share, at the smaller limits of the two.
    pub fn intersect(&self, other: &Self) -> Self {
        Self {
            codecs: self
                .codecs
                .iter()
                .filter(|c| other.supports(c))
                .cloned()
                .collect(),
            max_width: self.max_width.min(other.max_width),
            max_height: self.max_height.min(other.max_height),
            max_fps: self.max_fps.min(other.max_fps),
            color_ranges: self
                .color_ranges
                .iter()
                .filter(|r| other.color_ranges.contains(r))
                .cloned()
                .collect(),
            any_aspect: self.any_aspect && other.any_aspect,
        }
    }
}

/// Operating system of this build, sent in Hello so each side can name its peer.
pub fn local_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "other"
    }
}

/// Accepts only known platform names from a peer; anything else is unknown.
/// Longest computer name kept, in characters.
pub const MAX_DISPLAY_NAME: usize = 48;

/// A computer name safe to show and save: control, zero-width and bidirectional-override
/// characters removed, runs of whitespace collapsed to one space, at most
/// [`MAX_DISPLAY_NAME`] characters. `None` when nothing printable remains.
pub fn display_name(raw: &str) -> Option<String> {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
    };
    let words: Vec<String> = raw
        .split(|c: char| c.is_whitespace())
        .map(|w| w.chars().filter(|c| !hidden(*c)).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect();
    let name: String = words.join(" ").chars().take(MAX_DISPLAY_NAME).collect();
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

pub fn known_platform(value: Option<&str>) -> Option<&'static str> {
    match value? {
        "macos" => Some("macos"),
        "windows" => Some("windows"),
        _ => None,
    }
}

/// 單一顯示器描述（status JSON 與 Capabilities 共用形狀）。
///
/// `x`/`y` 為全域虛擬桌面原點；`width`/`height` 為原生像素；
/// `scale` 為縮放百分比（100 = 1.0x）。輸入事件的座標是相對
/// 該顯示器原點的本地像素，必須落在 `[0,width) × [0,height)`。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonitorInfo {
    #[serde(default)]
    pub stable_id: Option<String>,
    /// OS-reported signal connector; not a physical socket position or cable specification.
    #[serde(default)]
    pub connector: Option<String>,
    /// Native Windows output technology; unknown peers/metadata return None.
    #[serde(default)]
    pub is_internal: Option<bool>,
    /// 穩定顯示器 ID（如 `\\.\DISPLAY1`）。
    pub id: String,
    /// 使用者可讀名稱。
    pub name: String,
    /// 全域原點 x。
    pub x: i64,
    /// 全域原點 y。
    pub y: i64,
    /// 原生像素寬。
    pub width: i64,
    /// 原生像素高。
    pub height: i64,
    /// 縮放百分比。
    pub scale: u32,
}

/// 視訊 codec 協商。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CodecConfig {
    H264,
    Jpeg,
}

/// Prepare 參數。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrepareMode {
    /// 目標清晰度（ receiver 顯示解析度）。
    pub width: i64,
    /// 目標高度。
    pub height: i64,
    /// 常規 fps（目標 60, flatten 到 30 也可以）。
    pub fps: u16,
    /// 是否 keyframe-opportunistic（接收端可要求）。
    pub receiver_fullscreen: bool,
}

/// 提交。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitMode {
    /// 進行中的 generation。
    pub generation: u64,
}

/// 輸入事件（serde 序列化）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "v", rename_all = "kebab-case")]
pub enum InputKind {
    /// 滑鼠移動（像素座標相對 surface）。
    MouseMove {
        /// x。
        x: i64,
        /// y。
        y: i64,
    },
    /// 滑鼠鍵。
    MouseButton {
        /// 按鈕。
        button: MouseButton,
        /// true = down。
        down: bool,
    },
    /// 捲動。
    Scroll {
        /// 水平位移（0 = 垂直捲動；向後相容，缺省 0）。
        #[serde(default)]
        dx: i64,
        /// delta y。
        dy: i64,
    },
    /// 鍵盤。
    Key {
        /// 平台 keycode。
        code: u32,
        /// true = down。
        down: bool,
    },
    /// 滑鼠絕對座標移動（SendInput normalized 前一級）。
    MouseAbsoluteMove {
        /// x。
        x: i64,
        /// y。
        y: i64,
    },
}

/// Input envelope。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputEvent {
    /// 事件種類。
    #[serde(flatten)]
    pub kind: InputKind,
    /// 事件的 generation（stale 保護：接受方拒收不符者）。
    pub generation: u64,
    /// 目標顯示器 ID。move 事件必填；key/button/scroll 缺省時沿用
    /// 接收端目前選取的 monitor（明示填寫時必須一致）。
    #[serde(default)]
    pub monitor: Option<String>,
}

/// 滑鼠鍵。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MouseButton {
    /// 左鍵。
    Left,
    /// 右鍵。
    Right,
}

/// Input from the agent computer's own devices, while it shares the controller's pointer.
/// Moves and scrolls are relative: raw device counts and wheel units (120 a notch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SharedInput {
    Move {
        dx: i32,
        dy: i32,
    },
    Button {
        button: MouseButton,
        down: bool,
    },
    Scroll {
        dx: i32,
        dy: i32,
    },
    /// A Windows virtual-key code, left and right modifiers kept apart.
    Key {
        vk: u32,
        down: bool,
    },
}

/// 視訊訊息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoFrame {
    /// 遞增 frame ID。
    pub frame_id: u64,
    /// 掠到時間（ms，mac 端 CMTime 轉換）。
    pub timestamp_ms: u64,
    /// codec。
    pub codec: CodecConfig,
    /// 是否為 keyframe（IDR）。
    pub keyframe: bool,
    /// SPS／PPS（首幀內嵌，一律帶 keyframe）。
    pub codec_configuration: Option<Vec<u8>>,
    /// 畫面資料。
    #[serde(with = "serde_bytes_base64")]
    pub data: Vec<u8>,
}

/// 視訊信封（獨立 channel 使用；不做 length 交代，由 codec 邊界處理）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoMsg {
    /// 協定版本。
    pub protocol: ProtoVersion,
    /// session。
    pub session_id: u64,
    /// generation。
    pub generation: u64,
    /// frame 資訊。
    #[serde(flatten)]
    pub frame: VideoFrame,
}

/// Base64 包裝 serde_bytes helper。
pub mod serde_bytes_base64 {
    use serde::{Deserialize as _, Deserializer, Serializer};
    const ERR: &str = "expected base64 bytes";
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn encode(data: &[u8]) -> String {
        let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
        let (chunks, remainder) = data.as_chunks::<3>();
        for c in chunks {
            let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
            for shift in (0..4).rev() {
                out.push(TABLE[(n >> (6 * shift)) as usize & 63] as char);
            }
        }
        match remainder {
            [a] => {
                let n = (*a as u32) << 16;
                out.push(TABLE[(n >> 18) as usize & 63] as char);
                out.push(TABLE[(n >> 12) as usize & 63] as char);
                out.push('=');
                out.push('=');
            }
            [a, b] => {
                let n = ((*a as u32) << 16) | ((*b as u32) << 8);
                out.push(TABLE[(n >> 18) as usize & 63] as char);
                out.push(TABLE[(n >> 12) as usize & 63] as char);
                out.push(TABLE[(n >> 6) as usize & 63] as char);
                out.push('=');
            }
            _ => {}
        }
        out
    }

    fn decode(s: &str) -> Option<Vec<u8>> {
        fn val(c: u8) -> Option<u32> {
            match c {
                b'A'..=b'Z' => Some((c - b'A') as u32),
                b'a'..=b'z' => Some((c - b'a' + 26) as u32),
                b'0'..=b'9' => Some((c - b'0' + 52) as u32),
                b'+' => Some(62),
                b'/' => Some(63),
                _ => None,
            }
        }
        let bytes = s.as_bytes();
        if !bytes.len().is_multiple_of(4) {
            return None;
        }
        let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
        for chunk in bytes.chunks(4) {
            let v = |i: usize| -> Option<u32> {
                if i >= chunk.len() || chunk[i] == b'=' {
                    None
                } else {
                    val(chunk[i])
                }
            };
            let v0 = v(0)?;
            let v1 = v(1)?;
            out.push(((v0 << 2) | (v1 >> 4)) as u8);
            if let Some(v2) = v(2) {
                out.push((((v1 & 0xF) << 4) | (v2 >> 2)) as u8);
                if let Some(v3) = v(3) {
                    out.push((((v2 & 0x3) << 6) | v3) as u8);
                }
            }
        }
        Some(out)
    }

    pub fn serialize<S: Serializer>(data: &[u8], ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_str(&encode(data))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        decode(&s).ok_or_else(|| serde::de::Error::custom(ERR))
    }
}

/// spec 容許的訊息集合；未知型別 decoder 對應。回傳 kind 字串供 debug。
pub fn expected_types() -> &'static [&'static str] {
    &[
        "hello",
        "capabilities",
        "prepare-mode",
        "ready",
        "commit-mode",
        "abort",
        "heartbeat",
        "link-ping",
        "link-pong",
        "link-probe",
        "link-probe-ack",
        "stream-prepare",
        "stream-ready",
        "stream-presented",
        "stream-commit",
        "stream-committed",
        "stream-stop",
        "stream-stopped",
        "stream-failed",
        "video-open",
        "input",
        "release-all",
        "error",
    ]
}

#[cfg(test)]
mod video_stats_tests {
    use super::*;
    #[test]
    fn legacy_link_pong_without_stats_remains_decodable() {
        let message: ControlMsg =
            serde_json::from_str(r#"{"type":"link-pong","body":{"token":7,"network":null}}"#)
                .unwrap();
        assert!(matches!(
            message,
            ControlMsg::LinkPong {
                token: 7,
                video_stats: None,
                ..
            }
        ));
        let encoded = serde_json::to_value(message).unwrap();
        assert!(encoded["body"].get("video_stats").is_none());
        assert!(encoded["body"].get("video_arrivals").is_none());
    }
    #[test]
    fn key_frame_requests_ride_on_presented_without_breaking_older_peers() {
        let old: ControlMsg = serde_json::from_str(
            r#"{"type":"stream-presented","body":{"stream_id":3,"frame_id":9}}"#,
        )
        .unwrap();
        assert!(matches!(
            old,
            ControlMsg::StreamPresented { refresh: false, .. }
        ));
        let plain = serde_json::to_value(&old).unwrap();
        assert!(plain["body"].get("refresh").is_none());
        let request = ControlMsg::StreamPresented {
            stream_id: 3,
            frame_id: 9,
            refresh: true,
        };
        assert_eq!(
            serde_json::to_value(request).unwrap()["body"]["refresh"],
            true
        );
    }
    #[test]
    fn invalid_receiver_numbers_are_not_publishable() {
        let mut sample = VideoStats {
            stream_id: 1,
            received_fps_milli: 30000,
            painted_fps_milli: 30000,
            decode_us: 500,
            convert_us: 1000,
            paint_us: 1000,
            width: 1920,
            height: 1080,
            overwritten_fps_milli: 0,
            cursor_received_hz_milli: 125_000,
            cursor_painted_hz_milli: 60_000,
            cursor_latency_us: 3000,
            cursor_latency_max_us: 20_000,
            gpu_presenting: Some(true),
        };
        assert!(sample.valid());
        sample.cursor_latency_max_us = u32::MAX;
        assert!(!sample.valid());
        sample.cursor_latency_max_us = 0;
        // A receiver older than the cursor overlay omits the cursor numbers.
        let old: VideoStats = serde_json::from_str(
            r#"{"stream_id":1,"received_fps_milli":1,"painted_fps_milli":1,"decode_us":1,"convert_us":1,"paint_us":1,"width":1,"height":1,"overwritten_fps_milli":0}"#,
        )
        .unwrap();
        assert_eq!(old.cursor_received_hz_milli, 0);
        assert_eq!(old.gpu_presenting, None);
        assert!(old.valid());
        sample.painted_fps_milli = u32::MAX;
        assert!(!sample.valid());
    }
}
