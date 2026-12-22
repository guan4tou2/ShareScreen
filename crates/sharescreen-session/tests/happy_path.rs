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

#[tokio::test]
async fn desk_round_trip_preserves_forward_channel() {
    use sharescreen_protocol::ControlMsg;
    use sharescreen_session::ffi::{ss_desk_command, ss_desk_read};
    use std::ffi::CString;
    let mac = setup_identity("mac-desk");
    let win = setup_identity("win-desk");
    trust_peer(&win, &mac);
    trust_peer(&mac, &win);
    let monitors = default_monitors();
    let backend = Arc::new(RecorderBackend::new(monitors.clone()));
    let mut limits = default_limits();
    let sequence = [
        [6, 0, 0],
        [5, 0, 25],
        [1, -15, 4],
        [3, 65, 1],
        [3, 65, 0],
        [0, 0, 0],
    ];
    let (ready, mut rx) = tokio::sync::mpsc::channel(1);
    limits.open_desk = Some(Arc::new(move |weak, epoch, strips| {
        assert_eq!(strips[0][4..], [0, 0, 100]);
        let s = weak.upgrade().unwrap();
        for data in sequence {
            s.try_enqueue(ControlMsg::DeskEvent { epoch, data })
                .unwrap()
        }
        ready.try_send((s, epoch)).unwrap();
    }));
    let (addr, shutdown, server) =
        start_server(reload(&win), monitors, backend.clone(), limits).await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    let handle = Arc::as_ptr(&session).cast_mut();
    let call = |action, value: serde_json::Value| {
        let text = CString::new(value.to_string()).unwrap();
        assert_eq!(unsafe { ss_desk_command(handle, action, text.as_ptr()) }, 1);
    };
    call(1, json!([[ID1, 0, 0, 100]]));
    let (peer, epoch) = tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await
        .unwrap()
        .unwrap();
    let mut received = Vec::<[i32; 3]>::new();
    let mut batch = [[0; 3]; 256];
    assert_eq!(
        unsafe { ss_desk_read(handle, batch.as_mut_ptr().cast(), 767) },
        -1
    );
    for _ in 0..150 {
        let count = unsafe { ss_desk_read(handle, batch.as_mut_ptr().cast(), 768) };
        assert!((0..=256).contains(&count));
        received.extend_from_slice(&batch[..count as usize]);
        if received.len() >= sequence.len() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(received, sequence);
    call(2, json!([ID1, 50, 75]));
    call(0, json!(null));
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
    assert!(!peer.desk.active(epoch));
    assert_eq!(peer.desk.take_pause(epoch), Some(Some([50, 75])));
    session.teardown(Phase::Disconnected { reason: None });
    shutdown.send(true).unwrap();
    server.await.unwrap().unwrap();
    cleanup(&[&mac, &win]);
}
