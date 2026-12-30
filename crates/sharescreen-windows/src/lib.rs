//! Native Windows input adapter; authenticated listener is enabled explicitly by the CLI.
use sharescreen_core::topology::Display;
use std::{collections::BTreeSet, fmt};
pub mod clipboard;
#[cfg(windows)]
pub mod controller;
pub mod diagnostics;
pub mod share_rate;
#[cfg(windows)]
pub mod shared_input;
pub mod stall;
pub mod state;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentError {
    NotSupported(&'static str),
    PermissionDenied(&'static str),
    System(String),
}
impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSupported(s) => write!(f, "not-supported: {s}"),
            Self::PermissionDenied(s) => write!(f, "permission-denied: {s}"),
            Self::System(s) => write!(f, "system-error: {s}"),
        }
    }
}
impl std::error::Error for AgentError {}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MouseButton {
    Left,
    Right,
}
pub trait AgentSendInput {
    fn send_mouse_move(&mut self, x: i64, y: i64) -> Result<(), AgentError>;
    fn send_mouse_button(&mut self, button: MouseButton, down: bool) -> Result<(), AgentError>;
    /// Windows virtual-key code (1..=254), not a macOS keycode.
    fn send_key(&mut self, code: u32, down: bool) -> Result<(), AgentError>;
    fn release_all(&mut self) -> Result<(), AgentError>;
}

/// Normalize a physical pixel against the entire Windows virtual desktop.
pub fn normalize_axis(position: i64, origin: i64, extent: i64) -> Result<i32, AgentError> {
    if extent <= 0 {
        return Err(AgentError::System("invalid desktop extent".into()));
    }
    if extent == 1 {
        return Ok(0);
    }
    let local = (i128::from(position) - i128::from(origin)).clamp(0, i128::from(extent) - 1);
    Ok((local * 65535 / (i128::from(extent) - 1)) as i32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeldInput {
    Key(u16),
    Button(MouseButton),
}
/// Only successfully injected down events are recorded. Failed releases stay pending.
#[derive(Default)]
pub struct HeldInputs(BTreeSet<HeldInput>);
impl HeldInputs {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn record_success(&mut self, input: HeldInput, down: bool) {
        if down {
            self.0.insert(input);
        } else {
            self.0.remove(&input);
        }
    }
    pub fn release_with(
        &mut self,
        mut send: impl FnMut(HeldInput) -> Result<(), AgentError>,
    ) -> Result<(), AgentError> {
        let mut first_error = None;
        for input in self.0.iter().copied().collect::<Vec<_>>() {
            match send(input) {
                Ok(()) => {
                    self.0.remove(&input);
                }
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

#[cfg(any(windows, test))]
mod key_encoding;

#[cfg(windows)]
mod platform {
    use super::*;
    use sharescreen_core::topology::{DisplayId, LogicalRect, LogicalSize, Ppi};
    use windows_sys::Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::{
                GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
                SM_YVIRTUALSCREEN,
            },
        },
    };
    pub const INJECTION_TAG: usize = 0x53534352;
    // key_encoding mirrors the winuser.h flag bits so host tests stay
    // dependency-free; fail the Windows build if the bindings ever drift.
    const _: () = {
        assert!(key_encoding::KEYEVENTF_EXTENDEDKEY == KEYEVENTF_EXTENDEDKEY);
        assert!(key_encoding::KEYEVENTF_KEYUP == KEYEVENTF_KEYUP);
        assert!(key_encoding::KEYEVENTF_SCANCODE == KEYEVENTF_SCANCODE);
    };
    fn send(input: INPUT) -> Result<(), AgentError> {
        // INPUT comes from the Microsoft-maintained bindings (correct pointer-width layout).
        if unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) } != 1 {
            return Err(AgentError::System(format!(
                "SendInput failed (UIPI may block): {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(())
    }
    fn mouse(flags: u32, x: i32, y: i32, data: u32) -> Result<(), AgentError> {
        send(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: x,
                    dy: y,
                    mouseData: data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: INJECTION_TAG,
                },
            },
        })
    }
    fn button(b: MouseButton, down: bool) -> Result<(), AgentError> {
        mouse(
            match (b, down) {
                (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
                (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
                (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
                (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
            },
            0,
            0,
            0,
        )
    }
    fn key(vk: u16, down: bool) -> Result<(), AgentError> {
        // Include the physical scan code required to represent a hardware key.
        // This repairs the missing scan information observed in remote Shift;
        // actual Microsoft Bopomofo switching still requires Windows validation.
        let encoded = key_encoding::encode_key_input(
            vk,
            unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC_EX) },
            down,
        );
        send(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: encoded.wvk,
                    wScan: encoded.wscan,
                    dwFlags: encoded.dw_flags,
                    time: 0,
                    dwExtraInfo: INJECTION_TAG,
                },
            },
        })
    }
    #[derive(Default)]
    pub struct WindowsAgent {
        held: HeldInputs,
    }
    impl WindowsAgent {
        pub fn has_held(&self) -> bool {
            !self.held.is_empty()
        }
        pub fn scroll(&mut self, horizontal: bool, delta: i32) -> Result<(), AgentError> {
            mouse(
                if horizontal {
                    MOUSEEVENTF_HWHEEL
                } else {
                    MOUSEEVENTF_WHEEL
                },
                0,
                0,
                delta as u32,
            )
        }
    }
    impl AgentSendInput for WindowsAgent {
        fn send_mouse_move(&mut self, x: i64, y: i64) -> Result<(), AgentError> {
            let (vx, vy, w, h) = unsafe {
                (
                    GetSystemMetrics(SM_XVIRTUALSCREEN),
                    GetSystemMetrics(SM_YVIRTUALSCREEN),
                    GetSystemMetrics(SM_CXVIRTUALSCREEN),
                    GetSystemMetrics(SM_CYVIRTUALSCREEN),
                )
            };
            mouse(
                MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                normalize_axis(x, vx as i64, w as i64)?,
                normalize_axis(y, vy as i64, h as i64)?,
                0,
            )
        }
        fn send_mouse_button(&mut self, b: MouseButton, down: bool) -> Result<(), AgentError> {
            button(b, down)?;
            self.held.record_success(HeldInput::Button(b), down);
            Ok(())
        }
        fn send_key(&mut self, code: u32, down: bool) -> Result<(), AgentError> {
            if !(1..=254).contains(&code) {
                return Err(AgentError::System(
                    "invalid Windows virtual-key code".into(),
                ));
            }
            key(code as u16, down)?;
            self.held.record_success(HeldInput::Key(code as u16), down);
            Ok(())
        }
        fn release_all(&mut self) -> Result<(), AgentError> {
            self.held.release_with(|input| match input {
                HeldInput::Key(k) => key(k, false),
                HeldInput::Button(b) => button(b, false),
            })
        }
    }
    impl Drop for WindowsAgent {
        fn drop(&mut self) {
            let _ = self.release_all();
        }
    }
    /// Win32 calls this during EnumDisplayMonitors; a panic must not unwind into Win32.
    unsafe extern "system" fn monitor_proc(
        monitor: HMONITOR,
        hdc: HDC,
        rect: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        sharescreen_session::ffi::guard(|| 0, || unsafe { add_monitor(monitor, hdc, rect, data) })
    }
    unsafe fn add_monitor(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        let out = &mut *(data as *mut Vec<Display>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) == 0 {
            return 0;
        }
        let end = info
            .szDevice
            .iter()
            .position(|v| *v == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..end]);
        let Ok(id) = DisplayId::new(name.clone()) else {
            return 0;
        };
        let r = info.monitorInfo.rcMonitor;
        let (mut dx, mut dy) = (96, 96);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 {
            dx = 96;
        }
        // Native geometry is physical pixels. Topology binding must convert into logical space.
        out.push(Display {
            id,
            name,
            logical: LogicalRect {
                x: r.left as i64,
                y: r.top as i64,
                size: LogicalSize {
                    width: i64::from(r.right) - i64::from(r.left),
                    height: i64::from(r.bottom) - i64::from(r.top),
                },
            },
            ppi: Ppi {
                scaled: (dx * 100 + 48) / 96,
            },
        });
        1
    }
    pub fn detect_displays() -> Result<Vec<Display>, AgentError> {
        let mut out = Vec::<Display>::new();
        let ok = unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(monitor_proc),
                &mut out as *mut _ as LPARAM,
            )
        };
        if ok == 0 || out.is_empty() {
            return Err(AgentError::System("display enumeration failed".into()));
        }
        Ok(out)
    }
}
#[cfg(windows)]
pub use platform::{detect_displays, WindowsAgent, INJECTION_TAG};

#[cfg(not(windows))]
pub struct WindowsAgentStub;
#[cfg(not(windows))]
impl AgentSendInput for WindowsAgentStub {
    fn send_mouse_move(&mut self, _: i64, _: i64) -> Result<(), AgentError> {
        Err(AgentError::NotSupported("Windows required"))
    }
    fn send_mouse_button(&mut self, _: MouseButton, _: bool) -> Result<(), AgentError> {
        Err(AgentError::NotSupported("Windows required"))
    }
    fn send_key(&mut self, _: u32, _: bool) -> Result<(), AgentError> {
        Err(AgentError::NotSupported("Windows required"))
    }
    fn release_all(&mut self) -> Result<(), AgentError> {
        Err(AgentError::NotSupported("Windows required"))
    }
}
#[cfg(not(windows))]
pub fn detect_displays() -> Result<Vec<Display>, AgentError> {
    Err(AgentError::NotSupported("Windows required"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_extremes_and_negative_origin() {
        assert_eq!(normalize_axis(-1920, -1920, 1920).unwrap(), 0);
        assert_eq!(normalize_axis(-1, -1920, 1920).unwrap(), 65535);
        assert_eq!(normalize_axis(i64::MAX, i64::MIN, i64::MAX).unwrap(), 65535);
        assert_eq!(normalize_axis(i64::MIN, 0, 1920).unwrap(), 0);
        assert_eq!(normalize_axis(20, 20, 1).unwrap(), 0);
        assert!(normalize_axis(0, 0, 0).is_err());
    }
    #[test]
    fn release_retries_failure_without_forgetting_other_keys() {
        let mut held = HeldInputs::default();
        held.record_success(HeldInput::Key(16), true);
        held.record_success(HeldInput::Button(MouseButton::Left), true);
        let mut attempts = 0;
        assert!(held
            .release_with(|input| {
                attempts += 1;
                if input == HeldInput::Key(16) {
                    Err(AgentError::System("blocked".into()))
                } else {
                    Ok(())
                }
            })
            .is_err());
        assert_eq!(attempts, 2);
        let mut retry = Vec::new();
        held.release_with(|input| {
            retry.push(input);
            Ok(())
        })
        .unwrap();
        assert_eq!(retry, vec![HeldInput::Key(16)]);
        held.release_with(|_| panic!("already released")).unwrap();
    }
    #[cfg(not(windows))]
    #[test]
    fn non_windows_never_injects() {
        let mut a = WindowsAgentStub;
        assert!(a.send_key(16, true).is_err());
        assert!(detect_displays().is_err());
    }
}

#[cfg(windows)]
pub mod receiver;

#[cfg(windows)]
pub fn detect_monitors() -> Result<Vec<sharescreen_protocol::MonitorInfo>, AgentError> {
    unsafe extern "C" {
        fn ss_monitor_metadata(
            gdi: *const u16,
            label: *mut u16,
            capacity: usize,
            internal: *mut i32,
            connector: *mut i32,
            stable: *mut std::ffi::c_char,
            stable_capacity: usize,
        ) -> i32;
    }
    detect_displays().map(|displays| {
        let mut monitors: Vec<sharescreen_protocol::MonitorInfo> = displays
            .into_iter()
            .map(|d| {
                let gdi =
                    d.id.as_str()
                        .encode_utf16()
                        .chain(Some(0))
                        .collect::<Vec<_>>();
                let mut label = [0u16; 128];
                let mut internal = -1;
                let mut connector = -1;
                let mut stable = [0i8; 64];
                let valid = unsafe {
                    ss_monitor_metadata(
                        gdi.as_ptr(),
                        label.as_mut_ptr(),
                        label.len(),
                        &mut internal,
                        &mut connector,
                        stable.as_mut_ptr(),
                        stable.len(),
                    )
                } != 0;
                let end = label.iter().position(|c| *c == 0).unwrap_or(label.len());
                sharescreen_protocol::MonitorInfo {
                    stable_id: if valid && stable[0] != 0 {
                        Some(
                            unsafe { std::ffi::CStr::from_ptr(stable.as_ptr()) }
                                .to_string_lossy()
                                .into_owned(),
                        )
                    } else {
                        None
                    },
                    connector: if valid {
                        match connector {
                            5 => Some("HDMI"),
                            16 => Some("Indirect Wired"),
                            17 => Some("Indirect Virtual"),
                            10 => Some("DisplayPort"),
                            4 => Some("DVI"),
                            0 => Some("VGA"),
                            6 => Some("LVDS"),
                            11 => Some("Embedded DisplayPort"),
                            -2147483648 => Some("Internal"),
                            _ => None,
                        }
                        .map(str::to_string)
                    } else {
                        None
                    },
                    id: d.id.as_str().into(),
                    name: if valid && end > 0 {
                        format!(
                            "{} ({})",
                            String::from_utf16_lossy(&label[..end]),
                            d.id.as_str()
                        )
                    } else {
                        d.name
                    },
                    x: d.logical.x,
                    y: d.logical.y,
                    width: d.logical.size.width,
                    height: d.logical.size.height,
                    scale: d.ppi.scaled,
                    is_internal: if valid && internal >= 0 {
                        Some(internal != 0)
                    } else {
                        None
                    },
                }
            })
            .collect();
        unique_monitor_bindings(&mut monitors);
        monitors
    })
}

#[cfg(windows)]
pub mod network;

pub mod guardian;

pub mod restart;

#[cfg(windows)]
pub mod manager;

pub mod installer;

pub mod discovery;

pub fn unique_monitor_bindings(monitors: &mut [sharescreen_protocol::MonitorInfo]) {
    let mut counts = std::collections::HashMap::new();
    for monitor in monitors.iter() {
        if let Some(id) = &monitor.stable_id {
            *counts.entry(id.clone()).or_insert(0usize) += 1;
        }
    }
    for monitor in monitors {
        if monitor
            .stable_id
            .as_ref()
            .is_some_and(|id| counts.get(id).copied().unwrap_or(0) > 1)
        {
            monitor.stable_id = None;
        }
    }
}

#[cfg(test)]
mod monitor_binding_tests {
    #[test]
    fn ambiguous_physical_ids_are_not_used_for_restoration() {
        let mut monitors = vec![sharescreen_protocol::MonitorInfo {
            id: "gdi1".into(),
            name: "Dell".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 100,
            stable_id: Some("edid-same".into()),
            connector: None,
            is_internal: Some(false),
        }];
        let mut second = monitors[0].clone();
        second.id = "gdi2".into();
        monitors.push(second);
        super::unique_monitor_bindings(&mut monitors);
        assert!(monitors.iter().all(|m| m.stable_id.is_none()));
        monitors[0].stable_id = Some("unique".into());
        super::unique_monitor_bindings(&mut monitors);
        assert_eq!(monitors[0].stable_id.as_deref(), Some("unique"));
    }
}
