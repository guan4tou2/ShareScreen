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
/// width, height, hot_x, hot_y, byte length
type CursorPicture = (u32, u32, u32, u32, usize);
#[derive(Default)]
struct Receiver {
    /// Behaves like the macOS receiver (host.rs Frames): JPEG-capable and also
    /// accepts 1080p30 H.264 with inter frames.
    mac_viewer: bool,
    ordered: bool,
    received: Mutex<Vec<u64>>,
    requested: Option<sharescreen_session::video::Profile>,
    prepared: Mutex<Option<String>>,
    submitted: Mutex<Option<u64>>,
    paint: AtomicBool,
    stops: Mutex<u32>,
    draws_cursor: AtomicBool,
    cursor: Mutex<Vec<(i32, i32, bool)>>,
    cursor_images: Mutex<Vec<CursorPicture>>,
    /// Simulates a decoder that was replaced and needs a key frame.
    wants_refresh: AtomicBool,
    /// What the receiver declares instead of the default for its kind.
    declared: Option<sharescreen_protocol::VideoCapabilities>,
    /// The last stream asked for a 0–255 picture.
    full_range: AtomicBool,
    /// The last stream asked for a 4:4:4 picture.
    chroma444: AtomicBool,
}
impl VideoBackend for Receiver {
    fn capabilities(&self) -> sharescreen_protocol::VideoCapabilities {
        self.declared
            .clone()
            .unwrap_or_else(|| sharescreen_protocol::VideoCapabilities::legacy(true, self.jpeg()))
    }
    fn take_refresh(&self) -> bool {
        self.wants_refresh.swap(false, Ordering::SeqCst)
    }
    fn jpeg(&self) -> bool {
        self.mac_viewer || self.requested == Some(sharescreen_session::video::JPEG)
    }
    fn prepare_profile(
        &self,
        m: &MonitorInfo,
        p: sharescreen_session::video::Profile,
    ) -> Result<(), String> {
        assert_eq!(
            p,
            self.requested
                .unwrap_or(sharescreen_session::video::STANDARD)
        );
        self.prepare(m)
    }

    fn prepare_stream(
        &self,
        m: &MonitorInfo,
        p: sharescreen_session::video::Profile,
        full_range: bool,
    ) -> Result<(), String> {
        self.full_range.store(full_range, Ordering::SeqCst);
        self.prepare_profile(m, p)
    }
    fn prepare_picture(
        &self,
        m: &MonitorInfo,
        p: sharescreen_session::video::Profile,
        full_range: bool,
        chroma444: bool,
    ) -> Result<(), String> {
        self.chroma444.store(chroma444, Ordering::SeqCst);
        self.prepare_stream(m, p, full_range)
    }
    fn prepare(&self, m: &MonitorInfo) -> Result<(), String> {
        *self.prepared.lock().unwrap() = Some(m.id.clone());
        self.paint.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn submit(&self, p: &Packet) -> Result<(), String> {
        self.received.lock().unwrap().push(p.id);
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
            cursor_received_hz_milli: 0,
            cursor_painted_hz_milli: 0,
            cursor_latency_us: 0,
            cursor_latency_max_us: 0,
            gpu_presenting: None,
        })
    }
    fn stop(&self) -> Result<(), String> {
        *self.stops.lock().unwrap() += 1;
        *self.prepared.lock().unwrap() = None;
        Ok(())
    }
    fn supports_cursor(&self) -> bool {
        self.draws_cursor.load(Ordering::SeqCst)
    }
    fn cursor(&self, x: i32, y: i32, visible: bool) {
        self.cursor.lock().unwrap().push((x, y, visible));
    }
    fn cursor_image(&self, width: u32, height: u32, hot_x: u32, hot_y: u32, bgra: &[u8]) {
        self.cursor_images
            .lock()
            .unwrap()
            .push((width, height, hot_x, hot_y, bgra.len()));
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
    // The receiver returns the frame's arrival time and the sender turns it into a queueing
    // delay, also for a stream's first frame. Its size depends on scheduling, so only its
    // presence is checked.
    tokio::time::timeout(Duration::from_secs(5), async {
        while !session.diagnostics.snapshot()["video_queue_ms"]
            .as_f64()
            .is_some_and(|ms| ms >= 0.0)
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("sender measures queueing delay from the receiver's arrival report");
    // A receiver that lost its reference frames gets a key frame request through to the sender.
    let stream = session.video.status().stream_id;
    assert!(!session.video.take_refresh(stream));
    receiver.wants_refresh.store(true, Ordering::SeqCst);
    tokio::time::timeout(Duration::from_secs(2), async {
        while !session.video.take_refresh(stream) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("sender learns that the receiver wants a key frame");
    assert!(
        !session.video.take_refresh(stream),
        "one request, one key frame"
    );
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
                inter: false,
                profile: None,
                stream_id: 42,
                monitor: ID2.into(),
                color_range: None,
                chroma: None,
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
        if let sharescreen_protocol::ControlMsg::StreamReady {
            stream_id, grant, ..
        } = sharescreen_protocol::codec::decode(&body).unwrap().payload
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
                inter: false,
                profile: None,
                stream_id: 123,
                monitor: target.into(),
                color_range: None,
                chroma: None,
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

/// Starts an agent with the given receiver, connects and opens a stream on ID2.
async fn open_stream(
    name: &str,
    receiver: Arc<Receiver>,
) -> (
    Arc<sharescreen_session::session::SessionInner>,
    tokio::sync::watch::Sender<bool>,
    tokio::task::JoinHandle<()>,
) {
    let ordered = receiver.ordered;
    let requested = receiver
        .requested
        .unwrap_or(sharescreen_session::video::STANDARD);
    let mac = setup_identity(&format!("{name}-mac"));
    let win = setup_identity(&format!("{name}-win"));
    trust_peer(&win, &mac);
    let limits = default_limits();
    let server = AgentServer {
        identity: win.identity.clone(),
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: vec![
            monitor(ID1, "Laptop", 0, 0, 1920, 1080, 100),
            monitor(ID2, "Dell", 1920, 0, 1920, 1080, 100),
        ],
        limits: limits.clone(),
        video: Some(receiver),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        let _ = server.run_at(listener, rx).await;
    });
    let session = connect_client(&mac, &win.fp_hex, &address, limits).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    sharescreen_session::video::prepare_mode(&session, ID2.into(), requested, ordered).unwrap();
    wait_video(&session, "ready").await;
    (session, tx, task)
}
async fn eventually(mut done: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cursor_overlay_reaches_a_receiver_that_announced_it() {
    use sharescreen_session::video::{send_cursor, send_cursor_image};
    let receiver = Arc::new(Receiver::default());
    receiver.draws_cursor.store(true, Ordering::SeqCst);
    let (session, stop, task) = open_stream("cursor-on", receiver.clone()).await;
    assert!(session.video.status().cursor_overlay);
    assert!(session.status_json().contains("\"cursor_overlay\":true"));

    assert!(send_cursor(&session, 960, 540, true));
    assert!(send_cursor(&session, 1919, 0, false));
    // Far outside is clamped by the sender to the accepted margin, never rejected remotely.
    assert!(send_cursor(&session, 50_000, -50_000, true));
    eventually(|| receiver.cursor.lock().unwrap().len() == 3).await;
    assert_eq!(
        *receiver.cursor.lock().unwrap(),
        vec![(960, 540, true), (1919, 0, false), (1968, -48, true)]
    );

    assert!(send_cursor_image(&session, 2, 3, 1, 2, &[7; 24]));
    assert!(send_cursor_image(
        &session,
        48,
        48,
        47,
        47,
        &[0; 48 * 48 * 4]
    ));
    eventually(|| receiver.cursor_images.lock().unwrap().len() == 2).await;
    assert_eq!(
        *receiver.cursor_images.lock().unwrap(),
        vec![(2, 3, 1, 2, 24), (48, 48, 47, 47, 9216)]
    );
    // Malformed pictures never leave the sender.
    assert!(!send_cursor_image(&session, 49, 1, 0, 0, &[0; 196]));
    assert!(!send_cursor_image(&session, 2, 2, 2, 0, &[0; 16]));
    assert!(!send_cursor_image(&session, 2, 2, 0, 0, &[0; 15]));
    assert!(!send_cursor_image(&session, 0, 2, 0, 0, &[]));

    // After the stream stops nothing more is sent, and the session is still healthy.
    sharescreen_session::video::stop(&session).unwrap();
    wait_video(&session, "off").await;
    assert!(!send_cursor(&session, 1, 1, true));
    assert!(!session.is_breaking_down());
    assert_eq!(receiver.cursor.lock().unwrap().len(), 3);
    stop.send(true).unwrap();
    let _ = task.await;
}

#[tokio::test]
async fn cursor_overlay_is_never_sent_to_a_receiver_that_did_not_announce_it() {
    let receiver = Arc::new(Receiver::default());
    let (session, stop, task) = open_stream("cursor-off", receiver.clone()).await;
    assert!(!session.video.status().cursor_overlay);
    assert!(!sharescreen_session::video::send_cursor(
        &session, 10, 10, true
    ));
    assert!(!sharescreen_session::video::send_cursor_image(
        &session, 1, 1, 0, 0, &[0; 4]
    ));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(receiver.cursor.lock().unwrap().is_empty());
    assert!(!session.is_breaking_down());
    stop.send(true).unwrap();
    let _ = task.await;
}

#[tokio::test]
async fn ordered_ip_survives_bursts_on_mutual_tls() {
    let receiver = Arc::new(Receiver {
        ordered: true,
        ..Default::default()
    });
    let (session, stop, task) = open_stream("ordered-ip", receiver.clone()).await;
    let status = session.video.status();
    assert!(status.inter);
    let p = vec![0, 0, 0, 1, 0x41, 0x88];
    assert!(session.video.submit(1, p.clone()).is_err());
    session
        .video
        .submit(
            1,
            vec![
                0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 1, 0, 0, 0, 1, 0x65, 128,
            ],
        )
        .unwrap();
    for id in 2..=60 {
        eventually(|| session.video.has_room(status.stream_id)).await;
        session.video.submit(id, p.clone()).unwrap();
    }
    eventually(|| receiver.received.lock().unwrap().len() == 60).await;
    assert_eq!(
        *receiver.received.lock().unwrap(),
        (1..=60).collect::<Vec<_>>()
    );
    sharescreen_session::video::stop(&session).unwrap();
    wait_video(&session, "off").await;
    stop.send(true).unwrap();
    let _ = task.await;
}
#[tokio::test]
async fn encrypted_hevc_profile_reaches_receiver() {
    let receiver = Arc::new(Receiver {
        requested: Some((3840, 2160, 60, true)),
        ..Default::default()
    });
    let (session, stop, task) = open_stream("hevc-4k", receiver.clone()).await;
    assert!(session.video.submit(1, idr()).is_err());
    let data = [32u8, 33, 34, 19]
        .into_iter()
        .flat_map(|n| [0, 0, 0, 1, n << 1, 1])
        .collect();
    session.video.submit(2, data).unwrap();
    eventually(|| *receiver.submitted.lock().unwrap() == Some(2)).await;
    sharescreen_session::video::stop(&session).unwrap();
    wait_video(&session, "off").await;
    stop.send(true).unwrap();
    let _ = task.await;
}

#[tokio::test]
async fn jpeg_is_negotiated_and_requires_display_ack() {
    let receiver = Arc::new(Receiver {
        requested: Some(sharescreen_session::video::JPEG),
        ..Default::default()
    });
    let (session, stop, task) = open_stream("jpeg", receiver.clone()).await;
    assert!(session.peer_jpeg.load(Ordering::SeqCst));
    assert!(session.video.submit(1, idr()).is_err());
    let mut frame = vec![255, 216, 255];
    frame.extend([1; 24]);
    assert!(session.video.submit(1, frame.clone()).is_err());
    frame.extend([255, 217]);
    session.video.submit(1, frame).unwrap();
    eventually(|| *receiver.submitted.lock().unwrap() == Some(1)).await;
    assert_eq!(session.video.status().phase, "ready");
    receiver.paint.store(true, Ordering::SeqCst);
    wait_video(&session, "active").await;
    sharescreen_session::video::stop(&session).unwrap();
    wait_video(&session, "off").await;
    stop.send(true).unwrap();
    let _ = task.await;
}

/// Mac→Mac extended desktop: the macOS receiver takes 1080p30 H.264 with inter
/// frames from a same-version Mac controller and acknowledges painted frames.
#[tokio::test]
async fn mac_receiver_accepts_low_latency_h264_from_a_mac_controller() {
    let receiver = Arc::new(Receiver {
        mac_viewer: true,
        ordered: true,
        ..Default::default()
    });
    let (session, stop, task) = open_stream("mac-to-mac", receiver.clone()).await;
    assert!(session.peer_jpeg.load(Ordering::SeqCst));
    let status = session.video.status();
    assert!(status.inter);
    session.video.submit(1, idr()).unwrap();
    let p = vec![0, 0, 0, 1, 0x41, 0x88];
    for id in 2..=10 {
        eventually(|| session.video.has_room(status.stream_id)).await;
        session.video.submit(id, p.clone()).unwrap();
    }
    eventually(|| receiver.received.lock().unwrap().len() == 10).await;
    receiver.paint.store(true, Ordering::SeqCst);
    wait_video(&session, "active").await;
    sharescreen_session::video::stop(&session).unwrap();
    wait_video(&session, "off").await;
    stop.send(true).unwrap();
    let _ = task.await;
}

/// Windows→Mac share (0.15): a Mac viewer that declares 1080p60 takes ordered H.264 at 60.
#[tokio::test]
async fn mac_viewer_that_declared_60_takes_1080p60_h264() {
    use sharescreen_protocol::frames::{RANGE_STUDIO, VIDEO_H264_INTER, VIDEO_JPEG};
    let smooth = (1920, 1080, 60, false);
    let receiver = Arc::new(Receiver {
        mac_viewer: true,
        ordered: true,
        requested: Some(smooth),
        declared: Some(sharescreen_protocol::VideoCapabilities::new(
            &[VIDEO_JPEG, VIDEO_H264_INTER],
            (1920, 1080, 60),
            &[RANGE_STUDIO],
        )),
        ..Default::default()
    });
    let (session, stop, task) = open_stream("mac-60", receiver.clone()).await;
    assert!(sharescreen_session::video::peer_allows(
        &session, smooth, true
    ));
    let status = session.video.status();
    assert!(status.inter);
    session.video.submit(1, idr()).unwrap();
    let p = vec![0, 0, 0, 1, 0x41, 0x88];
    for id in 2..=10 {
        eventually(|| session.video.has_room(status.stream_id)).await;
        session.video.submit(id, p.clone()).unwrap();
    }
    eventually(|| receiver.received.lock().unwrap().len() == 10).await;
    receiver.paint.store(true, Ordering::SeqCst);
    wait_video(&session, "active").await;
    sharescreen_session::video::stop(&session).unwrap();
    wait_video(&session, "off").await;
    stop.send(true).unwrap();
    let _ = task.await;
}

/// A Mac in "ask each time" standby: a share started after the one-minute approval window
/// still opens its video link, which belongs to the session the person allowed, and raises no
/// new request on screen.
#[tokio::test]
async fn a_share_started_after_the_approval_window_still_opens() {
    use sharescreen_protocol::frames::{RANGE_STUDIO, VIDEO_H264_INTER, VIDEO_JPEG};
    let smooth = (1920, 1080, 60, false);
    let controller = setup_identity("late-share-win");
    let viewer = setup_identity("late-share-mac");
    trust_peer(&viewer, &controller);
    let grant = Arc::new(sharescreen_session::host::Grant::standby(true));
    let receiver = Arc::new(Receiver {
        mac_viewer: true,
        ordered: true,
        requested: Some(smooth),
        declared: Some(sharescreen_protocol::VideoCapabilities::new(
            &[VIDEO_JPEG, VIDEO_H264_INTER],
            (1920, 1080, 60),
            &[RANGE_STUDIO],
        )),
        ..Default::default()
    });
    let server = AgentServer {
        identity: viewer.identity.clone(),
        trust: Arc::new(TrustStore::open(&viewer.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: vec![monitor(ID2, "Mac", 0, 0, 1920, 1080, 100)],
        limits: sharescreen_session::session::SessionLimits {
            receiver_grant: Some(grant.clone()),
            ..default_limits()
        },
        video: Some(receiver.clone()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        let _ = server.run_at(listener, rx).await;
    });
    let connect =
        || connect_client(&controller, &viewer.fp_hex, &address, default_limits()).unwrap();
    let asked = connect();
    assert!(wait_state(&asked, "error", Duration::from_secs(5))
        .await
        .is_some());
    assert_eq!(grant.pending().as_deref(), Some(controller.fp_hex.as_str()));
    assert!(grant.decide(&controller.fp_hex, true));
    let session = connect();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    grant.expire_allowances();
    sharescreen_session::video::prepare_mode(&session, ID2.into(), smooth, true).unwrap();
    wait_video(&session, "ready").await;
    session.video.submit(1, idr()).unwrap();
    eventually(|| receiver.received.lock().unwrap().len() == 1).await;
    receiver.paint.store(true, Ordering::SeqCst);
    wait_video(&session, "active").await;
    assert_eq!(grant.pending(), None, "the video link must not ask again");
    sharescreen_session::video::stop(&session).unwrap();
    tx.send(true).unwrap();
    let _ = task.await;
}

/// The macOS receiver has no HEVC or 1440p/4K path; the controller must not offer them.
#[tokio::test]
async fn mac_receiver_rejects_profiles_it_cannot_decode() {
    let mac = setup_identity("mac-only-mac");
    let peer = setup_identity("mac-only-peer");
    trust_peer(&peer, &mac);
    let limits = default_limits();
    let server = AgentServer {
        identity: peer.identity.clone(),
        trust: Arc::new(TrustStore::open(&peer.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: vec![monitor(ID2, "Mac", 0, 0, 2560, 1600, 200)],
        limits: limits.clone(),
        video: Some(Arc::new(Receiver {
            mac_viewer: true,
            ..Default::default()
        })),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        let _ = server.run_at(listener, rx).await;
    });
    let session = connect_client(&mac, &peer.fp_hex, &address, limits).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    for (profile, inter) in [
        ((1920, 1080, 30, true), true),
        ((2560, 1440, 30, false), true),
        ((1920, 1080, 60, false), true),
        (sharescreen_session::video::STANDARD, false),
    ] {
        assert!(
            sharescreen_session::video::prepare_mode(&session, ID2.into(), profile, inter).is_err(),
            "{profile:?} inter={inter} must be refused"
        );
    }
    tx.send(true).unwrap();
    let _ = task.await;
}

/// A receiver that declares no HEVC: the controller sees what it declared, HEVC is refused
/// before anything is sent, and H.264 opens. The receiver also refuses a format it did not
/// declare even when the controller asks for it anyway.
#[tokio::test]
async fn the_controller_offers_only_what_the_receiver_declared() {
    use sharescreen_protocol::frames::{VIDEO_H264_INTER, VIDEO_H264_INTRA, VIDEO_HEVC_INTER};
    let declared = sharescreen_protocol::VideoCapabilities::new(
        &[VIDEO_H264_INTRA, VIDEO_H264_INTER],
        (2560, 1440, 60),
        &["studio"],
    );
    let receiver = Arc::new(Receiver {
        declared: Some(declared.clone()),
        ordered: true,
        ..Default::default()
    });
    let mac = setup_identity("caps-mac");
    let win = setup_identity("caps-win");
    trust_peer(&win, &mac);
    let limits = default_limits();
    let server = AgentServer {
        identity: win.identity.clone(),
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: vec![monitor(ID2, "Dell", 0, 0, 2560, 1440, 100)],
        limits: limits.clone(),
        video: Some(receiver.clone()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        let _ = server.run_at(listener, rx).await;
    });
    let session = connect_client(&mac, &win.fp_hex, &address, limits).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(*session.peer_video_caps.read().unwrap(), Some(declared));
    let status: serde_json::Value = serde_json::from_str(&session.status_json()).unwrap();
    assert_eq!(status["peer_video_caps"]["codecs"][1], VIDEO_H264_INTER);
    use sharescreen_session::video::{peer_allows, prepare_mode};
    assert!(!peer_allows(&session, (2560, 1440, 60, true), true));
    assert!(prepare_mode(&session, ID2.into(), (2560, 1440, 60, true), true).is_err());
    assert!(!peer_allows(&session, (3840, 2160, 30, false), true));
    assert!(peer_allows(&session, (2560, 1440, 60, false), true));
    // A controller that ignores the declaration is refused by the receiver itself.
    session
        .peer_video_caps
        .write()
        .unwrap()
        .as_mut()
        .unwrap()
        .codecs
        .push(VIDEO_HEVC_INTER.into());
    prepare_mode(&session, ID2.into(), (1920, 1080, 30, true), true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !session.is_breaking_down() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the receiver refuses HEVC it did not declare");
    assert!(receiver.prepared.lock().unwrap().is_none());
    tx.send(true).unwrap();
    let _ = task.await;
}

/// A receiver that declares any size and full range gets a 1920×1200 picture in 0–255 for a
/// 16:10 screen; a controller never asks for full range from one that did not declare it.
#[tokio::test]
async fn a_16_by_10_screen_gets_its_own_size_in_full_range() {
    use sharescreen_protocol::frames::{RANGE_FULL, RANGE_STUDIO, VIDEO_H264_INTER};
    let declared = sharescreen_protocol::VideoCapabilities::new(
        &[VIDEO_H264_INTER],
        (3840, 2160, 60),
        &[RANGE_STUDIO, RANGE_FULL],
    )
    .with_any_aspect();
    let receiver = Arc::new(Receiver {
        declared: Some(declared.clone()),
        ordered: true,
        requested: Some((1920, 1200, 60, false)),
        ..Default::default()
    });
    let mac = setup_identity("aspect-mac");
    let win = setup_identity("aspect-win");
    trust_peer(&win, &mac);
    let limits = default_limits();
    let server = AgentServer {
        identity: win.identity.clone(),
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: vec![monitor(ID2, "Dell", 0, 0, 1920, 1200, 100)],
        limits: limits.clone(),
        video: Some(receiver.clone()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        let _ = server.run_at(listener, rx).await;
    });
    let session = connect_client(&mac, &win.fp_hex, &address, limits).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    use sharescreen_session::video::{peer_allows, prepare_stream};
    assert!(peer_allows(&session, (1920, 1200, 60, false), true));
    assert!(!peer_allows(&session, (1920, 1200, 60, true), true));
    // Without "full" in the declaration the controller refuses before sending anything.
    let saved = session.peer_video_caps.read().unwrap().clone();
    session
        .peer_video_caps
        .write()
        .unwrap()
        .as_mut()
        .unwrap()
        .color_ranges
        .retain(|r| r != RANGE_FULL);
    assert!(prepare_stream(&session, ID2.into(), (1920, 1200, 60, false), true, true).is_err());
    *session.peer_video_caps.write().unwrap() = saved;
    prepare_stream(&session, ID2.into(), (1920, 1200, 60, false), true, true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while receiver.prepared.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the receiver prepares the 16:10 stream");
    assert!(receiver.full_range.load(Ordering::SeqCst));
    tx.send(true).unwrap();
    let _ = task.await;
}

/// HEVC 4:4:4 goes only to a receiver that declared `hevc_444`, only as ordered HEVC, and the
/// receiver is told to expect 4:4:4.
#[tokio::test]
async fn a_receiver_that_declared_444_gets_a_444_stream() {
    use sharescreen_protocol::frames::{RANGE_STUDIO, VIDEO_HEVC_444, VIDEO_HEVC_INTER};
    let declared = sharescreen_protocol::VideoCapabilities::new(
        &[VIDEO_HEVC_INTER, VIDEO_HEVC_444],
        (3840, 2160, 60),
        &[RANGE_STUDIO],
    );
    let receiver = Arc::new(Receiver {
        declared: Some(declared),
        ordered: true,
        requested: Some((1920, 1080, 60, true)),
        ..Default::default()
    });
    let mac = setup_identity("sharp-mac");
    let win = setup_identity("sharp-win");
    trust_peer(&win, &mac);
    let limits = default_limits();
    let server = AgentServer {
        identity: win.identity.clone(),
        trust: Arc::new(TrustStore::open(&win.dir).unwrap()),
        backend: Arc::new(RecorderBackend::new(default_monitors())),
        monitors: vec![monitor(ID2, "Dell", 0, 0, 1920, 1080, 100)],
        limits: limits.clone(),
        video: Some(receiver.clone()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        let _ = server.run_at(listener, rx).await;
    });
    let session = connect_client(&mac, &win.fp_hex, &address, limits).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    use sharescreen_session::video::prepare_picture;
    // H.264 or independent frames cannot carry 4:4:4.
    assert!(prepare_picture(
        &session,
        ID2.into(),
        (1920, 1080, 60, false),
        true,
        false,
        true
    )
    .is_err());
    assert!(prepare_picture(
        &session,
        ID2.into(),
        (1920, 1080, 60, true),
        false,
        false,
        true
    )
    .is_err());
    // Without "hevc_444" in the declaration the controller refuses before sending anything.
    let saved = session.peer_video_caps.read().unwrap().clone();
    session
        .peer_video_caps
        .write()
        .unwrap()
        .as_mut()
        .unwrap()
        .codecs
        .retain(|c| c != VIDEO_HEVC_444);
    assert!(prepare_picture(
        &session,
        ID2.into(),
        (1920, 1080, 60, true),
        true,
        false,
        true
    )
    .is_err());
    *session.peer_video_caps.write().unwrap() = saved;
    prepare_picture(
        &session,
        ID2.into(),
        (1920, 1080, 60, true),
        true,
        false,
        true,
    )
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while receiver.prepared.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the receiver prepares the 4:4:4 stream");
    assert!(receiver.chroma444.load(Ordering::SeqCst));
    tx.send(true).unwrap();
    let _ = task.await;
}
