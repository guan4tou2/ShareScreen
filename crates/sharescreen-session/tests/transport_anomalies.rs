//! 過長 frame、半包超時（watchdog 不被凍結）。
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;

#[tokio::test]
async fn oversized_frame_is_rejected_and_releases() {
    let mac = setup_identity("mac-big");
    let win = setup_identity("win-big");
    trust_peer(&win, &mac);
    trust_peer(&mac, &win);

    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let (addr, shutdown, server_task) = start_server(
        reload(&win),
        default_monitors(),
        backend.clone(),
        default_limits(),
    )
    .await;

    let (mut tls, _nonce) = raw_tls_handshaken(&mac, &win, &addr)
        .await
        .expect("handshake");

    let releases = release_count(&backend);
    let mut oversized = Vec::new();
    oversized.extend_from_slice(&(0x200000u32).to_le_bytes()); // 2MiB > MAX_FRAME
    oversized.extend_from_slice(&[0u8; 16]);
    tokio::io::AsyncWriteExt::write_all(&mut tls, &oversized)
        .await
        .unwrap();
    tokio::io::AsyncWriteExt::flush(&mut tls).await.unwrap();

    // server teardown → release all
    assert!(
        wait_release_after(&backend, releases, Duration::from_secs(5)).await,
        "oversized frame must teardown + release"
    );
    shutdown.send(true).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), server_task)
        .await
        .unwrap();
    cleanup(&[&mac, &win]);
    let _ = &mut tls;
}

#[tokio::test]
async fn partial_frame_silence_times_out_and_releases() {
    let mac = setup_identity("mac-half");
    let win = setup_identity("win-half");
    trust_peer(&win, &mac);
    trust_peer(&mac, &win);

    let backend = Arc::new(RecorderBackend::new(default_monitors()));
    let (addr, shutdown, server_task) = start_server(
        reload(&win),
        default_monitors(),
        backend.clone(),
        default_limits(),
    )
    .await;

    // raw client：握手後送半個 header 然後靜默
    let (mut tls, _nonce) = raw_tls_handshaken(&mac, &win, &addr).await.unwrap();
    let releases = release_count(&backend);
    tokio::io::AsyncWriteExt::write_all(&mut tls, &[0x02, 0x00])
        .await
        .unwrap();
    tokio::io::AsyncWriteExt::flush(&mut tls).await.unwrap();

    // heartbeat_timeout = 3s；server 應在讀取 deadline 撤租並釋放
    assert!(
        wait_release_after(&backend, releases, Duration::from_secs(6)).await,
        "half-open silence must trigger watchdog + release"
    );
    shutdown.send(true).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), server_task)
        .await
        .unwrap();
    cleanup(&[&mac, &win]);
}
