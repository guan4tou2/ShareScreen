//! ShareScreen 安全 session crate：TLS 1.3 mutual authentication、
//! Keychain/DPAPI 身分保護、bounded 非阻塞 C ABI、watchdog。
//!
//! 模組：
//! - [`store`]：私鑰保護（macOS Keychain、Windows DPAPI）。
//! - [`identity`]：自簽身分（rcgen）、指紋、key↔cert 對應驗證。
//! - [`trust`]：指紋釘選清單（原子寫入、可撤銷；serve 端逐幀動態檢查）。
//! - [`tls_config`]：rustls + ring TLS 1.3 設定與指紋 pinned verifier。
//! - [`framing`]：16KiB 長度前綴 frame（讀寫 deadline）。
//! - [`input`]：FFI 輸入 JSON 解析與 monitor bounds 護欄。
//! - [`backend`]：注入後端介面（Windows 實作 + 測試 recorder）。
//! - [`session`]／[`pipeline`]：client/server 連線狀態機、watchdog。
//! - [`client`]／[`server`]：兩端入口。
//! - [`ffi`]：C ABI（`ss_session_*`）。

pub mod backend;
pub mod certs;
pub mod client;
pub mod clipboard;
pub mod desk;
pub mod error;
pub mod ffi;
pub mod files;
pub mod framing;
pub mod fsutil;
pub mod host;
pub mod identity;
pub mod input;
pub mod paste;
pub mod pipeline;
pub mod queue_delay;
pub mod reverse;
pub mod server;
pub mod session;
pub mod store;
pub mod tls_config;
pub mod trust;

/// 對 C header 的 opaque handle 型別（`ss_session_handle_t`）。
pub mod ffi_types {
    /// Rust 端實為 `SessionInner` 之 Arc；C 端視為 opaque。
    pub type SsSessionHandle = crate::session::SessionInner;
}

pub mod video;

pub mod diagnostics;

pub mod build_info;
pub mod link_probe;
pub mod pairing;
pub mod pairing_ffi;
pub mod peer_names;
pub mod shared;
