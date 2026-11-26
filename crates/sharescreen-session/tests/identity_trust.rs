//! Identity/trust tests use test-only memory secrets.
mod support;

use std::path::PathBuf;

use sharescreen_session::certs::{certificate_to_pem, sha256_hex};
use sharescreen_session::identity::Identity;
use sharescreen_session::store::SecretStore;
use sharescreen_session::trust::TrustStore;

fn temp_dir(tag: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sharescreen-test-{tag}-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn identity_roundtrip_and_fingerprint() {
    let dir = temp_dir("identity");
    let store = &support::MemoryStore;
    let created = Identity::create(&dir, store).unwrap();
    let loaded = Identity::load(&dir, store).unwrap();
    assert_eq!(created.fingerprint_hex, loaded.fingerprint_hex);
    assert_eq!(loaded.fingerprint_hex.len(), 64);
    let pem = loaded.public_pem();
    assert!(pem.contains("BEGIN CERTIFICATE"));
    let _ = store.delete(&dir);
}

#[test]
fn double_create_rejected() {
    let dir = temp_dir("double");
    let store = &support::MemoryStore;
    let _ = Identity::create(&dir, store).unwrap();
    assert!(Identity::create(&dir, store).is_err());
    let _ = store.delete(&dir);
}

#[test]
fn tampered_cert_is_rejected() {
    let dir = temp_dir("tamper");
    let store = &support::MemoryStore;
    let identity = Identity::create(&dir, store).unwrap();
    // 以另一身份之憑證覆蓋 cert.pem → 指紋與 identity.json 不符
    let other = Identity::create(&temp_dir("other"), store).unwrap();
    std::fs::write(
        sharescreen_session::identity::cert_path(&dir),
        other.public_pem(),
    )
    .unwrap();
    assert!(
        Identity::load(&dir, store).is_err(),
        "tampered cert rejected"
    );
    let _ = identity;
    let _ = store.delete(&dir);
}

#[test]
fn trust_add_revoke_and_wrong_sha_rejected() {
    let dir = temp_dir("trustroot");
    let _ = dir;
    let store = &support::MemoryStore;
    let peer = Identity::create(&temp_dir("peer"), store).unwrap();
    let work = temp_dir("trust");
    let trust = TrustStore::open(&work).unwrap();
    let pem_file = work.join("peer.pem");
    let pem = certificate_to_pem(&peer.certificate_der);
    std::fs::write(&pem_file, &pem).unwrap();

    // 錯誤指紋被拒絕且不寫入
    let wrong = "0".repeat(64);
    assert!(trust.add_with_expected_sha256(&pem, &wrong).is_err());
    assert_eq!(trust.list().unwrap().len(), 0);

    // 正確指紋 → 寫入 + 動態信任
    let fp = sha256_hex(peer.certificate_der.as_ref());
    trust.add_with_expected_sha256(&pem, &fp).unwrap();
    trust.add_with_expected_sha256(&pem, &fp).unwrap(); // atomic replacement can repeat safely
    assert!(trust.revoke(&"../".repeat(22)).is_err());
    assert!(trust
        .add_with_expected_sha256(&pem, &"界".repeat(22))
        .is_err());
    assert!(trust.is_trusted_hex(&fp).unwrap());
    assert_eq!(trust.list().unwrap(), vec![fp.clone()]);

    // 大小寫寬容
    assert!(trust.is_trusted_hex(&fp.to_ascii_uppercase()).unwrap());

    // 撤銷
    assert!(trust.revoke(&fp).unwrap());
    assert!(!trust.is_trusted_hex(&fp).unwrap());
    assert!(!trust.revoke(&fp).unwrap(), "double revoke reports absence");
    let _ = store.delete(&dir);
}
