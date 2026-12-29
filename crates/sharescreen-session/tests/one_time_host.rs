mod common;
use common::*;
use sharescreen_session::{host::Grant, server::AgentServer, session::SessionLimits};
use std::{sync::Arc, time::Duration};
#[tokio::test]
async fn receiver_only_accepts_selected_peer_once() {
    let host = setup_identity("host");
    let peer = setup_identity("selected");
    let other = setup_identity("other");
    let trust = trust_peer(&host, &peer);
    trust_peer(&host, &other);
    let backend = Arc::new(RecorderBackend::default());
    let server = AgentServer {
        identity: host.identity.clone(),
        trust: Arc::new(trust),
        backend: backend.clone(),
        monitors: vec![sharescreen_session::reverse::target(1440, 900).unwrap()],
        video: None,
        limits: SessionLimits {
            receiver_grant: Some(Arc::new(Grant::new(peer.fp_hex.clone()))),
            ..default_limits()
        },
    };
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let (stop, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_at(l, rx));
    let connect = |e: &Endpoint| connect_client(e, &host.fp_hex, &addr, default_limits()).unwrap();
    let deadline = Duration::from_secs(3);
    let wrong = connect(&other);
    assert!(wait_state(&wrong, "error", deadline).await.is_some());
    let session = connect(&peer);
    wait_state(&session, "connected", deadline).await.unwrap();
    assert!(session.roles.get().unwrap().send_input);
    assert!(!session.roles.get().unwrap().send_video);
    send_json(
        &session,
        serde_json::json!({"kind":"move","monitor":"primary","x":1439,"y":899}),
    )
    .unwrap();
    send_json(
        &session,
        serde_json::json!({"kind":"key","vk":65,"down":true}),
    )
    .unwrap();
    assert!(wait_for_event(&backend, "key vk=65 down", deadline).await);
    // Both transitions must arrive for repeated IME switches to work.
    let mut expected = Vec::new();
    for vk in [16, 16, 20, 20, 37] {
        for down in [true, false] {
            send_json(
                &session,
                serde_json::json!({"kind":"key","vk":vk,"down":down}),
            )
            .unwrap();
            expected.push(format!("key vk={vk} {}", if down { "down" } else { "up" }));
        }
    }
    assert!(wait_for_event(&backend, "key vk=37 up", deadline).await);
    assert!(backend.events().ends_with(&expected));
    let before = release_count(&backend);
    session.teardown(Phase::Disconnected { reason: None });
    assert!(wait_release_after(&backend, before, deadline).await);
    let replay = connect(&peer);
    assert!(wait_state(&replay, "error", deadline).await.is_some());
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
}
#[tokio::test]
async fn stalled_tls_is_not_reported_as_an_unreachable_port() {
    let host = setup_identity("stall");
    let peer = setup_identity("caller");
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let s = connect_client(
        &peer,
        &host.fp_hex,
        &l.local_addr().unwrap().to_string(),
        SessionLimits {
            handshake_timeout: Duration::from_millis(500),
            ..default_limits()
        },
    )
    .unwrap();
    let _accepted = tokio::time::timeout(Duration::from_secs(2), l.accept())
        .await
        .unwrap()
        .unwrap();
    let status = wait_state(&s, "error", Duration::from_secs(2))
        .await
        .unwrap();
    assert!(status.contains("handshake-timeout:tls"), "{status}");
}

/// Peer standby (0.15) in "ask" mode: a trusted computer's first attempt is refused and waits as
/// a request; after "allow" its next attempt connects; after that session ends it connects
/// again. An untrusted computer never gets a request.
#[tokio::test]
async fn standby_asks_once_then_admits_the_allowed_peer_again() {
    let host = setup_identity("standby-host");
    let peer = setup_identity("standby-peer");
    let stranger = setup_identity("standby-stranger");
    let trust = trust_peer(&host, &peer);
    let grant = Arc::new(Grant::standby(true));
    let backend = Arc::new(RecorderBackend::default());
    let server = AgentServer {
        identity: host.identity.clone(),
        trust: Arc::new(trust),
        backend: backend.clone(),
        monitors: vec![sharescreen_session::reverse::target(1440, 900).unwrap()],
        video: None,
        limits: SessionLimits {
            receiver_grant: Some(grant.clone()),
            ..default_limits()
        },
    };
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let (stop, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_at(l, rx));
    let deadline = Duration::from_secs(3);
    let unknown = connect_client(&stranger, &host.fp_hex, &addr, default_limits()).unwrap();
    assert!(wait_state(&unknown, "error", deadline).await.is_some());
    assert!(
        grant.pending().is_none(),
        "an untrusted computer leaves no request"
    );
    let first = connect_client(&peer, &host.fp_hex, &addr, default_limits()).unwrap();
    assert!(wait_state(&first, "error", deadline).await.is_some());
    assert_eq!(grant.pending().as_deref(), Some(peer.fp_hex.as_str()));
    assert!(grant.decide(&peer.fp_hex, true));
    for _ in 0..2 {
        let session = connect_client(&peer, &host.fp_hex, &addr, default_limits()).unwrap();
        wait_state(&session, "connected", deadline).await.unwrap();
        assert!(session.roles.get().unwrap().send_input);
        let before = release_count(&backend);
        session.teardown(Phase::Disconnected { reason: None });
        assert!(wait_release_after(&backend, before, deadline).await);
    }
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
}
