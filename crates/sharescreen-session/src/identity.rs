//! 身分建立／載入：自簽 TLS 憑證 + PKCS#8 私鑰（平台保護）。
//!
//! - 私鑰由 [`crate::store::SecretStore`] 保護，絕不寫入 identity 目錄，
//!   也絕不從本模組輸出。
//! - `fingerprint` = SHA-256(cert DER)，hexdigest 小寫。
//! - key ↔ cert 對應驗證：identity.json 記錄建立時的 SPKI hash，
//!   載入時以儲存的 PKCS#8 還原金鑰重算 SPKI hash 比對，證明
//!   金鑰與憑證對應（契约要求）。
//! - 憑證可匯出（cert.pem）；`identity.json` 為公開設定檔。

use std::path::{Path, PathBuf};

use rustls_pki_types::CertificateDer;
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::store::{SecretStore, StoreError};

pub const CERT_FILE: &str = "cert.pem";
pub const IDENTITY_FILE: &str = "identity.json";

/// 身分（公開憑證 + 私鑰 DER，供 TLS 設定使用）。
#[derive(Clone)]
pub struct Identity {
    /// SHA-256 指紋（hex）。
    pub fingerprint_hex: String,
    /// 憑證 DER。
    pub certificate_der: CertificateDer<'static>,
    /// PKCS#8 私鑰 DER（絕不序列化輸出）。
    pub key_pkcs8_der: Vec<u8>,
}

impl Identity {
    /// 建立或載入既有身分；同時驗證 key ↔ cert 對應。
    pub fn create_or_load(dir: &Path, store: &dyn SecretStore) -> Result<Identity, Error> {
        std::fs::create_dir_all(dir).map_err(|e| Error::Io(format!("create identity dir: {e}")))?;
        if identity_path(dir).is_file() {
            Self::load(dir, store)
        } else {
            Self::create(dir, store).map_err(|e| match e {
                Error::AlreadyExists(reason) => Error::AlreadyExists(reason),
                other => other,
            })
        }
    }

    /// 建立新身分（已存在時拒絕，避免覆蓋綁定 trust 的身分）。
    pub fn create(dir: &Path, store: &dyn SecretStore) -> Result<Identity, Error> {
        if identity_path(dir).exists() || cert_path(dir).exists() {
            return Err(Error::AlreadyExists("identity already exists".into()));
        }
        let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
            .map_err(|e| Error::Identity(format!("key generation: {e}")))?;
        let mut params = rcgen::CertificateParams::default();
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "sharescreen-identity");
        let san_dns = rcgen::string::Ia5String::try_from("sharescreen.local")
            .map_err(|e| Error::Identity(format!("san: {e}")))?;
        params.subject_alt_names = vec![rcgen::SanType::DnsName(san_dns)];
        params.is_ca = rcgen::IsCa::ExplicitNoCa;
        params.key_usages = vec![
            rcgen::KeyUsagePurpose::DigitalSignature,
            rcgen::KeyUsagePurpose::KeyEncipherment,
        ];
        params.extended_key_usages = vec![
            rcgen::ExtendedKeyUsagePurpose::ServerAuth,
            rcgen::ExtendedKeyUsagePurpose::ClientAuth,
        ];
        // 簽章演算法：明確 P-256（ring provider 支援）。
        let cert = params
            .self_signed(&key_pair)
            .map_err(|e| Error::Identity(format!("self-sign: {e}")))?;

        let key_pkcs8_der = key_pair.serialize_der();
        let spki_sha256 = crate::certs::sha256_hex(key_pair.public_key_raw());
        let der = cert.der().as_ref().to_vec();
        let fingerprint_hex = crate::certs::sha256_hex(&der);

        let rec = IdentityRecord {
            version: 1,
            fingerprint: fingerprint_hex.clone(),
            public_key_sha256: spki_sha256,
            certificate_file: CERT_FILE.to_string(),
            created_unix: unix_now(),
        };
        let json = serde_json::to_vec_pretty(&rec)
            .map_err(|e| Error::Identity(format!("serialize identity record: {e}")))?;
        store.store(dir, &key_pkcs8_der).map_err(map_store_err)?;
        let result = (|| {
            crate::fsutil::write_atomic(&cert_path(dir), format!("{}\n", cert.pem()).as_bytes())
                .map_err(|e| Error::Io(format!("write cert.pem: {e}")))?;
            // Commit marker is written last. A failed creation can be retried.
            crate::fsutil::write_atomic(&identity_path(dir), &json)
                .map_err(|e| Error::Io(format!("write identity.json: {e}")))
        })();
        if let Err(e) = result {
            let _ = store.delete(dir);
            let _ = std::fs::remove_file(cert_path(dir));
            let _ = std::fs::remove_file(identity_path(dir));
            return Err(e);
        }

        Ok(Identity {
            fingerprint_hex,
            certificate_der: CertificateDer::from(der),
            key_pkcs8_der,
        })
    }

    /// 載入並完整驗證（檔案完整性、金鑰保護還原、key ↔ cert 對應）。
    pub fn load(dir: &Path, store: &dyn SecretStore) -> Result<Identity, Error> {
        let raw = std::fs::read(identity_path(dir))
            .map_err(|e| Error::Io(format!("read identity.json: {e}")))?;
        let rec: IdentityRecord = serde_json::from_slice(&raw)
            .map_err(|e| Error::Identity(format!("parse identity.json: {e}")))?;
        if rec.version != 1 {
            return Err(Error::Identity(
                "unsupported identity record version".into(),
            ));
        }

        // 憑證檔完整性：重新計算 DER 指紋。
        let pem = std::fs::read_to_string(cert_path(dir))
            .map_err(|e| Error::Io(format!("read cert.pem: {e}")))?;
        let cert_der = crate::certs::parse_certificate_pem(&pem)?;
        let actual_fp = crate::certs::sha256_hex(&cert_der);
        if !ct_hex_eq(&actual_fp, &rec.fingerprint) {
            return Err(Error::Identity(
                "certificate file does not match identity record".into(),
            ));
        }

        // 私鑰還原（平台保護）。
        let key_der = store.load(dir).map_err(map_store_err)?;
        // key ↔ cert 對應：還原金鑰重算 SPKI hash。
        let key_pair = rcgen::KeyPair::try_from(&key_der[..])
            .map_err(|e| Error::Identity(format!("stored key is not valid PKCS#8: {e}")))?;
        let spki_sha256 = crate::certs::sha256_hex(key_pair.public_key_raw());
        if !ct_hex_eq(&spki_sha256, &rec.public_key_sha256) {
            return Err(Error::Identity(
                "private key does not match certificate (key-cert mismatch)".into(),
            ));
        }

        rustls::sign::CertifiedKey::from_der(
            vec![CertificateDer::from(cert_der.clone())],
            rustls_pki_types::PrivateKeyDer::Pkcs8(key_der.clone().into()),
            &rustls::crypto::ring::default_provider(),
        )
        .map_err(|e| Error::Identity(format!("certificate-key mismatch: {e}")))?;

        Ok(Identity {
            fingerprint_hex: rec.fingerprint,
            certificate_der: CertificateDer::from(cert_der),
            key_pkcs8_der: key_der,
        })
    }

    /// 公開憑證 PEM（可匯出）。
    pub fn public_pem(&self) -> String {
        crate::certs::certificate_to_pem(&self.certificate_der)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct IdentityRecord {
    version: u32,
    fingerprint: String,
    public_key_sha256: String,
    certificate_file: String,
    created_unix: u64,
}

pub fn identity_path(dir: &Path) -> PathBuf {
    dir.join(IDENTITY_FILE)
}
pub fn cert_path(dir: &Path) -> PathBuf {
    dir.join(CERT_FILE)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 常數時間 hex 指紋比對（忽略大小寫）。
pub fn ct_hex_eq(a: &str, b: &str) -> bool {
    let (Some(abytes), Some(bbytes)) = (hex_decode(a), hex_decode(b)) else {
        return false;
    };
    use subtle::ConstantTimeEq;
    bool::from(abytes.ct_eq(&bbytes))
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let lower = s.trim().to_ascii_lowercase();
    if lower.len() != 64 || !lower.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..lower.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&lower[i..i + 2], 16).ok())
        .collect()
}

fn map_store_err(e: StoreError) -> Error {
    match e {
        StoreError::NotFound => Error::Identity("private key not found in secret store".into()),
        other => Error::Identity(format!(
            "secret store ({}): {other}",
            crate::store::default_store().name()
        )),
    }
}
