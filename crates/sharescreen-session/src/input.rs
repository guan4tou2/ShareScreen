//! FFI 層輸入 JSON 解析與共用輸入護欄。
//!
//! 契約形狀（session 侧 / status 對稱）：
//! - `{"kind":"move","monitor":"…","x":10,"y":20}`
//! - `{"kind":"button","button":"left|right","down":true}`
//! - `{"kind":"key","vk":65,"down":true}`
//! - `{"kind":"scroll","horizontal":false,"delta":120}`
//! - `{"kind":"release_all"}`
//!
//! 護欄規則：
//! - `move` 必須指向已知 monitor，且本地像素在 `[0,width)×[0,height)`；
//!   成功後選取該 monitor。
//! - `key`/`button`/`scroll` 必須在存在有效選取 monitor 後才收；
//!   顯式 monitor 不符時拒絕。
//! - `release_all` 一律允許。

use sharescreen_protocol::{InputEvent, InputKind, MonitorInfo, MouseButton as WireButton};

use crate::error::Error;

/// FFI 輸入 JSON payload。
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputPayload {
    Move {
        monitor: String,
        x: i64,
        y: i64,
    },
    Button {
        button: ButtonName,
        down: bool,
    },
    Key {
        vk: u32,
        down: bool,
    },
    Scroll {
        /// 水平捲動。
        horizontal: bool,
        /// 位移量（Windows wheel delta 單位；±範圍會被壓縮）。
        #[serde(default)]
        delta: i64,
    },
    ReleaseAll {
        #[serde(default)]
        returning_to_mac: bool,
    },
}

/// FFI 按鈕名稱（kebab 之外直送 left/right）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonName {
    Left,
    Right,
}

impl From<ButtonName> for WireButton {
    fn from(b: ButtonName) -> Self {
        match b {
            ButtonName::Left => WireButton::Left,
            ButtonName::Right => WireButton::Right,
        }
    }
}

/// 客戶端 FF／server 兩端共用的輸入護欄。
#[derive(Debug, Clone)]
pub struct InputGuard {
    monitors: Vec<MonitorInfo>,
    selected: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GuardError {
    #[error("unknown monitor")]
    UnknownMonitor,
    #[error("monitor out-of-bounds")]
    OutOfBounds,
    #[error("no monitor selected for input")]
    NoMonitorSelected,
    #[error("monitor mismatch")]
    MonitorMismatch,
}

impl From<GuardError> for Error {
    fn from(e: GuardError) -> Error {
        Error::Input(format!("input-guard: {e}"))
    }
}

impl InputGuard {
    pub fn new(monitors: Vec<MonitorInfo>) -> Self {
        InputGuard {
            monitors,
            selected: None,
        }
    }

    pub fn monitors(&self) -> &[MonitorInfo] {
        &self.monitors
    }

    pub fn selected(&self) -> Option<&MonitorInfo> {
        self.selected.and_then(|i| self.monitors.get(i))
    }

    /// `move`。成功即選取。
    pub fn validate_move(
        &mut self,
        monitor: &str,
        x: i64,
        y: i64,
    ) -> Result<MonitorInfo, GuardError> {
        let idx = self
            .monitors
            .iter()
            .position(|m| m.id == monitor)
            .ok_or(GuardError::UnknownMonitor)?;
        let m = &self.monitors[idx];
        if x < 0 || y < 0 || x >= m.width || y >= m.height {
            return Err(GuardError::OutOfBounds);
        }
        self.selected = Some(idx);
        Ok(m.clone())
    }

    /// key／button／scroll：需要已選取的 monitor；顯式 monitor 必須一致。
    pub fn validate_secondary(&mut self, monitor: Option<&str>) -> Result<MonitorInfo, GuardError> {
        let idx = self.selected.ok_or(GuardError::NoMonitorSelected)?;
        let info = self.monitors[idx].clone();
        if let Some(explicit) = monitor {
            if explicit != info.id {
                return Err(GuardError::MonitorMismatch);
            }
        }
        Ok(info)
    }

    /// `release_all` 一律通過。
    pub fn validate_release(&mut self) -> Result<(), GuardError> {
        self.selected = None;
        Ok(())
    }
}

pub const VK_CODE_MAX: u32 = 254;

/// 轉出後的 wire 訊息（release_all 有專屬 control 訊息）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireMessage {
    Input(InputEvent),
    ReleaseAll(u64, bool),
}

/// 把 payload 轉為 protocol 訊息（generation = session nonce）。
pub fn to_wire(
    payload: &InputPayload,
    guard: &mut InputGuard,
    generation: u64,
) -> Result<WireMessage, Error> {
    Ok(match payload {
        InputPayload::Move { monitor, x, y } => {
            let m = guard.validate_move(monitor, *x, *y).map_err(Error::from)?;
            WireMessage::Input(InputEvent {
                kind: InputKind::MouseMove { x: *x, y: *y },
                generation,
                monitor: Some(m.id),
            })
        }
        InputPayload::Button { button, down } => {
            let m = guard.validate_secondary(None)?;
            WireMessage::Input(InputEvent {
                kind: InputKind::MouseButton {
                    button: WireButton::from(*button),
                    down: *down,
                },
                generation,
                monitor: Some(m.id),
            })
        }
        InputPayload::Key { vk, down } => {
            if !valid_vk(*vk) {
                return Err(Error::Input(
                    "invalid virtual-key code (expected 1..=254)".into(),
                ));
            }
            let m = guard.validate_secondary(None)?;
            WireMessage::Input(InputEvent {
                kind: InputKind::Key {
                    code: *vk,
                    down: *down,
                },
                generation,
                monitor: Some(m.id),
            })
        }
        InputPayload::Scroll { horizontal, delta } => {
            let m = guard.validate_secondary(None)?;
            let (dx, dy) = if *horizontal {
                (*delta, 0)
            } else {
                (0, *delta)
            };
            WireMessage::Input(InputEvent {
                kind: InputKind::Scroll { dx, dy },
                generation,
                monitor: Some(m.id),
            })
        }
        InputPayload::ReleaseAll { returning_to_mac } => {
            guard.validate_release()?;
            WireMessage::ReleaseAll(generation, *returning_to_mac)
        }
    })
}

fn valid_vk(vk: u32) -> bool {
    (1..=VK_CODE_MAX).contains(&vk)
}
