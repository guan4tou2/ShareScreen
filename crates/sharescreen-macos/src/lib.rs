//! ShareScreen macOS 平台 adapter（Rust 側；正式選單列 UI 為 SwiftUI，
//! 見 apps/macos/——SwiftUI 透過 core 的穩定 C ABI 呼叫共用核心）。
//!
//! 本 crate 實作「可本機驗證」的 macOS 相關能力：
//! 1. 顯示器偵測（CoreGraphics MacOSGetActiveDisplayList）。
//! 2. 權限檢查（輔助使用 AXIsProcessTrusted、螢幕錄製 CGPreflight）。
//! 3. 錯誤路徑（NotSupported / PermissionDenied / SystemError）。
//!
//! 不在本 crate 實作（M3+ 或無法本機驗證，見 README「實作狀態」）：
//! ScreenCaptureKit capture、CGVirtualDisplay（非公開 API，
//! 須 feature gate 且只能 runtime 嘗試 + 明確錯誤）、TLS 傳輸。
#![allow(non_upper_case_globals)]
#![allow(non_snake_case)]

pub mod ffi;

use std::fmt;
use std::os::raw::{c_int, c_ulong};

use sharescreen_core::topology::{Display, DisplayId, LogicalRect, LogicalSize, Ppi};

/// Adapter 錯誤；不得以空函式回報成功。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacAdapterError {
    /// 功能非支援範圍（如 CGVirtualDisplay 於本 build 禁用）。
    NotSupported(&'static str),
    /// 權限未授予。
    PermissionDenied(&'static str),
    /// 系統 API 呼叫失敗（含原因 token）。
    System(String),
}

impl fmt::Display for MacAdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MacAdapterError::NotSupported(w) => write!(f, "not-supported: {w}"),
            MacAdapterError::PermissionDenied(w) => write!(f, "permission-denied: {w}"),
            MacAdapterError::System(s) => write!(f, "system-error: {s}"),
        }
    }
}

impl std::error::Error for MacAdapterError {}

extern "C" {
    // CoreGraphics
    fn CGGetActiveDisplayList(
        max_displays: u32,
        active_displays: *mut u32,
        display_count: *mut u32,
    ) -> c_int;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGDisplayPixelsWide(display: u32) -> c_ulong;
    fn CGDisplayPixelsHigh(display: u32) -> c_ulong;
    fn CGDisplayModelNumber(display: u32) -> c_ulong;
    fn CGMainDisplayID() -> u32;
    // ApplicationServices
    fn AXIsProcessTrusted() -> bool;
    fn CGPreflightScreenCaptureAccess() -> bool;
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

/// 顯示器偵測：以 CGBuildActiveDisplayList 取得幾何與 stable id（此處以
/// 「主顯示器序號+ vendor」組合成 stable key；正式配對應取 EDID UUID——
/// 目前未實作，回 None id 前置 `cg-<displayId>` 佔位並在 UI 標示為
/// 【需實機驗證的 EDID UUID 穩定性】）。
pub fn detect_displays() -> Result<Vec<Display>, MacAdapterError> {
    unsafe {
        let mut count: u32 = 0;
        // 先取得數量
        if CGGetActiveDisplayList(0, std::ptr::null_mut(), &mut count) != 0 {
            return Err(MacAdapterError::System(
                "CGGetActiveDisplayList size query failed".into(),
            ));
        }
        if count == 0 {
            return Err(MacAdapterError::System("no active displays".into()));
        }
        let mut ids = vec![0u32; count as usize];
        if CGGetActiveDisplayList(count, ids.as_mut_ptr(), &mut count) != 0 {
            return Err(MacAdapterError::System(
                "CGGetActiveDisplayList failed".into(),
            ));
        }
        let mut out = Vec::with_capacity(count as usize);
        ids.truncate(count as usize);
        let main = CGMainDisplayID();
        ids.sort_by_key(|id| *id != main);
        for &id in &ids {
            let bounds = CGDisplayBounds(id);
            let pw = CGDisplayPixelsWide(id);
            let _ph = CGDisplayPixelsHigh(id);
            let model = CGDisplayModelNumber(id) as u32;
            // 以 (物理寬比邏輯寬) 估算 scale；四捨五入到 *100。
            let logical_w = bounds.size.width as i64;
            let scale = if logical_w > 0 && pw > 0 {
                (((pw as f64) / (logical_w as f64)) * 100.0).round() as u32
            } else {
                100
            };
            // Keep Quartz global coordinates, matching CGEvent.location and CGDisplayBounds.
            out.push(Display {
                id: DisplayId::new(format!("cg-{id}-{model}"))
                    .map_err(|e| MacAdapterError::System(e.to_string()))?,
                name: format!("CGDisplay#{id}"),
                logical: LogicalRect {
                    x: bounds.origin.x.round() as i64,
                    y: bounds.origin.y.round() as i64,
                    size: LogicalSize {
                        width: logical_w,
                        height: bounds.size.height.round() as i64,
                    },
                },
                ppi: Ppi { scaled: scale },
            });
        }
        Ok(out)
    }
}

/// 輔助使用（事件 tap 必要）權限查詢。
pub fn accessibility_granted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// 螢幕錄製權限查詢（ScreenCaptureKit 的前置）。
pub fn screen_capture_granted() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// macos adapter 於此 build 未提供本機輸入注入（以 NotSupported 回報，
/// 不可假成功）；retry 策略由 SwiftUI UI 控制。
pub fn inject_mouse_move(_x: i64, _y: i64) -> Result<(), MacAdapterError> {
    // ⚠️ M2：需要 CGEventPost 併有 tap spot 防迴圈設計；見 README 狀態表。
    Err(MacAdapterError::NotSupported(
        "mouse injection 於 M2 邊接（本 build 以 NotSupported 回報）",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_displays_returns_something_on_mac() {
        // 在有螢幕的系統上必須成功；CI 無頭也應該會有虛擬顯示
        match detect_displays() {
            Ok(v) => assert!(!v.is_empty()),
            Err(e) => panic!("detect_displays failed: {e}"),
        }
    }

    #[test]
    fn injection_reports_not_supported() {
        let r = inject_mouse_move(0, 0);
        assert!(matches!(r, Err(MacAdapterError::NotSupported(_))));
    }
}

#[cfg(test)]
mod demo_ffi_tests {
    /// ss_demo_displayset 需含 demo 標記與 demo- 前綴 id。
    #[test]
    fn demo_displayset_shape() {
        let json = unsafe {
            let ptr = crate::ffi::ss_demo_displayset();
            assert!(!ptr.is_null());
            let s = std::ffi::CStr::from_ptr(ptr).to_string_lossy().to_string();
            crate::ffi::ss_string_free(ptr);
            s
        };
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["demo"], true);
        let set = &v["display_set"];
        assert!(set["latitude"]["id"].as_str().unwrap().starts_with("demo-"));
        assert!(set["dell"]["id"].as_str().unwrap().starts_with("demo-"));
        assert_eq!(
            set["dell"]["logical"]["size"],
            set["latitude"]["logical"]["size"]
        );
    }
}
