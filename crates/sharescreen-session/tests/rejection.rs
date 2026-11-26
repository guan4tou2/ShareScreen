//! 未知 peer／指紋錯誤拒絕。
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use serde_json::json;

#[tokio::test]
async fn unknown_peer_is_rejected_at_handshake() {
    let mac = setup_identity("mac-rej");
    let win = setup_identity("win-rej");
    let stranger = setup_identity("stranger-rej");
    // Win 只信任 mac；stranger 未被信任（mutual TLS 會被拒）
    trust_peer(&win, &mac);

    let monitors = default_monitors();
    let backend = Arc::new(RecorderBackend::new(monitors.clone()));
    let (addr, shutdown, server_task) =
        start_server(reload(&win), monitors, backend.clone(), default_limits()).await;

    // stranger 連線：server verifier 拒絕 → client 握手失敗
    let result = sharescreen_session::client::connect(
        stranger.identity.clone(),
        {
            let mut pins = std::collections::HashSet::new();
            pins.insert(sharescreen_session::trust::hex_to_32(&win.fp_hex).unwrap());
            pins
        },
        &addr,
        default_limits(),
    )
    .unwrap();
    let status = wait_state(&result, "x-never", Duration::from_secs(6))
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_str(&status).unwrap();
    assert_eq!(v["state"], json!("error"), "{status}");
    assert!(backend.events().is_empty(), "rejected peer must not inject");

    shutdown.send(true).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), server_task)
        .await
        .unwrap()
        .unwrap();
    cleanup(&[&mac, &win, &stranger]);
}

#[tokio::test]
async fn connect_without_trust_fails_immediately() {
    let mac = setup_identity("mac-notrust");
    let win = setup_identity("win-notrust");
    // mac 未 trust 任何對端
    let identity = mac.identity.clone();
    let result = sharescreen_session::client::connect(
        identity,
        std::collections::HashSet::new(), // 無信任
        "127.0.0.1:1",
        default_limits(),
    );
    assert!(result.is_err(), "no trusted peer must fail immediately");
    cleanup(&[&mac, &win]);
}
