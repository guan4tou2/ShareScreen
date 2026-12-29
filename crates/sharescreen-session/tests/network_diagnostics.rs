mod common;
use common::*;
use sharescreen_protocol::{NetworkAdapter, NetworkInventory};
use sharescreen_session::{link_probe::probe, server::AgentServer, trust::TrustStore};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

#[tokio::test]
async fn live_inventory_rtt_and_probe_preserve_held_input_across_listeners() {
    let mac = setup_identity("mac-network");
    let win = setup_identity("win-network");
    trust_peer(&win, &mac);
    trust_peer(&mac, &win);
    let a = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let first = a.local_addr().unwrap();
    let second = b.local_addr().unwrap();
    let changed = Arc::new(AtomicBool::new(false));
    let read = changed.clone();
    let monitors = default_monitors();
    let backend = Arc::new(RecorderBackend::new(monitors.clone()));
    let mut limits = default_limits();
    limits.network_inventory = Some(Arc::new(move || NetworkInventory {
        adapters: vec![NetworkAdapter {
            id: "eth".into(),
            name: "Test Ethernet".into(),
            kind: "ethernet".into(),
            up: !read.load(Ordering::SeqCst),
            addresses: vec!["127.0.0.1".into()],
            link_speed_bps: Some(1_000_000_000),
        }],
        listeners: vec![first.to_string(), second.to_string()],
        error: None,
    }));
    let (tx, rx) = tokio::sync::watch::channel(false);
    let server = AgentServer {
        video: None,
        identity: reload(&win).identity,
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: backend.clone(),
        monitors,
        limits,
    };
    let task = tokio::spawn(server.run_with_listeners(vec![a, b], rx));
    let session = connect_client(&mac, &win.fp_hex, &first.to_string(), default_limits()).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    let status: serde_json::Value = serde_json::from_str(&session.status_json()).unwrap();
    assert_eq!(status["network"]["peer_endpoint"], first.to_string());
    assert_eq!(
        status["network"]["remote"]["listeners"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    send_json(
        &session,
        serde_json::json!({"kind":"move","monitor":ID1,"x":1,"y":1}),
    )
    .unwrap();
    send_json(
        &session,
        serde_json::json!({"kind":"key","vk":65,"down":true}),
    )
    .unwrap();
    assert!(wait_for_event(&backend, "key vk=65 down", Duration::from_secs(2)).await);
    let releases = release_count(&backend);
    let checked = probe(session.clone(), second).await.unwrap();
    assert_eq!(checked["peer_fingerprint"], win.fp_hex);
    assert_eq!(checked["address"], second.to_string());
    assert!(checked["rtt_ms"].is_number());
    assert_eq!(
        release_count(&backend),
        releases,
        "read-only probe must not release active input"
    );
    assert!(
        probe(session.clone(), "127.0.0.1:9".parse().unwrap())
            .await
            .is_err(),
        "non-advertised port rejected before dialing"
    );
    let end = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let v: serde_json::Value = serde_json::from_str(&session.status_json()).unwrap();
        if v["network"]["rtt_ms"].is_number() {
            break;
        }
        assert!(tokio::time::Instant::now() < end);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    changed.store(true, Ordering::SeqCst);
    let end = tokio::time::Instant::now() + Duration::from_secs(7);
    loop {
        let v: serde_json::Value = serde_json::from_str(&session.status_json()).unwrap();
        if v["network"]["remote"]["adapters"][0]["up"] == false {
            break;
        }
        assert!(
            tokio::time::Instant::now() < end,
            "hot-plug report did not refresh"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    session.teardown(Phase::Disconnected {
        reason: Some("switch".into()),
    });
    assert!(wait_release_after(&backend, releases, Duration::from_secs(2)).await);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let next = connect_client(&mac, &win.fp_hex, &second.to_string(), default_limits()).unwrap();
    wait_state(&next, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    assert_ne!(session.nonce_get(), next.nonce_get());
    assert_eq!(
        backend
            .events()
            .iter()
            .filter(|e| *e == "key vk=65 down")
            .count(),
        1,
        "new route must not replay held keys"
    );
    next.teardown(Phase::Disconnected { reason: None });
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}

#[tokio::test]
async fn legacy_peer_does_not_receive_new_probe_messages() {
    let mac = setup_identity("mac-network-old");
    let win = setup_identity("win-network-old");
    trust_peer(&win, &mac);
    trust_peer(&mac, &win);
    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let (addr, tx, task) =
        start_server(reload(&win), default_monitors(), backend, default_limits()).await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(matches!(session.phase(), Phase::Connected { .. }));
    assert_eq!(session.diagnostics.snapshot()["supported"], false);
    assert!(probe(session.clone(), addr.parse().unwrap()).await.is_err());
    session.teardown(Phase::Disconnected { reason: None });
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}

#[tokio::test]
async fn probe_rejects_a_different_device_even_if_both_certificates_are_trusted() {
    let mac = setup_identity("mac-probe-pins");
    let win = setup_identity("win-probe-pins");
    let other = setup_identity("other-probe-pins");
    trust_peer(&win, &mac);
    trust_peer(&other, &mac);
    let a = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let first = a.local_addr().unwrap();
    let wrong = b.local_addr().unwrap();
    let mut limits = default_limits();
    limits.network_inventory = Some(Arc::new(move || NetworkInventory {
        adapters: vec![],
        listeners: vec![first.to_string(), wrong.to_string()],
        error: None,
    }));
    let original_backend = Arc::new(RecorderBackend::new(default_monitors()));
    let wrong_backend = Arc::new(RecorderBackend::new(default_monitors()));
    let original = AgentServer {
        video: None,
        identity: reload(&win).identity,
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: original_backend.clone(),
        monitors: default_monitors(),
        limits: limits.clone(),
    };
    let different = AgentServer {
        video: None,
        identity: reload(&other).identity,
        trust: Arc::new(TrustStore::open(&other.dir).unwrap()),
        backend: wrong_backend.clone(),
        monitors: default_monitors(),
        limits,
    };
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(original.run_at(a, rx.clone()));
    let task2 = tokio::spawn(different.run_at(b, rx));
    let pins = [
        sharescreen_session::trust::hex_to_32(&win.fp_hex).unwrap(),
        sharescreen_session::trust::hex_to_32(&other.fp_hex).unwrap(),
    ]
    .into_iter()
    .collect();
    let session = sharescreen_session::client::connect(
        reload(&mac).identity,
        pins,
        &first.to_string(),
        default_limits(),
    )
    .unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    let error = probe(session.clone(), wrong).await.unwrap_err();
    assert!(error.contains("differs from paired computer"), "{error}");
    assert!(matches!(session.phase(), Phase::Connected { .. }));
    assert!(
        wrong_backend.events().is_empty(),
        "the wrong peer must not receive a control Hello or inject input"
    );
    session.teardown(Phase::Disconnected { reason: None });
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    task2.await.unwrap().unwrap();
    cleanup(&[&mac, &win, &other]);
}

#[tokio::test]
async fn discovered_address_requires_pairing_and_never_creates_control() {
    use sharescreen_session::link_probe::discovery_probe;
    let mac = setup_identity("mac-discovery");
    let win = setup_identity("win-discovery");
    trust_peer(&win, &mac);
    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let mut limits = default_limits();
    limits.network_inventory = Some(Arc::new(|| NetworkInventory {
        adapters: vec![],
        listeners: vec![],
        error: None,
    }));
    let (addr, tx, task) =
        start_server(reload(&win), default_monitors(), backend.clone(), limits).await;
    let address = addr.parse().unwrap();
    let wanted = sharescreen_session::trust::hex_to_32(&win.fp_hex).unwrap();
    let error = discovery_probe(
        reload(&mac).identity,
        Default::default(),
        address,
        win.fp_hex.clone(),
    )
    .await
    .unwrap_err();
    assert!(error.contains("has not been paired"));
    let result = discovery_probe(
        reload(&mac).identity,
        [wanted].into_iter().collect(),
        address,
        win.fp_hex.clone(),
    )
    .await
    .unwrap();
    assert_eq!(result["peer_fingerprint"], win.fp_hex);
    assert!(result["network"].is_object());
    assert!(
        backend.events().is_empty(),
        "discovery must not inject or release input, or acquire control"
    );
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}

/// A receiver that answers link probes (0.12 and later report their network).
fn probe_limits() -> sharescreen_session::session::SessionLimits {
    let mut limits = default_limits();
    limits.network_inventory = Some(Arc::new(|| NetworkInventory {
        adapters: vec![],
        listeners: vec![],
        error: None,
    }));
    limits
}

fn race_config(mac: &Endpoint, win: &Endpoint) -> Arc<rustls::ClientConfig> {
    let pin = sharescreen_session::trust::hex_to_32(&win.fp_hex).unwrap();
    Arc::new(
        sharescreen_session::tls_config::client_config(
            [pin].into_iter().collect(),
            &reload(mac).identity,
        )
        .unwrap(),
    )
}

/// Happy Eyeballs: a candidate that never answers neither delays nor blocks the one that does,
/// and it is cancelled (its socket closes) once the race has a winner.
#[tokio::test]
async fn race_takes_the_first_answer_and_cancels_the_rest() {
    use sharescreen_session::link_probe::race_config as race;
    use tokio::io::AsyncReadExt;
    let mac = setup_identity("mac-race");
    let win = setup_identity("win-race");
    trust_peer(&win, &mac);
    let live = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let good = live.local_addr().unwrap();
    // Accepts TCP but never answers TLS, like a stale address on a dead route.
    let stuck = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent = stuck.local_addr().unwrap();
    let server = AgentServer {
        video: None,
        identity: reload(&win).identity,
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: default_monitors(),
        limits: probe_limits(),
    };
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_at(live, rx));
    let started = std::time::Instant::now();
    let (reply, accepted) = tokio::join!(
        race(
            race_config(&mac, &win),
            vec![(silent, true), (good, false)],
            win.fp_hex.clone(),
            Duration::from_millis(100),
        ),
        stuck.accept()
    );
    let reply = reply.unwrap();
    assert_eq!(reply["address"], good.to_string());
    // One probe times out after 3 s; the race must not wait for it.
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    let (mut socket, _) = accepted.unwrap();
    let mut buffer = [0u8; 4096];
    let closed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match socket.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(_) => continue,
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "the losing probe kept its socket open");
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}

/// A wired candidate starts first, so it wins when both paths work.
#[tokio::test]
async fn race_prefers_a_wired_candidate_that_answers() {
    use sharescreen_session::link_probe::race_config as race;
    let mac = setup_identity("mac-race-wired");
    let win = setup_identity("win-race-wired");
    trust_peer(&win, &mac);
    let a = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (wifi, cable) = (a.local_addr().unwrap(), b.local_addr().unwrap());
    let server = AgentServer {
        video: None,
        identity: reload(&win).identity,
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: default_monitors(),
        limits: probe_limits(),
    };
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_with_listeners(vec![a, b], rx));
    let config = race_config(&mac, &win);
    for _ in 0..3 {
        let reply = race(
            config.clone(),
            vec![(wifi, false), (cable, true)],
            win.fp_hex.clone(),
            Duration::from_millis(100),
        )
        .await
        .unwrap();
        assert_eq!(reply["address"], cable.to_string());
    }
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}

/// Only the paired computer can win: another trusted device fails its probe, and a race in which
/// nobody answers reports an error.
#[tokio::test]
async fn race_never_picks_a_different_device() {
    use sharescreen_session::link_probe::race_config as race;
    let mac = setup_identity("mac-race-pin");
    let win = setup_identity("win-race-pin");
    let other = setup_identity("other-race-pin");
    trust_peer(&other, &mac);
    let wrong = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = wrong.local_addr().unwrap();
    let server = AgentServer {
        video: None,
        identity: reload(&other).identity,
        trust: Arc::new(TrustStore::open(&other.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: default_monitors(),
        limits: probe_limits(),
    };
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_at(wrong, rx));
    let error = race(
        race_config(&mac, &win),
        vec![(address, true), ("0.0.0.0:1".parse().unwrap(), false)],
        win.fp_hex.clone(),
        Duration::from_millis(100),
    )
    .await
    .unwrap_err();
    assert!(
        error.contains("rejected") || error.contains("differs"),
        "{error}"
    );
    let none = race(
        race_config(&mac, &win),
        vec![],
        win.fp_hex.clone(),
        Duration::ZERO,
    )
    .await
    .unwrap_err();
    assert!(none.contains("no usable candidate"), "{none}");
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    cleanup(&[&mac, &win, &other]);
}
