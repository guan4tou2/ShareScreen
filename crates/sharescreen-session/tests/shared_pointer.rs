//! Real mutual-TLS session: the controller shares its pointer, the agent's own input arrives
//! at the controller, and stops arriving when sharing ends.
mod common;
use common::*;
use sharescreen_protocol::{MouseButton, SharedInput};
use sharescreen_session::session::SessionInner;
use std::{
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

async fn connect(
    name: &str,
    shared_input: bool,
) -> (
    Arc<SessionInner>,
    Arc<SessionInner>,
    tokio::sync::watch::Sender<bool>,
) {
    let mac = setup_identity(&format!("{name}-mac"));
    let win = setup_identity(&format!("{name}-win"));
    trust_peer(&win, &mac);
    let slot = Arc::new(Mutex::new(Weak::new()));
    let mut limits = default_limits();
    limits.workspace = Some(slot.clone());
    limits.shared_input = shared_input;
    let (addr, stop, _task) = start_server(
        reload(&win),
        default_monitors(),
        Arc::new(RecorderBackend::new(default_monitors())),
        limits,
    )
    .await;
    let session = connect_client(&mac, &win.fp_hex, &addr, default_limits()).unwrap();
    wait_state(&session, "connected", Duration::from_secs(5))
        .await
        .unwrap();
    eventually("agent session", || slot.lock().unwrap().upgrade().is_some()).await;
    let agent = slot.lock().unwrap().upgrade().unwrap();
    (session, agent, stop)
}

#[tokio::test]
async fn the_agents_own_input_reaches_the_controller_only_while_shared() {
    let (mac, win, stop) = connect("shared-on", true).await;
    // Not shared yet: the agent keeps its input.
    assert_eq!(win.shared.pointer(), None);
    assert!(!win.shared.send(&win, SharedInput::Move { dx: 1, dy: 1 }));

    assert!(mac.shared.announce(&mac, true, false));
    eventually("pointer on the Mac", || win.shared.pointer() == Some(false)).await;
    for input in [
        SharedInput::Move { dx: 5, dy: -2 },
        SharedInput::Move { dx: 5, dy: -2 },
        SharedInput::Button {
            button: MouseButton::Left,
            down: true,
        },
        SharedInput::Key {
            vk: 0xA2,
            down: true,
        },
        SharedInput::Scroll { dx: 0, dy: 120 },
    ] {
        assert!(win.shared.send(&win, input));
    }
    let mut got = Vec::new();
    eventually("input at the Mac", || {
        got.extend(mac.shared.drain());
        got.len() >= 4
    })
    .await;
    assert_eq!(got[got.len() - 3..], [[2, 0, 1], [3, 0xA2, 1], [4, 0, 120]]);
    let moved: i64 = got[..got.len() - 3].iter().map(|e| e[1]).sum();
    assert_eq!(moved, 10);

    assert!(mac.shared.announce(&mac, true, true));
    eventually("pointer on Windows", || win.shared.pointer() == Some(true)).await;
    assert!(mac.shared.announce(&mac, false, false));
    eventually("sharing ended", || win.shared.pointer().is_none()).await;
    assert!(!win.shared.send(&win, SharedInput::Move { dx: 1, dy: 1 }));
    let status: serde_json::Value = serde_json::from_str(&mac.status_json()).unwrap();
    assert_eq!(status["state"], "connected");
    let _ = stop.send(true);
}

#[tokio::test]
async fn an_agent_that_does_not_take_part_is_never_asked() {
    let (mac, win, stop) = connect("shared-off", false).await;
    assert!(!mac.shared.announce(&mac, true, false));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(win.shared.pointer(), None);
    let _ = stop.send(true);
}
