//! Pairing handle owns cancellation; no network wait or join runs on the UI thread.
#![allow(clippy::missing_safety_doc)]
use crate::pairing::PairingClient;
use std::ffi::{c_char, CStr, CString};

#[no_mangle]
pub unsafe extern "C" fn ss_pairing_client_start(
    directory: *const c_char,
    address: *const c_char,
    code: *const c_char,
    name: *const c_char,
) -> *mut PairingClient {
    crate::ffi::guard(std::ptr::null_mut, || {
        if [directory, address, code, name].iter().any(|p| p.is_null()) {
            return std::ptr::null_mut();
        }
        let strings =
            [directory, address, code, name].map(|p| unsafe { CStr::from_ptr(p) }.to_str());
        let [Ok(directory), Ok(address), Ok(code), Ok(name)] = strings else {
            return std::ptr::null_mut();
        };
        let Ok(address) = address.parse() else {
            return std::ptr::null_mut();
        };
        match PairingClient::start(directory.into(), address, code.into(), name.into()) {
            Ok(client) => Box::into_raw(Box::new(client)),
            Err(_) => std::ptr::null_mut(),
        }
    })
}
#[no_mangle]
pub unsafe extern "C" fn ss_pairing_client_status(client: *mut PairingClient) -> *mut c_char {
    crate::ffi::guard(crate::ffi::pairing_panic_json, || {
        let value = if client.is_null() {
            serde_json::json!({"phase":"error","message":"配對未開始"}).to_string()
        } else {
            serde_json::to_string(&unsafe { &*client }.snapshot()).unwrap()
        };
        CString::new(value).unwrap().into_raw()
    })
}
#[no_mangle]
pub unsafe extern "C" fn ss_pairing_client_free(client: *mut PairingClient) {
    crate::ffi::guard(
        || (),
        || {
            if !client.is_null() {
                drop(unsafe { Box::from_raw(client) });
            }
        },
    )
}
