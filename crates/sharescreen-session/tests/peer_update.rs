//! Real mutual-TLS session: a controller offers its agent installer, the agent fetches,
//! checks and saves it. Nothing is installed or run.
mod common;
use common::*;
use sharescreen_session::{
    peer_update::{UpdateSink, UpdateSource},
    session::SessionInner,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

const OLD: &str = "100-0123456789ab";
const NEW: &str = "200-ba9876543210";

async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

struct Pair {
    mac: Arc<SessionInner>,
    agent: Arc<Mutex<Weak<SessionInner>>>,
    stop: tokio::sync::watch::Sender<bool>,
    saved: PathBuf,
}
impl Pair {
    fn agent(&self) -> Arc<SessionInner> {
        self.agent.lock().unwrap().upgrade().expect("agent session")
    }
}

async fn connect(name: &str, installer: &[u8], source: &str, sink: Option<&str>) -> Pair {
    let mac = setup_identity(&format!("{name}-mac"));
    let win = setup_identity(&format!("{name}-win"));
    trust_peer(&win, &mac);
    let saved = temp_dir(&format!("{name}-updates"));
    let path = temp_dir(&format!("{name}-bundle")).join("ShareScreenSetup-Windows-x64.exe");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, installer).unwrap();
    let agent = Arc::new(Mutex::new(Weak::new()));
    let mut agent_limits = default_limits();
    agent_limits.workspace = Some(agent.clone());
    agent_limits.update_sink = sink.map(|build| {
        Arc::new(UpdateSink {
            dir: saved.clone(),
            build: build.into(),
        })
    });
    let (addr, stop, _task) = start_server(
        reload(&win),
        default_monitors(),
        Arc::new(RecorderBackend::new(default_monitors())),
        agent_limits,
    )
    .await;
    let mut mac_limits = default_limits();
    mac_limits.update_source = Some(Arc::new(UpdateSource {
        version: sharescreen_session::peer_update::APP_VERSION.into(),
        build: source.into(),
        path,
    }));
    let session = connect_client(&mac, &win.fp_hex, &addr, mac_limits).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    let pair = Pair {
        mac: session,
        agent,
        stop,
        saved,
    };
    eventually("agent session", || {
        pair.agent.lock().unwrap().upgrade().is_some()
    })
    .await;
    pair
}

#[tokio::test]
async fn an_older_agent_fetches_checks_and_saves_the_offered_installer() {
    // Three pieces, the last one short.
    let installer: Vec<u8> = (0..20_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let pair = connect("update-ok", &installer, NEW, Some(OLD)).await;
    let agent = pair.agent();
    eventually("offer", || agent.update.status_json()["phase"] == "offered").await;
    let offer = agent.update.status_json();
    assert_eq!(offer["build"], NEW);
    assert_eq!(offer["size"], installer.len());
    // Nothing moves before the agent asks.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(pair.mac.update.status_json()["phase"], "offered");
    agent.update.request(&agent).unwrap();
    eventually("saved installer", || {
        agent.update.status_json()["phase"] == "ready"
    })
    .await;
    let path = agent.update.status_json()["path"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(PathBuf::from(&path).starts_with(&pair.saved));
    assert_eq!(std::fs::read(&path).unwrap(), installer);
    eventually("sent", || pair.mac.update.status_json()["phase"] == "sent").await;
    // The session is still usable.
    let status: serde_json::Value = serde_json::from_str(&pair.mac.status_json()).unwrap();
    assert_eq!(status["state"], "connected");
    let _ = pair.stop.send(true);
}

#[tokio::test]
async fn no_offer_to_a_newer_agent_or_one_without_updates() {
    let pair = connect("update-newer", b"MZ", OLD, Some(NEW)).await;
    let agent = pair.agent();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(agent.update.status_json().is_null());
    assert!(pair.mac.update.status_json().is_null());
    let _ = pair.stop.send(true);

    let pair = connect("update-none", b"MZ", NEW, None).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(pair.agent().update.status_json().is_null());
    assert!(pair.mac.update.status_json().is_null());
    // A request with nothing offered is refused locally, never sent.
    assert!(pair.agent().update.request(&pair.agent()).is_err());
    let _ = pair.stop.send(true);
}
