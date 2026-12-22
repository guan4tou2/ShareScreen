//! 穩定 C ABI（ARCHTTECTURE.md：Mac Swift 透過穩定 C ABI 使用核心）。
//!
//! 僅暴露純資料函式：JSON in → JSON out / 指標，不涉及任何網路或 OS。
//! 使用「caller free」的 `ss_*_free` 釋放。崩潰安全：不 unwrap、回傳
//! null 或 error token 字串。

use crate::arrange::{ArrangeEdit, ArrangeLayout};
use crate::topology::{DisplayId, DisplaySet};

/// Runs one C ABI body and converts a Rust panic into `fallback()`.
///
/// A panic must not unwind into Swift or C++: with `extern "C"` the process
/// aborts. Every exported function in this workspace wraps its body with this
/// guard (or the session crate's copy) and returns its documented error value.
pub fn guard<T>(fallback: impl FnOnce() -> T, body: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or_else(|_| fallback())
}

/// Error JSON returned by string-producing functions after a caught panic.
pub fn panic_json() -> *mut std::os::raw::c_char {
    to_c(r#"{"ok":false,"error":"internal-panic"}"#).unwrap_or(std::ptr::null_mut())
}

/// Create a validated, immutable native router. A non-null result must be freed
/// exactly once with ss_input_router_free; the input is a live NUL-terminated string.
#[no_mangle]
pub extern "C" fn ss_input_router_create(
    input: *const std::os::raw::c_char,
) -> *mut std::ffi::c_void {
    guard(std::ptr::null_mut, || {
        let router = from_c(input)
            .and_then(|s| serde_json::from_slice::<ArrangeLayout>(s.to_bytes()).ok())
            .and_then(|layout| crate::input_route::PreparedRouter::new(&layout).ok());
        router
            .map(|r| Box::into_raw(Box::new(r)).cast())
            .unwrap_or(std::ptr::null_mut())
    })
}

/// Native route result: block index, global x/y, local x/y, in layout order.
/// # Safety
/// handle is a live router from create; output points to output_len writable i64s.
/// Neither may be freed during this call. Null/short buffers and bad motion return 0.
#[no_mangle]
pub unsafe extern "C" fn ss_input_router_step(
    handle: *const std::ffi::c_void,
    x: i64,
    y: i64,
    dx: i64,
    dy: i64,
    output: *mut i64,
    output_len: usize,
) -> i32 {
    guard(
        || 0,
        || {
            if handle.is_null() || output.is_null() || output_len < 5 {
                return 0;
            }
            let router = &*handle.cast::<crate::input_route::PreparedRouter>();
            let Ok(step) = router.step(crate::topology::LogicPoint { x, y }, dx, dy) else {
                return 0;
            };
            let Some(index) = router.index(&step.id) else {
                return 0;
            };
            std::ptr::copy_nonoverlapping(
                [index as i64, step.x, step.y, step.local_x, step.local_y].as_ptr(),
                output,
                5,
            );
            1
        },
    )
}

/// # Safety
/// handle is null or an unfreed result of ss_input_router_create. No active calls.
#[no_mangle]
pub unsafe extern "C" fn ss_input_router_free(handle: *mut std::ffi::c_void) {
    guard(
        || (),
        || {
            if !handle.is_null() {
                drop(Box::from_raw(
                    handle.cast::<crate::input_route::PreparedRouter>(),
                ));
            }
        },
    )
}

/// Native input routing. JSON in: layout/from_x/from_y/dx/dy; JSON out: ok/step.
/// Pointer must reference a live NUL-terminated UTF-8 string for this call.
#[no_mangle]
pub extern "C" fn ss_input_route_step(
    input: *const std::os::raw::c_char,
) -> *mut std::os::raw::c_char {
    guard(panic_json, || {
        #[derive(serde::Deserialize)]
        struct Request {
            layout: ArrangeLayout,
            from_x: i64,
            from_y: i64,
            dx: i64,
            dy: i64,
        }
        let result = from_c(input).ok_or("null input".to_string()).and_then(|s| {
            let request: Request =
                serde_json::from_slice(s.to_bytes()).map_err(|e| e.to_string())?;
            crate::input_route::route_step(
                &request.layout,
                crate::topology::LogicPoint {
                    x: request.from_x,
                    y: request.from_y,
                },
                request.dx,
                request.dy,
            )
        });
        let json = match result {
            Ok(step) => serde_json::json!({"ok": true, "step": step}),
            Err(error) => serde_json::json!({"ok": false, "error": error}),
        };
        to_c(json.to_string()).unwrap_or(std::ptr::null_mut())
    })
}

mod j {
    use serde::de::DeserializeOwned;

    /// 從 bytes 解析 JSON。
    pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
        serde_json::from_slice(bytes).ok()
    }
}

/// 供 C ABI 的 boxed 字串釋放。
///
/// # Safety
/// `ptr` 必須是本 FFI 以 `into_raw` 返回的指標（或 null）；對其他指標
/// 呼叫為 UB。
#[no_mangle]
pub unsafe extern "C" fn ss_string_free(ptr: *mut std::os::raw::c_char) {
    guard(
        || (),
        || {
            if ptr.is_null() {
                return;
            }
            drop(std::ffi::CString::from_raw(ptr));
        },
    )
}

/// 內部：轉成 CString、返回 raw；錯誤回 None。
fn to_c(s: impl AsRef<str>) -> Option<*mut std::os::raw::c_char> {
    // 避免中間外部材料：本函式實現為 CString::new；所有輸入皆不含 \0。
    std::ffi::CString::new(s.as_ref())
        .ok()
        .map(|c| c.into_raw())
}

fn from_c<'a>(ptr: *const std::os::raw::c_char) -> Option<&'a std::ffi::CStr> {
    if ptr.is_null() {
        return None;
    }
    unsafe { Some(std::ffi::CStr::from_ptr(ptr)) }
}

/// 排列 JSON in：返回
///  {"ok":true,"effects":[…"gen":…]} 或 {"ok":false,"error":"reason"}。
#[no_mangle]
pub extern "C" fn ss_arrange_apply(
    baseline_json: *const std::os::raw::c_char,
    working_json: *const std::os::raw::c_char,
    displays_json: *const std::os::raw::c_char,
    generation: u64,
    now_ms: u64,
) -> *mut std::os::raw::c_char {
    guard(panic_json, || {
        let Some(baseline) = from_c(baseline_json) else {
            return to_c(r#"{"ok":false,"error":"baseline null"}"#).unwrap_or(std::ptr::null_mut());
        };
        let Some(working) = from_c(working_json) else {
            return to_c(r#"{"ok":false,"error":"working null"}"#).unwrap_or(std::ptr::null_mut());
        };
        let Some(displays) = from_c(displays_json) else {
            return to_c(r#"{"ok":false,"error":"displays null"}"#).unwrap_or(std::ptr::null_mut());
        };
        let edit = match read_edit(baseline.to_bytes(), working.to_bytes()) {
            Ok(e) => e,
            Err(msg) => {
                let payload = serde_json::json!({"ok": false, "error": msg});
                return to_c(payload.to_string()).unwrap_or(std::ptr::null_mut());
            }
        };
        let _ds: DisplaySet = match j::decode(displays.to_bytes()) {
            Some(d) => d,
            None => {
                let payload = serde_json::json!({"ok": false, "error": "displays json malformed"});
                return to_c(payload.to_string()).unwrap_or(std::ptr::null_mut());
            }
        };
        let cfg = crate::config::AppConfig::default();
        match edit.apply(generation, &cfg, now_ms) {
            Ok(effects) => {
                let payload = serde_json::json!({"ok": true, "effects": effects});
                to_c(payload.to_string()).unwrap_or(std::ptr::null_mut())
            }
            Err(e) => {
                let payload = serde_json::json!({"ok": false, "error": e.to_string()});
                to_c(payload.to_string()).unwrap_or(std::ptr::null_mut())
            }
        }
    })
}

/// 讀取 baseline+working JSON 組 ArrangeEdit。
fn read_edit(baseline: &[u8], working: &[u8]) -> Result<ArrangeEdit, String> {
    let b: ArrangeLayout = j::decode(baseline).ok_or("baseline json malformed")?;
    let w: ArrangeLayout = j::decode(working).ok_or("working json malformed")?;
    Ok(ArrangeEdit::from_layouts(b, w))
}

/// 拖曳 delta 計算吸附（純幾何）：working 內 blocks + drag id/dx/dy →
/// 最佳 delta 與新 working JSON。
#[no_mangle]
pub extern "C" fn ss_arrange_drag(
    working_json: *const std::os::raw::c_char,
    id: *const std::os::raw::c_char,
    dx: i64,
    dy: i64,
) -> *mut std::os::raw::c_char {
    guard(panic_json, || {
        let (Some(w), Some(id)) = (from_c(working_json), from_c(id)) else {
            return to_c(r#"{"ok":false,"error":"null"}"#).unwrap_or(std::ptr::null_mut());
        };
        let layout: ArrangeLayout = match j::decode(w.to_bytes()) {
            Some(l) => l,
            None => {
                return to_c(r#"{"ok":false,"error":"working json malformed"}"#)
                    .unwrap_or(std::ptr::null_mut())
            }
        };
        let id_str = id.to_string_lossy().to_string();
        let did = match DisplayId::new(id_str.clone()) {
            Ok(v) => v,
            Err(_) => {
                return to_c(r#"{"ok":false,"error":"bad id"}"#).unwrap_or(std::ptr::null_mut())
            }
        };
        let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout);
        let result = match editor.drag(&did, dx, dy) {
            Ok(()) => serde_json::json!({"ok": true, "working": editor.working()}),
            Err(error) => serde_json::json!({"ok": false, "error": error.to_string()}),
        };
        to_c(result.to_string()).unwrap_or(std::ptr::null_mut())
    })
}

/// Pure magnetic preview/drop; radius is expressed in logical pixels by the UI.
#[no_mangle]
pub extern "C" fn ss_arrange_magnetic_drag(
    working_json: *const std::os::raw::c_char,
    id: *const std::os::raw::c_char,
    dx: i64,
    dy: i64,
    radius: i64,
    attach: bool,
) -> *mut std::os::raw::c_char {
    guard(panic_json, || {
        let result = (|| -> Result<serde_json::Value, String> {
            let w = from_c(working_json).ok_or("null working")?;
            let id = from_c(id).ok_or("null id")?;
            let layout: ArrangeLayout = j::decode(w.to_bytes()).ok_or("working json malformed")?;
            let did =
                DisplayId::new(id.to_string_lossy().to_string()).map_err(|e| e.to_string())?;
            let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout);
            let snapped = editor
                .magnetic_drag(&did, dx, dy, radius, attach)
                .map_err(|e| e.to_string())?;
            Ok(serde_json::json!({"ok":true,"snapped":snapped,"working":editor.working()}))
        })();
        let payload = result.unwrap_or_else(|error| serde_json::json!({"ok":false,"error":error}));
        to_c(payload.to_string()).unwrap_or(std::ptr::null_mut())
    })
}

/// 驗證 working：回 ok 或 error message（不執行 effects）。
#[no_mangle]
pub extern "C" fn ss_arrange_validate(
    working_json: *const std::os::raw::c_char,
) -> *mut std::os::raw::c_char {
    guard(panic_json, || {
        let Some(w) = from_c(working_json) else {
            return to_c(r#"{"ok":false,"error":"null"}"#).unwrap_or(std::ptr::null_mut());
        };
        let layout: ArrangeLayout = match j::decode(w.to_bytes()) {
            Some(l) => l,
            None => {
                return to_c(r#"{"ok":false,"error":"json malformed"}"#)
                    .unwrap_or(std::ptr::null_mut())
            }
        };
        match ArrangeEdit::validate_blocks(&layout.blocks) {
            Ok(()) => to_c(r#"{"ok":true}"#).unwrap_or(std::ptr::null_mut()),
            Err(e) => {
                let payload = serde_json::json!({ "ok": false, "error": e.to_string() });
                to_c(payload.to_string()).unwrap_or(std::ptr::null_mut())
            }
        }
    })
}

/// 佈局 JSON 解析為 DisplaySet（供 SwiftUI 直接建立拓撲 / 顯示 Examining）。
#[no_mangle]
pub extern "C" fn ss_displayset_from_json(
    json: *const std::os::raw::c_char,
) -> *mut std::os::raw::c_char {
    guard(panic_json, || {
        let Some(j) = from_c(json) else {
            return to_c(r#"{"ok":false,"error":"null"}"#).unwrap_or(std::ptr::null_mut());
        };
        let ds: DisplaySet = match j::decode(j.to_bytes()) {
            Some(d) => d,
            None => {
                return to_c(r#"{"ok":false,"error":"displayset json malformed"}"#)
                    .unwrap_or(std::ptr::null_mut())
            }
        };
        let payload = serde_json::json!({"ok": true, "display_set": ds});
        to_c(payload.to_string()).unwrap_or(std::ptr::null_mut())
    })
}
