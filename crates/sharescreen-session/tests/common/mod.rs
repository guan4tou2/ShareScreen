//! loopback 測試共用工具。
#![allow(dead_code, unused_imports)]
#[path = "../support/mod.rs"]
mod support;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sharescreen_protocol::{
    codec as proto_codec, ControlMsg, Envelope, MonitorInfo, PROTOCOL_CURRENT,
};
use sharescreen_session::identity::Identity;
use sharescreen_session::input::InputPayload;
use sharescreen_session::server::AgentServer;
use sharescreen_session::session::{
    encode_client_send, EnvironmentCheck, SessionInner, SessionLimits,
};
use sharescreen_session::store::SecretStore;
use sharescreen_session::tls_config;
use sharescreen_session::trust::{hex_to_32, TrustStore};

// 供各測試檔 glob 引用。
pub use sharescreen_session::backend::{InputBackend, RecorderBackend};
pub use sharescreen_session::session::{EnvironmentIssue, Phase};

pub const ID1: &str = "\\\\.\\DISPLAY1";
pub const ID2: &str = "\\\\.\\DISPLAY2";

pub struct Endpoint {
    pub identity: Identity,
    pub dir: PathBuf,
    pub fp_hex: String,
    pub pem: String,
}

pub fn temp_dir(tag: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("ss-tls-{tag}-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn monitor(id: &str, name: &str, x: i64, y: i64, w: i64, h: i64, scale: u32) -> MonitorInfo {
    MonitorInfo {
        stable_id: None,
        connector: None,
        is_internal: Some(id == ID1),
        id: id.to_string(),
        name: name.to_string(),
        x,
        y,
        width: w,
        height: h,
        scale,
    }
}

/// 建立一端身分（測試專用記憶體金鑰儲存），並匯出 PEM 檔。
pub fn setup_identity(tag: &str) -> Endpoint {
    let dir = temp_dir(tag);
    let identity = Identity::create(&dir, &support::MemoryStore).unwrap();
    let fp_hex = identity.fingerprint_hex.clone();
    let pem = sharescreen_session::certs::certificate_to_pem(&identity.certificate_der);
    Endpoint {
        identity,
        dir,
        fp_hex,
        pem,
    }
}

/// 把 `peer` 的憑證加進 `ep` 的 trust 目錄。
pub fn trust_peer(ep: &Endpoint, peer: &Endpoint) -> TrustStore {
    let trust = TrustStore::open(&ep.dir).unwrap();
    trust
        .add_with_expected_sha256(&peer.pem, &peer.fp_hex)
        .unwrap();
    trust
}

pub fn connect_client(
    mac: &Endpoint,
    win_fp_hex: &str,
    addr: &str,
    limits: SessionLimits,
) -> Result<Arc<SessionInner>, sharescreen_session::error::Error> {
    let identity = Identity::load(&mac.dir, &support::MemoryStore).unwrap();
    let mut pins = HashSet::new();
    pins.insert(hex_to_32(win_fp_hex).unwrap());
    sharescreen_session::client::connect(identity, pins, addr, limits)
}

pub async fn start_server(
    win: Endpoint,
    monitors: Vec<MonitorInfo>,
    backend: Arc<RecorderBackend>,
    limits: SessionLimits,
) -> (
    String,
    tokio::sync::watch::Sender<bool>,
    tokio::task::JoinHandle<Result<(), sharescreen_session::error::Error>>,
) {
    let trust = TrustStore::open(&win.dir).unwrap();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let server = AgentServer {
        video: None,
        identity: win.identity,
        trust: Arc::new(trust),
        backend,
        monitors,
        limits,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let handle = tokio::spawn(server.run_at(listener, rx));
    (addr, tx, handle)
}

/// 重新載入身分（起 server 需要 owned identity）。
pub fn reload(ep: &Endpoint) -> Endpoint {
    Endpoint {
        identity: Identity::load(&ep.dir, &support::MemoryStore).unwrap(),
        dir: ep.dir.clone(),
        fp_hex: ep.fp_hex.clone(),
        pem: ep.pem.clone(),
    }
}

/// 以 endpoint 建立未握手之 raw TLS client stream（測過大／半包／重播）。
pub async fn raw_tls_client(
    mac: &Endpoint,
    win: &Endpoint,
    addr: &str,
) -> Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>, String> {
    let identity = Identity::load(&mac.dir, &support::MemoryStore).unwrap();
    let mut pins = HashSet::new();
    pins.insert(hex_to_32(&win.fp_hex).unwrap());
    let config = tls_config::client_config(pins, &identity).map_err(|e| e.to_string())?;
    let socket = tokio::net::TcpStream::connect(addr)
        .await
        .map_err(|e| e.to_string())?;
    let name = rustls_pki_types::ServerName::try_from(format!(
        "{}.ip.sharescreen",
        socket.local_addr().unwrap().ip()
    ))
    .map_err(|_| "bad-name".to_string())?;
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, socket)
        .await
        .map_err(|e| e.to_string())
}

/// 完成 raw 握手（write Hello；等 server 完成 Hello/Capabilities 回覆）
/// 並回傳 stream 與 session nonce。
pub async fn raw_tls_handshaken(
    mac: &Endpoint,
    win: &Endpoint,
    addr: &str,
) -> Result<(tokio_rustls::client::TlsStream<tokio::net::TcpStream>, u64), String> {
    let mut tls = raw_tls_client(mac, win, addr).await?;
    let mut buf = [0u8; 8];
    getrandom::fill(&mut buf).map_err(|e| e.to_string())?;
    buf[0] &= 0x3F; // 正數 u64
    let nonce = u64::from_be_bytes(buf).max(1);
    let env = Envelope {
        protocol: PROTOCOL_CURRENT,
        session_id: nonce,
        generation: nonce,
        seq: 1,
        payload: ControlMsg::Hello {
            roles: None,
            input_target: None,
            network_diagnostics: false,
            public_id: mac.fp_hex.clone(),
            app_version: "test".into(),
            platform: None,
            display_name: None,
            features: Vec::new(),
        },
    };
    let bytes = proto_codec::encode(&env).map_err(|e| e.to_string())?;
    tokio::io::AsyncWriteExt::write_all(&mut tls, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    tokio::io::AsyncWriteExt::flush(&mut tls)
        .await
        .map_err(|e| e.to_string())?;
    let mut frames = sharescreen_session::framing::Accum::default();
    for expected in 0..2 {
        let body = frames
            .next_frame(&mut tls, Duration::from_secs(5), Duration::from_secs(2))
            .await
            .map_err(|e| e.to_string())?
            .ok_or("handshake EOF")?;
        let env = proto_codec::decode(&body).map_err(|e| e.to_string())?;
        if env.session_id != nonce || env.generation != nonce {
            return Err("handshake nonce mismatch".into());
        }
        match (expected, env.payload) {
            (0, ControlMsg::Hello { public_id, .. }) if public_id == win.fp_hex => {}
            (1, ControlMsg::Capabilities(_)) => {}
            _ => return Err("invalid handshake response".into()),
        }
    }
    Ok((tls, nonce))
}

/// raw 握手用的 Input envelope 編碼。
pub fn raw_envelope(nonce: u64, seq: u64, payload: ControlMsg) -> Result<Vec<u8>, String> {
    proto_codec::encode(&Envelope {
        protocol: PROTOCOL_CURRENT,
        session_id: nonce,
        generation: nonce,
        seq,
        payload,
    })
    .map_err(|e| e.to_string())
}

/// 等 session 進入 wants（或 error）state，回 status JSON。
pub async fn wait_state(
    session: &Arc<SessionInner>,
    want: &str,
    deadline: Duration,
) -> Option<String> {
    let start = Instant::now();
    while start.elapsed() < deadline {
        let status = session.status_json();
        let v: serde_json::Value = serde_json::from_str(&status).unwrap();
        if v["state"] == want || v["state"] == "error" {
            return Some(status);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

pub async fn wait_for_event(backend: &RecorderBackend, token: &str, deadline: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < deadline {
        if backend.events().iter().any(|e| e.contains(token)) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

pub async fn wait_release_after(
    backend: &RecorderBackend,
    count: usize,
    deadline: Duration,
) -> bool {
    let start = Instant::now();
    while start.elapsed() < deadline {
        if backend
            .events()
            .iter()
            .filter(|e| e.as_str() == "release_all")
            .count()
            > count
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

pub fn release_count(backend: &RecorderBackend) -> usize {
    backend
        .events()
        .iter()
        .filter(|e| e.as_str() == "release_all")
        .count()
}

/// 送 FFI 形狀的輸入 JSON。
pub fn send_json(session: &Arc<SessionInner>, event: serde_json::Value) -> Result<(), String> {
    let payload: InputPayload = serde_json::from_value(event).map_err(|e| e.to_string())?;
    encode_client_send(session, &payload).map_err(|e| e.to_string())
}

/// 永不觸發之環境檢查（Some 代表某平台版；測試預設）。
pub fn env_check_clean() -> Option<EnvironmentCheck> {
    Some(Arc::new(|| None))
}

/// 測試收尾：刪除金鑰儲存項（best effort）。
pub fn cleanup(eps: &[&Endpoint]) {
    let store = &support::MemoryStore;
    for ep in eps {
        let _ = store.delete(&ep.dir);
        let _ = std::fs::remove_dir_all(&ep.dir);
    }
}

pub fn default_monitors() -> Vec<MonitorInfo> {
    vec![
        monitor(ID1, "Primary", 0, 0, 1920, 1080, 100),
        monitor(ID2, "Upper", -1920, -1080, 2560, 1440, 150),
    ]
}

pub fn default_limits() -> SessionLimits {
    SessionLimits::default()
}
