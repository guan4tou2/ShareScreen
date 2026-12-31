//! Real mutual-TLS session, recorded clipboards. Never touches the system clipboard.
mod common;
use common::*;
use sharescreen_session::{
    clipboard::{file_limit, set_enabled, ClipboardBackend},
    files::{Outgoing, ReceivedFile, LARGE_LIMIT},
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
    disk_out: Mutex<Option<Outgoing>>,
    disk_in: Mutex<Vec<ReceivedFile>>,
    out: Mutex<Option<String>>,
    copied: Mutex<Option<String>>,
    received: Mutex<Vec<String>>,
    copied_files: Mutex<Option<Vec<Outgoing>>>,
    pasted: Mutex<Vec<std::path::PathBuf>>,
}
impl ClipboardBackend for AgentClipboard {
    fn take_local_files(&self) -> Option<Vec<Outgoing>> {
        self.copied_files.lock().unwrap().take()
    }
    fn paste_files(&self, paths: &[std::path::PathBuf]) -> Result<(), String> {
        *self.pasted.lock().unwrap() = paths.to_vec();
        Ok(())
    }
    fn take_file(&self) -> Option<Outgoing> {
        self.disk_out.lock().unwrap().take()
    }
    fn receive_file(&self, file: ReceivedFile) -> Result<(), ReceivedFile> {
        self.disk_in.lock().unwrap().push(file);
        Ok(())
    }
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

async fn eventually_for(seconds: u64, mut done: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(seconds), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}
fn sample(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[3] ^ seed)
        .collect()
}

/// Task 3.2: files over 16 MiB stream from disk to a private temporary file, several in a
/// row, both ways, beside text; switching sharing off removes what was not saved.
#[tokio::test]
async fn large_files_stream_both_ways_beside_text() {
    let dir = std::env::temp_dir().join(format!("ss-large-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let agent = Arc::new(AgentClipboard::default());
    let (session, stop, task) = connect("attachment", false, false, Some(agent.clone())).await;
    assert!(set_enabled(&session, true));
    assert_eq!(
        file_limit(&session),
        LARGE_LIMIT,
        "both ends list large-files"
    );
    let big = sample(17 * 1024 * 1024 + 5, 1);
    let mut sent = Vec::new();
    for (index, bytes) in [big, sample(10, 2), Vec::new()].into_iter().enumerate() {
        let path = dir.join(format!("out-{index}"));
        std::fs::write(&path, &bytes).unwrap();
        let name = format!("檔案 {index}.bin");
        session
            .clipboard
            .attachments
            .offer_file(Outgoing {
                path,
                name: name.clone(),
            })
            .unwrap();
        if index == 0 {
            assert!(session.clipboard.offer("parallel"));
        }
        eventually_for(60, || agent.disk_in.lock().unwrap().len() == index + 1).await;
        sent.push((name, bytes));
    }
    eventually(|| !agent.received.lock().unwrap().is_empty()).await;
    assert_eq!(agent.received.lock().unwrap()[0], "parallel");
    for (file, (name, bytes)) in agent.disk_in.lock().unwrap().drain(..).zip(&sent) {
        assert_eq!((&file.name, file.size), (name, bytes.len() as u64));
        let target = dir.join(format!("saved-{}", file.id));
        let _ = std::fs::remove_file(&target);
        file.save_to(&target).unwrap();
        assert_eq!(&std::fs::read(&target).unwrap(), bytes);
    }
    // The other way: into the controller's queue.
    let back = dir.join("back");
    std::fs::write(&back, sample(300_000, 3)).unwrap();
    for name in ["a", "b"] {
        *agent.disk_out.lock().unwrap() = Some(Outgoing {
            path: back.clone(),
            name: name.into(),
        });
        let want = if name == "a" { 1 } else { 2 };
        eventually_for(30, || session.clipboard.attachments.files().len() == want).await;
    }
    let queued = session.clipboard.attachments.files();
    assert_eq!(
        queued.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    let first = session
        .clipboard
        .attachments
        .take_file(queued[0].id)
        .unwrap();
    let target = dir.join("from-agent");
    let _ = std::fs::remove_file(&target);
    first.save_to(&target).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), sample(300_000, 3));
    let left = queued[1].temp_path().to_owned();
    assert!(left.exists());
    assert!(set_enabled(&session, false));
    assert!(
        !left.exists(),
        "switching sharing off removes unsaved files"
    );
    assert!(session.clipboard.attachments.files().is_empty());
    assert!(session
        .clipboard
        .attachments
        .start(None, LARGE_LIMIT)
        .is_none());
    stop.send(true).unwrap();
    let _ = task.await;
    let _ = std::fs::remove_dir_all(&dir);
}

fn copied(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Outgoing {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    Outgoing {
        path,
        name: name.into(),
    }
}

/// Windows copies two files; nothing moves until the Mac pastes, then both arrive under their
/// names, ready for the Mac's clipboard.
#[tokio::test]
async fn files_copied_on_windows_move_only_when_the_mac_pastes() {
    use sharescreen_session::paste;
    let agent = Arc::new(AgentClipboard::default());
    let (session, stop, task) = connect("paste-mac", false, false, Some(agent.clone())).await;
    assert!(set_enabled(&session, true));
    let dir = std::env::temp_dir().join(format!("ss-paste-win-{}", std::process::id()));
    let big: Vec<u8> = (0..40_000u32).map(|i| (i % 251) as u8).collect();
    *agent.copied_files.lock().unwrap() = Some(vec![
        copied(&dir, "報告.pdf", &big),
        copied(&dir, "a.txt", b"hello"),
    ]);
    eventually(|| session.clipboard.attachments.paste.remote_files().is_some()).await;
    let remote = session.clipboard.attachments.paste.remote_files().unwrap();
    assert_eq!(remote.len(), 2);
    assert_eq!(
        (remote[0].name.as_str(), remote[0].size),
        ("報告.pdf", 40_000)
    );
    assert_eq!(
        session.clipboard.attachments.progress.json()["receive_total"],
        0,
        "copying alone sends nothing"
    );
    paste::request(&session).unwrap();
    eventually(|| session.clipboard.attachments.paste.status().phase == "ready").await;
    let status = session.clipboard.attachments.paste.status();
    assert_eq!(status.done, 2);
    let paths: Vec<_> = status.paths.iter().map(std::path::PathBuf::from).collect();
    assert!(paths[0].ends_with("報告.pdf") && paths[1].ends_with("a.txt"));
    assert_eq!(std::fs::read(&paths[0]).unwrap(), big);
    assert_eq!(std::fs::read(&paths[1]).unwrap(), b"hello");
    assert!(
        session.clipboard.attachments.files().is_empty(),
        "not the save queue"
    );

    // Copying text on Windows replaces the files: a paste now asks for nothing.
    *agent.copied.lock().unwrap() = Some("text now".into());
    eventually(|| session.clipboard.attachments.paste.remote_files().is_none()).await;
    assert!(paste::request(&session).is_err());
    let _ = std::fs::remove_dir_all(dir);
    stop.send(true).unwrap();
    let _ = task.await;
}

/// The Mac pushes its copied file for a paste on Windows; Windows puts it on its clipboard and
/// answers before the Mac would send the paste key.
#[tokio::test]
async fn files_copied_on_the_mac_reach_the_windows_clipboard_before_the_paste() {
    use sharescreen_session::paste;
    let agent = Arc::new(AgentClipboard::default());
    let (session, stop, task) = connect("paste-win", false, false, Some(agent.clone())).await;
    assert!(set_enabled(&session, true));
    // The agent clears its copy when sharing switches on; let that pass first.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let dir = std::env::temp_dir().join(format!("ss-paste-mac-{}", std::process::id()));
    paste::announce(
        &session,
        false,
        vec![copied(&dir, "圖.png", b"\x89PNG data")],
    )
    .unwrap();
    // Windows copies text afterwards: a paste on Windows is Windows's own text, no push.
    *agent.copied.lock().unwrap() = Some("copied on windows".into());
    eventually(|| !session.clipboard.attachments.paste.has_local()).await;
    assert!(paste::push(&session).is_err());
    paste::announce(
        &session,
        false,
        vec![copied(&dir, "圖.png", b"\x89PNG data")],
    )
    .unwrap();
    assert!(paste::push(&session).is_ok());
    eventually(|| session.clipboard.attachments.paste.status().phase == "delivered").await;
    let pasted = agent.pasted.lock().unwrap().clone();
    assert_eq!(pasted.len(), 1);
    assert!(pasted[0].ends_with("圖.png"));
    assert_eq!(std::fs::read(&pasted[0]).unwrap(), b"\x89PNG data");
    assert!(
        agent.disk_in.lock().unwrap().is_empty(),
        "not the save queue"
    );

    // A folder is refused when copied, and the peer forgets the earlier files.
    assert!(paste::announce(
        &session,
        false,
        vec![Outgoing {
            path: dir.clone(),
            name: "folder".into()
        }]
    )
    .unwrap_err()
    .contains("資料夾"));
    assert!(paste::push(&session).is_err());
    let _ = std::fs::remove_dir_all(dir);
    stop.send(true).unwrap();
    let _ = task.await;
}

/// A paste of files the other end no longer holds fails cleanly; nothing is left ready.
#[tokio::test]
async fn a_paste_of_files_that_are_gone_fails() {
    use sharescreen_session::paste;
    let agent = Arc::new(AgentClipboard::default());
    let (session, stop, task) = connect("paste-gone", false, false, Some(agent.clone())).await;
    assert!(set_enabled(&session, true));
    let dir = std::env::temp_dir().join(format!("ss-paste-gone-{}", std::process::id()));
    let file = copied(&dir, "gone.bin", b"bytes");
    *agent.copied_files.lock().unwrap() = Some(vec![file.clone()]);
    eventually(|| session.clipboard.attachments.paste.remote_files().is_some()).await;
    std::fs::remove_file(&file.path).unwrap();
    paste::request(&session).unwrap();
    eventually(|| session.clipboard.attachments.paste.status().phase == "failed").await;
    assert!(session
        .clipboard
        .attachments
        .paste
        .status()
        .paths
        .is_empty());
    let _ = std::fs::remove_dir_all(dir);
    stop.send(true).unwrap();
    let _ = task.await;
}

/// A paste cancelled while a file arrives: Windows stops sending, the half file never joins
/// the save queue, and the next paste works. Each paste removes the files of the one before.
#[tokio::test]
async fn a_cancelled_paste_stops_its_file_and_leaves_nothing_to_save() {
    use sharescreen_session::paste;
    let agent = Arc::new(AgentClipboard::default());
    let (session, stop, task) = connect("paste-cancel", false, false, Some(agent.clone())).await;
    assert!(set_enabled(&session, true));
    let dir = std::env::temp_dir().join(format!("ss-paste-cancel-{}", std::process::id()));
    let big = sample(64 << 20, 7);
    *agent.copied_files.lock().unwrap() = Some(vec![
        copied(&dir, "one.bin", &big),
        copied(&dir, "two.bin", &big),
    ]);
    let attachments = &session.clipboard.attachments;
    // Two 64 MiB files take longer than the default 5 s to reach the other end on the Windows
    // CI runner (three timeouts on main, 2026-12-31).
    eventually_for(30, || attachments.paste.remote_files().is_some()).await;
    paste::request(&session).unwrap();
    let progress = || {
        let p = attachments.progress.json();
        (
            p["received"].as_u64().unwrap(),
            p["receive_total"].as_u64().unwrap(),
        )
    };
    eventually_for(20, || progress().0 > 0).await;
    paste::cancel(&session, paste::CANCELLED);
    let (at_cancel, total) = progress();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (later, _) = progress();
    assert_eq!(attachments.paste.status().phase, "cancelled");
    assert!(attachments.files().is_empty(), "nothing waits to be saved");
    assert!(
        at_cancel == total || later < total,
        "the file stops: {at_cancel} then {later} of {total} chunks"
    );

    let mut paths = Vec::new();
    for name in ["a.txt", "b.txt"] {
        let before = attachments.paste.remote_transfer();
        *agent.copied_files.lock().unwrap() = Some(vec![copied(&dir, name, name.as_bytes())]);
        eventually_for(10, || attachments.paste.remote_transfer() != before).await;
        paste::request(&session).unwrap();
        eventually_for(10, || attachments.paste.status().phase == "ready").await;
        let path = std::path::PathBuf::from(&attachments.paste.status().paths[0]);
        assert_eq!(std::fs::read(&path).unwrap(), name.as_bytes());
        paths.push(path);
    }
    assert!(!paths[0].exists(), "the earlier paste's files are removed");
    assert!(paths[1].exists());
    assert!(attachments.files().is_empty());
    let _ = std::fs::remove_dir_all(dir);
    stop.send(true).unwrap();
    let _ = task.await;
}
