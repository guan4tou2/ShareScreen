//! 輸入後端介面（server 端注入）與測試用 recorder。
//!
//! 契約：整合測試「注入 backend 用 recorder，不能實際操控系統」；
//! 平台真實後端由 sharescreen-windows 實作此 trait。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use sharescreen_protocol::MonitorInfo;

use crate::error::Error;

/// server 端輸入後端；monitor 資訊由 server 提供。
pub trait InputBackend: Send + Sync + 'static {
    /// 移動滑鼠到指定 monitor 的本地像素（已由 guard 驗證界內）。
    fn move_to(&self, monitor: &MonitorInfo, x: i64, y: i64) -> Result<(), String>;
    /// 滑鼠鍵。
    fn button(&self, button: MouseButton, down: bool) -> Result<(), String>;
    /// 鍵盤（Windows virtual-key 1..=254）。
    fn key(&self, vk: u32, down: bool) -> Result<(), String>;
    /// 捲動（delta 為 Windows wheel 單位）。
    fn scroll(&self, horizontal: bool, delta: i64) -> Result<(), String>;
    /// 釋放所有按下中輸入；**必須保留失敗 pending**（回 Ok 代表全部釋放）。
    fn release_all(&self) -> Result<(), String>;
    /// Hide the idle Windows pointer under the bound Mac receiver's own window.
    /// This is separate from emergency releases and never replaces system cursors.
    fn park_cursor(&self, _monitor: &MonitorInfo) -> Result<(), String> {
        Ok(())
    }
}

/// 滑鼠按鈕（session 層獨立形狀，避免暴露 protocol enum 級別耦合）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
}

/// 測試用 recorder backend：記錄事件、可模擬 monitor 與釋放失敗。
#[derive(Debug, Default)]
pub struct RecorderBackend {
    monitors: Vec<MonitorInfo>,
    events: Mutex<Vec<String>>,
    release_failures_left: AtomicU64,
}

impl RecorderBackend {
    /// 建立後端；`monitors` 為 server 對外宣告的螢幕清單。
    pub fn new(monitors: Vec<MonitorInfo>) -> Self {
        RecorderBackend {
            monitors,
            events: Mutex::new(Vec::new()),
            release_failures_left: AtomicU64::new(0),
        }
    }

    pub fn record(&self, event: impl Into<String>) {
        self.events.lock().unwrap().push(event.into());
    }

    /// 已記錄事件快照。
    pub fn events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }

    pub fn declared_monitors(&self) -> Vec<MonitorInfo> {
        self.monitors.clone()
    }

    /// 讓接下來 `n` 次 `release_all` 失敗（測 pending 重試）。
    pub fn fail_next_releases(&self, n: u64) {
        self.release_failures_left.store(n, Ordering::SeqCst);
    }
}

impl InputBackend for RecorderBackend {
    fn park_cursor(&self, monitor: &MonitorInfo) -> Result<(), String> {
        self.record(format!("park monitor={}", monitor.id));
        Ok(())
    }
    fn move_to(&self, monitor: &MonitorInfo, x: i64, y: i64) -> Result<(), String> {
        self.record(format!("move monitor={} x={x} y={y}", monitor.id));
        Ok(())
    }
    fn button(&self, button: MouseButton, down: bool) -> Result<(), String> {
        self.record(format!(
            "button {} {}",
            match button {
                MouseButton::Left => "left",
                MouseButton::Right => "right",
            },
            if down { "down" } else { "up" }
        ));
        Ok(())
    }
    fn key(&self, vk: u32, down: bool) -> Result<(), String> {
        self.record(format!("key vk={vk} {}", if down { "down" } else { "up" }));
        Ok(())
    }
    fn scroll(&self, horizontal: bool, delta: i64) -> Result<(), String> {
        self.record(format!(
            "scroll {} delta={delta}",
            if horizontal { "horizontal" } else { "vertical" }
        ));
        Ok(())
    }
    fn release_all(&self) -> Result<(), String> {
        let should_fail = self
            .release_failures_left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                if v == 0 {
                    None
                } else {
                    Some(v - 1)
                }
            })
            .is_ok();
        if should_fail {
            self.record("release_failed");
            return Err("release-blocked".into());
        }
        self.record("release_all");
        Ok(())
    }
}

/// client 端（Mac）沒有本機注入；占位後端（任何呼叫都是契約違規。
/// client 不會收到 Input frame，收到即 teardown）。
pub struct NoopBackend;

impl InputBackend for NoopBackend {
    fn move_to(&self, _: &MonitorInfo, _: i64, _: i64) -> Result<(), String> {
        Err("client-side-never-injects".into())
    }
    fn button(&self, _: MouseButton, _: bool) -> Result<(), String> {
        Err("client-side-never-injects".into())
    }
    fn key(&self, _: u32, _: bool) -> Result<(), String> {
        Err("client-side-never-injects".into())
    }
    fn scroll(&self, _: bool, _: i64) -> Result<(), String> {
        Err("client-side-never-injects".into())
    }
    fn release_all(&self) -> Result<(), String> {
        Ok(())
    }
}

/// backend 錯誤 → session 錯誤（供 server 回報 Error frame）。
pub fn backend_err(token: String) -> Error {
    Error::Backend(format!("backend: {token}"))
}
