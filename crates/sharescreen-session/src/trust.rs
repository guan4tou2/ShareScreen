//! Trust store：對端憑證的指紋釘選清單（寫入原子、可撤銷）。
//!
//! 格式：`<identity_dir>/trust/<sha256hex>.pem`（憑證 PEM 直存）。
//! 指紋一律由檔案內容重新計算，不信任檔名。`add` 在寫入前以
//! 常數時間比對使用者明示的 SHA-256；不符即拒絕（不寫檔）。
//!
//! serve 端動態檢查：[`TrustStore::pins`] 每幀重新掃描目錄，
//! revoke 對活躍 session 的效果最慢在下一次 inbound frame（≤1 心跳週期）生效。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::certs::{parse_certificate_pem, sha256_hex};
use crate::error::Error;
use crate::identity::ct_hex_eq;

const TRUST_DIR: &str = "trust";

#[derive(Debug, Clone)]
pub struct TrustStore {
    dir: PathBuf,
}

impl TrustStore {
    /// trust 目錄（lazy 建立於首次寫入）。
    pub fn open(dir: &Path) -> Result<Self, Error> {
        let path = dir.join(TRUST_DIR);
        std::fs::create_dir_all(&path).map_err(|e| Error::Io(format!("create trust dir: {e}")))?;
        Ok(TrustStore { dir: path })
    }

    /// 加入對端憑證（PEM 檔內容 + 預期 SHA-256 hex）。
    /// 回傳檔案指紋。比對不符時**不寫檔**。
    pub fn add_with_expected_sha256(
        &self,
        peer_pem: &str,
        expected_sha256: &str,
    ) -> Result<String, Error> {
        let der = parse_certificate_pem(peer_pem)?;
        let fp_hex = sha256_hex(&der);
        if !ct_hex_eq(&fp_hex, expected_sha256) {
            return Err(Error::Trust(
                "expected fingerprint does not match certificate content".into(),
            ));
        }
        self.write_pem(&fp_hex, peer_pem)?;
        Ok(fp_hex)
    }

    /// 加入對端憑證（PEM 檔內容，指紋為計算值，僅供內部載入用）。
    pub fn add_der(&self, der: &[u8]) -> Result<String, Error> {
        let fp_hex = sha256_hex(der);
        let pem =
            crate::certs::certificate_to_pem(&rustls_pki_types::CertificateDer::from(der.to_vec()));
        self.write_pem(&fp_hex, &pem)?;
        Ok(fp_hex)
    }

    fn write_pem(&self, fp_hex: &str, pem: &str) -> Result<(), Error> {
        if fp_hex.len() != 64 || !fp_hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Trust("computed fingerprint is malformed".into()));
        }
        crate::fsutil::write_atomic(&self.path_for(fp_hex), format!("{pem}\n").as_bytes())
            .map_err(|e| Error::Io(format!("write trust entry: {e}")))
    }

    /// 撤銷。回傳是否真的存在並刪除。
    pub fn revoke(&self, fingerprint: &str) -> Result<bool, Error> {
        if hex_to_32(fingerprint).is_none() {
            return Err(Error::Trust("fingerprint must be 64 hex chars".into()));
        }
        let lower = fingerprint.trim().to_ascii_lowercase();
        let path = self.path_for(&lower);
        if !path.is_file() {
            return Ok(false);
        }
        std::fs::remove_file(&path).map_err(|e| Error::Io(format!("revoke: {e}")))?;
        Ok(true)
    }

    /// 目前釘選集（由檔案內容重算；每幀動態檢查用）。
    pub fn pinned_leaf_fingerprints(&self) -> Result<HashSet<[u8; 32]>, Error> {
        let mut pins = HashSet::new();
        if !self.dir.is_dir() {
            return Ok(pins);
        }
        let entries =
            std::fs::read_dir(&self.dir).map_err(|e| Error::Io(format!("read trust dir: {e}")))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("pem") {
                continue;
            }
            let pem = match std::fs::read_to_string(&path) {
                Ok(v) => v,
                Err(_) => continue, // 競態寫入刪除：跳過壞項
            };
            let der = match parse_certificate_pem(&pem) {
                Ok(v) => v,
                Err(_) => continue, // 壞項目不列入，也不毒化其他項
            };
            let mut fp = [0u8; 32];
            fp.copy_from_slice(&hex_to_bytes_raw(&sha256_hex(&der)));
            pins.insert(fp);
        }
        Ok(pins)
    }

    /// 已信任指紋清單（顯示用）。
    pub fn list(&self) -> Result<Vec<String>, Error> {
        let mut fingerprints = self
            .pinned_leaf_fingerprints()?
            .into_iter()
            .map(|fp| hex_lower(&fp))
            .collect::<Vec<_>>();
        fingerprints.sort();
        Ok(fingerprints)
    }

    /// 單一指紋是否現在仍受信任（動態檢查）。
    pub fn is_trusted_hex(&self, fingerprint_hex: &str) -> Result<bool, Error> {
        if fingerprint_hex.len() != 64 {
            return Ok(false);
        }
        let Some(bytes) = hex_to_32(fingerprint_hex) else {
            return Ok(false);
        };
        Ok(self.pinned_leaf_fingerprints()?.contains(&bytes))
    }

    fn path_for(&self, fp_hex_lower: &str) -> PathBuf {
        self.dir.join(format!("{fp_hex_lower}.pem"))
    }

    /// 已存入之 trust PEM 檔路徑（顯示用；不驗證存在）。
    pub fn stored_pem_path(&self, fp_hex: &str) -> PathBuf {
        self.path_for(&fp_hex.to_ascii_lowercase())
    }
}

fn hex_lower(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(data.len() * 2);
    for b in data {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xF) as usize] as char);
    }
    out
}

fn hex_to_bytes_raw(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0))
        .collect()
}

pub fn hex_to_32(hex: &str) -> Option<[u8; 32]> {
    let lower = hex.trim().to_ascii_lowercase();
    if lower.len() != 64 || !lower.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = hex_to_bytes_raw(&lower);
    let mut out = [0u8; 32];
    out.copy_from_slice(&v);
    Some(out)
}
