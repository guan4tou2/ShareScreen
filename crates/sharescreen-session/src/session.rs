//! session 共用核心：狀態、watchdog、frame 管線與 bounded 非阻塞佇列。
//!
//! 安全失效設計（M2 契約）：
//! - heartbeat 每 1s；3s 沒收到 peer frame → teardown + release all。
//! - handshake / TCP / 每幀讀寫都有 deadline。
//! - 佇列滿載 → 立即回 `queue-full`（try_send，非阻塞）。
//! - 協定違規（過長、序號重播、session / generation 不符）→ teardown。
//! - teardown 一律先 release all（server 端；release 失敗保留 pending，
//!   由重試 src 續推，不丟棄按下集合）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, watch};

use sharescreen_protocol::{
    codec as proto_codec, ControlMsg, Envelope, InputEvent, InputKind, MonitorInfo, Seq,
    PROTOCOL_CURRENT,
};

use crate::backend::{InputBackend, MouseButton};
use crate::error::Error;
use crate::input::InputGuard;

pub type Outbound = ControlMsg;

/// 環境議題（Windows runtime 實作真值；測試可注入 trigger）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentIssue {
    WorkstationLocked,
    DisplayChanged,
    Other(String),
}

/// 回 `Some(issue)` = 環境已變化，session 必須撤銷 + 釋放輸入。
pub type TrustCheck = Arc<dyn Fn(&[u8; 32]) -> bool + Send + Sync>;

pub type EnvironmentCheck = Arc<dyn Fn() -> Option<EnvironmentIssue> + Send + Sync>;

/// session 限制（測試可調整；預設值符合契約）。
pub type ControllerOpen = Arc<dyn Fn(std::sync::Weak<SessionInner>, u32, u32) + Send + Sync>;
#[derive(Clone)]
pub struct SessionLimits {
    pub receiver_grant: Option<Arc<crate::host::Grant>>,
    pub workspace: Option<Arc<Mutex<std::sync::Weak<SessionInner>>>>,
    pub open_desk: Option<crate::desk::Open>,
    pub open_controller: Option<ControllerOpen>,
    pub receive_target: Option<(u32, u32, Arc<dyn InputBackend>)>,
    pub clipboard_only: bool,
    /// TCP + TLS + 應用握手總時限。
    pub handshake_timeout: Duration,
    /// 心跳間隔。
    pub heartbeat_interval: Duration,
    /// 撤租：收不到 peer frame 的時限。
    pub heartbeat_timeout: Duration,
    /// 單幀 body 收齊時限。
    pub frame_body_timeout: Duration,
    /// 寫入單幀時限。
    pub write_timeout: Duration,
    /// bounded 送出佇列容量。
    pub queue_capacity: usize,
    /// （測試）停用本端心跳送出，用於驗證 watchdog。
    pub disable_heartbeat: bool,
    /// Platform clipboard of an agent. None: this end has no clipboard of its own
    /// (the controller uses the C ABI slots) or does not share.
    pub clipboard: Option<Arc<dyn crate::clipboard::ClipboardBackend>>,
    /// 環境檢查（Windows runtime：lock／螢幕變更偵測）。
    pub environment_check: Option<EnvironmentCheck>,
    /// Read-only OS inventory, evaluated at most once every 5 seconds.
    pub status_observer: Option<Arc<dyn Fn(String) + Send + Sync>>,
    pub network_inventory:
        Option<Arc<dyn Fn() -> sharescreen_protocol::NetworkInventory + Send + Sync>>,
    /// Controller: the agent installer this app carries, offered to older agents.
    pub update_source: Option<Arc<crate::peer_update::UpdateSource>>,
    /// Agent: the directory a received installer is saved in. None: updates are not accepted.
    pub update_sink: Option<Arc<crate::peer_update::UpdateSink>>,
    /// Agent: its own mouse and keyboard may drive the controller's pointer (shared.rs).
    pub shared_input: bool,
}

impl std::fmt::Debug for SessionLimits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionLimits")
            .field("handshake_timeout", &self.handshake_timeout)
            .field("heartbeat_interval", &self.heartbeat_interval)
            .field("heartbeat_timeout", &self.heartbeat_timeout)
            .field("frame_body_timeout", &self.frame_body_timeout)
            .field("write_timeout", &self.write_timeout)
            .field("queue_capacity", &self.queue_capacity)
            .field("disable_heartbeat", &self.disable_heartbeat)
            .finish()
    }
}

impl Default for SessionLimits {
    fn default() -> Self {
        SessionLimits {
            receiver_grant: None,
            workspace: None,
            open_desk: None,
            open_controller: None,
            receive_target: None,
            clipboard_only: false,
            handshake_timeout: Duration::from_secs(5),
            heartbeat_interval: Duration::from_secs(1),
            heartbeat_timeout: Duration::from_secs(3),
            frame_body_timeout: Duration::from_secs(2),
            write_timeout: Duration::from_secs(2),
            queue_capacity: 256,
            disable_heartbeat: false,
            clipboard: None,
            environment_check: None,
            network_inventory: None,
            status_observer: None,
            update_source: None,
            update_sink: None,
            shared_input: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Phase {
    Connecting,
    Connected { peer_fingerprint: String },
    Disconnected { reason: Option<String> },
    Error { message: String },
}

impl Phase {
    pub fn state_str(&self) -> &'static str {
        match self {
            Phase::Connecting => "connecting",
            Phase::Connected { .. } => "connected",
            Phase::Disconnected { .. } => "disconnected",
            Phase::Error { .. } => "error",
        }
    }
}

/// 共用 session 內部狀態（client 與 server 同構）。
pub struct SessionInner {
    pub diagnostics: crate::diagnostics::Diagnostics,
    pub video: crate::video::VideoHub,
    pub clipboard: crate::clipboard::Clipboard,
    pub workspace_layout: Mutex<Option<(u64, String)>>,
    pub workspace_edit: Mutex<Option<serde_json::Value>>,
    pub workspace_access: AtomicBool,
    pub workspace_request: std::sync::atomic::AtomicU8,
    /// Accepted remote input, for the receiver to show that someone controls it now.
    pub input_activity: InputActivity,
    pub desk: crate::desk::Desk,
    pub reverse_queue: OnceLock<Arc<crate::reverse::Queue>>,
    pub peer_jpeg: AtomicBool,
    pub peer_video: AtomicBool,
    pub roles: OnceLock<sharescreen_protocol::roles::Offer>,
    pub fingerprint_hex: String,
    /// session nonce。client 產生；server 以首幀 session_id 鎖定。
    pub nonce: RwLock<u64>,
    pub limits: SessionLimits,
    pub state: Mutex<Phase>,
    pub monitors: RwLock<Vec<MonitorInfo>>,
    pub peer_fingerprint: RwLock<Option<String>>,
    pub peer_app_version: RwLock<Option<String>>,
    /// What the peer's video receiver decodes; None until its Capabilities arrive.
    pub peer_video_caps: RwLock<Option<sharescreen_protocol::VideoCapabilities>>,
    pub update: crate::peer_update::Update,
    pub shared: crate::shared::Shared,
    /// Agent: the controller handles AgentLocked, so a lock pauses the session instead of ending it.
    pub peer_lock_aware: AtomicBool,
    /// Agent: this computer is locked. Controller: the agent said it is locked.
    pub agent_locked: AtomicBool,
    /// Peer OS from Hello ("macos" / "windows"); None for older peers.
    pub peer_platform: RwLock<Option<&'static str>>,
    pub guard: Mutex<InputGuard>,
    pub(crate) input_lock: Mutex<()>,
    pub seq: AtomicU64,
    pub inbound_seq: Mutex<Seq>,
    pub session_locked: AtomicBool,
    pub hello_seen: AtomicBool,
    pub tx: mpsc::Sender<Outbound>,
    /// 佇列接收端（start 管線時取走；保留位置防重複消耗）。
    pub outbound_rx: Mutex<Option<mpsc::Receiver<Outbound>>>,
    pub shutdown_tx: watch::Sender<bool>,
    pub shutdown_rx: watch::Receiver<bool>,
    pub tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    pub done: AtomicBool,
    pub last_inbound: Mutex<Instant>,
    /// FFI controller's main loop lease; None for Rust-only clients/server.
    pub local_poll: Mutex<Option<Instant>>,
    /// Only a receiver has a local injection backend.
    pub backend: Option<Arc<dyn InputBackend>>,
    /// server 每 inbound frame 之動態 trust 檢查（None = 跳過）。
    pub trust_check: Option<TrustCheck>,
}

impl SessionInner {
    pub(crate) fn new(
        fingerprint_hex: String,
        nonce: u64,
        limits: SessionLimits,
        backend: Option<Arc<dyn InputBackend>>,
        trust_check: Option<TrustCheck>,
    ) -> Arc<SessionInner> {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (tx, rx) = mpsc::channel(limits.queue_capacity.max(1));
        let monitors = backend
            .as_ref()
            .map(|_| Vec::<MonitorInfo>::new())
            .unwrap_or_default();
        Arc::new(SessionInner {
            diagnostics: Default::default(),
            video: crate::video::VideoHub::new(None),
            clipboard: {
                let clipboard = crate::clipboard::Clipboard::default();
                // An agent with a clipboard backend shares as soon as the controller asks.
                clipboard
                    .enabled
                    .store(limits.clipboard.is_some(), Ordering::SeqCst);
                clipboard
            },
            roles: OnceLock::new(),
            workspace_layout: Default::default(),
            workspace_edit: Default::default(),
            workspace_access: AtomicBool::new(false),
            workspace_request: Default::default(),
            input_activity: Default::default(),
            desk: Default::default(),
            reverse_queue: OnceLock::new(),
            peer_jpeg: Default::default(),
            peer_video: AtomicBool::new(false),
            fingerprint_hex,
            nonce: RwLock::new(nonce),
            limits,
            state: Mutex::new(Phase::Connecting),
            monitors: RwLock::new(monitors),
            peer_fingerprint: RwLock::new(None),
            peer_app_version: RwLock::new(None),
            peer_video_caps: RwLock::new(None),
            update: Default::default(),
            shared: Default::default(),
            peer_lock_aware: AtomicBool::new(false),
            agent_locked: AtomicBool::new(false),
            peer_platform: RwLock::new(None),
            guard: Mutex::new(InputGuard::new(Vec::new())),
            input_lock: Mutex::new(()),
            seq: AtomicU64::new(0),
            inbound_seq: Mutex::new(Seq::new()),
            session_locked: AtomicBool::new(false),
            hello_seen: AtomicBool::new(false),
            tx,
            outbound_rx: Mutex::new(Some(rx)),
            shutdown_tx,
            shutdown_rx,
            tasks: Mutex::new(Vec::new()),
            done: AtomicBool::new(false),
            last_inbound: Mutex::new(Instant::now()),
            local_poll: Mutex::new(None),
            backend,
            trust_check,
        })
    }

    pub fn nonce_get(&self) -> u64 {
        *self.nonce.read().unwrap()
    }

    /// bounded 非阻塞送出；滿載 → `queue-full`，斷線/停止 → `session-closed`。
    pub fn try_enqueue(&self, frame: Outbound) -> Result<(), Error> {
        if self.is_breaking_down()
            || matches!(
                *self.state.lock().unwrap(),
                Phase::Disconnected { .. } | Phase::Error { .. }
            )
        {
            return Err(Error::State("session-closed".into()));
        }
        match self.tx.try_send(frame) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.teardown(Phase::Error {
                    message: "queue-full".into(),
                });
                Err(Error::State("queue-full".into()))
            }
            Err(mpsc::error::TrySendError::Closed(_)) => Err(Error::State("session-closed".into())),
        }
    }

    /// For messages that may be lost without harm (cursor overlay updates): a full
    /// queue drops the message instead of tearing the session down.
    pub fn enqueue_droppable(&self, frame: Outbound) -> bool {
        if self.is_breaking_down()
            || matches!(
                *self.state.lock().unwrap(),
                Phase::Disconnected { .. } | Phase::Error { .. }
            )
        {
            return false;
        }
        self.tx.try_send(frame).is_ok()
    }

    pub fn next_seq(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn mark_inbound(&self) {
        *self.last_inbound.lock().unwrap() = Instant::now();
    }

    pub fn is_breaking_down(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    pub fn phase(&self) -> Phase {
        self.state.lock().unwrap().clone()
    }

    pub fn monitors(&self) -> Vec<MonitorInfo> {
        self.monitors.read().unwrap().clone()
    }

    /// 依契約之 status JSON（error 欄位僅於 error state 有值）。
    pub fn status_json(&self) -> String {
        let phase = self.phase();
        let error = match &phase {
            Phase::Error { message } => Some(message.clone()),
            _ => None,
        };
        serde_json::json!({
            "workspace_edit":self.workspace_edit.lock().unwrap().take(),"workspace_request":self.workspace_request.swap(0,Ordering::SeqCst),
            "state": phase.state_str(),
            "roles":self.roles.get(),
            "error": error,
            "peer_fingerprint": self.peer_fingerprint.read().unwrap().clone(),
            "peer_app_version": self.peer_app_version.read().unwrap().clone(),
            "peer_video_caps": self.peer_video_caps.read().unwrap().clone(),
            "update": self.update.status_json(),
            "peer_locked": self.agent_locked.load(Ordering::SeqCst),
            "peer_platform": *self.peer_platform.read().unwrap(),
            "monitors": self.monitors.read().unwrap().clone(),
            "network": self.diagnostics.snapshot(),
            "video": self.video.status(), "video_supported":self.peer_video.load(Ordering::SeqCst),
            "images_enabled":self.clipboard.images_enabled.load(Ordering::SeqCst),
            "clipboard_active": self.clipboard.active(self.limits.clipboard.is_some()),
            "clipboard_supported": self.clipboard.peer_supported.load(Ordering::SeqCst),
            "input_active": self.input_activity.active(),
        })
        .to_string()
    }

    /// 填 monitors + 重建 guard（client 收到 Capabilities；server accept 時）。
    pub fn set_monitors(&self, monitors: Vec<MonitorInfo>) {
        *self.monitors.write().unwrap() = monitors.clone();
        *self.guard.lock().unwrap() = InputGuard::new(monitors);
    }

    /// teardown（冪等）：terminal phase、shutdown 信號、abort tasks、
    /// server 端先 release all（失敗 → 保留 pending + 重試 src）。
    pub fn teardown(&self, terminal: Phase) {
        if !self.done.swap(true, Ordering::SeqCst) {
            *self.state.lock().unwrap() = terminal;
            let _ = self.shutdown_tx.send(true);
            if let Ok(mut tasks) = self.tasks.try_lock() {
                for handle in tasks.drain(..) {
                    handle.abort();
                }
            }
            {
                let _input = self.input_lock.lock().unwrap();
                if let Some(backend) = self.backend.as_ref() {
                    let _ = backend.release_all();
                }
            }
            if let Some(backend) = &self.limits.clipboard {
                self.clipboard.peer_enabled.store(false, Ordering::SeqCst);
                backend.reset(false);
            }
            self.clipboard.clear();
            let _ = self.video.stop(None);
        }
    }

    /// 產生 Envelope（填 seq / session_id / generation；nonce = session）。
    pub fn envelope_for(&self, payload: ControlMsg) -> Result<Vec<u8>, Error> {
        proto_codec::encode(&Envelope {
            protocol: PROTOCOL_CURRENT,
            session_id: self.nonce_get(),
            generation: self.nonce_get(),
            seq: self.next_seq(),
            payload,
        })
        .map_err(|e| Error::Protocol(format!("encode: {e}")))
    }

    /// server pipeline 之 Error frame（佇列滿即放棄，不阻塞）。
    pub fn push_error_frame(&self, code: &str, message: &str) {
        let _ = self.try_enqueue(ControlMsg::Error {
            code: code.to_string(),
            message: message.to_string(),
        });
    }
}

/// teardown 時之 panic 防護 spawn：任務 panic → teardown(Error)。
pub fn spawn_checked<F>(inner: Arc<SessionInner>, fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let task = {
        let guard = inner.clone();
        async move {
            let outcome =
                futures_util::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(fut)).await;
            if outcome.is_err() {
                guard.teardown(Phase::Error {
                    message: "internal-panic".into(),
                });
            }
        }
    };
    let handle = runtime::shared().spawn(task);
    if let Ok(mut tasks) = inner.tasks.lock() {
        if inner.is_breaking_down() {
            handle.abort();
            return;
        }
        tasks.push(handle);
    } else {
        handle.abort();
    }
}

/// 解析 inbound 完整 frame body；安全違規直接 teardown。
/// 回 Err(()) 表示 session 已 teardown，reader 應停止。
pub(crate) fn dispatch_body(
    inner: &Arc<SessionInner>,
    body: &[u8],
    role_client: bool,
) -> Result<(), ()> {
    let dispatch_started = Instant::now();
    let env = match proto_codec::decode(body) {
        Ok(env) => env,
        Err(e) => {
            inner.teardown(Phase::Error {
                message: format!("protocol: {e}"),
            });
            return Err(());
        }
    };
    // 單調序號：重播／亂序 → teardown。
    if let Err(e) = inner.inbound_seq.lock().unwrap().accept(env.seq) {
        inner.teardown(Phase::Error {
            message: format!("protocol: {e}"),
        });
        return Err(());
    }
    // session nonce 鎖定（server：採首幀 session_id）。
    if inner
        .session_locked
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
        && !role_client
    {
        *inner.nonce.write().unwrap() = env.session_id;
    }
    if env.session_id != inner.nonce_get() || env.generation != inner.nonce_get() {
        inner.teardown(Phase::Error {
            message: "session-mismatch".into(),
        });
        return Err(());
    }
    inner.mark_inbound();
    // server revoke 契約：每 inbound frame 動態檢查 trust。
    if !role_client {
        if let Some(check) = &inner.trust_check {
            if let Some(fp) = inner.peer_fingerprint.read().unwrap().clone() {
                if let Some(fp_bytes) = crate::trust::hex_to_32(&fp) {
                    if !check(&fp_bytes) {
                        inner.teardown(Phase::Disconnected {
                            reason: Some("peer-revoked".into()),
                        });
                        return Err(());
                    }
                }
            }
        }
    }
    let pointer_move = inner.roles.get().is_some_and(|r| r.receive_input)
        && matches!(
            &env.payload,
            ControlMsg::Input(InputEvent {
                kind: InputKind::MouseMove { .. },
                ..
            })
        );
    match apply_payload(inner, env.payload, role_client) {
        Ok(()) => {
            if pointer_move {
                inner.diagnostics.record_input(dispatch_started.elapsed());
            }
            Ok(())
        }
        Err(token) => {
            inner.teardown(Phase::Error { message: token });
            Err(())
        }
    }
}

/// payload 分派。Err(token) = teardown 之英文錯誤 token。
fn apply_payload(
    inner: &Arc<SessionInner>,
    payload: ControlMsg,
    role_client: bool,
) -> Result<(), String> {
    match payload {
        ControlMsg::WorkspaceLayout { revision, layout } => {
            if role_client || layout.len() > 6000 {
                return Err("layout-invalid".into());
            }
            if inner.workspace_access.load(Ordering::SeqCst) {
                *inner.workspace_layout.lock().unwrap() = Some((revision, layout))
            }
            Ok(())
        }
        ControlMsg::WorkspaceEdit {
            revision,
            positions,
        } => {
            if !role_client
                || !(2..=8).contains(&positions.len())
                || positions
                    .iter()
                    .flatten()
                    .any(|v| v.unsigned_abs() > 1_000_000)
            {
                return Err("layout-invalid".into());
            }
            if inner.workspace_access.load(Ordering::SeqCst) {
                *inner.workspace_edit.lock().unwrap() =
                    Some(serde_json::json!({"revision":revision,"positions":positions}))
            }
            Ok(())
        }
        ControlMsg::WorkspaceAccess { enabled }
            if !role_client
                && inner
                    .roles
                    .get()
                    .is_some_and(|r| r.receive_input && r.receive_video) =>
        {
            *inner.workspace_layout.lock().unwrap() = None;
            inner.workspace_access.store(enabled, Ordering::SeqCst);
            Ok(())
        }
        ControlMsg::WorkspaceRequest {
            action: action @ 1..=3,
        } if role_client => {
            if (action == 3 || inner.workspace_access.load(Ordering::SeqCst))
                && inner
                    .roles
                    .get()
                    .is_some_and(|r| r.send_input && r.send_video)
            {
                inner.workspace_request.store(action, Ordering::SeqCst);
            }
            Ok(())
        }
        ControlMsg::WorkspaceAccess { .. } | ControlMsg::WorkspaceRequest { .. } => {
            Err("workspace-direction".into())
        }
        ControlMsg::DeskGrant { epoch, edges } if !role_client => {
            crate::desk::open(inner, epoch, edges)
        }
        ControlMsg::DeskEvent { epoch, data } if role_client => inner.desk.receive(epoch, data),
        ControlMsg::DeskPause { epoch, landing } if !role_client => {
            crate::desk::pause(inner, epoch, landing)
        }
        ControlMsg::DeskGrant { .. }
        | ControlMsg::DeskEvent { .. }
        | ControlMsg::DeskPause { .. } => Err("desk-direction".into()),
        ControlMsg::Hello { public_id, .. } => {
            if role_client {
                let pinned = inner.peer_fingerprint.read().unwrap().clone();
                if let Some(pinned) = pinned {
                    if pinned != public_id {
                        return Err("hello-fingerprint-mismatch".into());
                    }
                }
                Ok(())
            } else if inner.hello_seen.swap(true, Ordering::SeqCst) {
                Err("unexpected-hello".into())
            } else {
                Ok(())
            }
        }
        ControlMsg::Capabilities(caps) => {
            if !role_client || inner.roles.get().is_some_and(|r| r.receive_input) {
                return Err("unexpected-capabilities".into());
            }
            inner
                .clipboard
                .peer_supported
                .store(caps.clipboard_text, Ordering::SeqCst);
            inner.set_monitors(caps.monitors);
            let mut st = inner.state.lock().unwrap();
            if matches!(*st, Phase::Connecting) {
                let fp = inner
                    .peer_fingerprint
                    .read()
                    .unwrap()
                    .clone()
                    .unwrap_or_default();
                *st = Phase::Connected {
                    peer_fingerprint: fp,
                };
            }
            Ok(())
        }
        ControlMsg::LinkPing { token } => {
            if role_client || !inner.diagnostics.enabled.load(Ordering::SeqCst) {
                return Err("unexpected-link-ping".into());
            }
            let network = if inner.diagnostics.report_due() {
                inner
                    .limits
                    .network_inventory
                    .as_ref()
                    .map(|read| read())
                    .filter(|n| n.valid())
            } else {
                None
            };
            inner
                .try_enqueue(ControlMsg::LinkPong {
                    token,
                    network,
                    video_stats: inner.video.receiver_stats(),
                    input_stats: inner.diagnostics.input_stats(),
                    video_arrivals: inner.diagnostics.take_arrivals(),
                })
                .map_err(|e| e.to_string())
        }
        ControlMsg::LinkPong {
            token,
            network,
            video_stats,
            input_stats,
            video_arrivals,
        } => {
            if !role_client || !inner.diagnostics.enabled.load(Ordering::SeqCst) {
                return Err("unexpected-link-pong".into());
            }
            if network.as_ref().is_some_and(|n| !n.valid()) {
                return Err("invalid-network-inventory".into());
            }
            inner
                .diagnostics
                .pong_full(token, network, video_stats, input_stats, video_arrivals)
        }
        ControlMsg::Heartbeat { .. } => Ok(()),
        ControlMsg::Input(event) => {
            if !inner.roles.get().is_some_and(|r| r.receive_input) {
                return Err("input-role-disabled".into());
            }
            // Input sent before the controller heard of the lock does nothing.
            if !role_client && inner.agent_locked.load(Ordering::SeqCst) {
                return Ok(());
            }
            handle_inbound_input(inner, event)
        }
        ControlMsg::ReleaseAll {
            generation,
            returning_to_mac,
        } => {
            if !inner.roles.get().is_some_and(|r| r.receive_input) {
                return Err("release-role-disabled".into());
            }
            if generation != inner.nonce_get() {
                return Err("release-generation-mismatch".into());
            }
            let _input = inner.input_lock.lock().unwrap();
            if inner.is_breaking_down() {
                return Err("session-closed".into());
            }
            inner
                .guard
                .lock()
                .unwrap()
                .validate_release()
                .map_err(|e| e.to_string())?;
            inner.input_activity.release();
            if let Some(backend) = inner.backend.as_ref() {
                if let Err(token) = backend.release_all() {
                    return Err(format!("release: {token}"));
                }
                // Only park beneath this session's existing Mac receiver, after
                // all held inputs have been released. Never click a covered desktop.
                if returning_to_mac && !inner.desk.armed() && inner.video.status().phase == "active"
                {
                    if let Some(id) = inner.video.blocked_monitor() {
                        if let Some(monitor) = inner.monitors().into_iter().find(|m| m.id == id) {
                            backend
                                .park_cursor(&monitor)
                                .map_err(|e| format!("cursor-park: {e}"))?;
                        }
                    }
                }
            }
            Ok(())
        }
        ControlMsg::ClipboardState { enabled } => {
            if role_client {
                return Err("unexpected-clipboard-state".into());
            }
            if enabled && !inner.roles.get().is_some_and(|r| r.text) {
                return Err("clipboard-role-disabled".into());
            }
            if enabled != inner.clipboard.peer_enabled.load(Ordering::SeqCst) {
                inner.clipboard.peer_enabled.store(false, Ordering::SeqCst);
                inner.clipboard.clear();
                if let Some(backend) = &inner.limits.clipboard {
                    backend.reset(enabled);
                }
                inner
                    .clipboard
                    .peer_enabled
                    .store(enabled, Ordering::SeqCst);
            }
            Ok(())
        }
        ControlMsg::AttachmentMode { images } => {
            if role_client {
                if inner.clipboard.active(false) {
                    inner
                        .clipboard
                        .images_enabled
                        .store(images, Ordering::SeqCst);
                }
                return Ok(());
            }
            if !inner.clipboard.active(true) || !crate::clipboard::modern(inner) {
                return Err("unexpected attachment mode".into());
            }
            if let Some(backend) = &inner.limits.clipboard {
                backend.allow_images(images);
                inner
                    .try_enqueue(ControlMsg::AttachmentMode {
                        images: backend.images_enabled(),
                    })
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        // In-app update (peer_update.rs): offers and pieces go to an agent, requests to a
        // controller. Either end refuses one in the wrong direction.
        ControlMsg::UpdateOffer {
            version,
            build,
            size,
            sha256,
        } => {
            if role_client {
                return Err("unexpected-update-offer".into());
            }
            inner.update.on_offer(inner, version, build, size, sha256)
        }
        ControlMsg::AgentLocked { locked } => {
            if !role_client {
                return Err("unexpected-agent-locked".into());
            }
            inner.agent_locked.store(locked, Ordering::SeqCst);
            Ok(())
        }
        ControlMsg::SharedPointer { active, on_peer } => {
            if role_client {
                return Err("unexpected-shared-pointer".into());
            }
            if inner.limits.shared_input {
                inner.shared.on_pointer(active, on_peer);
            }
            Ok(())
        }
        ControlMsg::SharedInput(input) => {
            if !role_client {
                return Err("unexpected-shared-input".into());
            }
            inner.shared.on_input(input)
        }
        ControlMsg::UpdateRequest { build } => {
            if !role_client {
                return Err("unexpected-update-request".into());
            }
            inner.update.on_request(inner, &build)
        }
        ControlMsg::UpdateChunk { index, count, data } => {
            if role_client {
                return Err("unexpected-update-chunk".into());
            }
            inner.update.on_chunk(inner, index, count, data)
        }
        ControlMsg::AttachmentChunk {
            transfer,
            index,
            count,
            data,
        } => {
            if !inner.clipboard.active(!role_client) || !crate::clipboard::modern(inner) {
                return Ok(());
            }
            if let Some(wire) = inner
                .clipboard
                .attachments
                .accept(transfer, index, count, data)?
            {
                if let Some(backend) = &inner.limits.clipboard {
                    backend.set_attachment(wire)
                } else {
                    inner.clipboard.attachments.deliver(wire)
                }
            }
            Ok(())
        }
        ControlMsg::ClipboardChunk {
            transfer,
            index,
            count,
            data,
        } => {
            // The agent is the end with an input backend.
            let agent = !role_client;
            if let Some(text) = inner
                .clipboard
                .accept(agent, transfer, index, count, &data)?
            {
                match &inner.limits.clipboard {
                    Some(backend) => backend.set_remote(&text),
                    None => inner.clipboard.deliver(text),
                }
            }
            Ok(())
        }
        msg @ (ControlMsg::StreamPrepare { .. }
        | ControlMsg::StreamReady { .. }
        | ControlMsg::StreamCursor { .. }
        | ControlMsg::StreamCursorImage { .. }
        | ControlMsg::StreamPresented { .. }
        | ControlMsg::StreamCommit { .. }
        | ControlMsg::StreamCommitted { .. }
        | ControlMsg::StreamStop { .. }
        | ControlMsg::StreamStopped { .. }
        | ControlMsg::StreamFailed { .. }) => {
            if matches!(
                msg,
                ControlMsg::StreamPrepare { .. } | ControlMsg::StreamStop { .. }
            ) && !role_client
            {
                let _input = inner.input_lock.lock().unwrap();
                inner
                    .backend
                    .as_ref()
                    .ok_or("input backend missing")?
                    .release_all()?;
                inner
                    .guard
                    .lock()
                    .unwrap()
                    .validate_release()
                    .map_err(|e| e.to_string())?;
            }
            if matches!(msg, ControlMsg::StreamPrepare { .. })
                && !inner.roles.get().is_some_and(|r| r.receive_video)
            {
                return Err("video-role-disabled".into());
            }
            crate::video::control(inner, msg, role_client)
        }
        ControlMsg::Error { code, .. } => Err(format!("peer-error:{code}")),
        _ => Err("unexpected-message".into()),
    }
}

/// server 端輸入：generation 防重播、monitor 本地像素 bounds、guard、注入。
fn handle_inbound_input(inner: &Arc<SessionInner>, event: InputEvent) -> Result<(), String> {
    if event.generation != inner.nonce_get() {
        return Err("input-generation-mismatch".into());
    }
    let Some(backend) = inner.backend.as_ref() else {
        return Err("client-never-receives-input".into());
    };
    let _input = inner.input_lock.lock().unwrap();
    if inner.is_breaking_down() {
        return Err("session-closed".into());
    }
    let selected = event
        .monitor
        .clone()
        .or_else(|| inner.guard.lock().unwrap().selected().map(|m| m.id.clone()));
    if selected.is_some() && selected == inner.video.blocked_monitor() {
        return Err("input to covered Windows monitor rejected".into());
    }
    let outcome = match &event.kind {
        InputKind::MouseMove { x, y } => {
            let mut guard = inner.guard.lock().unwrap();
            if let Some(id) = event.monitor.as_deref() {
                match guard.validate_move(id, *x, *y) {
                    Ok(monitor) => backend.move_to(&monitor, *x, *y),
                    Err(e) => Err(format!("guard: {e}")),
                }
            } else {
                Err("move-requires-monitor".into())
            }
        }
        InputKind::MouseButton { button, down } => {
            let mut guard = inner.guard.lock().unwrap();
            match guard.validate_secondary(event.monitor.as_deref()) {
                Ok(_monitor) => {
                    let b = match button {
                        sharescreen_protocol::MouseButton::Left => MouseButton::Left,
                        sharescreen_protocol::MouseButton::Right => MouseButton::Right,
                    };
                    backend.button(b, *down)
                }
                Err(e) => Err(format!("guard: {e}")),
            }
        }
        InputKind::Key { code, down } => {
            if !valid_vk(*code) {
                Err("invalid-virtual-key".into())
            } else {
                let mut guard = inner.guard.lock().unwrap();
                match guard.validate_secondary(event.monitor.as_deref()) {
                    Ok(_monitor) => backend.key(*code, *down),
                    Err(e) => Err(format!("guard: {e}")),
                }
            }
        }
        InputKind::Scroll { dx, dy } => {
            let mut guard = inner.guard.lock().unwrap();
            match guard.validate_secondary(event.monitor.as_deref()) {
                Ok(_monitor) => {
                    if *dx != 0 && *dy != 0 {
                        Err("combined-scroll-unsupported".into())
                    } else if *dx != 0 {
                        backend.scroll(true, *dx)
                    } else {
                        backend.scroll(false, *dy)
                    }
                }
                Err(e) => Err(format!("guard: {e}")),
            }
        }
        InputKind::MouseAbsoluteMove { .. } => Err("absolute-move-unsupported".into()),
    };
    if outcome.is_ok() {
        inner.input_activity.touch();
    }
    outcome.map_err(|token| format!("input-rejected: {token}"))
}

/// When the receiver last applied remote input. The controller sends no input while its
/// pointer stays on its own screens, and sends ReleaseAll when the pointer comes back, so
/// recent input means the remote side is in control of this computer right now.
#[derive(Debug, Default)]
pub struct InputActivity {
    /// Milliseconds since `epoch()` of the last applied input; 0 when control was released.
    last_ms: std::sync::atomic::AtomicU64,
}

impl InputActivity {
    /// Input older than this no longer counts as active control.
    pub const WINDOW_MS: u64 = 3000;

    fn epoch() -> std::time::Instant {
        static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
        *EPOCH.get_or_init(std::time::Instant::now)
    }

    fn now_ms() -> u64 {
        // Never 0, which means "released".
        Self::epoch().elapsed().as_millis() as u64 + 1
    }

    pub fn touch(&self) {
        self.last_ms.store(Self::now_ms(), Ordering::SeqCst);
    }

    pub fn release(&self) {
        self.last_ms.store(0, Ordering::SeqCst);
    }

    pub fn active_at(&self, now_ms: u64) -> bool {
        let last = self.last_ms.load(Ordering::SeqCst);
        last != 0 && now_ms.saturating_sub(last) < Self::WINDOW_MS
    }

    pub fn active(&self) -> bool {
        self.active_at(Self::now_ms())
    }
}

fn valid_vk(vk: u32) -> bool {
    (1..=254).contains(&vk)
}

/// client 端送出路徑：parse → guard 驗證 → envelope → 非阻塞 try_send。
pub fn encode_client_send(
    inner: &Arc<SessionInner>,
    payload: &crate::input::InputPayload,
) -> Result<(), Error> {
    let nonce = inner.nonce_get();
    if !inner.roles.get().is_some_and(|r| r.send_input) {
        return Err(Error::State("input-role-disabled".into()));
    }
    let control = {
        let mut guard = inner.guard.lock().unwrap();
        match crate::input::to_wire(payload, &mut guard, nonce)? {
            crate::input::WireMessage::Input(event) => ControlMsg::Input(event),
            crate::input::WireMessage::ReleaseAll(gen, returning_to_mac) => {
                ControlMsg::ReleaseAll {
                    generation: gen,
                    returning_to_mac,
                }
            }
        }
    };
    if !matches!(inner.phase(), Phase::Connected { .. }) {
        return Err(Error::State("not-connected".into()));
    }
    inner.try_enqueue(control)
}

// ─── FFI 共用 runtime ─────────────────────────────────────────────

/// process 級 tokio runtime（FFI/staticlib 用）。
pub mod runtime {
    use super::*;

    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

    pub fn shared() -> &'static tokio::runtime::Runtime {
        RUNTIME.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("build tokio runtime")
        })
    }

    pub fn spawn<F>(fut: F) -> tokio::task::JoinHandle<()>
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        shared().spawn(fut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_activity_expires_and_release_clears_it() {
        let activity = InputActivity::default();
        assert!(!activity.active());
        activity.touch();
        let last = activity.last_ms.load(Ordering::SeqCst);
        assert!(activity.active_at(last + 100));
        assert!(!activity.active_at(last + InputActivity::WINDOW_MS));
        activity.release();
        assert!(!activity.active_at(last + 100));
    }
    #[test]
    fn full_queue_tears_down_and_release_resets_selection() {
        let inner = SessionInner::new(
            "test".into(),
            1,
            SessionLimits {
                queue_capacity: 1,
                ..Default::default()
            },
            None,
            None,
        );
        *inner.state.lock().unwrap() = Phase::Connected {
            peer_fingerprint: "peer".into(),
        };
        inner
            .try_enqueue(ControlMsg::Heartbeat { t_ms: 1 })
            .unwrap();
        assert!(inner
            .try_enqueue(ControlMsg::Heartbeat { t_ms: 2 })
            .is_err());
        assert!(inner.is_breaking_down());
        assert!(inner
            .try_enqueue(ControlMsg::Heartbeat { t_ms: 3 })
            .is_err());
        let mut guard = InputGuard::new(vec![MonitorInfo {
            stable_id: None,
            connector: None,
            is_internal: Some(false),
            id: "m".into(),
            name: "test".into(),
            x: 0,
            y: 0,
            width: 10,
            height: 10,
            scale: 100,
        }]);
        guard.validate_move("m", 1, 1).unwrap();
        guard.validate_release().unwrap();
        assert!(guard.validate_secondary(None).is_err());
    }
}
