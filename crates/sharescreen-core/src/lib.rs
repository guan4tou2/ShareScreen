//! ShareScreen 共用核心。
//!
//! 依 ARCHITECTURE.md：本 crate 不依賴 UI、網路或 OS API；一切平台互動以
//! [`effects::Effect`] 表達，由宿主（Mac 選單列程式或 Windows Agent）解譯執行。
//! 狀態轉移集中在 [`reducer`]，為純函式、可測試、決定性（deterministic）。

pub mod arrange;
pub mod config;
pub mod effects;
pub mod ffi;
pub mod input_route;
pub mod lease;
pub mod reducer;
pub mod topology;
pub mod types;

pub use arrange::{snap_delta, ArrangeBlock, ArrangeEdit, ArrangeError, ArrangeLayout, SNAP_PX};
pub use config::{AppConfig, ConfigError, DisplayProfile, UiState};
pub use effects::{Effect, InputEvent, InputEventKind, InputRoute, MouseButton, Permission};
pub use lease::{LeaseId, LeaseState, WatchdogConfig};
pub use reducer::{
    AbortReason, Coordinator, Event, HeartbeatPolicy, LinkClass, LinkInfo, MacModeLayout,
    MacSession, Mode, ModeKind, PendingMac, Restore, SessionId, SwitchStage, Transition,
};
pub use topology::{
    Display, DisplayId, DisplaySet, Edge, Inches, LogicPoint, LogicalRect, LogicalSize,
    MappedPoint, Ppi, Span, Surface, SurfaceId, Topology, TopologyError, WindowPlacement,
};
pub use types::Ident;

/// 核心版本（也用作 protocol 相容性檢查參考）。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 核心與 protocol 訊息可互通的主.minor 版本（目前 0.1）。
pub const PROTOCOL_VERSION: (u16, u16) = (0, 1);
