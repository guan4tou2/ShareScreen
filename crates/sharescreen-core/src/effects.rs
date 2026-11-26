//! 平台副作用模型。
//!
//! 核心永不接觸 OS／網路；它只產生有序的 [`Effect`] 佇列，由宿主執行。
//! 這讓模式切換與補償序列可以以快照＋重放方式在測試中完全驗證。

use serde::{Deserialize, Serialize};

use crate::topology::{DisplayId, MappedPoint, SurfaceId};
use crate::types::Millis;

/// 本機（Mac）擷取到的輸入事件；核心決定路由後轉為 SendInput effect。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputEvent {
    /// 事件向（down/up）。
    pub kind: InputEventKind,
    /// 來源座標（Mac 全域邏輯）。
    pub point: Option<(i64, i64)>,
}

/// 輸入事件向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InputEventKind {
    /// 滑鼠移動。
    MouseMove,
    /// 左鍵按下／放開。
    MouseButton { button: MouseButton, down: bool },
    /// 捲動（delta 正值向上）。
    Scroll { dy: i64 },
    /// 鍵盤按鍵 down／up（keycode 由平台映射層解讀）。
    Key { code: u32, down: bool },
}

/// 滑鼠按鈕。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseButton {
    /// 左鍵。
    Left,
    /// 右鍵。
    Right,
}

/// 平台需執行的副作用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    // ── 輸入注入 ──
    /// 以絕對座標注入滑鼠事件（已正規化前的邏輯座標＋目標 surface）。
    SendMouseMove {
        /// 目標 surface。
        surface: SurfaceId,
        /// 相對該 surface 的像素座標。
        pixel: (i64, i64),
    },
    /// 注入滑鼠按鍵。
    SendMouseButton {
        /// 按鈕。
        button: MouseButton,
        /// true = down，false = up。
        down: bool,
    },
    /// 注入捲動。
    SendScroll {
        /// delta。
        delta: i64,
    },
    /// 注入鍵盤事件。
    SendKey {
        /// 平台 keycode（SendInput side 由 adapter 映射）。
        code: u32,
        /// true = down，false = up。
        down: bool,
    },
    /// 釋放所有遠端可能仍按住的鍵與滑鼠鍵（清單由宿主依最近注入狀態）。
    ReleaseAllInputs,

    // ── 拓扑／顯示 ──
    /// 對宿主提交新的邏輯拓撲（OS 排列）。
    ApplyTopology {
        /// 序號。
        generation: u64,
    },
    /// Mac：建立指定尺寸之虛擬顯示器（回報成功或明確失敗，不可默默成功）。
    CreateVirtualDisplay {
        /// 邏輯尺寸。
        width: i64,
        /// 邏輯高度。
        height: i64,
    },
    /// Mac：銷毀虛擬顯示器（冪等）。
    DestroyVirtualDisplay,
    /// 開啟 Dell 接收視窗（全螢幕、於 Dell 顯示器）。
    OpenReceiver {
        /// 目標顯示器。
        target: DisplayId,
    },
    /// 關閉接收視窗（冪等）。
    CloseReceiver,
    /// Mac：啟用事件擷取 tap（需「輔助使用」權限）。
    EnableEventTap,
    /// Mac：停用事件 tap。
    DisableEventTap,
    /// Windows：將游標限制在 Dell 的未被覆蓋區域（F06）。
    ConstrainCursor {
        /// 限制矩形（全域像素座標）。
        rect: (i64, i64, i64, i64),
    },
    /// Windows：解除游標限制（使用者本機接管）。
    ReleaseCursorConstraint,

    // ──_CAPTURE ──
    /// Mac：啟動 ScreenCaptureKit 擷取虛擬顯示器。
    StartCapture,
    /// Mac：停止擷取（冪等）。
    StopCapture,

    // ── 心跳／租約 ──
    /// 依 policy 安排下一個 heartbeat。
    ScheduleHeartbeat {
        /// 間隔（毫秒）。
        interval: Millis,
    },
    /// 啟動 watchdog（逾時即回報 [`Effect::WatchdogTimeout`] 由宿主回呼核心）。
    StartWatchdog {
        /// 逾時（毫秒）。
        timeout: Millis,
    },
    /// 停止 watchdog（冪等）。
    StopWatchdog,

    // ── UI／設定 ──
    /// 更新選單列／Agent 顯示的狀態文字。
    UiState(crate::config::UiState),
    /// 原子寫入版本化設定。
    SaveConfig {
        /// JSON 內容（宿主負責 tmp+rename）。
        json: String,
    },
    /// 錄製／輔助使用權限缺失時開啟引導。
    RequestPermissions {
        /// 需要哪個權限。
        permission: Permission,
    },
    /// 記錄稽核事件（不含任何畫面或按鍵內容）。
    Audit {
        /// 訊息（固定英數 token，方便測試斷言）。
        message: String,
    },
    /// 清理串流（網路未由核心掌握，宿主關閉視訊通道）。
    StopStream,
    /// Mac：在宿主端注入本機輸入（僅 Mac 模式；來自 Windows Agent 的遠端事件）。
    PostLocalInput {
        /// 事件。
        event: InputEvent,
    },
}

/// 權限種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Permission {
    /// 螢幕錄製。
    ScreenRecording,
    /// 輔助使用（事件 tap）。
    Accessibility,
}

/// 詳細的輸入路由結果（給宿主記錄與 SendInput 使用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRoute {
    /// 目標 surface；None 表示留在 Mac 本機（不需遠端注入）。
    pub target: Option<SurfaceId>,
    /// 命中點詳情（含像素正規化前座標）。
    pub mapped: Option<MappedPoint>,
}
