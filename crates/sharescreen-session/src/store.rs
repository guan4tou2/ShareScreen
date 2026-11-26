//! 平台私密金鑰保護：macOS Keychain / Windows DPAPI。
//!
//! 契約（M2）：本機私鑰僅存 Keychain（macOS）或 DPAPI（Windows），
//! 設定檔目錄只存公開（憑證、trust）。任何 store 實作不得把秘密寫進
//! identity 目錄（Windows 端 DPAPI blob 例外：內容為 DPAPI 加密資料）。
//!
//! 測試與 FFI 以 [`default_store`] 選取平台原語；Rust API 允許注入
//! 自訂 store（供 loopback 整合測試使用，見 `tests`）。不在此 crate
//! 提供純文字 fallback —— 生產路徑一律走平台保護。

use std::path::Path;

/// 私密金鑰存取介面。
pub trait SecretStore: Send + Sync {
    /// 儲存秘密（覆蓋既有值）。
    fn store(&self, dir: &Path, secret: &[u8]) -> Result<(), StoreError>;
    /// 載入秘密。
    fn load(&self, dir: &Path) -> Result<Vec<u8>, StoreError>;
    /// 刪除秘密（不存在視為成功）。
    fn delete(&self, dir: &Path) -> Result<(), StoreError>;
    /// 英文 token，供錯誤訊息使用（不洩漏內容）。
    fn name(&self) -> &'static str;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    #[error("secret store I/O failed: {0}")]
    Io(String),
    #[error("secret not found")]
    NotFound,
    #[error("{0}")]
    Platform(String),
}

pub type StoreResult<T> = Result<T, StoreError>;

#[cfg(any(target_os = "macos", test))]
#[path = "secret_cache.rs"]
mod cache;

// ─── macOS Keychain ────────────────────────────────────────────────

#[cfg(target_os = "macos")]
mod keychain {
    use super::*;
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };

    const SERVICE: &str = "com.sharescreen.session";

    pub struct KeychainStore;

    pub(super) static STORE: cache::CachedStore<KeychainStore> =
        cache::CachedStore::new(KeychainStore);

    fn account(dir: &Path) -> StoreResult<String> {
        let canon = std::fs::canonicalize(dir)
            .map_err(|e| StoreError::Io(format!("canonicalize identity dir: {e}")))?;
        Ok(canon.to_string_lossy().into_owned())
    }

    impl SecretStore for KeychainStore {
        fn store(&self, dir: &Path, secret: &[u8]) -> StoreResult<()> {
            set_generic_password(SERVICE, &account(dir)?, secret)
                .map_err(|e| StoreError::Platform(format!("keychain store: {e}")))
        }
        fn load(&self, dir: &Path) -> StoreResult<Vec<u8>> {
            get_generic_password(SERVICE, &account(dir)?)
                .map_err(|e| StoreError::Platform(format!("keychain load: {e}")))
        }
        fn delete(&self, dir: &Path) -> StoreResult<()> {
            let act = account(dir)?;
            let _ = delete_generic_password(SERVICE, &act);
            Ok(())
        }
        fn name(&self) -> &'static str {
            "keychain"
        }
    }
}

#[cfg(target_os = "macos")]
pub use keychain::KeychainStore;

// ─── Windows DPAPI ─────────────────────────────────────────────────

#[cfg(windows)]
mod dpapi {
    use super::*;
    use std::path::PathBuf;
    use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    const BLOB_FILE: &str = "key.dpapi";
    const DESCRIPTION: &str = "sharescreen-identity.rs";

    pub struct DpapiStore;

    fn blob_path(dir: &Path) -> PathBuf {
        dir.join(BLOB_FILE)
    }

    fn protect(data: &[u8]) -> StoreResult<Vec<u8>> {
        let mut desc: Vec<u16> = DESCRIPTION.encode_utf16().collect();
        desc.push(0);
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &input,
                desc.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(StoreError::Platform(format!(
                "CryptProtectData failed: {}",
                std::io::Error::last_os_error()
            )));
        }
        let blob = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe {
            LocalFree(out.pbData as HLOCAL);
        }
        Ok(blob)
    }

    fn unprotect(blob: &[u8]) -> StoreResult<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: blob.len() as u32,
            pbData: blob.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(StoreError::Platform(format!(
                "CryptUnprotectData failed: {}",
                std::io::Error::last_os_error()
            )));
        }
        let data = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe {
            LocalFree(out.pbData as HLOCAL);
        }
        Ok(data)
    }

    impl SecretStore for DpapiStore {
        fn store(&self, dir: &Path, secret: &[u8]) -> StoreResult<()> {
            let blob = protect(secret)?;
            crate::fsutil::write_atomic(&blob_path(dir), &blob)
                .map_err(|e| StoreError::Io(e.to_string()))
        }
        fn load(&self, dir: &Path) -> StoreResult<Vec<u8>> {
            let path = blob_path(dir);
            let blob = std::fs::read(&path).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => StoreError::NotFound,
                _ => StoreError::Io(format!("read dpapi blob: {e}")),
            })?;
            unprotect(&blob)
        }
        fn delete(&self, dir: &Path) -> StoreResult<()> {
            match std::fs::remove_file(blob_path(dir)) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(StoreError::Io(format!("delete dpapi blob: {e}"))),
            }
        }
        fn name(&self) -> &'static str {
            "dpapi"
        }
    }
}

#[cfg(windows)]
pub use dpapi::DpapiStore;

// ─── 其他平台（不支援：僅保證能編譯，執行時直接失敗） ───────────────

#[cfg(not(any(target_os = "macos", windows)))]
mod dummy {
    use super::*;
    pub struct DummyStore;
    impl SecretStore for DummyStore {
        fn store(&self, _: &Path, _: &[u8]) -> StoreResult<()> {
            Err(StoreError::Platform(
                "no secret store on this platform".into(),
            ))
        }
        fn load(&self, _: &Path) -> StoreResult<Vec<u8>> {
            Err(StoreError::Platform(
                "no secret store on this platform".into(),
            ))
        }
        fn delete(&self, _: &Path) -> StoreResult<()> {
            Err(StoreError::Platform(
                "no secret store on this platform".into(),
            ))
        }
        fn name(&self) -> &'static str {
            "none"
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub use dummy::DummyStore;

/// 平台預設 store：macOS → Keychain、Windows → DPAPI。
pub fn default_store() -> &'static dyn SecretStore {
    #[cfg(target_os = "macos")]
    {
        &keychain::STORE
    }
    #[cfg(windows)]
    {
        &dpapi::DpapiStore
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        &dummy::DummyStore
    }
}

/// Discard the macOS process cache after stopping pairing, probes and sessions
/// on lock/sleep. Does not alter the Keychain item, its ACL or existing trust.
pub fn clear_default_store_cache() {
    #[cfg(target_os = "macos")]
    keychain::STORE.clear();
}
