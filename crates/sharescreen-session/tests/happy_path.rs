//! 正常握手與完整輸入流程（status JSON、monitors、所有輸入種類）。
mod common;

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use sharescreen_session::backend::RecorderBackend;
use sharescreen_session::session::Phase;

use common::*;

#[tokio::test]
async fn happy_path_handshake_and_input() {
    let mac = setup_identity("mac-happy");
    let win = setup_identity("win-happy");
    trust_peer(&win, &mac);
    let _ = trust_peer(&mac, &win);

    let monitors = default_monitors();
    let backend = Arc::new(RecorderBackend::new(monitors.clone()));
    let (addr, shutdown, server_task) =
        start_server(reload(&win), monitors, backend.clone(), default_limits()).await;

    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    let status = wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .expect("session never connected");
    let v: serde_json::Value = serde_json::from_str(&status).unwrap();
    assert_eq!(v["state"], json!("connected"));
    assert_eq!(v["peer_fingerprint"], json!(win.fp_hex));
    assert_eq!(v["error"], serde_json::Value::Null);
    assert_eq!(v["monitors"].as_array().unwrap().len(), 2);
    assert_eq!(v["monitors"][0]["width"], json!(1920));
    assert_eq!(v["monitors"][0]["scale"], json!(100));
    assert_eq!(v["monitors"][1]["scale"], json!(150));
    assert_eq!(v["monitors"][1]["id"], json!(ID2));

    // 輸入順序契約：先 move 選取
    assert!(
        send_json(
            &session,
            json!({"kind":"move","monitor":ID1,"x":640,"y":360})
        )
        .is_ok(),
        "move failed: {:?}",
        send_json(
            &session,
            json!({"kind":"move","monitor":ID1,"x":640,"y":360})
        )
    );
    assert!(send_json(
        &session,
        json!({"kind":"button","button":"left","down":true})
    )
    .is_ok());
    assert!(send_json(&session, json!({"kind":"key","vk":65,"down":true})).is_ok());
    assert!(send_json(&session, json!({"kind":"key","vk":65,"down":false})).is_ok());
    assert!(send_json(
        &session,
        json!({"kind":"button","button":"left","down":false})
    )
    .is_ok());
    assert!(send_json(
        &session,
        json!({"kind":"scroll","horizontal":false,"delta":120})
    )
    .is_ok());
    assert!(send_json(
        &session,
        json!({"kind":"scroll","horizontal":true,"delta":-120})
    )
    .is_ok());
    assert!(send_json(&session, json!({"kind":"release_all"})).is_ok());

    for token in [
        format!("move monitor={ID1} x=640 y=360"),
        "button left down".into(),
        "key vk=65 down".into(),
        "key vk=65 up".into(),
        "button left up".into(),
        "scroll vertical delta=120".into(),
        "scroll horizontal delta=-120".into(),
        "release_all".into(),
    ] {
        assert!(
            wait_for_event(&backend, &token, Duration::from_secs(3)).await,
            "missing recorder event: {token}"
        );
    }

    // client 停止 → server 釋放（release_all 已記錄）
    let releases = release_count(&backend);
    session.teardown(Phase::Disconnected {
        reason: Some("stopped".into()),
    });
    assert!(
        wait_release_after(&backend, releases, Duration::from_secs(2)).await,
        "client stop must release remote inputs"
    );

    shutdown.send(true).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), server_task)
        .await
        .unwrap()
        .unwrap();
    cleanup(&[&mac, &win]);
}

/// A 0.14 controller may still invite this receiver to its two-way desk. 0.15 answers that the
/// desk closed and keeps the connection; input keeps flowing.
#[tokio::test]
async fn an_old_desk_invitation_is_closed_and_the_connection_stays() {
    use sharescreen_protocol::ControlMsg;
    let mac = setup_identity("mac-desk");
    let win = setup_identity("win-desk");
    trust_peer(&win, &mac);
    trust_peer(&mac, &win);
    let monitors = default_monitors();
    let backend = Arc::new(RecorderBackend::new(monitors.clone()));
    let (addr, shutdown, server) =
        start_server(reload(&win), monitors, backend.clone(), default_limits()).await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    session
        .try_enqueue(ControlMsg::DeskGrant {
            epoch: 1,
            edges: vec![(ID1.into(), 0, 0, 100)],
        })
        .unwrap();
    session
        .try_enqueue(ControlMsg::DeskPause {
            epoch: 1,
            landing: None,
        })
        .unwrap();
    send_json(
        &session,
        json!({"kind":"move","monitor":ID1,"x":640,"y":360}),
    )
    .unwrap();
    assert!(
        wait_for_event(
            &backend,
            &format!("move monitor={ID1} x=640 y=360"),
            Duration::from_secs(3)
        )
        .await
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    let status: serde_json::Value = serde_json::from_str(&session.status_json()).unwrap();
    assert_eq!(status["state"], json!("connected"));
    session.teardown(Phase::Disconnected { reason: None });
    shutdown.send(true).unwrap();
    server.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}
