//! Real mutual-TLS transport with recorder input; no OS injection or real secrets.
mod common;
use common::*;
use serde_json::json;
use sharescreen_protocol::{ControlMsg, InputEvent, InputKind};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

async fn connected(session: &Arc<sharescreen_session::session::SessionInner>) {
    let v = wait_state(session, "connected", Duration::from_secs(5))
        .await
        .expect("connect timeout");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&v).unwrap()["state"],
        "connected",
        "{v}"
    );
}
async fn stopped(session: &Arc<sharescreen_session::session::SessionInner>) {
    tokio::time::timeout(Duration::from_secs(4), async {
        while !session.is_breaking_down() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("session remained active");
}

#[tokio::test]
async fn ordered_burst_then_disconnect_and_reconnect() {
    let mac = setup_identity("burst-mac");
    let win = setup_identity("burst-win");
    trust_peer(&win, &mac);
    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let mut limits = default_limits();
    limits.heartbeat_interval = Duration::from_millis(10);
    let (addr, shutdown, server) = start_server(
        reload(&win),
        default_monitors(),
        backend.clone(),
        limits.clone(),
    )
    .await;
    let session = connect_client(&mac, &win.fp_hex, &addr, limits.clone()).unwrap();
    connected(&session).await;
    for x in 0..200 {
        send_json(&session, json!({"kind":"move","monitor":ID1,"x":x,"y":1})).unwrap();
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(
        wait_for_event(
            &backend,
            &format!("move monitor={ID1} x=199 y=1"),
            Duration::from_secs(3)
        )
        .await
    );
    assert!(!session.is_breaking_down());
    let moves = backend
        .events()
        .into_iter()
        .filter(|e| e.starts_with("move "))
        .collect::<Vec<_>>();
    assert_eq!(moves.len(), 200);
    for (x, event) in moves.iter().enumerate() {
        assert_eq!(event, &format!("move monitor={ID1} x={x} y=1"));
    }
    send_json(&session, json!({"kind":"key","vk":17,"down":true})).unwrap();
    assert!(wait_for_event(&backend, "key vk=17 down", Duration::from_secs(2)).await);
    let releases = release_count(&backend);
    backend.fail_next_releases(2);
    session.teardown(Phase::Disconnected {
        reason: Some("test-stop".into()),
    });
    assert!(wait_for_event(&backend, "release_failed", Duration::from_secs(2)).await);
    assert!(wait_release_after(&backend, releases, Duration::from_secs(3)).await);
    let next = connect_client(&mac, &win.fp_hex, &addr, limits).unwrap();
    connected(&next).await;
    send_json(&next, json!({"kind":"move","monitor":ID2,"x":5,"y":5})).unwrap();
    send_json(&next, json!({"kind":"key","vk":66,"down":true})).unwrap();
    assert!(wait_for_event(&backend, "key vk=66 down", Duration::from_secs(2)).await);
    let releases = release_count(&backend);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        release_count(&backend),
        releases,
        "old release retry must not release new session keys"
    );
    next.teardown(Phase::Disconnected { reason: None });
    shutdown.send(true).unwrap();
    server.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}

#[tokio::test]
async fn revoke_active_peer_releases_and_rejects_reconnect() {
    let mac = setup_identity("revoke-mac");
    let win = setup_identity("revoke-win");
    let trust = trust_peer(&win, &mac);
    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let (addr, shutdown, server) = start_server(
        reload(&win),
        default_monitors(),
        backend.clone(),
        default_limits(),
    )
    .await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    connected(&session).await;
    send_json(&session, json!({"kind":"move","monitor":ID1,"x":1,"y":1})).unwrap();
    send_json(&session, json!({"kind":"key","vk":65,"down":true})).unwrap();
    assert!(wait_for_event(&backend, "key vk=65 down", Duration::from_secs(2)).await);
    let releases = release_count(&backend);
    assert!(trust.revoke(&mac.fp_hex).unwrap());
    stopped(&session).await;
    assert!(wait_release_after(&backend, releases, Duration::from_secs(2)).await);
    let next = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    stopped(&next).await;
    assert!(matches!(next.phase(), Phase::Error { .. }));
    shutdown.send(true).unwrap();
    server.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}

#[tokio::test]
async fn heartbeat_and_environment_revoke_held_inputs() {
    for locked in [false, true] {
        let mac = setup_identity("expire-mac");
        let win = setup_identity("expire-win");
        trust_peer(&win, &mac);
        let backend = Arc::new(RecorderBackend::new(default_monitors()));
        let trigger = Arc::new(AtomicBool::new(false));
        let read = trigger.clone();
        let mut limits = default_limits();
        limits.heartbeat_timeout = Duration::from_millis(400);
        limits.environment_check = Some(Arc::new(move || {
            read.load(Ordering::SeqCst)
                .then_some(EnvironmentIssue::WorkstationLocked)
        }));
        let (addr, shutdown, server) = start_server(
            reload(&win),
            default_monitors(),
            backend.clone(),
            limits.clone(),
        )
        .await;
        // The lock is the Windows computer's; the Mac's own check stays off.
        limits.environment_check = None;
        if locked {
            // The session must outlive the lock; the agent's own heartbeats are slower.
            limits.heartbeat_timeout = Duration::from_secs(3);
        }
        limits.disable_heartbeat = !locked;
        limits.heartbeat_interval = Duration::from_millis(100);
        let session = connect_client(&mac, &win.fp_hex, &addr, limits).unwrap();
        connected(&session).await;
        send_json(&session, json!({"kind":"move","monitor":ID1,"x":1,"y":1})).unwrap();
        send_json(&session, json!({"kind":"key","vk":65,"down":true})).unwrap();
        assert!(wait_for_event(&backend, "key vk=65 down", Duration::from_secs(2)).await);
        let releases = release_count(&backend);
        if locked {
            // This Mac handles locks: the session stays, held input is released, input
            // sent while locked is not applied, and input works again after unlock.
            trigger.store(true, Ordering::SeqCst);
            assert!(wait_release_after(&backend, releases, Duration::from_secs(2)).await);
            let status =
                || -> serde_json::Value { serde_json::from_str(&session.status_json()).unwrap() };
            let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
            while status()["peer_locked"] != true && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert_eq!(status()["peer_locked"], true, "{}", status());
            assert_eq!(status()["state"], "connected");
            send_json(&session, json!({"kind":"key","vk":66,"down":true})).unwrap();
            assert!(!wait_for_event(&backend, "key vk=66 down", Duration::from_millis(400)).await);
            trigger.store(false, Ordering::SeqCst);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
            while status()["peer_locked"] != false && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert_eq!(status()["peer_locked"], false);
            send_json(&session, json!({"kind":"key","vk":67,"down":true})).unwrap();
            assert!(wait_for_event(&backend, "key vk=67 down", Duration::from_secs(2)).await);
        } else {
            stopped(&session).await;
            assert!(wait_release_after(&backend, releases, Duration::from_secs(2)).await);
        }
        shutdown.send(true).unwrap();
        server.await.unwrap().unwrap();
        cleanup(&[&mac, &win]);
    }
}

#[tokio::test]
async fn hostile_frames_close_without_injecting() {
    for attack in [
        "replay",
        "nonce",
        "generation",
        "bounds",
        "unselected",
        "hello",
    ] {
        let mac = setup_identity("hostile-mac");
        let win = setup_identity("hostile-win");
        trust_peer(&win, &mac);
        let backend = Arc::new(RecorderBackend::new(default_monitors()));
        let (addr, shutdown, server) = start_server(
            reload(&win),
            default_monitors(),
            backend.clone(),
            default_limits(),
        )
        .await;
        let (mut tls, nonce) = raw_tls_handshaken(&mac, &win, &addr).await.unwrap();
        let mut env = sharescreen_protocol::Envelope {
            protocol: sharescreen_protocol::PROTOCOL_CURRENT,
            session_id: nonce,
            generation: nonce,
            seq: 2,
            payload: ControlMsg::Input(InputEvent {
                generation: nonce,
                monitor: Some(ID1.into()),
                kind: InputKind::MouseMove { x: 1, y: 1 },
            }),
        };
        match attack {
            "replay" => env.seq = 1,
            "nonce" => env.session_id ^= 1,
            "generation" => env.generation ^= 1,
            "bounds" => {
                env.payload = ControlMsg::Input(InputEvent {
                    generation: nonce,
                    monitor: Some(ID1.into()),
                    kind: InputKind::MouseMove { x: 1920, y: 1 },
                })
            }
            "unselected" => {
                env.payload = ControlMsg::Input(InputEvent {
                    generation: nonce,
                    monitor: Some(ID1.into()),
                    kind: InputKind::Key {
                        code: 65,
                        down: true,
                    },
                })
            }
            "hello" => {
                env.payload = ControlMsg::Hello {
                    roles: None,
                    input_target: None,
                    network_diagnostics: false,
                    public_id: mac.fp_hex.clone(),
                    app_version: "test".into(),
                    platform: None,
                    display_name: None,
                    features: Vec::new(),
                }
            }
            _ => unreachable!(),
        }
        let releases = release_count(&backend);
        tokio::io::AsyncWriteExt::write_all(
            &mut tls,
            &sharescreen_protocol::codec::encode(&env).unwrap(),
        )
        .await
        .unwrap();
        assert!(
            wait_release_after(&backend, releases, Duration::from_secs(3)).await,
            "{attack}"
        );
        assert!(
            !backend
                .events()
                .iter()
                .any(|e| e.starts_with("key ") || e.starts_with("move ")),
            "{attack}"
        );
        shutdown.send(true).unwrap();
        server.await.unwrap().unwrap();
        cleanup(&[&mac, &win]);
    }
}

#[tokio::test]
async fn stalled_controller_releases_even_with_live_tls_heartbeats() {
    let mac = setup_identity("stalled-mac");
    let win = setup_identity("stalled-win");
    trust_peer(&win, &mac);
    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let (addr, shutdown, server) = start_server(
        reload(&win),
        default_monitors(),
        backend.clone(),
        default_limits(),
    )
    .await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    connected(&session).await;
    send_json(&session, json!({"kind":"move","monitor":ID1,"x":1,"y":1})).unwrap();
    send_json(&session, json!({"kind":"key","vk":17,"down":true})).unwrap();
    assert!(wait_for_event(&backend, "key vk=17 down", Duration::from_secs(2)).await);
    let releases = release_count(&backend);
    *session.local_poll.lock().unwrap() = Some(std::time::Instant::now() - Duration::from_secs(4));
    stopped(&session).await;
    assert!(session.status_json().contains("controller-unresponsive"));
    assert!(wait_release_after(&backend, releases, Duration::from_secs(2)).await);
    shutdown.send(true).unwrap();
    server.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}
