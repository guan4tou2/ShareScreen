//! 模式狀態機 reducer（決定性、可測試）。
//!
//! `Disconnected → WindowsActive → PreparingMac(階段) → MacActive →
//! RestoringWindows → WindowsActive`。所有時間由呼叫端供給（`now`，
//! 單位毫秒）；核心不讀時鐘。
//!
//! 每次模式切換以 `generation` 保護：過期 ACK／舊 generation 的回覆一律
//! 忽略並留下 note。任何失敗路徑皆產生補償 effects（destroy virtual
//! display、close receiver、stop capture、release all、restore routing），
//! 冪等且順序固定。

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;
use crate::effects::{Effect, InputEvent, InputEventKind, InputRoute};
use crate::lease::{LeaseId, LeaseState, WatchdogConfig};
use crate::topology::{
    CursorMover, DisplayId, DisplaySet, LogicPoint, Ppi, Surface, SurfaceKind, Topology,
};
use crate::types::Millis;

/// session 識別（配對協商產生，宿主供給）。
pub type SessionId = u64;

/// 連線品質類別（F08：有線優先）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LinkClass {
    /// 有線 IP（例如經 Thunderbolt/USB bridge 的 IP 網路——名字不代表可用，
    /// 此值由 adapter 以實際可路由 IP 驗證後填入）。
    Wired,
    /// Wi-Fi。
    Wifi,
    /// 回環（僅 simulation，明示；不可開放非本機注入，見 SPEC 非目標）。
    Loopback,
}

/// 連線描述（配對完成後由宿主建立）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkInfo {
    /// 類別。
    pub class: LinkClass,
    /// 對端地址（人類可讀；不進審計）。
    pub peer: String,
    /// 已驗證的對端公開指紋 ID。
    pub peer_fingerprint: String,
}

/// 原子切換階段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwitchStage {
    /// prepare 已送出，等 `VirtualDisplayReady`。
    AwaitingVirtualDisplay,
    /// 虛擬顯示器就緒，等接收端 `ReceiverReady`。
    AwaitingReceiver,
    /// 接收端 ready，等 `FirstFrameAcked`。
    AwaitingFirstFrame,
    /// 首幀確認、commit 已送出，等 `CommitAcked`。
    Committing,
}

impl SwitchStage {
    /// 英文 token（審計／測試斷言）。
    pub const fn token(self) -> &'static str {
        match self {
            SwitchStage::AwaitingVirtualDisplay => "awaiting-virtual-display",
            SwitchStage::AwaitingReceiver => "awaiting-receiver",
            SwitchStage::AwaitingFirstFrame => "awaiting-first-frame",
            SwitchStage::Committing => "committing",
        }
    }

    /// 階段對應 deadline（由 watchdog 設定推得）。
    pub const fn deadline_ms(self, w: &WatchdogConfig) -> Millis {
        match self {
            SwitchStage::AwaitingVirtualDisplay => w.prepare_deadline,
            SwitchStage::AwaitingReceiver => w.prepare_deadline,
            SwitchStage::AwaitingFirstFrame => w.first_frame_deadline,
            SwitchStage::Committing => w.commit_deadline,
        }
    }
}

/// 終止／回滾的原因。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AbortReason {
    /// 虛擬顯示器建立失敗。
    VirtualDisplayFailed,
    /// 接收端視窗失敗／退出。
    ReceiverFailed,
    /// 首幀逾時。
    FirstFrameTimeout,
    /// 準備階段逾時（virtual display / receiver 等待）。
    PrepareTimeout,
    /// commit ACK 逾時。
    CommitTimeout,
    /// 使用者要求中止。
    UserAbort,
    /// 對端拒絕（帶 token）。
    PeerRejected(String),
    /// 斷線（心跳逾時或運輸斷）。
    Disconnected,
}

impl AbortReason {
    /// 英文 token。
    pub const fn token(&self) -> &'static str {
        match self {
            AbortReason::VirtualDisplayFailed => "virtual-display-failed",
            AbortReason::ReceiverFailed => "receiver-failed",
            AbortReason::FirstFrameTimeout => "first-frame-timeout",
            AbortReason::PrepareTimeout => "prepare-timeout",
            AbortReason::CommitTimeout => "commit-timeout",
            AbortReason::UserAbort => "user-abort",
            AbortReason::PeerRejected(_) => "peer-rejected",
            AbortReason::Disconnected => "disconnected",
        }
    }
}

/// 模式快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    /// 狀態機類。
    pub kind: ModeKind,
    /// PreparingMac 時的階段。
    pub stage: Option<SwitchStage>,
}

/// 模式類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModeKind {
    /// 未連線。
    Disconnected,
    /// Windows 主導：Mac 是控制端，輸入跨邊界送到 Windows。
    WindowsActive,
    /// Mac 延伸桌面切換中。
    PreparingMac,
    /// Mac 延伸桌面。
    MacActive,
    /// 切回 Windows 中。
    RestoringWindows,
}

impl ModeKind {
    /// 英文 token。
    pub const fn token(self) -> &'static str {
        match self {
            ModeKind::Disconnected => "disconnected",
            ModeKind::WindowsActive => "windows-active",
            ModeKind::PreparingMac => "preparing-mac",
            ModeKind::MacActive => "mac-active",
            ModeKind::RestoringWindows => "restoring-windows",
        }
    }
}

/// 心跳政策快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeartbeatPolicy {
    /// 間隔毫秒。
    pub interval: Millis,
    /// 逾時毫秒。
    pub timeout: Millis,
}

/// Mac 延伸桌面佈局。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacModeLayout {
    /// 虛擬顯示器邏輯寬。
    pub virtual_width: i64,
    /// 虛擬顯示器邏輯高。
    pub virtual_height: i64,
    /// 放在 Dell surface 的全域原點。
    pub place: (i64, i64),
}

impl Default for MacModeLayout {
    fn default() -> Self {
        MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            place: (0, 0),
        }
    }
}

/// Mac 模式的進行中切換上下文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingMac {
    /// 切換 generation。
    pub generation: u64,
    /// 目前階段。
    pub stage: SwitchStage,
    /// 進入該階段的時間。
    pub stage_since: Millis,
    /// 虛擬顯示器佈局。
    pub layout: MacModeLayout,
    /// 目標 Dell（顯示器 ID）。
    pub dell: Option<DisplayId>,
}

/// 已進入 Mac 模式的上下文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacSession {
    /// generation。
    pub generation: u64,
    /// 虛擬顯示器佈局快照。
    pub layout: MacModeLayout,
    /// 進入時間。
    pub entered_at: Millis,
    /// Dell 顯示器 ID。
    pub dell: Option<DisplayId>,
}

/// 恢復中上下文。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restore {
    /// generation（沿用切開時值）。
    pub generation: u64,
    /// 開始時間。
    pub started_at: Millis,
}

/// 連線上下文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Connection {
    session: SessionId,
    link: LinkInfo,
    generation: u64,
    lease: LeaseId,
    last_heartbeat: Millis,
}

/// 進入 reducer 的事件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// 配對完成（雙端確認後由宿主帶入、拓撲可靠）。
    PairingConfirmed {
        /// session。
        session: SessionId,
        /// 連線資訊。
        link: LinkInfo,
        /// Mac／Latitude／Dell 幾何。
        displays: DisplaySet,
        /// 現在。
        now: Millis,
    },
    /// 收到 heartbeat。
    Heartbeat {
        /// 收到的時間。
        now: Millis,
    },
    /// 連線斷。
    Disconnected {
        /// 原因。
        why: AbortReason,
        /// 現在。
        now: Millis,
    },
    /// 實體拓撲更新（熱插拔／移動螢幕）。
    TopologyChanged {
        /// 新幾何。
        displays: DisplaySet,
        /// 現在。
        now: Millis,
    },
    /// 進入 Mac 模式要求（僅在 WindowsActive 且 Dell 存在時可受理）。
    EnterMacModeRequested {
        /// 佈局。
        layout: MacModeLayout,
        /// 現在。
        now: Millis,
    },
    /// 虛擬顯示器建立成功。
    VirtualDisplayReady {
        /// generation（過期即忽略）。
        generation: u64,
        /// 現在。
        now: Millis,
    },
    /// 接收端 ready（Ready message）。
    ReceiverReady {
        /// generation。
        generation: u64,
        /// 現在。
        now: Millis,
    },
    /// 首幀 ACK。
    FirstFrameAcked {
        /// generation。
        generation: u64,
        /// 現在。
        now: Millis,
    },
    /// Commit ACK。
    CommitAcked {
        /// generation。
        generation: u64,
        /// 現在。
        now: Millis,
    },
    /// Abort（任一源）。
    Abort {
        /// 原因。
        why: AbortReason,
        /// 現在。
        now: Millis,
    },
    /// 要求切回 Windows。
    RestoreWindowsRequested {
        /// 現在。
        now: Millis,
    },
    /// 恢復完成 ACK。
    RestoreAcked {
        /// generation。
        generation: u64,
        /// 現在。
        now: Millis,
    },
    /// Mac 本機擷取到的輸入事件（僅在 WindowsActive 路由到遠端）。
    LocalInput {
        /// 事件。
        event: InputEvent,
        /// 現在。
        now: Millis,
    },
    /// 遠端傳入的輸入（Mac 模式下來自 Windows Agent；屬 Dell 虛擬顯示器）。
    RemoteInput {
        /// 事件。
        event: InputEvent,
        /// 現在。
        now: Millis,
    },
    /// watchdog 逾時。
    WatchdogTimeout {
        /// 現在。
        now: Millis,
    },
    /// 緊急停止。
    EmergencyStop {
        /// 現在。
        now: Millis,
    },
}

/// 單一事件的處理結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    /// 事件名（英文 token）。
    pub event: &'static str,
    /// 處理後的模式。
    pub mode: Mode,
    /// 按序要執行的 effects。
    pub effects: Vec<Effect>,
    /// 拒收／忽略原因（供審計，不視為異常）。
    pub note: Option<String>,
}

impl Transition {
    fn noop(event: &'static str, mode: Mode) -> Self {
        Transition {
            event,
            mode,
            effects: Vec::new(),
            note: None,
        }
    }
    fn with(event: &'static str, mode: Mode, effects: Vec<Effect>) -> Self {
        Transition {
            event,
            mode,
            effects,
            note: None,
        }
    }
    fn ignore(event: &'static str, mode: Mode, why: impl Into<String>) -> Self {
        Transition {
            event,
            mode,
            effects: Vec::new(),
            note: Some(why.into()),
        }
    }
}

/// 核心協調器：狀態機 + 拓撲 + 輸入路由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coordinator {
    cfg: AppConfig,
    mode: Mode,
    conn: Option<Connection>,
    displays: Option<DisplaySet>,
    topology: Option<Topology>,
    pending: Option<PendingMac>,
    mac: Option<MacSession>,
    restore: Option<Restore>,
    lease_state: LeaseState,
    next_lease: LeaseId,
    last_now: Millis,
    /// 游標追蹤（stateful crossing 用）。
    cursor_on: Option<usize>,
    cursor_at: Option<LogicPoint>,
}

impl Coordinator {
    /// 以已驗證之 `[`AppConfig`]` 建構。
    pub fn new(cfg: AppConfig) -> Result<Self, crate::config::ConfigError> {
        cfg.validate()?;
        Ok(Coordinator {
            cfg,
            mode: Mode {
                kind: ModeKind::Disconnected,
                stage: None,
            },
            conn: None,
            displays: None,
            topology: None,
            pending: None,
            mac: None,
            restore: None,
            lease_state: LeaseState::Idle,
            next_lease: 1,
            last_now: 0,
            cursor_on: None,
            cursor_at: None,
        })
    }

    /// 目前模式。
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// 目前拓撲（可能未建立）。
    pub fn topology(&self) -> Option<&Topology> {
        self.topology.as_ref()
    }

    /// watchdog 設定。
    pub fn watchdog(&self) -> WatchdogConfig {
        self.cfg.watchdog
    }

    /// 心跳政策。
    pub fn heartbeat_policy(&self) -> HeartbeatPolicy {
        HeartbeatPolicy {
            interval: self.cfg.watchdog.heartbeat_interval,
            timeout: self.cfg.watchdog.lease_timeout,
        }
    }

    /// 目前租約。
    pub fn lease(&self) -> LeaseState {
        self.lease_state
    }

    /// generation（未連線 None）。
    pub fn generation(&self) -> Option<u64> {
        self.conn.as_ref().map(|c| c.generation)
    }

    /// session（未連線 None）。
    pub fn session(&self) -> Option<SessionId> {
        self.conn.as_ref().map(|c| c.session)
    }

    /// Fou surfaces。
    pub fn surfaces(&self) -> Option<&[Surface]> {
        self.topology.as_ref().map(|t| t.surfaces())
    }

    /// 路由請求（供宿主在擷取到事件前先判斷）。
    pub fn route_point(&self, x: i64, y: i64) -> Option<InputRoute> {
        self.topology.as_ref().map(|t| {
            let mp = t.route(crate::topology::LogicPoint { x, y });
            InputRoute {
                target: mp.map(|m| m.surface),
                mapped: mp,
            }
        })
    }

    // ── helpers ──
    fn set_mode(kind: ModeKind, stage: Option<SwitchStage>) -> Mode {
        Mode { kind, stage }
    }

    fn release_all(&self) -> Vec<Effect> {
        vec![Effect::ReleaseAllInputs]
    }

    /// mac 模式專屬拓撲：Mac panel + Latitude + 虛擬顯示器；Dell 實體不加入
    /// （Windows OS 端 Dell 仍存在，但不在 Mac 可路由 visible surfaces 中 → F06）。
    fn mac_topology(
        displays: &DisplaySet,
        mac: &MacSession,
    ) -> Result<Topology, crate::topology::TopologyError> {
        let mut surfaces = Vec::new();
        surfaces.push(displays.mac.as_surface(SurfaceKind::MacPanel));
        surfaces.push(displays.latitude.as_surface(SurfaceKind::Latitude));
        let (wx, wy) = mac.layout.place;
        let virtual_display_id = DisplayId::from_static("virtual");
        surfaces.push(Surface {
            kind: SurfaceKind::MacPanel,
            display: virtual_display_id,
            logical: crate::topology::LogicalRect {
                x: wx,
                y: wy,
                size: crate::topology::LogicalSize {
                    width: mac.layout.virtual_width,
                    height: mac.layout.virtual_height,
                },
            },
            ppi: Ppi::ONE,
        });
        Topology::new(surfaces)
    }

    fn windows_topology(displays: &DisplaySet) -> Result<Topology, crate::topology::TopologyError> {
        let mut surfaces = Vec::new();
        surfaces.push(displays.mac.as_surface(SurfaceKind::MacPanel));
        surfaces.push(displays.latitude.as_surface(SurfaceKind::Latitude));
        if let Some(dell) = &displays.dell {
            surfaces.push(dell.as_surface(SurfaceKind::Dell));
        }
        Topology::new(surfaces)
    }

    fn try_topology(
        &mut self,
        displays: &DisplaySet,
        mode: ModeKind,
    ) -> Result<Topology, crate::topology::TopologyError> {
        match mode {
            ModeKind::MacActive => {
                let mac = self.mac.as_ref().expect("mac session expected");
                Self::mac_topology(displays, mac)
            }
            _ => Self::windows_topology(displays),
        }
    }

    fn deadline_exceeded(&self, now: Millis, pend: &PendingMac) -> bool {
        now.saturating_sub(pend.stage_since) > pend.stage.deadline_ms(&self.cfg.watchdog)
    }

    /// 產生完整的 abort 補償 effects（由任何狀態呼叫）。
    fn rollback_effects(&self, reason: &AbortReason) -> Vec<Effect> {
        let mut es = self.release_all();
        es.push(Effect::StopStream);
        es.push(Effect::StopCapture);
        es.push(Effect::DestroyVirtualDisplay);
        es.push(Effect::CloseReceiver);
        es.push(Effect::ReleaseCursorConstraint);
        if self.mode.kind != ModeKind::Disconnected {
            es.push(Effect::DisableEventTap);
        }
        es.push(Effect::ApplyTopology {
            generation: self.current_generation_or(0),
        });
        es.push(Effect::StopWatchdog);
        es.push(Effect::ScheduleHeartbeat { interval: 0 });
        es.push(Effect::UiState(crate::config::UiState {
            state_token: match reason {
                AbortReason::PeerRejected(_) | AbortReason::Disconnected => "error",
                AbortReason::UserAbort => "windows-active",
                _ => "windows-active",
            }
            .to_string(),
            message: format!("模式切換已回滾（{}）", reason.token()),
        }));
        es.push(Effect::Audit {
            message: format!("rollback:{}", reason.token()),
        });
        es
    }

    fn current_generation_or(&self, fallback: u64) -> u64 {
        if let Some(p) = &self.pending {
            p.generation
        } else if let Some(m) = &self.mac {
            m.generation
        } else if let Some(c) = &self.conn {
            c.generation
        } else {
            fallback
        }
    }

    // ── main entry ──
    /// 事件處理。對所有輸入冪等、無副作用（僅產生 effects）。
    pub fn handle(&mut self, e: Event) -> Transition {
        self.last_now = match &e {
            Event::PairingConfirmed { now, .. }
            | Event::Heartbeat { now }
            | Event::Disconnected { now, .. }
            | Event::TopologyChanged { now, .. }
            | Event::EnterMacModeRequested { now, .. }
            | Event::VirtualDisplayReady { now, .. }
            | Event::ReceiverReady { now, .. }
            | Event::FirstFrameAcked { now, .. }
            | Event::CommitAcked { now, .. }
            | Event::Abort { now, .. }
            | Event::RestoreWindowsRequested { now }
            | Event::RestoreAcked { now, .. }
            | Event::LocalInput { now, .. }
            | Event::RemoteInput { now, .. }
            | Event::WatchdogTimeout { now }
            | Event::EmergencyStop { now } => *now,
        };
        match &e {
            Event::PairingConfirmed {
                session,
                link,
                displays,
                ..
            } => self.handle_pairing(*session, link.clone(), displays.clone(), self.last_now),
            Event::Heartbeat { .. } => self.handle_heartbeat(),
            Event::Disconnected { why, .. } => self.handle_disconnect(why.clone()),
            Event::TopologyChanged { displays, .. } => self.handle_topology(displays.clone()),
            Event::EnterMacModeRequested { layout, .. } => self.handle_enter_mac(layout.clone()),
            Event::VirtualDisplayReady { generation, .. } => self.handle_stage_advance(
                *generation,
                SwitchStage::AwaitingVirtualDisplay,
                SwitchStage::AwaitingReceiver,
                "virtual-display-ready",
                effect_virtual_ready(),
            ),
            Event::ReceiverReady { generation, .. } => self.handle_stage_advance(
                *generation,
                SwitchStage::AwaitingReceiver,
                SwitchStage::AwaitingFirstFrame,
                "receiver-ready",
                effect_receiver_ready(),
            ),
            Event::FirstFrameAcked { generation, .. } => {
                self.handle_stage_advance_committing(*generation)
            }
            Event::CommitAcked { generation, .. } => self.handle_commit_acked(*generation),
            Event::Abort { why, .. } => self.handle_disconnect(why.clone()),
            Event::RestoreWindowsRequested { .. } => self.handle_restore_start(),
            Event::RestoreAcked { generation, .. } => self.handle_restore_acked(*generation),
            Event::LocalInput { event, .. } => self.handle_local_input(event.clone()),
            Event::RemoteInput { event, .. } => self.handle_remote_input(event.clone()),
            Event::WatchdogTimeout { .. } => self.handle_watchdog(),
            Event::EmergencyStop { .. } => self.handle_emergency(),
        }
    }

    fn handle_pairing(
        &mut self,
        session: SessionId,
        link: LinkInfo,
        displays: DisplaySet,
        now: Millis,
    ) -> Transition {
        // 已連線時：拒絕重複配對，不改變狀態。
        if self.conn.is_some() {
            return Transition::ignore(
                "pairing-confirmed",
                self.mode,
                "已連線中，忽略重複 PairingConfirmed",
            );
        }
        // MacDisplay 幾何必須有；沒有 Dell 仍允許（僅 Windows 模式）。
        let topo = match Self::windows_topology(&displays) {
            Ok(t) => t,
            Err(err) => {
                return Transition::ignore(
                    "pairing-confirmed",
                    self.mode,
                    format!("新拓撲不符合規則：{err}"),
                )
            }
        };
        self.conn = Some(Connection {
            session,
            link,
            generation: 1,
            lease: 1,
            last_heartbeat: now,
        });
        self.displays = Some(displays);
        self.topology = Some(topo);
        self.mode = Self::set_mode(ModeKind::WindowsActive, None);
        self.lease_state = LeaseState::MacLocal;
        Transition::with(
            "pairing-confirmed",
            self.mode,
            vec![
                Effect::ApplyTopology { generation: 1 },
                Effect::ScheduleHeartbeat {
                    interval: self.cfg.watchdog.heartbeat_interval,
                },
                Effect::StartWatchdog {
                    timeout: self.cfg.watchdog.lease_timeout,
                },
                Effect::UiState(crate::config::UiState {
                    state_token: "windows-active".into(),
                    message: "已配對（Windows 模式）".into(),
                }),
                Effect::Audit {
                    message: format!("paired:session={session}"),
                },
            ],
        )
    }

    fn handle_heartbeat(&mut self) -> Transition {
        match &mut self.conn {
            Some(c) => {
                c.last_heartbeat = self.last_now;
                Transition::noop("heartbeat", self.mode)
            }
            None => Transition::ignore("heartbeat", self.mode, "未連線，忽略 heartbeat"),
        }
    }

    fn handle_disconnect(&mut self, why: AbortReason) -> Transition {
        let from = self.mode.kind;
        // RestoringWindows 或 Mac mode 的 rollback 也會吃掉 Disconnected。
        if matches!(from, ModeKind::Disconnected) {
            // 未連線時仍要用戶知道的冪等。
            return Transition::ignore("disconnect", self.mode, "已處於未連線，冪等忽略");
        }
        let effects = self.rollback_effects(&why);
        self.mode = Self::set_mode(ModeKind::Disconnected, None);
        self.conn = None;
        self.pending = None;
        self.mac = None;
        self.restore = None;
        self.topology = None;
        self.displays = None;
        self.lease_state = LeaseState::Suspended;
        Transition::with("disconnect", self.mode, effects)
    }

    fn handle_topology(&mut self, displays: DisplaySet) -> Transition {
        self.displays = Some(displays.clone());
        match self.mode.kind {
            ModeKind::Disconnected => {
                // 沒有 session 但拓撲可以先儲存；不產生 topo 效果。
                Transition::noop("topology-changed", self.mode)
            }
            _ => {
                let topo = match self.try_topology(&displays, self.mode.kind) {
                    Ok(t) => t,
                    Err(err) => {
                        return Transition::ignore(
                            "topology-changed",
                            self.mode,
                            format!("拓撲更新失敗：{err}"),
                        )
                    }
                };
                self.topology = Some(topo);
                Transition::noop("topology-changed", self.mode)
            }
        }
    }

    fn handle_enter_mac(&mut self, layout: MacModeLayout) -> Transition {
        // F01：未配對（未連線）不得進入 Mac 模式。
        if self.conn.is_none() {
            return Transition::ignore("enter-mac-mode", self.mode, "未配對，無法進入 Mac mode");
        }
        if self.mode.kind != ModeKind::WindowsActive {
            return Transition::ignore(
                "enter-mac-mode",
                self.mode,
                format!("{} 不可進入 Mac mode", self.mode.kind.token()),
            );
        }
        let displays = self
            .displays
            .clone()
            .expect("displays expected after pairing");
        let Some(dell) = displays.dell.as_ref().map(|d| d.id.clone()) else {
            return Transition::ignore(
                "enter-mac-mode",
                self.mode,
                "缺少 Dell 顯示器，無法進入 Mac mode",
            );
        };
        let generation;
        {
            let conn = self.conn.as_mut().expect("conn");
            if conn.generation > u64::MAX - 2 {
                return Transition::ignore("enter-mac-mode", self.mode, "generation overflow");
            }
            conn.generation += 1;
            generation = conn.generation;
        }
        self.pending = Some(PendingMac {
            generation,
            stage: SwitchStage::AwaitingVirtualDisplay,
            stage_since: self.last_now,
            layout: layout.clone(),
            dell: Some(dell.clone()),
        });
        self.mode = Self::set_mode(
            ModeKind::PreparingMac,
            Some(SwitchStage::AwaitingVirtualDisplay),
        );
        self.mac = None;
        Transition::with(
            "enter-mac-mode",
            self.mode,
            vec![
                Effect::CreateVirtualDisplay {
                    width: layout.virtual_width,
                    height: layout.virtual_height,
                },
                Effect::ApplyTopology { generation },
                Effect::OpenReceiver { target: dell },
                Effect::StartWatchdog {
                    timeout: self.cfg.watchdog.prepare_deadline,
                },
                Effect::UiState(crate::config::UiState {
                    state_token: "preparing-mac".into(),
                    message: "正在建立 Mac 延伸桌面…".into(),
                }),
                Effect::Audit {
                    message: format!("prepare-mac:gen={generation}"),
                },
            ],
        )
    }

    fn handle_stage_advance(
        &mut self,
        generation: u64,
        prev: SwitchStage,
        next: SwitchStage,
        event_token: &'static str,
        extra_effect: Option<Effect>,
    ) -> Transition {
        if self.pending.is_none() {
            return Transition::ignore(event_token, self.mode, "沒有進行中的切換");
        }
        if self.pending.as_ref().map(|p| p.generation) != Some(generation) {
            return Transition::ignore(
                event_token,
                self.mode,
                format!(
                    "stale ACK：{generation} ≠ 當前 {:?}",
                    self.pending.as_ref().map(|p| p.generation)
                ),
            );
        }
        if self.pending.as_ref().map(|p| p.stage) == Some(next) {
            return Transition::ignore(event_token, self.mode, "重複 ACK");
        }
        // 嚴格階段推進：只接受 prev（正確前置）→ next 的轉移。
        // 跳階與倒退一律拒絕，避免 ReceiverReady 跳過 VirtualDisplayReady，
        // 或延遲 VirtualDisplayReady 把已前進的階段倒退。
        if self.pending.as_ref().map(|p| p.stage) != Some(prev) {
            return Transition::ignore(
                event_token,
                self.mode,
                format!(
                    "階段不符：需 {:?}，目前 {:?}",
                    prev,
                    self.pending.as_ref().map(|p| p.stage)
                ),
            );
        }
        {
            let pend = self.pending.as_mut().expect("pending");
            pend.stage = next;
            pend.stage_since = self.last_now;
        }
        self.mode = Self::set_mode(ModeKind::PreparingMac, Some(next));
        let mut effects = vec![Effect::StartWatchdog {
            timeout: next.deadline_ms(&self.cfg.watchdog),
        }];
        if let Some(e) = extra_effect {
            effects.push(e);
        }
        Transition::with(event_token, self.mode, effects)
    }

    fn handle_stage_advance_committing(&mut self, generation: u64) -> Transition {
        if self.pending.is_none() {
            return Transition::ignore("first-frame-acked", self.mode, "沒有進行中的切換");
        }
        if self.pending.as_ref().map(|p| p.generation) != Some(generation) {
            return Transition::ignore(
                "first-frame-acked",
                self.mode,
                format!(
                    "stale ACK：{generation} ≠ 當前 {:?}",
                    self.pending.as_ref().map(|p| p.generation)
                ),
            );
        }
        if self.pending.as_ref().map(|p| p.stage) != Some(SwitchStage::AwaitingFirstFrame) {
            return Transition::ignore(
                "first-frame-acked",
                self.mode,
                "階段不符（未處於等待首幀）",
            );
        }
        {
            let pend = self.pending.as_mut().expect("pending");
            pend.stage = SwitchStage::Committing;
            pend.stage_since = self.last_now;
        }

        // 首幀確認 → 準備 commit；先送 Commit（由宿主在網路上發出），
        // 同時把拓撲切到 mac 模式（保留 rollback 以防 ack 失敗）。先在
        // 本地標記 Committing 等確認才落在 MacActive。

        self.mode = Self::set_mode(ModeKind::PreparingMac, Some(SwitchStage::Committing));
        Transition::with(
            "first-frame-acked",
            self.mode,
            vec![
                Effect::StartWatchdog {
                    timeout: SwitchStage::Committing.deadline_ms(&self.cfg.watchdog),
                },
                Effect::UiState(crate::config::UiState {
                    state_token: "preparing-mac".into(),
                    message: "首幀已確認，提交拓撲…".into(),
                }),
            ],
        )
    }

    fn handle_commit_acked(&mut self, generation: u64) -> Transition {
        // 此時尚無 MacSession：從 pending 構建。
        let Some(pend) = self.pending.clone() else {
            return Transition::ignore("commit-acked", self.mode, "沒有進行中的切換");
        };
        if pend.generation != generation {
            return Transition::ignore(
                "commit-acked",
                self.mode,
                format!("stale ACK：{generation} ≠ 當前 {}", pend.generation),
            );
        }
        if pend.stage != SwitchStage::Committing {
            return Transition::ignore(
                "commit-acked",
                self.mode,
                format!("階段不符（{}）", pend.stage.token()),
            );
        }
        let mac = MacSession {
            generation: pend.generation,
            layout: pend.layout.clone(),
            entered_at: self.last_now,
            dell: pend.dell.clone(),
        };
        let displays = self.displays.clone().expect("displays expected");
        let topo = match Self::mac_topology(&displays, &mac) {
            Ok(t) => t,
            Err(err) => {
                return Transition::ignore(
                    "commit-acked",
                    self.mode,
                    format!("mac topology 錯誤：{err}"),
                )
            }
        };
        self.topology = Some(topo);
        self.mac = Some(mac);
        self.pending = None;
        self.mode = Self::set_mode(ModeKind::MacActive, None);
        self.lease_state = LeaseState::MacLocal;
        Transition::with(
            "commit-acked",
            self.mode,
            vec![
                Effect::StartWatchdog {
                    timeout: self.cfg.watchdog.lease_timeout,
                },
                Effect::ScheduleHeartbeat {
                    interval: self.cfg.watchdog.heartbeat_interval,
                },
                Effect::UiState(crate::config::UiState {
                    state_token: "mac-active".into(),
                    message: "Mac 延伸桌面已建立".into(),
                }),
                Effect::Audit {
                    message: "mac-mode-entered".into(),
                },
            ],
        )
    }

    fn handle_restore_start(&mut self) -> Transition {
        match self.mode.kind {
            ModeKind::MacActive if self.mac.is_some() => {
                let mac = self.mac.clone().expect("mac");
                self.restore = Some(Restore {
                    generation: mac.generation,
                    started_at: self.last_now,
                });
                self.mode = Self::set_mode(ModeKind::RestoringWindows, None);
                let mut es = self.release_all();
                es.push(Effect::StopStream);
                es.push(Effect::StopCapture);
                es.push(Effect::CloseReceiver);
                es.push(Effect::DestroyVirtualDisplay);
                es.push(Effect::DisableEventTap);
                es.push(Effect::UiState(crate::config::UiState {
                    state_token: "restoring".into(),
                    message: "正在切回 Windows…".into(),
                }));
                Transition::with("restore-started", self.mode, es)
            }
            ModeKind::Disconnected => Transition::ignore(
                "restore-started",
                self.mode,
                "未連線，無法切回（可稍後再試）",
            ),
            _ => Transition::ignore(
                "restore-started",
                self.mode,
                format!("目前 {} 不在可切換之狀態", self.mode.kind.token()),
            ),
        }
    }

    fn handle_restore_acked(&mut self, generation: u64) -> Transition {
        let Some(r) = self.restore else {
            return Transition::ignore("restore-acked", self.mode, "沒有恢復中流程");
        };
        if r.generation != generation {
            return Transition::ignore(
                "restore-acked",
                self.mode,
                format!("stale ACK：{} ≠ 當前 {}", generation, r.generation),
            );
        }
        if let Some(conn) = &mut self.conn {
            conn.generation += 1;
        }
        let displays = self.displays.clone().expect("displays");
        let topo = match Self::windows_topology(&displays) {
            Ok(t) => t,
            Err(err) => {
                return Transition::ignore(
                    "restore-acked",
                    self.mode,
                    format!("Windows topology 錯誤：{err}"),
                )
            }
        };
        self.topology = Some(topo);
        self.restore = None;
        self.mac = None;
        self.mode = Self::set_mode(ModeKind::WindowsActive, None);
        self.lease_state = LeaseState::MacLocal;
        Transition::with(
            "restore-acked",
            self.mode,
            vec![
                Effect::ApplyTopology {
                    generation: self.conn.as_ref().map(|c| c.generation).unwrap_or(1),
                },
                Effect::StartWatchdog {
                    timeout: self.cfg.watchdog.lease_timeout,
                },
                Effect::ScheduleHeartbeat {
                    interval: self.cfg.watchdog.heartbeat_interval,
                },
                Effect::UiState(crate::config::UiState {
                    state_token: "windows-active".into(),
                    message: "已切回 Windows 模式".into(),
                }),
                Effect::Audit {
                    message: "windows-mode-restored".into(),
                },
            ],
        )
    }

    fn handle_local_input(&mut self, event: InputEvent) -> Transition {
        if self.mode.kind != ModeKind::WindowsActive {
            return Transition::ignore(
                "local-input",
                self.mode,
                format!("{} 不路由本機輸入", self.mode.kind.token()),
            );
        }
        let Some(topo) = &self.topology else {
            return Transition::ignore("local-input", self.mode, "拓撲尚未建立");
        };
        let Some((x, y)) = event.point else {
            return Transition::ignore("local-input", self.mode, "本事件不含座標");
        };
        let target = LogicPoint { x, y };
        // stateful crossing：不允許跳過空隙或非相鄰螢幕
        let mover = match (self.cursor_on, self.cursor_at) {
            (Some(on), Some(at)) => CursorMover::resume(on, at),
            _ => match CursorMover::new(topo, target) {
                Some(m) => m,
                None => {
                    return Transition::ignore("local-input", self.mode, "落點不在任何 surface")
                }
            },
        };
        let mut mover = mover;
        let step = mover.step(topo, target);
        let surface_id = step.surface;
        let mp = surface_id.map(|sid| {
            let surf = topo.surface(sid).expect("surface exists").clone();
            let scale = surf.ppi.scaled as i64;
            let local = LogicPoint {
                x: step.to.x - surf.logical.x,
                y: step.to.y - surf.logical.y,
            };
            (sid, local, (local.x * scale / 100, local.y * scale / 100))
        });
        self.cursor_on = step.surface;
        self.cursor_at = Some(step.to);
        let Some((sid, _, pixel)) = mp else {
            return Transition::ignore("local-input", self.mode, "無法路由（游標在拓撲之外）");
        };
        let surface_kind = topo.surface(sid).expect("surface exists").kind;
        if surface_kind == SurfaceKind::MacPanel {
            // Mac 本機面板：不再注入（避免作業系統事件 tap 迴圈）；游標
            // 位置仍更新（本機 CGEvent tap 由 adapter 控制）。
            return Transition::noop("local-input", self.mode);
        }
        // 跨界 → Remote lease
        if surface_kind != SurfaceKind::MacPanel
            && matches!(self.lease_state, LeaseState::MacLocal | LeaseState::Idle)
        {
            self.lease_state = LeaseState::Remote(self.next_lease);
            self.next_lease += 1;
        }
        // 回到 Mac 面板 → 本機
        if surface_kind == SurfaceKind::MacPanel
            && !matches!(self.lease_state, LeaseState::MacLocal | LeaseState::Idle)
        {
            self.lease_state = LeaseState::MacLocal;
        }
        let ev = match event.kind {
            InputEventKind::MouseMove => Effect::SendMouseMove {
                surface: sid,
                pixel,
            },
            InputEventKind::MouseButton { button, down } => {
                Effect::SendMouseButton { button, down }
            }
            InputEventKind::Scroll { dy } => Effect::SendScroll { delta: dy },
            InputEventKind::Key { code, down } => Effect::SendKey { code, down },
        };
        Transition::with("local-input", self.mode, vec![ev])
    }

    fn handle_remote_input(&mut self, event: InputEvent) -> Transition {
        if self.mode.kind != ModeKind::MacActive {
            return Transition::ignore(
                "remote-input",
                self.mode,
                format!("{} 不接受遠端輸入", self.mode.kind.token()),
            );
        }
        let ev = Effect::PostLocalInput { event };
        Transition::with("remote-input", self.mode, vec![ev])
    }

    fn handle_watchdog(&mut self) -> Transition {
        let now = self.last_now;
        // PreparingMac 逾時回滾
        if let Some(pend) = self.pending.clone() {
            if self.deadline_exceeded(now, &pend) {
                let reason = match pend.stage {
                    SwitchStage::AwaitingVirtualDisplay | SwitchStage::AwaitingReceiver => {
                        AbortReason::PrepareTimeout
                    }
                    SwitchStage::AwaitingFirstFrame => AbortReason::FirstFrameTimeout,
                    SwitchStage::Committing => AbortReason::CommitTimeout,
                };
                return self.handle_disconnect(reason);
            }
            return Transition::noop("watchdog", self.mode);
        }
        // MacActive / WindowsActive 的 heartbeat 逾時斷線
        let Some(conn) = self.conn.clone() else {
            return Transition::ignore("watchdog", self.mode, "沒有連線，watchdog 無對象");
        };
        let timeout = self.cfg.watchdog.lease_timeout;
        if now.saturating_sub(conn.last_heartbeat) > timeout {
            return self.handle_disconnect(AbortReason::Disconnected);
        }
        Transition::noop("watchdog", self.mode)
    }

    fn handle_emergency(&mut self) -> Transition {
        if self.mode.kind == ModeKind::Disconnected {
            return Transition::ignore("emergency-stop", self.mode, "未連線，冪等忽略");
        }
        let mut es = self.release_all();
        es.push(Effect::StopCapture);
        es.push(Effect::StopStream);
        es.push(Effect::CloseReceiver);
        es.push(Effect::DestroyVirtualDisplay);
        es.push(Effect::ReleaseCursorConstraint);
        es.push(Effect::DisableEventTap);
        es.push(Effect::UiState(crate::config::UiState {
            state_token: "windows-active".into(),
            message: "已緊急停止遠端控制".into(),
        }));
        if self.mode.kind == ModeKind::MacActive {
            // 緊急停止不在 MacActive：也要通知 Windows Agent 退出 receiver。
        }
        // 不清掉 conn，讓心跳允許下一次模式切換；若連線段嚴重故障，
        // watchdog 會另行斷線。
        self.mode = Self::set_mode(ModeKind::WindowsActive, None);
        self.pending = None;
        self.mac = None;
        self.restore = None;
        Transition::with("emergency-stop", self.mode, es)
    }
}

fn effect_virtual_ready() -> Option<Effect> {
    None
}

fn effect_receiver_ready() -> Option<Effect> {
    Some(Effect::StartCapture)
}

// EOF
