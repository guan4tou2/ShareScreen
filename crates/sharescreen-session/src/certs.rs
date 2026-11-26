//! 憑證工具：PEM 解析、指紋、DER↔PEM 轉換。

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use rustls_pki_types::CertificateDer;

use crate::error::Error;

/// SHA-256 → 小寫 hex。
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, data);
    hex_lower(digest.as_ref())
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

/// 從 PEM 抽出第一個 CERTIFICATE 區塊並解出 DER。
pub fn parse_certificate_pem(pem: &str) -> Result<Vec<u8>, Error> {
    let begin = "-----BEGIN CERTIFICATE-----";
    let end = "-----END CERTIFICATE-----";
    let Some(start) = pem.find(begin) else {
        return Err(Error::Identity(
            "certificate file has no PEM CERTIFICATE block".into(),
        ));
    };
    let rest = &pem[start + begin.len()..];
    let Some(relative) = rest.find(end) else {
        return Err(Error::Identity(
            "certificate PEM block is unterminated".into(),
        ));
    };
    let body = rest[..relative]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>();
    B64.decode(body.as_bytes())
        .map_err(|e| Error::Identity(format!("certificate base64 decode: {e}")))
}

/// DER → PEM（新行結尾）。
pub fn certificate_to_pem(cert: &CertificateDer<'static>) -> String {
    let mut out = String::from("-----BEGIN CERTIFICATE-----\n");
    let b64 = B64.encode(cert.as_ref());
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        out.push('\n');
    }
    out.push_str("-----END CERTIFICATE-----\n");
    out
}
