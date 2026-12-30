//! staticlib C ABI（Swift SessionBridge 已依此綁定；簽名與回傳 JSON
//! 詳見 `include/sharescreen_session.h`）。
//!
//! Handle 規則（明確安全規範）：
//! - `ss_session_connect` 回 handle 指標（`ss_session_handle_t*`）；
//!   NULL = 立即失敗（身分／信任／位址不可用）。
//! - handle 只能傳 connect 回傳之指標（或 NULL）；NULL 回錯誤 JSON
//!   或 no-op，不 crash。
//! - `ss_session_free` 對每個 handle 恰好一次；free 之後不得再傳入
//!   其他函式（raw-pointer handle 的標準 C 規則）。
//! - `ss_session_string_free` 可安全傳 NULL（no-op）。
//!
//! # 個別函式之 Safety
//! 以上 handle／pointer 規則即各 unsafe fn 的安全性要求。
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, CStr, CString};
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use crate::identity::Identity;
use crate::input::InputPayload;
use crate::session::{encode_client_send, Phase, SessionInner, SessionLimits};
use crate::trust::TrustStore;

const MAX_INPUT_JSON: usize = 8192;

/// Runs one C ABI body and converts a Rust panic into `fallback()`.
///
/// A panic must not unwind into Swift or C++: with `extern "C"` the process
/// aborts. A caught panic may leave a mutex poisoned; later calls on the same
/// handle then fail the same way, and the caller recovers by freeing the
/// handle and reconnecting.
pub fn guard<T>(fallback: impl FnOnce() -> T, body: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or_else(|_| fallback())
}

/// Error token returned by string-producing functions after a caught panic.
pub const PANIC_TOKEN: &str = "internal-panic";

fn panic_json() -> *mut c_char {
    fail(PANIC_TOKEN)
}

/// Pairing status after a caught panic: the UI shows an error phase.
pub(crate) fn pairing_panic_json() -> *mut c_char {
    to_c(json!({"phase": "error", "message": "配對程序發生內部錯誤，請重新開始配對。"}).to_string())
}

/// Borrowed static release string shared by the handshake and local UI.
#[no_mangle]
pub extern "C" fn ss_stream_release() -> *const c_char {
    concat!(env!("SHARESCREEN_APP_VERSION"), "\0")
        .as_ptr()
        .cast()
}
/// Called after the controller stops work on sleep/lock or application exit.
#[no_mangle]
pub extern "C" fn ss_session_clear_cached_secrets() {
    guard(
        || (),
        || {
            crate::store::clear_default_store_cache();
        },
    )
}

/// 回傳字串一律由呼叫方以 `ss_session_string_free` 釋放。
pub(crate) fn to_c(json: String) -> *mut c_char {
    match CString::new(json) {
        Ok(c) => c.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

thread_local! {
    /// Why the last `connect_mode` on this thread returned NULL.
    static OPEN_ERROR: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn open_failed(reason: String) -> *mut SessionInner {
    OPEN_ERROR.with(|e| *e.borrow_mut() = Some(reason));
    std::ptr::null_mut()
}

/// Why the last session open on this thread returned NULL: `identity-unavailable: …`,
/// `trust-unavailable`, `not-paired`, `peer-not-paired` or `connect: …`. NULL when it did not
/// fail. Call it on the thread that opened. Free with `ss_session_string_free`.
#[no_mangle]
pub extern "C" fn ss_session_open_error() -> *mut c_char {
    guard(std::ptr::null_mut, || {
        OPEN_ERROR
            .with(|e| e.borrow().clone())
            .map_or(std::ptr::null_mut(), to_c)
    })
}

fn fail(token: &str) -> *mut c_char {
    to_c(json!({"ok": false, "error": token}).to_string())
}

/// # Safety
/// `p` 必須為呼叫方持有的合法 `const char*`（或 NULL）。
unsafe fn opt_str<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        None
    } else {
        CStr::from_ptr(p).to_str().ok()
    }
}

/// 借用 FFI handle（不改 Arc 計數；呼叫棧內有效）。
fn inner_of(handle: *mut SessionInner) -> Arc<SessionInner> {
    let borrowed = ManuallyDrop::new(unsafe { Arc::from_raw(handle) });
    Arc::clone(&borrowed)
}

// ─── 身分與信任 ───────────────────────────────────────────────────

/// 建立（或載入）身分；私鑰走 Keychain/DPAPI，只輸出指紋與憑證路徑。
#[no_mangle]
pub unsafe extern "C" fn ss_session_init_identity(directory: *const c_char) -> *mut c_char {
    guard(panic_json, || {
        let Some(dir) = (unsafe { opt_str(directory) }) else {
            return fail("null-argument");
        };
        let path = PathBuf::from(dir);
        match Identity::create_or_load(&path, crate::store::default_store()) {
            Ok(identity) => {
                let cert = crate::identity::cert_path(&path);
                let cert = std::fs::canonicalize(&cert)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| cert.to_string_lossy().into_owned());
                to_c(
                    json!({
                        "ok": true,
                        "fingerprint": identity.fingerprint_hex,
                        "certificate_path": cert,
                    })
                    .to_string(),
                )
            }
            Err(e) => fail(&format!("{e}")),
        }
    })
}

/// 以人核對過的 SHA-256 釘選對端公開憑證（PEM 路徑）；
/// 原子寫 `trust/<fingerprint>.pem`，可撤銷。
#[no_mangle]
pub unsafe extern "C" fn ss_session_trust(
    directory: *const c_char,
    certificate: *const c_char,
    fingerprint: *const c_char,
) -> *mut c_char {
    guard(panic_json, || {
        let Some(dir) = (unsafe { opt_str(directory) }) else {
            return fail("null-argument");
        };
        let Some(cert_path) = (unsafe { opt_str(certificate) }) else {
            return fail("null-argument");
        };
        let Some(expected) = (unsafe { opt_str(fingerprint) }) else {
            return fail("null-argument");
        };
        let Ok(pem) = std::fs::read_to_string(cert_path) else {
            return fail("peer-certificate-unreadable");
        };
        let Ok(store) = TrustStore::open(&PathBuf::from(dir)) else {
            return fail("trust-directory-unavailable");
        };
        match store.add_with_expected_sha256(&pem, expected) {
            Ok(fp) => {
                let stored = store.stored_pem_path(&fp);
                let stored = std::fs::canonicalize(&stored)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| stored.to_string_lossy().into_owned());
                to_c(json!({"ok": true, "fingerprint": fp, "certificate_path": stored}).to_string())
            }
            Err(e) => fail(&format!("{e}")),
        }
    })
}

/// 撤銷信任指紋；serve 端逐 inbound frame 動態檢查，撤銷最慢一個
/// 心跳週期內生效並釋放輸入。
#[no_mangle]
pub unsafe extern "C" fn ss_session_revoke(
    directory: *const c_char,
    fingerprint: *const c_char,
) -> *mut c_char {
    guard(panic_json, || {
        let Some(dir) = (unsafe { opt_str(directory) }) else {
            return fail("null-argument");
        };
        let Some(fp) = (unsafe { opt_str(fingerprint) }) else {
            return fail("null-argument");
        };
        let Ok(store) = TrustStore::open(&PathBuf::from(dir)) else {
            return fail("trust-directory-unavailable");
        };
        match store.revoke(fp) {
            Ok(removed) => to_c(json!({"ok": true, "revoked": removed}).to_string()),
            Err(e) => fail(&format!("{e}")),
        }
    })
}

// ─── session ──────────────────────────────────────────────────────

/// 開始連線（非阻塞）：回 handle 或 NULL（立即失敗）；
/// 狀態由 `ss_session_status` 查詢（connecting → connected／error）。
#[no_mangle]
pub unsafe extern "C" fn ss_session_connect(
    directory: *const c_char,
    address: *const c_char,
) -> *mut SessionInner {
    guard(std::ptr::null_mut, || unsafe {
        ss_session_connect_mode(directory, address, 0)
    })
}

#[no_mangle]
pub unsafe extern "C" fn ss_session_connect_mode(
    directory: *const c_char,
    address: *const c_char,
    clipboard_only: i32,
) -> *mut SessionInner {
    guard(std::ptr::null_mut, || unsafe {
        connect_mode(directory, address, clipboard_only != 0)
    })
}

/// Tells the agent whether its own mouse and keyboard drive this Mac's pointer, and whether
/// the pointer is on the agent. Returns 1 when sent, 0 when the agent cannot take part.
#[no_mangle]
pub unsafe extern "C" fn ss_session_shared_pointer(
    handle: *mut SessionInner,
    active: i32,
    on_peer: i32,
) -> i32 {
    guard(
        || 0,
        || {
            if handle.is_null() {
                return 0;
            }
            let inner = inner_of(handle);
            inner.shared.announce(&inner, active != 0, on_peer != 0) as i32
        },
    )
}

/// Writes one byte to `fd` (a pipe the app owns and keeps open) when the agent's input arrives,
/// so the app reads it at once instead of polling. -1 stops.
#[no_mangle]
pub unsafe extern "C" fn ss_session_shared_notify(handle: *mut SessionInner, fd: i32) {
    guard(
        || (),
        || {
            if !handle.is_null() {
                inner_of(handle).shared.set_notify(fd);
            }
        },
    )
}

/// Input the agent's own devices sent since the last call, as JSON `[[kind, a, b], ...]`
/// (shared.rs), or null when there is none.
#[no_mangle]
pub unsafe extern "C" fn ss_session_shared_events(handle: *mut SessionInner) -> *mut c_char {
    guard(std::ptr::null_mut, || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        let events = inner_of(handle).shared.drain();
        if events.is_empty() {
            return std::ptr::null_mut();
        }
        to_c(serde_json::to_string(&events).unwrap())
    })
}

unsafe fn connect_mode(
    directory: *const c_char,
    address: *const c_char,
    clipboard_only: bool,
) -> *mut SessionInner {
    let Some(dir) = (unsafe { opt_str(directory) }) else {
        return std::ptr::null_mut();
    };
    OPEN_ERROR.with(|e| *e.borrow_mut() = None);
    let Some(address) = (unsafe { opt_str(address) }) else {
        return std::ptr::null_mut();
    };
    let identity = match Identity::load(&PathBuf::from(dir), crate::store::default_store()) {
        Ok(identity) => identity,
        Err(e) => return open_failed(format!("identity-unavailable: {e}")),
    };
    let Ok(trust) = TrustStore::open(&PathBuf::from(dir)) else {
        return open_failed("trust-unavailable".into());
    };
    let Ok(pins) = trust.pinned_leaf_fingerprints() else {
        return open_failed("trust-unavailable".into());
    };
    if pins.is_empty() {
        return open_failed("not-paired".into());
    }
    let limits = SessionLimits {
        clipboard_only,
        ..Default::default()
    };
    match crate::client::connect(identity, pins, address, limits) {
        Ok(inner) => {
            *inner.local_poll.lock().unwrap() = Some(std::time::Instant::now());
            Arc::into_raw(inner) as *mut SessionInner
        }
        Err(e) => open_failed(format!("connect: {e}")),
    }
}

/// 查詢狀態 JSON。NULL handle → 明確錯誤 JSON，不 crash。
#[no_mangle]
pub unsafe extern "C" fn ss_session_status(handle: *mut SessionInner) -> *mut c_char {
    guard(panic_json, || {
        if handle.is_null() {
            return fail("null-handle");
        }
        let inner = inner_of(handle);
        *inner.local_poll.lock().unwrap() = Some(std::time::Instant::now());
        to_c(inner.status_json())
    })
}

/// 送出輸入（try_send，非阻塞）。隊列滿載／未驗證／斷線立即回錯誤。
#[no_mangle]
pub unsafe extern "C" fn ss_session_send(
    handle: *mut SessionInner,
    input_json: *const c_char,
) -> *mut c_char {
    guard(panic_json, || {
        if handle.is_null() || input_json.is_null() {
            return fail("null-handle");
        }
        let inner = inner_of(handle);
        let Some(json) = (unsafe { opt_str(input_json) }) else {
            return fail("invalid-input-json");
        };
        if json.len() > MAX_INPUT_JSON {
            return fail("input-too-large");
        }
        if !matches!(inner.phase(), Phase::Connected { .. }) {
            return fail("not-connected");
        }
        match serde_json::from_str::<InputPayload>(json) {
            Ok(payload) => match encode_client_send(&inner, &payload) {
                Ok(()) => to_c(json!({"ok": true, "queued": true}).to_string()),
                Err(e) => fail(&format!("{e}")),
            },
            Err(_) => fail("invalid-input-json"),
        }
    })
}

// ─── 定型輸入（熱路徑）─────────────────────────────────────────────
//
// Pointer motion, scroll, buttons and keys arrive many times a second. These entry points take
// plain values instead of JSON and return a status code instead of an allocated string, so the
// event tap neither serializes, parses nor frees anything per event. Rarer messages, such as
// release_all, still use `ss_session_send`.

/// Queued.
pub const SEND_OK: i32 = 0;
/// NULL handle or an argument that is not valid UTF-8 / out of range.
pub const SEND_INVALID: i32 = -1;
/// The session is not connected.
pub const SEND_NOT_CONNECTED: i32 = -2;
/// Refused: input role off, no monitor chosen yet, out of bounds, or the queue is full.
pub const SEND_REFUSED: i32 = -3;
/// A Rust panic was caught.
pub const SEND_PANIC: i32 = -4;

/// Shared body of the typed senders; each caller runs it inside its own panic guard.
fn send_typed(handle: *mut SessionInner, payload: impl FnOnce() -> Option<InputPayload>) -> i32 {
    if handle.is_null() {
        return SEND_INVALID;
    }
    let inner = inner_of(handle);
    let Some(payload) = payload() else {
        return SEND_INVALID;
    };
    if !matches!(inner.phase(), Phase::Connected { .. }) {
        return SEND_NOT_CONNECTED;
    }
    match encode_client_send(&inner, &payload) {
        Ok(()) => SEND_OK,
        Err(crate::error::Error::State(token)) if token == "not-connected" => SEND_NOT_CONNECTED,
        Err(_) => SEND_REFUSED,
    }
}

/// Moves the remote pointer to (x, y) on `monitor`, in that monitor's pixels.
///
/// # Safety
/// `handle` is a live session handle or NULL; `monitor` is a NUL-terminated string or NULL.
#[no_mangle]
pub unsafe extern "C" fn ss_session_send_move(
    handle: *mut SessionInner,
    monitor: *const c_char,
    x: i64,
    y: i64,
) -> i32 {
    guard(
        || SEND_PANIC,
        || {
            send_typed(handle, || {
                let monitor = unsafe { opt_str(monitor) }?;
                Some(InputPayload::Move {
                    monitor: monitor.to_owned(),
                    x,
                    y,
                })
            })
        },
    )
}

/// Presses (down) or releases a mouse button: 0 left, 1 right.
///
/// # Safety
/// `handle` is a live session handle or NULL.
#[no_mangle]
pub unsafe extern "C" fn ss_session_send_button(
    handle: *mut SessionInner,
    button: i32,
    down: bool,
) -> i32 {
    guard(
        || SEND_PANIC,
        || {
            send_typed(handle, || {
                let button = match button {
                    0 => crate::input::ButtonName::Left,
                    1 => crate::input::ButtonName::Right,
                    _ => return None,
                };
                Some(InputPayload::Button { button, down })
            })
        },
    )
}

/// Presses (down) or releases the Windows virtual key `vk`.
///
/// # Safety
/// `handle` is a live session handle or NULL.
#[no_mangle]
pub unsafe extern "C" fn ss_session_send_key(
    handle: *mut SessionInner,
    vk: u32,
    down: bool,
) -> i32 {
    guard(
        || SEND_PANIC,
        || send_typed(handle, || Some(InputPayload::Key { vk, down })),
    )
}

/// Scrolls by `delta` Windows wheel units, horizontally or vertically.
///
/// # Safety
/// `handle` is a live session handle or NULL.
#[no_mangle]
pub unsafe extern "C" fn ss_session_send_scroll(
    handle: *mut SessionInner,
    horizontal: bool,
    delta: i64,
) -> i32 {
    guard(
        || SEND_PANIC,
        || send_typed(handle, || Some(InputPayload::Scroll { horizontal, delta })),
    )
}

/// 停止（idempotent）：斷線、server 端釋放輸入；handle 之後仍可
/// 查 status，直到 `ss_session_free`。
#[no_mangle]
pub unsafe extern "C" fn ss_session_stop(handle: *mut SessionInner) {
    guard(
        || (),
        || {
            if handle.is_null() {
                return;
            }
            inner_of(handle).teardown(Phase::Disconnected {
                reason: Some("stopped".into()),
            });
        },
    )
}

/// free handle：恰好一次（NULL no-op）。
#[no_mangle]
pub unsafe extern "C" fn ss_session_free(handle: *mut SessionInner) {
    guard(
        || (),
        || {
            if handle.is_null() {
                return;
            }
            let inner = unsafe { Arc::from_raw(handle) };
            inner.teardown(Phase::Disconnected {
                reason: Some("freed".into()),
            });
            drop(inner);
        },
    )
}

/// # Safety
/// 必須只傳本 crate 之前回傳的指標（或 NULL）。
#[no_mangle]
pub unsafe extern "C" fn ss_session_string_free(pointer: *mut c_char) {
    guard(
        || (),
        || {
            if !pointer.is_null() {
                drop(unsafe { CString::from_raw(pointer) });
            }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn ss_prepare_profile(
    handle: *mut SessionInner,
    monitor: *const c_char,
    width: u32,
    height: u32,
    fps: u32,
    hevc: i32,
) -> *mut c_char {
    guard(panic_json, || {
        if handle.is_null() {
            return fail("null-handle");
        }
        let Some(id) = opt_str(monitor) else {
            return fail("null-monitor");
        };
        // Bit 0: HEVC. Bit 1: ordered (inter) frames. Bit 2: 0–255 color range.
        // Bit 3: 4:4:4 (ordered HEVC only).
        match crate::video::prepare_picture(
            &inner_of(handle),
            id.into(),
            (width, height, fps, hevc & 1 != 0),
            hevc & 2 != 0,
            hevc & 4 != 0,
            hevc & 8 != 0,
        ) {
            Ok(id) => to_c(json!({"ok":true,"stream_id":id}).to_string()),
            Err(e) => fail(&e.to_string()),
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn ss_stream_prepare(
    handle: *mut SessionInner,
    monitor: *const c_char,
) -> *mut c_char {
    guard(panic_json, || {
        if handle.is_null() {
            return fail("null-handle");
        }
        let Some(monitor) = opt_str(monitor) else {
            return fail("null-monitor");
        };
        match crate::video::prepare(&inner_of(handle), monitor.into()) {
            Ok(id) => to_c(json!({"ok":true,"stream_id":id}).to_string()),
            Err(e) => fail(&e.to_string()),
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn ss_stream_stop(handle: *mut SessionInner) -> *mut c_char {
    guard(panic_json, || {
        if handle.is_null() {
            return fail("null-handle");
        }
        match crate::video::stop(&inner_of(handle)) {
            Ok(()) => to_c(json!({"ok":true}).to_string()),
            Err(e) => fail(&e),
        }
    })
}
/// Switches plain-text clipboard sharing on or off for this session and tells
/// the agent. Returns 1 when the agent supports sharing.
#[no_mangle]
pub unsafe extern "C" fn ss_clipboard_enable(handle: *mut SessionInner, enabled: i32) -> i32 {
    guard(
        || 0,
        || {
            if handle.is_null() {
                return 0;
            }
            crate::clipboard::set_enabled(&inner_of(handle), enabled != 0).into()
        },
    )
}
/// Text the local user copied. Returns 1 when it will be sent.
#[no_mangle]
pub unsafe extern "C" fn ss_clipboard_offer(handle: *mut SessionInner, text: *const c_char) -> i32 {
    guard(
        || 0,
        || {
            if handle.is_null() {
                return 0;
            }
            let Some(text) = opt_str(text) else {
                return 0;
            };
            let inner = inner_of(handle);
            (inner.clipboard.active(false) && inner.clipboard.offer(text)).into()
        },
    )
}
/// Text received from the agent since the previous call, or null. Free with ss_session_string_free.
#[no_mangle]
pub unsafe extern "C" fn ss_clipboard_take(handle: *mut SessionInner) -> *mut c_char {
    guard(std::ptr::null_mut, || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        match inner_of(handle).clipboard.take_received() {
            // Text with an interior NUL cannot cross this boundary; drop it.
            Some(text) => CString::new(text).map_or(std::ptr::null_mut(), CString::into_raw),
            None => std::ptr::null_mut(),
        }
    })
}
/// Cursor overlay sender. Holds its own session reference, like `VideoSender`,
/// so it may be used from a thread other than the one that owns the session handle.
pub struct CursorSender {
    inner: Arc<SessionInner>,
}
#[no_mangle]
pub unsafe extern "C" fn ss_cursor_sender_create(handle: *mut SessionInner) -> *mut CursorSender {
    guard(std::ptr::null_mut, || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        let inner = inner_of(handle);
        if inner.is_breaking_down() {
            return std::ptr::null_mut();
        }
        Box::into_raw(Box::new(CursorSender { inner }))
    })
}
/// Cursor position on the stream in encoded pixels. Returns 1 when queued.
#[no_mangle]
pub unsafe extern "C" fn ss_cursor_sender_position(
    sender: *mut CursorSender,
    x: i32,
    y: i32,
    visible: i32,
) -> i32 {
    guard(
        || 0,
        || {
            if sender.is_null() {
                return 0;
            }
            crate::video::send_cursor(&(*sender).inner, x, y, visible != 0).into()
        },
    )
}
/// Cursor picture: premultiplied BGRA, rows from the top. Returns 1 when queued.
#[no_mangle]
pub unsafe extern "C" fn ss_cursor_sender_image(
    sender: *mut CursorSender,
    width: u32,
    height: u32,
    hot_x: u32,
    hot_y: u32,
    bgra: *const u8,
    length: usize,
) -> i32 {
    guard(
        || 0,
        || {
            let edge = crate::video::MAX_CURSOR_EDGE;
            if sender.is_null()
                || bgra.is_null()
                || width == 0
                || height == 0
                || width > edge
                || height > edge
                || length != (width * height * 4) as usize
            {
                return 0;
            }
            crate::video::send_cursor_image(
                &(*sender).inner,
                width,
                height,
                hot_x,
                hot_y,
                std::slice::from_raw_parts(bgra, length),
            )
            .into()
        },
    )
}
/// Free exactly once, after no other thread uses the sender.
#[no_mangle]
pub unsafe extern "C" fn ss_cursor_sender_free(sender: *mut CursorSender) {
    guard(
        || (),
        || {
            if !sender.is_null() {
                drop(Box::from_raw(sender));
            }
        },
    )
}
pub struct VideoSender {
    inner: Arc<SessionInner>,
    stream: u64,
}
#[no_mangle]
pub unsafe extern "C" fn ss_video_sender_create(
    handle: *mut SessionInner,
    stream: u64,
) -> *mut VideoSender {
    guard(std::ptr::null_mut, || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        let inner = inner_of(handle);
        if inner.video.status().stream_id != stream || inner.is_breaking_down() {
            return std::ptr::null_mut();
        }
        Box::into_raw(Box::new(VideoSender { inner, stream }))
    })
}
#[no_mangle]
pub unsafe extern "C" fn ss_video_sender_ready(sender: *mut VideoSender) -> i32 {
    guard(
        || 0,
        || {
            sender
                .as_ref()
                .is_some_and(|s| s.inner.video.has_room(s.stream))
                .into()
        },
    )
}
/// 1 once after the receiver asked for a key frame; the next frame should be one.
#[no_mangle]
pub unsafe extern "C" fn ss_video_sender_take_refresh(sender: *mut VideoSender) -> i32 {
    guard(
        || 0,
        || {
            sender
                .as_ref()
                .is_some_and(|s| s.inner.video.take_refresh(s.stream))
                .into()
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn ss_video_sender_frame(
    sender: *mut VideoSender,
    data: *const u8,
    length: usize,
    frame: u64,
) -> i32 {
    guard(
        || 0,
        || {
            if sender.is_null() || data.is_null() || length == 0 || length > crate::video::MAX_VIDEO
            {
                return 0;
            }
            let sender = &*sender;
            if sender.inner.is_breaking_down()
                || sender.inner.video.status().stream_id != sender.stream
            {
                return 0;
            }
            sender
                .inner
                .video
                .submit_for(
                    sender.stream,
                    frame,
                    std::slice::from_raw_parts(data, length).to_vec(),
                )
                .is_ok()
                .into()
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn ss_video_sender_free(sender: *mut VideoSender) {
    guard(
        || (),
        || {
            if !sender.is_null() {
                drop(Box::from_raw(sender));
            }
        },
    )
}

// Main-loop-owned handle; its task owns a separate result Arc. Free aborts the read-only probe.
struct LinkProbeHandle {
    result: Arc<std::sync::Mutex<Option<serde_json::Value>>>,
    task: tokio::task::JoinHandle<()>,
}
#[no_mangle]
pub unsafe extern "C" fn ss_link_probe_start(
    handle: *mut SessionInner,
    address: *const c_char,
) -> *mut std::ffi::c_void {
    guard(std::ptr::null_mut, || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        let Some(address) = opt_str(address).and_then(|s| s.parse::<std::net::SocketAddr>().ok())
        else {
            return std::ptr::null_mut();
        };
        Arc::increment_strong_count(handle);
        let inner = Arc::from_raw(handle);
        let result = Arc::new(std::sync::Mutex::new(None));
        let output = result.clone();
        let task = crate::session::runtime::shared().spawn(async move {
            let reply = match crate::link_probe::probe(inner, address).await {
                Ok(reply) => reply,
                Err(e) => json!({"ok":false,"state":"error","error":e}),
            };
            *output.lock().unwrap() = Some(reply);
        });
        Box::into_raw(Box::new(LinkProbeHandle { result, task })).cast()
    })
}
#[no_mangle]
pub unsafe extern "C" fn ss_link_probe_status(handle: *mut std::ffi::c_void) -> *mut c_char {
    guard(panic_json, || {
        if handle.is_null() {
            return fail("null-probe");
        }
        let probe = &*handle.cast::<LinkProbeHandle>();
        to_c(
            probe
                .result
                .lock()
                .unwrap()
                .clone()
                .unwrap_or(json!({"state":"checking"}))
                .to_string(),
        )
    })
}
#[no_mangle]
pub unsafe extern "C" fn ss_link_probe_free(handle: *mut std::ffi::c_void) {
    guard(
        || (),
        || {
            if !handle.is_null() {
                let probe = Box::from_raw(handle.cast::<LinkProbeHandle>());
                probe.task.abort();
            }
        },
    )
}

/// Read-only probe of a Bonjour-advertised address; pin must already exist in local trust.
#[no_mangle]
pub unsafe extern "C" fn ss_discovery_probe_start(
    directory: *const c_char,
    address: *const c_char,
    fingerprint: *const c_char,
) -> *mut std::ffi::c_void {
    guard(std::ptr::null_mut, || {
        let (Some(dir), Some(address), Some(expected)) = (
            opt_str(directory),
            opt_str(address).and_then(|s| s.parse::<std::net::SocketAddr>().ok()),
            opt_str(fingerprint),
        ) else {
            return std::ptr::null_mut();
        };
        let dir = PathBuf::from(dir);
        let identity = match Identity::load(&dir, crate::store::default_store()) {
            Ok(i) => i,
            Err(_) => return std::ptr::null_mut(),
        };
        let pins = match TrustStore::open(&dir).and_then(|s| s.pinned_leaf_fingerprints()) {
            Ok(p) => p,
            Err(_) => return std::ptr::null_mut(),
        };
        let expected = expected.to_ascii_lowercase();
        let result = Arc::new(std::sync::Mutex::new(None));
        let output = result.clone();
        let task = crate::session::runtime::shared().spawn(async move {
            let reply =
                match crate::link_probe::discovery_probe(identity, pins, address, expected).await {
                    Ok(v) => v,
                    Err(e) => json!({"ok":false,"state":"error","error":e}),
                };
            *output.lock().unwrap() = Some(reply);
        });
        Box::into_raw(Box::new(LinkProbeHandle { result, task })).cast()
    })
}

/// Sets the computer name this app sends in Hello (filtered, at most 48 characters). Returns 1
/// when a name was kept, 0 when nothing printable remained.
#[no_mangle]
pub unsafe extern "C" fn ss_set_display_name(name: *const c_char) -> i32 {
    guard(
        || 0,
        || {
            crate::peer_names::set_local(opt_str(name).unwrap_or(""));
            crate::peer_names::local().is_some() as i32
        },
    )
}

/// Races the paired computer's candidate addresses (`[{"address":"ip:port","wired":bool}]`) and
/// reports the first that answers as that computer; read it with `ss_link_probe_status`, free it
/// with `ss_link_probe_free`. The pin must already exist in local trust.
#[no_mangle]
pub unsafe extern "C" fn ss_link_race_start(
    directory: *const c_char,
    candidates: *const c_char,
    fingerprint: *const c_char,
) -> *mut std::ffi::c_void {
    guard(std::ptr::null_mut, || {
        let (Some(dir), Some(candidates), Some(expected)) = (
            opt_str(directory),
            opt_str(candidates)
                .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(s).ok()),
            opt_str(fingerprint),
        ) else {
            return std::ptr::null_mut();
        };
        let candidates: Vec<(std::net::SocketAddr, bool)> = candidates
            .iter()
            .filter_map(|c| {
                Some((
                    c["address"].as_str()?.parse().ok()?,
                    c["wired"].as_bool().unwrap_or(false),
                ))
            })
            .collect();
        let dir = PathBuf::from(dir);
        let Ok(identity) = Identity::load(&dir, crate::store::default_store()) else {
            return std::ptr::null_mut();
        };
        let Ok(pins) = TrustStore::open(&dir).and_then(|s| s.pinned_leaf_fingerprints()) else {
            return std::ptr::null_mut();
        };
        let expected = expected.to_ascii_lowercase();
        let result = Arc::new(std::sync::Mutex::new(None));
        let output = result.clone();
        let task = crate::session::runtime::shared().spawn(async move {
            let reply = match crate::link_probe::race(identity, pins, candidates, expected).await {
                Ok(v) => v,
                Err(e) => json!({"ok":false,"state":"error","error":e}),
            };
            *output.lock().unwrap() = Some(reply);
        });
        Box::into_raw(Box::new(LinkProbeHandle { result, task })).cast()
    })
}

#[no_mangle]
pub unsafe extern "C" fn ss_attachment_offer(
    handle: *mut SessionInner,
    wire: *const c_char,
) -> i32 {
    guard(
        || 0,
        || {
            if handle.is_null() {
                return 0;
            }
            let Some(value) = opt_str(wire) else { return 0 };
            let inner = inner_of(handle);
            (inner.clipboard.active(false)
                && crate::clipboard::modern(&inner)
                && inner.clipboard.attachments.offer(value.to_owned()))
            .into()
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn ss_attachment_take(handle: *mut SessionInner) -> *mut c_char {
    guard(std::ptr::null_mut, || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        inner_of(handle)
            .clipboard
            .attachments
            .take()
            .map_or(std::ptr::null_mut(), to_c)
    })
}
/// Queues the file at `path` under `name`. Returns null on success, or an error to free with
/// `ss_string_free`.
#[no_mangle]
pub unsafe extern "C" fn ss_file_offer(
    handle: *mut SessionInner,
    path: *const c_char,
    name: *const c_char,
) -> *mut c_char {
    guard(
        || to_c("內部錯誤".into()),
        || {
            if handle.is_null() {
                return to_c("未連線".into());
            }
            let (Some(path), Some(name)) = (opt_str(path), opt_str(name)) else {
                return to_c("未選取檔案".into());
            };
            let inner = inner_of(handle);
            if !inner.clipboard.active(false) || !crate::clipboard::modern(&inner) {
                return to_c("請先連線並啟用共用剪貼簿".into());
            }
            let size = std::fs::symlink_metadata(path)
                .map(|m| m.len())
                .unwrap_or(0);
            let limit = crate::clipboard::file_limit(&inner);
            if size > limit {
                return to_c(format!("對方只接受 {} MiB 內的檔案", limit >> 20));
            }
            match inner
                .clipboard
                .attachments
                .offer_file(crate::files::Outgoing {
                    path: path.into(),
                    name: name.to_owned(),
                }) {
                Ok(()) => std::ptr::null_mut(),
                Err(e) => to_c(e),
            }
        },
    )
}
/// Received files, progress, the largest file the peer takes and the latest problem, as JSON
/// `{"files":[{"id","name","size"}],"progress":{...},"limit":n,"notice":s|null}`.
#[no_mangle]
pub unsafe extern "C" fn ss_files_json(handle: *mut SessionInner) -> *mut c_char {
    guard(std::ptr::null_mut, || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        let inner = inner_of(handle);
        let a = &inner.clipboard.attachments;
        let files: Vec<_> = a
            .files()
            .into_iter()
            .map(|f| serde_json::json!({"id": f.id, "name": f.display_name(), "size": f.size}))
            .collect();
        to_c(
            serde_json::json!({
                "files": files,
                "progress": a.progress.json(),
                "limit": crate::clipboard::file_limit(&inner),
                "notice": a.take_notice(),
            })
            .to_string(),
        )
    })
}
/// Saves received file `id` to `path` (which must not exist), or discards it when `path` is
/// null. Returns null on success, or an error to free with `ss_session_string_free`.
#[no_mangle]
pub unsafe extern "C" fn ss_file_take(
    handle: *mut SessionInner,
    id: u64,
    path: *const c_char,
) -> *mut c_char {
    guard(
        || to_c("內部錯誤".into()),
        || {
            if handle.is_null() {
                return to_c("未連線".into());
            }
            let inner = inner_of(handle);
            let Some(file) = inner.clipboard.attachments.take_file(id) else {
                return to_c("檔案已不在佇列".into());
            };
            let Some(path) = opt_str(path) else {
                file.discard();
                return std::ptr::null_mut();
            };
            match file.save_to(std::path::Path::new(path)) {
                Ok(()) => std::ptr::null_mut(),
                Err(e) => {
                    inner.clipboard.attachments.restore_file(file);
                    to_c(e)
                }
            }
        },
    )
}
/// Announces the files the person just copied, as a JSON array of `{"path","name"}`; an empty
/// array says the clipboard no longer holds files. Returns null, or an error to free with
/// `ss_string_free`.
#[no_mangle]
pub unsafe extern "C" fn ss_paste_announce(
    handle: *mut SessionInner,
    files: *const c_char,
) -> *mut c_char {
    guard(
        || to_c("內部錯誤".into()),
        || {
            if handle.is_null() {
                return to_c("未連線".into());
            }
            let inner = inner_of(handle);
            let list: Vec<serde_json::Value> = opt_str(files)
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            if list.is_empty() {
                crate::paste::withdraw(&inner, false);
                return std::ptr::null_mut();
            }
            let files = list
                .iter()
                .filter_map(|f| {
                    Some(crate::files::Outgoing {
                        path: f["path"].as_str()?.into(),
                        name: f["name"].as_str()?.to_owned(),
                    })
                })
                .collect::<Vec<_>>();
            if files.len() != list.len() {
                return to_c("檔案清單無效".into());
            }
            match crate::paste::announce(&inner, false, files) {
                Ok(_) => std::ptr::null_mut(),
                Err(e) => to_c(e),
            }
        },
    )
}
/// Asks for the peer's copied files to paste them here (`request` 1), or sends this Mac's
/// copied files for a paste on the peer (`request` 0). Returns null, or an error to free with
/// `ss_string_free`. Progress and the result are in `ss_paste_json`.
#[no_mangle]
pub unsafe extern "C" fn ss_paste_start(handle: *mut SessionInner, request: i32) -> *mut c_char {
    guard(
        || to_c("內部錯誤".into()),
        || {
            if handle.is_null() {
                return to_c("未連線".into());
            }
            let inner = inner_of(handle);
            let result = if request != 0 {
                crate::paste::request(&inner)
            } else {
                crate::paste::push(&inner)
            };
            match result {
                Ok(_) => std::ptr::null_mut(),
                Err(e) => to_c(e),
            }
        },
    )
}
/// Gives up on the paste in progress; nothing is pasted.
#[no_mangle]
pub unsafe extern "C" fn ss_paste_cancel(handle: *mut SessionInner) {
    guard(
        || (),
        || {
            if !handle.is_null() {
                crate::paste::cancel(&inner_of(handle), crate::paste::CANCELLED);
            }
        },
    )
}
/// The paste state as JSON: `{"available","local","remote":[{"name","size"}]|null,"remote_transfer",
/// "status":{"phase","transfer","names","done","paths","error"},"progress":{...}}`.
#[no_mangle]
pub unsafe extern "C" fn ss_paste_json(handle: *mut SessionInner) -> *mut c_char {
    guard(std::ptr::null_mut, || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        let inner = inner_of(handle);
        let paste = &inner.clipboard.attachments.paste;
        to_c(
            serde_json::json!({
                "available": crate::paste::available(&inner, false),
                "local": paste.has_local(),
                "remote": paste.remote_files(),
                "remote_transfer": paste.remote_transfer(),
                "status": paste.status(),
                "progress": inner.clipboard.attachments.progress.json(),
            })
            .to_string(),
        )
    })
}
#[no_mangle]
pub unsafe extern "C" fn ss_image_sync(handle: *mut SessionInner, enabled: i32) -> i32 {
    guard(
        || 0,
        || {
            if handle.is_null() {
                return 0;
            }
            let inner = inner_of(handle);
            (inner.clipboard.active(false)
                && crate::clipboard::modern(&inner)
                && inner
                    .try_enqueue(sharescreen_protocol::ControlMsg::AttachmentMode {
                        images: enabled != 0,
                    })
                    .is_ok())
            .into()
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn ss_desk_command(
    handle: *mut SessionInner,
    action: i32,
    json: *const c_char,
) -> i32 {
    guard(
        || 0,
        || {
            if handle.is_null() {
                return 0;
            }
            crate::desk::command(&inner_of(handle), action, opt_str(json).unwrap_or("null")).is_ok()
                as i32
        },
    )
}
