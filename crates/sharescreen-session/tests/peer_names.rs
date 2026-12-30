//! The computer name travels in the authenticated Hello and reaches the other side's status.
mod common;
use common::*;
use std::{sync::Arc, time::Duration};

#[tokio::test]
async fn the_computer_name_reaches_the_peer_through_hello() {
    let mac = setup_identity("mac-names");
    let win = setup_identity("win-names");
    trust_peer(&win, &mac);
    trust_peer(&mac, &win);
    // Both ends run in this process and share the setting, so each reports the same name.
    sharescreen_session::peer_names::set_local("  Test\u{202E} Mac\n");
    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let (addr, shutdown, server) =
        start_server(reload(&win), default_monitors(), backend, default_limits()).await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    let status: serde_json::Value = serde_json::from_str(&session.status_json()).unwrap();
    assert_eq!(status["peer_display_name"], "Test Mac");
    session.teardown(sharescreen_session::session::Phase::Disconnected { reason: None });
    shutdown.send(true).unwrap();
    server.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}
