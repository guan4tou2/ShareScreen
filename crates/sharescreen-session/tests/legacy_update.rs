//! 0.15 removed in-app updates from the paired Mac. A 0.14 controller still sends UpdateOffer and
//! UpdateChunk to an agent it believes takes them: the agent ignores them and the session stays up.
mod common;
use common::*;
use sharescreen_protocol::frames::ControlMsg;
use std::{sync::Arc, time::Duration};

#[tokio::test]
async fn update_messages_from_an_older_controller_are_ignored() {
    let mac = setup_identity("legacy-update-mac");
    let win = setup_identity("legacy-update-win");
    trust_peer(&win, &mac);
    let (addr, stop, _task) = start_server(
        reload(&win),
        default_monitors(),
        Arc::new(RecorderBackend::new(default_monitors())),
        default_limits(),
    )
    .await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    session
        .try_enqueue(ControlMsg::UpdateOffer {
            version: "0.14.10".into(),
            build: "200-ba9876543210".into(),
            size: 1024,
            sha256: "0".repeat(64),
        })
        .unwrap();
    session
        .try_enqueue(ControlMsg::UpdateChunk {
            index: 0,
            count: 1,
            data: vec![1, 2, 3],
        })
        .unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    let status: serde_json::Value = serde_json::from_str(&session.status_json()).unwrap();
    assert_eq!(status["state"], "connected", "{status}");
    assert!(status.get("update").is_none());
    let _ = stop.send(true);
}
