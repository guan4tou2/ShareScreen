//! Workspace commands from the controller (display-mode access and the arrangement), and the
//! refusal of the 0.14 two-way "desk" invitation. Two-way input during a connection is the
//! shared pointer since 0.15; an older controller that still invites gets an immediate close,
//! so it shows the invitation as ended and the connection stays.
use crate::session::SessionInner;
use sharescreen_protocol::ControlMsg;

/// `DeskEvent` data meaning the desk closed.
const CLOSED: [i32; 3] = [7, 0, 0];

/// A 0.14 controller invited this receiver to its desk: answer that it closed.
pub(crate) fn refuse(
    s: &SessionInner,
    epoch: u64,
    edges: &[(String, i32, i32, i32)],
) -> Result<(), String> {
    if !s.roles.get().is_some_and(|r| r.receive_input) {
        return Err("desk-role".into());
    }
    // An empty grant withdraws an invitation; nothing is open to close.
    if edges.is_empty() {
        return Ok(());
    }
    s.try_enqueue(ControlMsg::DeskEvent {
        epoch,
        data: CLOSED,
    })
    .map_err(|e| e.to_string())
}

pub(crate) fn command(s: &SessionInner, action: i32, json: &str) -> Result<(), String> {
    if !s.roles.get().is_some_and(|r| r.send_input) || s.is_breaking_down() {
        return Err("desk-role".into());
    }
    if action == 5 && s.workspace_access.load(std::sync::atomic::Ordering::SeqCst) {
        let (revision, layout): (u64, String) =
            serde_json::from_str(json).map_err(|_| "layout-json")?;
        if layout.len() > 6000 {
            return Err("layout-size".into());
        }
        return s
            .try_enqueue(ControlMsg::WorkspaceLayout { revision, layout })
            .map_err(|e| e.to_string());
    }
    if matches!(action, 3 | 4) && s.roles.get().is_some_and(|r| r.send_video) {
        let enabled = action == 3;
        s.workspace_access
            .store(enabled, std::sync::atomic::Ordering::SeqCst);
        s.workspace_request
            .store(0, std::sync::atomic::Ordering::SeqCst);
        return s
            .try_enqueue(ControlMsg::WorkspaceAccess { enabled })
            .map_err(|e| e.to_string());
    }
    Err("desk-removed".into())
}

#[cfg(test)]
mod workspace_tests {
    use super::*;
    use crate::session::dispatch_body;
    use sharescreen_protocol::roles::Offer;
    use std::sync::atomic::Ordering;
    #[test]
    fn workspace_request_requires_access_and_is_consumed_once() {
        let a = SessionInner::new("mac".into(), 12, Default::default(), None, None);
        let b = SessionInner::new("win".into(), 12, Default::default(), None, None);
        a.roles.set(Offer::controller(false)).unwrap();
        b.roles.set(Offer::receiver(true, true, false)).unwrap();
        let body = |peer: &SessionInner, msg| {
            let frame = peer.envelope_for(msg).unwrap();
            sharescreen_protocol::codec::split_frame(&frame)
                .unwrap()
                .unwrap()
        };
        let send = || {
            dispatch_body(
                &a,
                &body(&b, ControlMsg::WorkspaceRequest { action: 2 }),
                true,
            )
            .unwrap()
        };
        let read = || {
            serde_json::from_str::<serde_json::Value>(&a.status_json()).unwrap()
                ["workspace_request"]
                .as_u64()
                .unwrap()
        };
        let grant = |action| {
            command(&a, action, "null").unwrap();
            let msg = a
                .outbound_rx
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .try_recv()
                .unwrap();
            dispatch_body(&b, &body(&a, msg), false).unwrap();
        };
        send();
        assert_eq!(read(), 0);
        dispatch_body(
            &a,
            &body(&b, ControlMsg::WorkspaceRequest { action: 3 }),
            true,
        )
        .unwrap();
        // 3 asked for the 0.14 two-way invitation, which the shared pointer replaced.
        assert_eq!(read(), 0);
        assert!(!a.workspace_access.load(Ordering::SeqCst));
        let propose = || {
            dispatch_body(
                &a,
                &body(
                    &b,
                    ControlMsg::WorkspaceEdit {
                        revision: 42,
                        positions: vec![[0, 0], [1920, 0]],
                    },
                ),
                true,
            )
            .unwrap()
        };
        propose();
        assert!(a.workspace_edit.lock().unwrap().is_none());
        grant(3);
        propose();
        let snapshot = || serde_json::from_str::<serde_json::Value>(&a.status_json()).unwrap();
        assert_eq!(snapshot()["workspace_edit"]["revision"], 42);
        assert!(snapshot()["workspace_edit"].is_null());
        assert!(b.workspace_access.load(Ordering::SeqCst));
        send();
        assert_eq!(read(), 2);
        assert_eq!(read(), 0);
        grant(4);
        assert!(!b.workspace_access.load(Ordering::SeqCst));
        send();
        assert_eq!(read(), 0);
    }
}
