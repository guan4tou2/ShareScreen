//! Two real mutual-TLS connections, fake native painting. Never captures or displays the desktop.
mod common;
use common::*;
use sharescreen_protocol::MonitorInfo;
use sharescreen_session::{
    server::AgentServer,
    trust::TrustStore,
    video::{Packet, VideoBackend},
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
#[derive(Default)]
struct Receiver {
    prepared: Mutex<Option<String>>,
    submitted: Mutex<Option<u64>>,
    paint: AtomicBool,
    stops: Mutex<u32>,
}
impl VideoBackend for Receiver {
    fn prepare(&self, m: &MonitorInfo) -> Result<(), String> {
        *self.prepared.lock().unwrap() = Some(m.id.clone());
        self.paint.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn submit(&self, p: &Packet) -> Result<(), String> {
        *self.submitted.lock().unwrap() = Some(p.id);
        Ok(())
    }
    fn presented(&self) -> Result<Option<u64>, String> {
        Ok(if self.paint.load(Ordering::SeqCst) {
            *self.submitted.lock().unwrap()
        } else {
            None
        })
    }
    fn stats(&self) -> Option<sharescreen_protocol::VideoStats> {
        self.prepared.lock().unwrap().as_ref()?;
        Some(sharescreen_protocol::VideoStats {
            stream_id: 0,
            received_fps_milli: 30000,
            painted_fps_milli: 21000,
            decode_us: 1000,
            convert_us: 15000,
            paint_us: 4000,
            width: 1920,
            height: 1080,
            overwritten_fps_milli: 9000,
        })
    }
    fn stop(&self) -> Result<(), String> {
        *self.stops.lock().unwrap() += 1;
        *self.prepared.lock().unwrap() = None;
        Ok(())
    }
}
fn idr() -> Vec<u8> {
    vec![
        0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 1, 0, 0, 0, 1, 0x65, 1,
    ]
}
async fn wait_video(session: &Arc<sharescreen_session::session::SessionInner>, phase: &str) {
    tokio::time::timeout(Duration::from_secs(6), async {
        while session.video.status().phase != phase {
            assert!(!session.is_breaking_down(), "{}", session.status_json());
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn presentation_commit_stop_and_hidden_input_guard() {
    let mac = setup_identity("video-mac");
    let win = setup_identity("video-win");
    trust_peer(&win, &mac);
    let recorder = Arc::new(RecorderBackend::new(default_monitors()));
    let receiver = Arc::new(Receiver::default());
    // Both monitors are 1080p in this integration fixture.
    let monitors = vec![
        monitor(ID1, "Laptop", 0, 0, 1920, 1080, 100),
        monitor(ID2, "Dell", 1920, 0, 1920, 1080, 100),
    ];
    let mut limits = default_limits();
    limits.network_inventory = Some(Arc::new(sharescreen_protocol::NetworkInventory::default));
    let server = AgentServer {
        identity: win.identity.clone(),
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: recorder.clone(),
        monitors,
        limits: limits.clone(),
        video: Some(receiver.clone()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_at(listener, rx));
    let session = connect_client(&mac, &win.fp_hex, &address, limits).unwrap();
    let status = wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    assert!(status.contains("\"connected\""));
    sharescreen_session::video::prepare(&session, ID2.into()).unwrap();
    wait_video(&session, "ready").await;
    // One frame only: the channel must pick up its initial latest-slot value even before it subscribes.
    session.video.submit(1, idr()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while receiver.submitted.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        session.video.status().phase,
        "ready",
        "decode/submit alone is not presentation"
    );
    receiver.paint.store(true, Ordering::SeqCst);
    wait_video(&session, "active").await;
    assert_eq!(receiver.prepared.lock().unwrap().as_deref(), Some(ID2));
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let stats = session.diagnostics.snapshot();
            if !stats["receiver"].is_null() {
                assert_eq!(
                    stats["receiver"]["stream_id"],
                    session.video.status().stream_id
                );
                assert_eq!(stats["receiver"]["painted_fps_milli"], 21000);
                assert_eq!(stats["receiver"]["convert_us"], 15000);
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    send_json(
        &session,
        serde_json::json!({"kind":"move","monitor":ID1,"x":10,"y":10}),
    )
    .unwrap();
    assert!(
        wait_for_event(
            &recorder,
            &format!("move monitor={ID1} x=10 y=10"),
            Duration::from_secs(2)
        )
        .await
    );
    send_json(
        &session,
        serde_json::json!({"kind":"release_all","returning_to_mac":true}),
    )
    .unwrap();
    assert!(
        wait_for_event(
            &recorder,
            &format!("park monitor={ID2}"),
            Duration::from_secs(2)
        )
        .await
    );
    let events = recorder.events();
    let parked = events
        .iter()
        .rposition(|e| e == &format!("park monitor={ID2}"))
        .unwrap();
    assert_eq!(events[parked - 1], "release_all");
    let parks = events.iter().filter(|e| e.starts_with("park ")).count();
    let releases = release_count(&recorder);
    send_json(&session, serde_json::json!({"kind":"release_all"})).unwrap();
    assert!(wait_release_after(&recorder, releases, Duration::from_secs(2)).await);
    assert_eq!(
        recorder
            .events()
            .iter()
            .filter(|e| e.starts_with("park "))
            .count(),
        parks
    );
    sharescreen_session::video::stop(&session).unwrap();
    wait_video(&session, "off").await;
    assert!(receiver.prepared.lock().unwrap().is_none());
    let releases = release_count(&recorder);
    send_json(
        &session,
        serde_json::json!({"kind":"release_all","returning_to_mac":true}),
    )
    .unwrap();
    assert!(wait_release_after(&recorder, releases, Duration::from_secs(2)).await);
    assert_eq!(
        recorder
            .events()
            .iter()
            .filter(|e| e.starts_with("park "))
            .count(),
        parks
    );
    // Re-enter, then attempt to control covered Dell as Windows. Agent must reject and close session.
    sharescreen_session::video::prepare(&session, ID2.into()).unwrap();
    wait_video(&session, "ready").await;
    let releases = release_count(&recorder);
    send_json(
        &session,
        serde_json::json!({"kind":"move","monitor":ID2,"x":10,"y":10}),
    )
    .unwrap();
    assert!(wait_release_after(&recorder, releases, Duration::from_secs(3)).await);
    assert!(!recorder
        .events()
        .iter()
        .any(|e| e == &format!("move monitor={ID2} x=10 y=10")));
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}

#[tokio::test]
async fn video_grant_is_bound_to_control_peer_nonce_and_single_use() {
    let mac = setup_identity("grant-mac");
    let win = setup_identity("grant-win");
    let other = setup_identity("grant-other");
    trust_peer(&win, &mac);
    trust_peer(&win, &other);
    let recorder = Arc::new(RecorderBackend::new(default_monitors()));
    let receiver = Arc::new(Receiver::default());
    let monitors = vec![
        monitor(ID1, "Laptop", 0, 0, 1920, 1080, 100),
        monitor(ID2, "Dell", 1920, 0, 1920, 1080, 100),
    ];
    let server = AgentServer {
        identity: win.identity.clone(),
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: recorder.clone(),
        monitors,
        limits: default_limits(),
        video: Some(receiver.clone()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_at(listener, rx));
    let (mut control, nonce) = raw_tls_handshaken(&mac, &win, &address).await.unwrap();
    tokio::io::AsyncWriteExt::write_all(
        &mut control,
        &raw_envelope(
            nonce,
            2,
            sharescreen_protocol::ControlMsg::StreamPrepare {
                stream_id: 42,
                monitor: ID2.into(),
            },
        )
        .unwrap(),
    )
    .await
    .unwrap();
    let mut frames = sharescreen_session::framing::Accum::default();
    let grant = loop {
        let body = frames
            .next_frame(&mut control, Duration::from_secs(3), Duration::from_secs(2))
            .await
            .unwrap()
            .unwrap();
        if let sharescreen_protocol::ControlMsg::StreamReady { stream_id, grant } =
            sharescreen_protocol::codec::decode(&body).unwrap().payload
        {
            assert_eq!(stream_id, 42);
            break grant;
        }
    };
    for variant in ["wrong-grant", "wrong-nonce", "different-trusted-peer"] {
        let ep = if variant == "different-trusted-peer" {
            &other
        } else {
            &mac
        };
        let mut tls = raw_tls_client(ep, &win, &address).await.unwrap();
        let message = raw_envelope(
            if variant == "wrong-nonce" {
                nonce ^ 1
            } else {
                nonce
            },
            1,
            sharescreen_protocol::ControlMsg::VideoOpen {
                stream_id: 42,
                grant: if variant == "wrong-grant" {
                    "0".repeat(64)
                } else {
                    grant.clone()
                },
            },
        )
        .unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut tls, &message)
            .await
            .unwrap();
        let mut byte = [0u8; 1];
        let closed = tokio::time::timeout(
            Duration::from_secs(2),
            tokio::io::AsyncReadExt::read(&mut tls, &mut byte),
        )
        .await
        .unwrap();
        assert!(
            closed.is_err() || closed.unwrap() == 0,
            "{variant} must close"
        );
        assert!(receiver.submitted.lock().unwrap().is_none());
    }
    // Bad video handshakes must not disrupt the authenticated control connection.
    tokio::io::AsyncWriteExt::write_all(
        &mut control,
        &raw_envelope(
            nonce,
            3,
            sharescreen_protocol::ControlMsg::Heartbeat { t_ms: 1 },
        )
        .unwrap(),
    )
    .await
    .unwrap();
    let mut video = raw_tls_client(&mac, &win, &address).await.unwrap();
    let open = raw_envelope(
        nonce,
        1,
        sharescreen_protocol::ControlMsg::VideoOpen {
            stream_id: 42,
            grant: grant.clone(),
        },
    )
    .unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut video, &open)
        .await
        .unwrap();
    let mut packet = b"SSVIDEO1".to_vec();
    packet.extend_from_slice(&42u64.to_le_bytes());
    packet.extend_from_slice(&1u64.to_le_bytes());
    packet.extend_from_slice(&(idr().len() as u32).to_le_bytes());
    packet.extend_from_slice(&idr());
    tokio::io::AsyncWriteExt::write_all(&mut video, &packet)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while receiver.submitted.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let mut replay = raw_tls_client(&mac, &win, &address).await.unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut replay, &open)
        .await
        .unwrap();
    let mut byte = [0; 1];
    let closed = tokio::time::timeout(
        Duration::from_secs(2),
        tokio::io::AsyncReadExt::read(&mut replay, &mut byte),
    )
    .await
    .unwrap();
    assert!(closed.is_err() || closed.unwrap() == 0);
    tokio::io::AsyncWriteExt::write_all(
        &mut control,
        &raw_envelope(
            nonce,
            4,
            sharescreen_protocol::ControlMsg::StreamStop { stream_id: 42 },
        )
        .unwrap(),
    )
    .await
    .unwrap();
    loop {
        let body = frames
            .next_frame(&mut control, Duration::from_secs(3), Duration::from_secs(2))
            .await
            .unwrap()
            .unwrap();
        if matches!(
            sharescreen_protocol::codec::decode(&body).unwrap().payload,
            sharescreen_protocol::ControlMsg::StreamStopped { stream_id: 42 }
        ) {
            break;
        }
    }
    assert!(receiver.prepared.lock().unwrap().is_none());
    tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    cleanup(&[&mac, &win, &other]);
}

#[tokio::test]
async fn invalid_target_geometry_never_opens_a_receiver() {
    for overflow in [false, true] {
        let mac = setup_identity("role-mac");
        let win = setup_identity("role-win");
        trust_peer(&win, &mac);
        let recorder = Arc::new(RecorderBackend::new(default_monitors()));
        let receiver = Arc::new(Receiver::default());
        let mut monitors = vec![
            monitor(ID1, "Laptop", 0, 0, 1920, 1080, 100),
            monitor(ID2, "Dell", 1920, 0, 1920, 1080, 100),
        ];
        if overflow {
            monitors[1].x = i64::MAX;
        } else {
            monitors[1].width = 0;
        }
        let target = ID2;
        let server = AgentServer {
            identity: win.identity.clone(),
            trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
            backend: recorder,
            monitors,
            limits: default_limits(),
            video: Some(receiver.clone()),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (tx, rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(server.run_at(listener, rx));
        let session = connect_client(&mac, &win.fp_hex, &address, default_limits()).unwrap();
        wait_state(&session, "connected", Duration::from_secs(5))
            .await
            .unwrap();
        assert!(sharescreen_session::video::prepare(&session, target.into()).is_err());
        assert!(receiver.prepared.lock().unwrap().is_none());
        // Bypass the client convenience interface; the authoritative Agent must still reject it.
        session
            .try_enqueue(sharescreen_protocol::ControlMsg::StreamPrepare {
                stream_id: 123,
                monitor: target.into(),
            })
            .unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            while !session.is_breaking_down() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(receiver.prepared.lock().unwrap().is_none());
        tx.send(true).unwrap();
        task.await.unwrap().unwrap();
        cleanup(&[&mac, &win]);
    }
}

#[tokio::test]
async fn explicit_selection_accepts_single_laptop_unknown_role_and_high_resolution_monitors() {
    for variant in ["single-laptop", "unknown-role", "4k-multiple"] {
        let mac = setup_identity("generic-mac");
        let win = setup_identity("generic-win");
        trust_peer(&win, &mac);
        let mut target = monitor(ID1, "Any monitor", 0, 0, 1920, 1080, 125);
        target.is_internal = match variant {
            "single-laptop" => Some(true),
            "unknown-role" => None,
            _ => Some(false),
        };
        if variant == "4k-multiple" {
            target.width = 3840;
            target.height = 2160;
            target.scale = 150;
        }
        let mut monitors = vec![target];
        if variant == "4k-multiple" {
            monitors.push(monitor(ID2, "Other screen", 3840, 0, 1920, 1080, 100));
            monitors.push(monitor("third", "Third screen", 5760, 0, 1920, 1080, 100));
        }
        let receiver = Arc::new(Receiver::default());
        let server = AgentServer {
            identity: win.identity.clone(),
            trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
            backend: Arc::new(RecorderBackend::new(monitors.clone())),
            monitors,
            limits: default_limits(),
            video: Some(receiver.clone()),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (tx, rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(server.run_at(listener, rx));
        let session = connect_client(&mac, &win.fp_hex, &address, default_limits()).unwrap();
        wait_state(&session, "connected", Duration::from_secs(5))
            .await
            .unwrap();
        sharescreen_session::video::prepare(&session, ID1.into()).unwrap();
        wait_video(&session, "ready").await;
        assert_eq!(receiver.prepared.lock().unwrap().as_deref(), Some(ID1));
        tx.send(true).unwrap();
        task.await.unwrap().unwrap();
        cleanup(&[&mac, &win]);
    }
}
