mod common;
use common::*;
use sharescreen_session::{server::AgentServer, session::SessionLimits};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[tokio::test]
async fn reverse_session_is_pinned_bounded_and_releases_on_disconnect() {
    let mac = setup_identity("reverse-mac");
    let win = setup_identity("reverse-win");
    let trust = Arc::new(trust_peer(&win, &mac));
    let backend = Arc::new(RecorderBackend::default());
    let controller = Arc::new(Mutex::new(None));
    let slot = controller.clone();
    let server = AgentServer {
        identity: win.identity.clone(),
        trust,
        backend: backend.clone(),
        monitors: default_monitors(),
        video: None,
        limits: SessionLimits {
            open_controller: Some(Arc::new(move |weak, w, h| {
                assert_eq!((w, h), (1440, 900));
                *slot.lock().unwrap() = weak.upgrade();
            })),
            ..default_limits()
        },
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (stop, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(server.run_at(listener, rx));
    let target = Arc::new(RecorderBackend::default());
    let session = connect_client(
        &mac,
        &win.fp_hex,
        &addr,
        SessionLimits {
            receive_target: Some((1440, 900, target.clone())),
            ..default_limits()
        },
    )
    .unwrap();
    wait_state(&session, "connected", Duration::from_secs(4))
        .await
        .unwrap();
    assert!(session.roles.get().unwrap().receive_input);
    let sender = controller.lock().unwrap().clone().unwrap();
    let movement = |x| serde_json::json!({"kind":"move","monitor":"primary","x":x,"y":899});
    assert!(send_json(&session, movement(1)).is_err());
    assert!(send_json(&sender, movement(1440)).is_err());
    send_json(&sender, movement(1439)).unwrap();
    send_json(
        &sender,
        serde_json::json!({"kind":"key","vk":65,"down":true}),
    )
    .unwrap();
    assert!(wait_for_event(&target, "key vk=65 down", Duration::from_secs(2)).await);
    assert_eq!(release_count(&target), 0);
    send_json(&sender, serde_json::json!({"kind":"release_all"})).unwrap();
    assert!(wait_release_after(&target, 0, Duration::from_secs(2)).await);
    assert!(send_json(
        &sender,
        serde_json::json!({"kind":"key","vk":66,"down":true})
    )
    .is_err());
    send_json(&sender, movement(8)).unwrap();
    send_json(
        &sender,
        serde_json::json!({"kind":"button","button":"left","down":true}),
    )
    .unwrap();
    assert!(wait_for_event(&target, "button left down", Duration::from_secs(2)).await);
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
    assert!(wait_release_after(&target, 1, Duration::from_secs(3)).await);
    assert!(!backend.events().iter().any(|v| v.starts_with("move")));
}
