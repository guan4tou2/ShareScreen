//! Typed input entry points (the event tap's hot path): the same events as the JSON entry,
//! without JSON, with a status code instead of a string.
mod common;

use std::ffi::CString;
use std::sync::Arc;
use std::time::Duration;

use sharescreen_session::backend::RecorderBackend;
use sharescreen_session::ffi::{
    ss_session_send_button, ss_session_send_key, ss_session_send_move, ss_session_send_scroll,
    SEND_INVALID, SEND_NOT_CONNECTED, SEND_OK, SEND_REFUSED,
};
use sharescreen_session::session::{Phase, SessionInner};

use common::*;

#[test]
fn a_null_handle_or_invalid_argument_is_refused_without_a_string() {
    let null = std::ptr::null_mut();
    let monitor = CString::new(ID1).unwrap();
    unsafe {
        assert_eq!(
            ss_session_send_move(null, monitor.as_ptr(), 1, 1),
            SEND_INVALID
        );
        assert_eq!(
            ss_session_send_move(null, std::ptr::null(), 1, 1),
            SEND_INVALID
        );
        assert_eq!(ss_session_send_button(null, 0, true), SEND_INVALID);
        assert_eq!(ss_session_send_key(null, 65, true), SEND_INVALID);
        assert_eq!(ss_session_send_scroll(null, false, 120), SEND_INVALID);
    }
}

#[tokio::test]
async fn typed_events_reach_the_receiver_in_order() {
    let mac = setup_identity("mac-typed");
    let win = setup_identity("win-typed");
    trust_peer(&win, &mac);
    let _ = trust_peer(&mac, &win);
    let monitors = default_monitors();
    let backend = Arc::new(RecorderBackend::new(monitors.clone()));
    let (addr, shutdown, server_task) =
        start_server(reload(&win), monitors, backend.clone(), default_limits()).await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    // Borrowed the way ss_session_connect hands it to Swift; inner_of never drops it.
    let handle = Arc::as_ptr(&session) as *mut SessionInner;
    let monitor = CString::new(ID1).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .expect("session never connected");

    unsafe {
        // A key before any move has no target monitor yet.
        assert_eq!(ss_session_send_key(handle, 65, true), SEND_REFUSED);
        assert_eq!(
            ss_session_send_move(handle, monitor.as_ptr(), 640, 360),
            SEND_OK
        );
        assert_eq!(ss_session_send_button(handle, 0, true), SEND_OK);
        assert_eq!(ss_session_send_key(handle, 65, true), SEND_OK);
        assert_eq!(ss_session_send_key(handle, 65, false), SEND_OK);
        assert_eq!(ss_session_send_button(handle, 0, false), SEND_OK);
        assert_eq!(ss_session_send_button(handle, 2, true), SEND_INVALID);
        assert_eq!(ss_session_send_scroll(handle, false, 120), SEND_OK);
        assert_eq!(ss_session_send_scroll(handle, true, -120), SEND_OK);
    }
    for token in [
        format!("move monitor={ID1} x=640 y=360"),
        "button left down".into(),
        "key vk=65 down".into(),
        "key vk=65 up".into(),
        "button left up".into(),
        "scroll vertical delta=120".into(),
        "scroll horizontal delta=-120".into(),
    ] {
        assert!(
            wait_for_event(&backend, &token, Duration::from_secs(3)).await,
            "missing recorder event: {token}"
        );
    }

    session.teardown(Phase::Disconnected {
        reason: Some("stopped".into()),
    });
    assert_eq!(
        unsafe { ss_session_send_move(handle, monitor.as_ptr(), 1, 1) },
        SEND_NOT_CONNECTED
    );
    shutdown.send(true).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), server_task)
        .await
        .unwrap()
        .unwrap();
    cleanup(&[&mac, &win]);
}
