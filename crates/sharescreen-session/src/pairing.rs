//! Explicit, short-lived SPAKE2 bootstrap. No input/video protocol is exposed here.
//! PAKE encrypts certificate exchange; pinned mutual TLS proves key possession before
//! a local Windows approval can persist trust. Discovery never supplies trust.
use crate::{identity::Identity, tls_config, trust::TrustStore};
use ring::{aead, digest, hkdf};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use spake2::{Ed25519Group, Identity as PakeIdentity, Password, Spake2};
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{oneshot, watch},
};

pub const PAIR_PORT: u16 = 53002;
pub const CONTROL_PORT: u16 = 53001;
const MAX_FRAME: usize = 8192;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const VERSION: &str = "ShareScreen-pair-v1";

#[derive(Clone, Copy)]
pub struct PairingPolicy {
    pub lifetime: Duration,
    pub max_attempts: u8,
}
impl Default for PairingPolicy {
    fn default() -> Self {
        Self {
            lifetime: Duration::from_secs(120),
            max_attempts: 5,
        }
    }
}
#[derive(Clone, Serialize, Default)]
pub struct OfferSnapshot {
    pub phase: String,
    pub code: String,
    pub message: String,
    pub request_id: String,
    pub peer_name: String,
    pub peer_fingerprint: Option<String>,
    pub attempts_left: u8,
    pub listeners: Vec<SocketAddr>,
}
struct OfferState {
    snapshot: OfferSnapshot,
    decision: Option<oneshot::Sender<bool>>,
    expires: Instant,
}
pub struct PairingServer {
    state: Arc<Mutex<OfferState>>,
    stop: watch::Sender<bool>,
}

fn local_address(address: SocketAddr) -> bool {
    matches!(address.ip(), std::net::IpAddr::V4(ip) if ip.is_loopback() || ip.is_private() || ip.is_link_local())
        && address.port() != 0
}
fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| "無法建立安全配對碼")?;
    Ok(bytes)
}
fn make_code() -> Result<String, String> {
    loop {
        let number = u32::from_le_bytes(random()?);
        if number < 4_294_000_000 {
            return Ok(format!("{:06}", number % 1_000_000));
        }
    }
}
fn name(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_alphanumeric() || " ._-()".contains(*c))
        .take(64)
        .collect()
}
fn token(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl PairingServer {
    pub fn start(
        identity: Identity,
        trust: TrustStore,
        addresses: Vec<SocketAddr>,
        policy: PairingPolicy,
    ) -> Result<Self, String> {
        if addresses.is_empty() || addresses.len() > 8 || addresses.iter().any(|a| {
            !(local_address(*a)
                || matches!(a.ip(), std::net::IpAddr::V4(ip) if ip.is_loopback() && a.port()==0))
        }) || policy.max_attempts == 0 || policy.lifetime.is_zero()
        {
            return Err("沒有可用的本機配對介面".into());
        }
        let mut listeners = Vec::new();
        for address in addresses {
            // Bind synchronously so failure is visible before showing a code. No wildcard listener.
            if let Ok(listener) = std::net::TcpListener::bind(address) {
                listener.set_nonblocking(true).map_err(|e| e.to_string())?;
                listeners.push(listener);
            }
        }
        if listeners.is_empty() {
            return Err("無法開啟配對連接埠，請關閉另一個配對視窗後重試".into());
        }
        let bound = listeners.iter().map(|l| l.local_addr().unwrap()).collect();
        let code = make_code()?;
        let state = Arc::new(Mutex::new(OfferState {
            snapshot: OfferSnapshot {
                phase: "offering".into(),
                code: code.clone(),
                message: "在另一台電腦輸入此配對碼；兩分鐘內有效".into(),
                attempts_left: policy.max_attempts,
                listeners: bound,
                ..Default::default()
            },
            decision: None,
            expires: Instant::now() + policy.lifetime,
        }));
        let (stop, mut cancelled) = watch::channel(false);
        let worker_state = state.clone();
        std::thread::spawn(move || {
            let outcome = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                runtime.block_on(async {
                    let listeners = listeners.into_iter().map(TcpListener::from_std).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
                    tokio::select! {
                        biased;
                        _ = cancelled.changed() => Err("配對已取消".into()),
                        result = tokio::time::timeout(policy.lifetime, offer_loop(&listeners, &identity, &trust, &code, &worker_state)) => result.unwrap_or_else(|_| Err("配對碼已過期，請重新產生".into())),
                    }
                })
            })();
            let mut state = worker_state.lock().unwrap();
            state.snapshot.code.clear();
            state.snapshot.request_id.clear();
            state.decision = None;
            match outcome {
                Ok(()) => {
                    state.snapshot.phase = "complete".into();
                    state.snapshot.message = "配對完成，兩台電腦已互相信任".into();
                }
                Err(message) => {
                    state.snapshot.phase = "closed".into();
                    state.snapshot.message = message;
                }
            }
        });
        Ok(Self { state, stop })
    }
    pub fn snapshot(&self) -> OfferSnapshot {
        self.state.lock().unwrap().snapshot.clone()
    }
    pub fn decide(&self, request: &str, allow: bool) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        if *self.stop.borrow()
            || state.expires <= Instant::now()
            || state.snapshot.phase != "pending"
            || state.snapshot.request_id != request
            || request.is_empty()
        {
            return Err("此配對要求已失效，請重新確認畫面".into());
        }
        let decision = state.decision.take().ok_or("此要求已處理")?;
        state.snapshot.phase = "approving".into();
        decision.send(allow).map_err(|_| "配對連線已結束".into())
    }
    pub fn cancel(&self) {
        let _ = self.stop.send(true);
    }
}
impl Drop for PairingServer {
    fn drop(&mut self) {
        self.cancel();
    }
}

async fn offer_loop(
    listeners: &[TcpListener],
    identity: &Identity,
    trust: &TrustStore,
    code: &str,
    state: &Arc<Mutex<OfferState>>,
) -> Result<(), String> {
    loop {
        if state.lock().unwrap().snapshot.attempts_left == 0 {
            return Err("嘗試次數已用完，請重新產生配對碼".into());
        }
        let accepts = listeners.iter().map(|l| Box::pin(l.accept()));
        let (accepted, _, _) = futures_util::future::select_all(accepts).await;
        let (stream, address) = accepted.map_err(|e| e.to_string())?;
        state.lock().unwrap().snapshot.attempts_left -= 1;
        if !local_address(address) {
            continue;
        }
        match server_attempt(stream, address, identity, trust, code, state).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                let mut state = state.lock().unwrap();
                // A proved-code request closes the offer even if rejected or disconnected.
                if !state.snapshot.request_id.is_empty() {
                    return Err(error);
                }
                state.snapshot.phase = "offering".into();
                state.snapshot.message = "配對碼錯誤或連線驗證失敗；可在有效時間內重試".into();
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    version: String,
    nonce: Vec<u8>,
    pake: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicIdentity {
    certificate: Vec<u8>,
    name: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    allowed: bool,
}

async fn write_frame<IO: AsyncWrite + Unpin>(io: &mut IO, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_FRAME {
        return Err("配對資料過大".into());
    }
    tokio::time::timeout(IO_TIMEOUT, async {
        io.write_all(&(bytes.len() as u32).to_le_bytes()).await?;
        io.write_all(bytes).await?;
        io.flush().await
    })
    .await
    .map_err(|_| "配對寫入逾時")?
    .map_err(|_| "配對連線中斷".into())
}
async fn read_frame<IO: AsyncRead + Unpin>(
    io: &mut IO,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    let mut size = [0; 4];
    tokio::time::timeout(timeout, io.read_exact(&mut size))
        .await
        .map_err(|_| "配對等待逾時")?
        .map_err(|_| "配對連線中斷")?;
    let size = u32::from_le_bytes(size) as usize;
    if size == 0 || size > MAX_FRAME {
        return Err("配對資料大小無效".into());
    }
    let mut bytes = vec![0; size];
    tokio::time::timeout(IO_TIMEOUT, io.read_exact(&mut bytes))
        .await
        .map_err(|_| "配對內容逾時")?
        .map_err(|_| "配對連線中斷")?;
    Ok(bytes)
}
async fn send_json<IO: AsyncWrite + Unpin, T: Serialize>(
    io: &mut IO,
    value: &T,
) -> Result<(), String> {
    write_frame(io, &serde_json::to_vec(value).map_err(|_| "配對編碼失敗")?).await
}
async fn read_json<IO: AsyncRead + Unpin, T: DeserializeOwned>(
    io: &mut IO,
    timeout: Duration,
) -> Result<T, String> {
    serde_json::from_slice(&read_frame(io, timeout).await?).map_err(|_| "配對資料格式無效".into())
}
fn parties(nonce: &[u8]) -> (PakeIdentity, PakeIdentity) {
    let mut a = b"ShareScreen/Mac/pair/v1/".to_vec();
    a.extend_from_slice(nonce);
    let mut b = b"ShareScreen/Windows/pair/v1/".to_vec();
    b.extend_from_slice(nonce);
    (PakeIdentity::new(&a), PakeIdentity::new(&b))
}
fn cipher(shared: &[u8], transcript: &[u8], direction: &[u8]) -> Result<aead::LessSafeKey, String> {
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, transcript);
    let prk = salt.extract(shared);
    let labels = [direction];
    let mut key = [0; 32];
    prk.expand(&labels, &aead::AES_256_GCM)
        .map_err(|_| "配對金鑰無效")?
        .fill(&mut key)
        .map_err(|_| "配對金鑰無效")?;
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &key).map_err(|_| "配對金鑰無效")?,
    ))
}
fn encrypt(
    key: &aead::LessSafeKey,
    transcript: &[u8],
    value: &PublicIdentity,
) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(value).map_err(|_| "公開憑證編碼失敗")?;
    // Exactly one message for each independently derived directional key per fresh PAKE.
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key([0; 12]),
        aead::Aad::from(transcript),
        &mut bytes,
    )
    .map_err(|_| "公開憑證加密失敗")?;
    Ok(bytes)
}
fn decrypt(
    key: &aead::LessSafeKey,
    transcript: &[u8],
    mut bytes: Vec<u8>,
) -> Result<PublicIdentity, String> {
    let plain = key
        .open_in_place(
            aead::Nonce::assume_unique_for_key([0; 12]),
            aead::Aad::from(transcript),
            &mut bytes,
        )
        .map_err(|_| "配對碼錯誤或裝置驗證失敗")?;
    let public: PublicIdentity = serde_json::from_slice(plain).map_err(|_| "公開憑證格式無效")?;
    if public.certificate.is_empty()
        || public.certificate.len() > 4096
        || public.name.len() > 256
        || public.name.chars().any(char::is_control)
    {
        return Err("公開憑證或裝置名稱無效".into());
    }
    Ok(public)
}
fn transcript(hello: &Hello, client_message: &[u8]) -> Vec<u8> {
    let mut bytes = VERSION.as_bytes().to_vec();
    bytes.extend_from_slice(&hello.nonce);
    bytes.extend_from_slice(&hello.pake);
    bytes.extend_from_slice(client_message);
    digest::digest(&digest::SHA256, &bytes).as_ref().to_vec()
}
fn pin(public: &PublicIdentity) -> std::collections::HashSet<[u8; 32]> {
    [digest::digest(&digest::SHA256, &public.certificate)
        .as_ref()
        .try_into()
        .unwrap()]
    .into_iter()
    .collect()
}

struct NewPin {
    trust: TrustStore,
    fingerprint: String,
    newly_added: bool,
    committed: bool,
}
impl NewPin {
    fn add(trust: &TrustStore, certificate: &[u8]) -> Result<Self, String> {
        let fingerprint = crate::certs::sha256_hex(certificate);
        let newly_added = !trust
            .is_trusted_hex(&fingerprint)
            .map_err(|e| e.to_string())?;
        trust.add_der(certificate).map_err(|e| e.to_string())?;
        Ok(Self {
            trust: trust.clone(),
            fingerprint,
            newly_added,
            committed: false,
        })
    }
}
impl Drop for NewPin {
    fn drop(&mut self) {
        if self.newly_added && !self.committed {
            let _ = self.trust.revoke(&self.fingerprint);
        }
    }
}

async fn server_attempt(
    mut stream: TcpStream,
    address: SocketAddr,
    identity: &Identity,
    trust: &TrustStore,
    code: &str,
    state: &Arc<Mutex<OfferState>>,
) -> Result<(), String> {
    stream.set_nodelay(true).map_err(|_| "配對 socket 失敗")?;
    let request: String = read_json(&mut stream, IO_TIMEOUT).await?;
    if request != VERSION {
        return Err("配對版本不相容".into());
    }
    let nonce = random::<32>()?;
    let (a, b) = parties(&nonce);
    let (exchange, message) =
        Spake2::<Ed25519Group>::start_b(&Password::new(code.as_bytes()), &a, &b);
    let hello = Hello {
        version: VERSION.into(),
        nonce: nonce.to_vec(),
        pake: message,
    };
    send_json(&mut stream, &hello).await?;
    let client_message = read_frame(&mut stream, IO_TIMEOUT).await?;
    if client_message.len() != 33 {
        return Err("配對交換無效".into());
    }
    let shared = exchange
        .finish(&client_message)
        .map_err(|_| "配對交換無效")?;
    let hash = transcript(&hello, &client_message);
    let send_key = cipher(&shared, &hash, b"Windows-to-Mac/cert")?;
    let receive_key = cipher(&shared, &hash, b"Mac-to-Windows/cert")?;
    write_frame(
        &mut stream,
        &encrypt(
            &send_key,
            &hash,
            &PublicIdentity {
                certificate: identity.certificate_der.as_ref().to_vec(),
                name: "Windows".into(),
            },
        )?,
    )
    .await?;
    let public = decrypt(
        &receive_key,
        &hash,
        read_frame(&mut stream, IO_TIMEOUT).await?,
    )?;
    let config = tls_config::server_config(pin(&public), identity).map_err(|e| e.to_string())?;
    let mut tls = tokio::time::timeout(
        IO_TIMEOUT,
        tokio_rustls::TlsAcceptor::from(Arc::new(config)).accept(stream),
    )
    .await
    .map_err(|_| "裝置驗證逾時")?
    .map_err(|_| "主控端憑證與私鑰驗證失敗")?;
    let (sender, decision) = oneshot::channel();
    {
        let mut state = state.lock().unwrap();
        state.snapshot.phase = "pending".into();
        state.snapshot.request_id = token(&nonce);
        state.snapshot.peer_name = format!("{}（{}）", name(&public.name), address.ip());
        state.snapshot.message = "配對碼已驗證。請按允許或拒絕此裝置".into();
        state.decision = Some(sender);
    }
    send_json(&mut tls, &"waiting_approval").await?;
    let allowed = tokio::select! {
        result=decision => result.map_err(|_| "配對要求已取消")?,
        _=read_frame(&mut tls,Duration::from_secs(120)) => return Err("對方已取消或中斷配對，請重新產生配對碼".into()),
    };
    send_json(&mut tls, &Decision { allowed }).await?;
    if !allowed {
        return Err("已拒絕此裝置，配對碼已失效".into());
    }
    // Require a live, TLS-authenticated client's commit before persisting Windows trust.
    let ready: String = read_json(&mut tls, IO_TIMEOUT).await?;
    if ready != "commit" {
        return Err("配對提交無效".into());
    }
    if state.lock().unwrap().expires <= Instant::now() {
        return Err("配對碼已過期".into());
    }
    let mut added = NewPin::add(trust, &public.certificate)?;
    send_json(&mut tls, &"complete").await?;
    state.lock().unwrap().snapshot.peer_fingerprint = Some(added.fingerprint.clone());
    added.committed = true;
    Ok(())
}

#[derive(Clone, Serialize)]
pub struct ClientSnapshot {
    pub phase: String,
    pub message: String,
    pub peer_fingerprint: Option<String>,
}
pub struct PairingClient {
    state: Arc<Mutex<ClientSnapshot>>,
    stop: watch::Sender<bool>,
}
impl PairingClient {
    pub fn start(
        directory: PathBuf,
        address: SocketAddr,
        code: String,
        device_name: String,
    ) -> Result<Self, String> {
        validate_client(address, &code)?;
        let state = Arc::new(Mutex::new(ClientSnapshot {
            phase: "connecting".into(),
            message: "正在驗證配對碼…".into(),
            peer_fingerprint: None,
        }));
        let worker_state = state.clone();
        let (stop, mut cancelled) = watch::channel(false);
        std::thread::spawn(move || {
            let outcome = (|| {
                let identity = Identity::create_or_load(&directory, crate::store::default_store())
                    .map_err(|e| e.to_string())?;
                let trust = TrustStore::open(&directory).map_err(|e| e.to_string())?;
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                runtime.block_on(async { tokio::select! {
                    biased;
                    _ = cancelled.changed() => Err("配對已取消".into()),
                    result = tokio::time::timeout(Duration::from_secs(125), pair_client(&identity, &trust, address, &code, &device_name, || {let mut s=worker_state.lock().unwrap();s.phase="waiting_approval".into();s.message="請在接收端 按允許此裝置".into();})) => result.unwrap_or_else(|_|Err("配對已逾時，請重新產生配對碼".into())),
                }})
            })();
            let mut state = worker_state.lock().unwrap();
            match outcome {
                Ok(fingerprint) => {
                    state.phase = "complete".into();
                    state.message =
                        "配對完成，兩台電腦已互相信任。要控制對方時，先在對方開始共享再連線".into();
                    state.peer_fingerprint = Some(fingerprint);
                }
                Err(error) => {
                    state.phase = "error".into();
                    state.message = error;
                }
            }
        });
        Ok(Self { state, stop })
    }
    pub fn snapshot(&self) -> ClientSnapshot {
        self.state.lock().unwrap().clone()
    }
    pub fn cancel(&self) {
        let _ = self.stop.send(true);
    }
}
impl Drop for PairingClient {
    fn drop(&mut self) {
        self.cancel();
    }
}
fn validate_client(address: SocketAddr, code: &str) -> Result<(), String> {
    if !local_address(address) {
        return Err("請使用同區網裝置的 IPv4 位址".into());
    }
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err("請輸入 接收端顯示的六位配對碼".into());
    }
    Ok(())
}

pub async fn pair_client(
    identity: &Identity,
    trust: &TrustStore,
    address: SocketAddr,
    code: &str,
    device_name: &str,
    waiting: impl FnOnce(),
) -> Result<String, String> {
    validate_client(address, code)?;
    let mut stream = tokio::time::timeout(IO_TIMEOUT, TcpStream::connect(address))
        .await
        .map_err(|_| "無法連到接收端 配對入口")?
        .map_err(|_| "無法連到接收端，請確認已顯示配對碼與防火牆提示")?;
    stream.set_nodelay(true).map_err(|_| "配對 socket 失敗")?;
    send_json(&mut stream, &VERSION).await?;
    let hello: Hello = read_json(&mut stream, IO_TIMEOUT).await?;
    if hello.version != VERSION || hello.nonce.len() != 32 || hello.pake.len() != 33 {
        return Err("配對版本或交換資料無效".into());
    }
    let (a, b) = parties(&hello.nonce);
    let (exchange, message) =
        Spake2::<Ed25519Group>::start_a(&Password::new(code.as_bytes()), &a, &b);
    write_frame(&mut stream, &message).await?;
    let shared = exchange.finish(&hello.pake).map_err(|_| "配對交换無效")?;
    let hash = transcript(&hello, &message);
    let receive_key = cipher(&shared, &hash, b"Windows-to-Mac/cert")?;
    let send_key = cipher(&shared, &hash, b"Mac-to-Windows/cert")?;
    let public = decrypt(
        &receive_key,
        &hash,
        read_frame(&mut stream, IO_TIMEOUT).await?,
    )?;
    write_frame(
        &mut stream,
        &encrypt(
            &send_key,
            &hash,
            &PublicIdentity {
                certificate: identity.certificate_der.as_ref().to_vec(),
                name: name(device_name),
            },
        )?,
    )
    .await?;
    let config = tls_config::client_config(pin(&public), identity).map_err(|e| e.to_string())?;
    let server_name = rustls_pki_types::ServerName::try_from("sharescreen.local").unwrap();
    let mut tls = tokio::time::timeout(
        IO_TIMEOUT,
        tokio_rustls::TlsConnector::from(Arc::new(config)).connect(server_name, stream),
    )
    .await
    .map_err(|_| "裝置驗證逾時")?
    .map_err(|_| "接收端憑證與私鑰驗證失敗")?;
    let phase: String = read_json(&mut tls, IO_TIMEOUT).await?;
    if phase != "waiting_approval" {
        return Err("配對狀態無效".into());
    }
    waiting();
    let decision: Decision = read_json(&mut tls, Duration::from_secs(120)).await?;
    if !decision.allowed {
        return Err("對方已拒絕配對".into());
    }
    let mut added = NewPin::add(trust, &public.certificate)?;
    send_json(&mut tls, &"commit").await?;
    let complete: String = read_json(&mut tls, IO_TIMEOUT).await?;
    if complete != "complete" {
        return Err("配對未完成，請重試".into());
    }
    added.committed = true;
    Ok(added.fingerprint.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn certificate_exchange_rejects_tampering_direction_swap_and_replay() {
        let shared = [7; 32];
        let transcript = [8; 32];
        let outgoing = cipher(&shared, &transcript, b"Windows-to-Mac/cert").unwrap();
        let valid = encrypt(
            &outgoing,
            &transcript,
            &PublicIdentity {
                certificate: vec![1, 2, 3],
                name: "Windows".into(),
            },
        )
        .unwrap();
        assert!(decrypt(&outgoing, &transcript, valid.clone()).is_ok());
        let mut corrupt = valid.clone();
        *corrupt.last_mut().unwrap() ^= 1;
        assert!(decrypt(&outgoing, &transcript, corrupt).is_err());
        let wrong_direction = cipher(&shared, &transcript, b"Mac-to-Windows/cert").unwrap();
        assert!(decrypt(&wrong_direction, &transcript, valid.clone()).is_err());
        let other_transcript = [9; 32];
        let new_offer = cipher(&shared, &other_transcript, b"Windows-to-Mac/cert").unwrap();
        assert!(decrypt(&new_offer, &other_transcript, valid).is_err());
    }
}
