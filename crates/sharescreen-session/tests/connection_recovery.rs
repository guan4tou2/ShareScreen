mod common;
use common::*;
use sharescreen_session::{server::AgentServer, trust::TrustStore};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

#[tokio::test]
async fn stalled_tls_does_not_block_authenticated_connection_supervision_or_shutdown() {
    let mac = setup_identity("mac-half-open");
    let win = setup_identity("win-half-open");
    trust_peer(&win, &mac);
    trust_peer(&mac, &win);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let ticks = Arc::new(AtomicUsize::new(0));
    let observed = ticks.clone();
    let mut limits = default_limits();
    limits.handshake_timeout = Duration::from_secs(4);
    limits.status_observer = Some(Arc::new(move |_| {
        observed.fetch_add(1, Ordering::SeqCst);
    }));
    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let server = AgentServer {
        identity: reload(&win).identity,
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: backend.clone(),
        monitors: default_monitors(),
        limits,
        video: None,
    };
    let (stop, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_at(listener, rx));
    let stalled = tokio::net::TcpStream::connect(address).await.unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;
    let before = release_count(&backend);
    assert_eq!(before, 0, "unauthenticated socket must not release input");
    let session =
        connect_client(&mac, &win.fp_hex, &address.to_string(), default_limits()).unwrap();
    let status = wait_state(&session, "connected", Duration::from_secs(2))
        .await
        .expect("stalled TLS blocked an authenticated peer");
    let value: serde_json::Value = serde_json::from_str(&status).unwrap();
    assert_eq!(value["peer_app_version"], env!("SHARESCREEN_APP_VERSION"));
    assert_eq!(
        value["peer_platform"],
        sharescreen_protocol::frames::local_platform()
    );
    tokio::time::sleep(Duration::from_millis(650)).await;
    assert!(
        ticks.load(Ordering::SeqCst) >= 2,
        "supervisor tick was blocked"
    );
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .expect("stalled TLS blocked shutdown")
        .unwrap()
        .unwrap();
    session.teardown(Phase::Disconnected {
        reason: Some("test complete".into()),
    });
    drop(stalled);
    cleanup(&[&mac, &win]);
}
