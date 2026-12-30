//! TLS 1.3 設定：雙端指紋釘選（mutual authentication）。
//!
//! 安全模型：
//! - 握手提供者為 rustls + ring（`x25519` / `secp256r1` kx、
//!   ECDSA P-256 簽章、AES-GCM / CHACHA20 = TLS 1.3 標準套件）。
//! - 對端憑證以 **葉憑證 SHA-256 指紋** 釘選（pinned）；釘選集來自
//!   trust store，握手內動態載入。
//! - CertificateVerify 簽章（證明持有對應私鑰）一律委託 rustls 的
//!   `verify_tls13_signature`（ring 實作），不略過握手簽章。
//! - 只允許 TLS 1.3（`versions(&[TLS13])`）。
//! - 已知限制：不單獨強制憑證有效期（自簽 + 手動核對指紋模式；
//!   輪替即撤銷）。文件需明示此點。

use std::collections::HashSet;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls13_signature, CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::ClientConfig;
use rustls::DigitallySignedStruct;
use rustls::ServerConfig;

use crate::error::Error;

/// 指紋釘選 verifier（同時實作 client 端檢查 server 憑證與
/// server 端檢查 client 憑證）。
#[derive(Debug)]
pub struct PinnedVerifier {
    algs: WebPkiSupportedAlgorithms,
    pins: HashSet<[u8; 32]>,
}

impl PinnedVerifier {
    /// `pins`：允許的葉憑證 SHA-256（raw 32 bytes）。
    pub fn new(algs: WebPkiSupportedAlgorithms, pins: HashSet<[u8; 32]>) -> Self {
        PinnedVerifier { algs, pins }
    }

    /// TLS 連線後可取得的 pinned 指紋（供 UI / status 顯示）。
    pub fn pins(&self) -> &HashSet<[u8; 32]> {
        &self.pins
    }

    fn check(&self, cert: &CertificateDer<'_>) -> Result<(), rustls::Error> {
        let digest = ring::digest::digest(&ring::digest::SHA256, cert.as_ref());
        let fp: [u8; 32] = digest
            .as_ref()
            .try_into()
            .map_err(|_| rustls::Error::General("fingerprint length mismatch".into()))?;
        if self.pins.contains(&fp) {
            Ok(())
        } else {
            Err(rustls::Error::General(
                "peer-certificate-not-trusted".into(),
            ))
        }
    }

    fn verify(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        // 證明對端持有憑證私鑰；用 rustls/ring 的標準驗證。
        verify_tls13_signature(message, cert, dss, &self.algs)
    }
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.check(end_entity)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.algs.supported_schemes()
    }
}

impl ClientCertVerifier for PinnedVerifier {
    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.check(end_entity)?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.algs.supported_schemes()
    }

    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        &[]
    }
}

/// 統一 crypto provider（ring；明確選擇，不依賴 process default）。
/// rustls 0.23.49 deprecates the ring provider because it has no post-quantum key
/// exchange. Switching to aws-lc-rs changes the Windows cross build, so ring stays for now.
#[allow(deprecated)]
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Client 設定（連 Windows Agent）：pinned server + 自己的 client cert。
pub fn client_config(
    pins: HashSet<[u8; 32]>,
    identity: &crate::identity::Identity,
) -> Result<ClientConfig, Error> {
    let prov = provider();
    let algs = prov.signature_verification_algorithms;
    let verifier = PinnedVerifier::new(algs, pins);
    let key_der = rustls_pki_types::PrivateKeyDer::Pkcs8(
        rustls_pki_types::PrivatePkcs8KeyDer::from(identity.key_pkcs8_der.clone()),
    );
    ClientConfig::builder_with_provider(prov)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| Error::Transport(format!("tls13 client config: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_client_auth_cert(vec![identity.certificate_der.clone()], key_der)
        .map_err(|e| Error::Transport(format!("client config: {e}")))
}

/// Server 設定（Windows Agent listener）：pinned client + server cert。
pub fn server_config(
    pins: HashSet<[u8; 32]>,
    identity: &crate::identity::Identity,
) -> Result<ServerConfig, Error> {
    let prov = provider();
    let algs = prov.signature_verification_algorithms;
    let verifier = PinnedVerifier::new(algs, pins);
    let key_der = rustls_pki_types::PrivateKeyDer::Pkcs8(
        rustls_pki_types::PrivatePkcs8KeyDer::from(identity.key_pkcs8_der.clone()),
    );
    ServerConfig::builder_with_provider(prov)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| Error::Transport(format!("tls13 server config: {e}")))?
        .with_client_cert_verifier(Arc::new(verifier))
        .with_single_cert(vec![identity.certificate_der.clone()], key_der)
        .map_err(|e| Error::Transport(format!("server config: {e}")))
}
