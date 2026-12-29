//! C ABI panic guard: a Rust panic must never unwind into Swift or C++.

use std::ffi::CStr;

#[path = "ffi_header.rs"]
#[allow(dead_code)]
mod ffi_header;

use sharescreen_session::ffi::{guard, ss_session_status, ss_session_string_free, PANIC_TOKEN};

#[test]
fn guard_returns_body_value_without_panic() {
    assert_eq!(guard(|| -1, || 7), 7);
}

#[test]
fn guard_returns_fallback_after_panic() {
    let value = guard(|| -1, || -> i32 { panic!("simulated FFI failure") });
    assert_eq!(value, -1);
}

#[test]
fn guard_survives_poisoned_mutex() {
    let lock = std::sync::Arc::new(std::sync::Mutex::new(0));
    let poison = lock.clone();
    let _ = std::thread::spawn(move || {
        let _held = poison.lock().unwrap();
        panic!("poison the lock");
    })
    .join();
    assert!(lock.is_poisoned());
    let value = guard(|| -1, || *lock.lock().unwrap());
    assert_eq!(value, -1);
}

#[test]
fn null_handle_status_is_error_json() {
    let text = unsafe { ss_session_status(std::ptr::null_mut()) };
    assert!(!text.is_null());
    let value = unsafe { CStr::from_ptr(text) }.to_str().unwrap().to_owned();
    unsafe { ss_session_string_free(text) };
    assert!(value.contains("null-handle"));
    assert_ne!(PANIC_TOKEN, "null-handle");
}

/// Every exported function body must start with the guard. This keeps new
/// exports from silently reintroducing abort-on-panic.
#[test]
fn every_exported_function_is_guarded() {
    // Every Rust file in the workspace that exports a C symbol.
    let files = ffi_header::exporting_sources();
    assert!(
        // core, macos, session ffi, pairing_ffi and host; 0.15 removed updates.rs.
        files.len() >= 5,
        "only {} exporting files found",
        files.len()
    );
    // Returns a static string and runs no fallible code.
    let exempt = ["ss_stream_release"];
    let mut checked = 0;
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        let file = file.display();
        let lines: Vec<&str> = source.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            if lines.get(index.wrapping_sub(1)).map(|l| l.trim()) != Some("#[no_mangle]") {
                continue;
            }
            let Some(name) = line
                .split("extern \"C\" fn ")
                .nth(1)
                .and_then(|rest| rest.split('(').next())
            else {
                continue;
            };
            if exempt.contains(&name) {
                continue;
            }
            let open = (index..lines.len())
                .find(|&i| lines[i].trim_end().ends_with('{'))
                .unwrap();
            let first = lines[open + 1].trim();
            assert!(
                first.starts_with("guard(")
                    || first.starts_with("crate::ffi::guard(")
                    || first.starts_with("sharescreen_core::ffi::guard("),
                "{file}: {name} is exported without the panic guard"
            );
            checked += 1;
        }
    }
    assert!(checked >= 55, "only {checked} exports checked");
}
