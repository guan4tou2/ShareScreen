//! macOS adapter 的 C ABI（給 SwiftUI 綁定）。
//!
//! 誠實原則：
//! - `ss_detect_displays` 只回傳 **本機**（此 Mac）真實 `CGGetActiveDisplayList`
//!   結果，形如 `{"ok":true,"local":true,"displays":[Display…]}`。
//! - 遠端的 Latitude / Dell 不可能出現在 Mac 顯示器清單中，因此另提供
//!   `ss_demo_displayset`：在 **未配對** 給排列 UI 試用的示範配置，
//!   JSON 帶 `"demo":true` 且 `.display` 欄位帶 `demo-` 前綴，**不偽裝成偵測結果**。
//! - 錯誤一律 `{"ok":false,"error":"…"}`；回傳字串以 `ss_string_free` 釋放。

use std::os::raw::c_char;

use serde_json::json;
use sharescreen_core::topology::{DisplaySet, Ppi};

fn to_c(s: String) -> *mut c_char {
    std::ffi::CString::new(s)
        .ok()
        .map(|c| c.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// 本機真實顯示器清單（此 Mac）。
#[no_mangle]
pub extern "C" fn ss_detect_displays() -> *mut c_char {
    sharescreen_core::ffi::guard(
        sharescreen_core::ffi::panic_json,
        || match crate::detect_displays() {
            Ok(displays) => {
                let payload = json!({ "ok": true, "local": true, "displays": displays });
                to_c(payload.to_string())
            }
            Err(e) => to_c(json!({ "ok": false, "error": e.to_string() }).to_string()),
        },
    )
}

/// 未配對之示範配置（明示 DEMO）：供排列 UI 試用。
///
/// - Mac 方塊 = 被偵測到的本機主顯示器真實幾何（真值）。
/// - Latitude / Dell 方塊 = 相對 Mac 的示範位置（`demo-` 前綴、`"demo":true`）。
#[no_mangle]
pub extern "C" fn ss_demo_displayset() -> *mut c_char {
    sharescreen_core::ffi::guard(sharescreen_core::ffi::panic_json, || {
        let locals = match crate::detect_displays() {
            Ok(v) => v,
            Err(e) => {
                return to_c(json!({ "ok": false, "error": e.to_string() }).to_string());
            }
        };
        let Some(mac) = locals.first() else {
            return to_c(json!({ "ok": false, "error": "本機無偵測到顯示器" }).to_string());
        };
        let demo_remote =
            |name: &str, id: &str, dx: i64, dy: i64| -> sharescreen_core::topology::Display {
                sharescreen_core::topology::Display {
                    id: sharescreen_core::Ident::new(id).expect("static id valid"),
                    name: name.to_string(),
                    logical: sharescreen_core::LogicalRect {
                        x: mac.logical.x + dx,
                        y: mac.logical.y + dy,
                        size: mac.logical.size,
                    },
                    ppi: Ppi { scaled: 100 },
                }
            };
        let target = mac
            .logical
            .right()
            .saturating_sub(mac.logical.size.width)
            .saturating_add(mac.logical.size.width.max(1));
        let set = DisplaySet {
            mac: mac.clone(),
            // 示範：Latitude 在 Mac 右側、Dell 在 Latitude 上方（負 y）。
            latitude: demo_remote(
                "Latitude (DEMO)",
                "demo-latitude",
                mac.logical.size.width,
                0,
            ),
            dell: Some(demo_remote(
                "Dell SE2722H (DEMO)",
                "demo-dell",
                mac.logical.size.width,
                -mac.logical.size.height,
            )),
        };
        let _ = target;
        let payload = json!({
            "ok": true,
            "demo": true,
            "note": "DEMO 配置：遠端 Latitude／Dell 為示範方塊，非偵測結果；配對完成後由 Hello/Capabilities 載入真實配置",
            "display_set": set,
        });
        to_c(payload.to_string())
    })
}

// The Swift app links both archives. Export a single CString destructor.
pub use sharescreen_core::ffi::ss_string_free;
