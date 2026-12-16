//! Real mutual-TLS session, recorded clipboards. Never touches the system clipboard.
mod common;
use common::*;
use sharescreen_session::{
    clipboard::{set_enabled, ClipboardBackend},
    server::AgentServer,
    trust::TrustStore,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default)]
struct AgentClipboard {
    files: Mutex<Option<String>>,
    out: Mutex<Option<String>>,
    copied: Mutex<Option<String>>,
    received: Mutex<Vec<String>>,
}
impl ClipboardBackend for AgentClipboard {
    fn take_attachment(&self) -> Option<String> {
        self.out.lock().unwrap().take()
    }
    fn set_attachment(&self, wire: String) {
        *self.files.lock().unwrap() = Some(wire);
    }
    fn reset(&self, _: bool) {
        self.copied.lock().unwrap().take();
    }
    fn take_local(&self) -> Option<String> {
        self.copied.lock().unwrap().take()
    }
    fn set_remote(&self, text: &str) {
        self.received.lock().unwrap().push(text.to_owned());
    }
}

async fn eventually(mut done: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}

async fn connect(
    name: &str,
    text_client: bool,
    text_server: bool,
    clipboard: Option<Arc<AgentClipboard>>,
) -> (
    Arc<sharescreen_session::session::SessionInner>,
    tokio::sync::watch::Sender<bool>,
    tokio::task::JoinHandle<()>,
) {
    let mac = setup_identity(&format!("{name}-mac"));
    let win = setup_identity(&format!("{name}-win"));
    trust_peer(&win, &mac);
    let mut agent_limits = default_limits();
    agent_limits.clipboard_only = text_server;
    agent_limits.clipboard = clipboard.map(|c| c as Arc<dyn ClipboardBackend>);
    let server = AgentServer {
        identity: win.identity.clone(),
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: default_monitors(),
        limits: agent_limits,
        video: None,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        let _ = server.run_at(listener, rx).await;
    });
    let mut limits = default_limits();
    limits.clipboard_only = text_client;
    let session = connect_client(&mac, &win.fp_hex, &address, limits).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    (session, tx, task)
}

#[tokio::test]
async fn text_crosses_both_ways_only_while_the_controller_has_it_switched_on() {
    let agent = Arc::new(AgentClipboard::default());
    let (session, stop, task) = connect("clip-on", false, false, Some(agent.clone())).await;
    assert!(session
        .status_json()
        .contains("\"clipboard_supported\":true"));

    // Before the controller switches it on, nothing moves in either direction.
    assert!(!session.clipboard.offer("too early") || !session.clipboard.active(false));
    *agent.copied.lock().unwrap() = Some("windows, too early".into());
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(agent.received.lock().unwrap().is_empty());
    assert_eq!(session.clipboard.take_received(), None);

    assert!(set_enabled(&session, true));
    // Mac -> Windows, including a text longer than one chunk.
    assert!(session.clipboard.offer("從 Mac 複製"));
    eventually(|| agent.received.lock().unwrap().len() == 1).await;
    let long: String = "長文字。".repeat(4000);
    assert!(session.clipboard.offer(&long));
    eventually(|| agent.received.lock().unwrap().len() == 2).await;
    assert_eq!(
        *agent.received.lock().unwrap(),
        vec!["從 Mac 複製".to_owned(), long.clone()]
    );

    // Windows -> Mac.
    *agent.copied.lock().unwrap() = Some("copied on Windows".into());
    let mut received = None;
    eventually(|| {
        received = received
            .take()
            .or_else(|| session.clipboard.take_received());
        received.is_some()
    })
    .await;
    assert_eq!(received.as_deref(), Some("copied on Windows"));
    // What just arrived is not offered back.
    assert!(!session.clipboard.offer("copied on Windows"));

    // Switched off: the agent stops sending and the controller stops offering.
    assert!(set_enabled(&session, false));
    tokio::time::sleep(Duration::from_millis(300)).await;
    *agent.copied.lock().unwrap() = Some("after switching off".into());
    session.clipboard.offer("mac after switching off");
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(session.clipboard.take_received(), None);
    assert_eq!(agent.received.lock().unwrap().len(), 2);
    assert!(set_enabled(&session, true));
    assert!(session.clipboard.offer("fresh after reset"));
    eventually(|| agent.received.lock().unwrap().len() == 3).await;
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert_eq!(session.clipboard.take_received(), None);
    assert!(!session.is_breaking_down());
    stop.send(true).unwrap();
    let _ = task.await;
}

#[tokio::test]
async fn an_agent_without_a_clipboard_is_never_sent_clipboard_messages() {
    let (session, stop, task) = connect("clip-none", false, false, None).await;
    assert!(session
        .status_json()
        .contains("\"clipboard_supported\":false"));
    assert!(!set_enabled(&session, true));
    session.clipboard.offer("must stay on the Mac");
    tokio::time::sleep(Duration::from_millis(700)).await;
    // An unexpected message would have closed the session.
    assert!(!session.is_breaking_down());
    assert!(session.status_json().contains("\"state\":\"connected\""));
    stop.send(true).unwrap();
    let _ = task.await;
}

#[tokio::test]
async fn either_endpoint_can_limit_a_real_tls_session_to_text() {
    for (name, c, s) in [
        ("limited-mac", true, false),
        ("limited-win", false, true),
        ("limited-both", true, true),
    ] {
        let agent = Arc::new(AgentClipboard::default());
        let (session, stop, task) = connect(name, c, s, Some(agent.clone())).await;
        assert_eq!(
            session.roles.get(),
            Some(&sharescreen_protocol::roles::Offer {
                text: true,
                ..Default::default()
            })
        );
        assert!(session.monitors().is_empty());
        assert!(send_json(
            &session,
            serde_json::json!({"kind":"move","monitor":ID1,"x":1,"y":1})
        )
        .unwrap_err()
        .contains("input-role-disabled"));
        assert!(sharescreen_session::video::prepare(&session, ID1.into()).is_err());
        assert!(set_enabled(&session, true));
        assert!(session.clipboard.offer("hello"));
        eventually(|| !agent.received.lock().unwrap().is_empty()).await;
        *agent.copied.lock().unwrap() = Some("reply".into());
        eventually(|| session.clipboard.take_received().as_deref() == Some("reply")).await;
        stop.send(true).unwrap();
        let _ = task.await;
    }
}

#[tokio::test]
async fn attachment_and_text_use_independent_slots() {
    let agent = Arc::new(AgentClipboard::default());
    let (session, stop, task) = connect("attachment", false, false, Some(agent.clone())).await;
    assert!(set_enabled(&session, true));
    let wire = format!("ShareScreen-File/1:eA==:{}", "YWJj".repeat(90000));
    assert!(session.clipboard.attachments.offer(wire.clone()));
    assert!(session.clipboard.offer("parallel"));
    eventually(|| agent.files.lock().unwrap().is_some()).await;
    assert_eq!(agent.files.lock().unwrap().take().unwrap(), wire);
    eventually(|| !agent.received.lock().unwrap().is_empty()).await;
    assert_eq!(agent.received.lock().unwrap()[0], "parallel");
    *agent.out.lock().unwrap() = Some(wire.clone());
    eventually(|| session.clipboard.attachments.take() == Some(wire.clone())).await;
    assert!(set_enabled(&session, false));
    assert!(session.clipboard.attachments.start(None).is_none());
    stop.send(true).unwrap();
    let _ = task.await;
}
