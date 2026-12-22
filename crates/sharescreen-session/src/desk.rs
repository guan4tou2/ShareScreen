//! Session-local, opt-in foreground control. Never changes the negotiated input role.
use crate::session::SessionInner;
use sharescreen_protocol::ControlMsg;
use std::sync::{Arc, Mutex, Weak};

pub type Open = Arc<dyn Fn(Weak<SessionInner>, u64, Vec<[i32; 7]>) + Send + Sync>;
type Edge = (String, i32, i32, i32);
#[derive(Default)]
pub struct Desk(Mutex<State>);
#[derive(Default)]
struct State {
    epoch: u64,
    enabled: bool,
    edges: Vec<Edge>,
    events: Vec<[i32; 3]>,
    pause: Option<Option<[i32; 2]>>,
    accepted: bool,
    focused: bool,
}

fn geometry(s: &SessionInner, id: &str) -> Result<[i32; 4], String> {
    let m = s
        .monitors()
        .into_iter()
        .find(|m| m.id == id)
        .ok_or("desk-monitor")?;
    if s.video.blocked_monitor().as_deref() == Some(id)
        || !(-1000000..=1000000).contains(&m.x)
        || !(-1000000..=1000000).contains(&m.y)
        || !(64..=32768).contains(&m.width)
        || !(64..=32768).contains(&m.height)
    {
        return Err("desk-bounds".into());
    }
    Ok([m.x as _, m.y as _, m.width as _, m.height as _])
}
fn validate(s: &SessionInner, edges: &[Edge]) -> Result<Vec<[i32; 7]>, String> {
    if edges.len() > 32 {
        return Err("desk-count".into());
    }
    edges
        .iter()
        .map(|(id, side, start, end)| {
            let [x, y, w, h] = geometry(s, id)?;
            if !(0..=3).contains(side)
                || *start < 0
                || start >= end
                || *end > if *side < 2 { h } else { w }
            {
                return Err("desk-edge".into());
            }
            Ok([x, y, w, h, *side, *start, *end])
        })
        .collect()
}
pub fn open(s: &Arc<SessionInner>, epoch: u64, edges: Vec<Edge>) -> Result<(), String> {
    if !s.roles.get().is_some_and(|r| r.receive_input) {
        return Err("desk-role".into());
    }
    let mut state = s.desk.0.lock().unwrap();
    if edges.is_empty() {
        if state.epoch == epoch {
            state.enabled = false
        }
        return Ok(());
    }
    if epoch <= state.epoch || state.enabled {
        return Err("desk-epoch".into());
    }
    let Some(open) = &s.limits.open_desk else {
        drop(state);
        return s
            .try_enqueue(ControlMsg::DeskEvent {
                epoch,
                data: [7, 0, 0],
            })
            .map_err(|e| e.to_string());
    };
    let strips = validate(s, &edges)?;
    *state = State {
        epoch,
        enabled: true,
        edges,
        ..Default::default()
    };
    drop(state);
    open(Arc::downgrade(s), epoch, strips);
    Ok(())
}
pub fn pause(
    s: &SessionInner,
    epoch: u64,
    landing: Option<(String, i32, i32)>,
) -> Result<(), String> {
    let mut state = s.desk.0.lock().unwrap();
    if state.enabled && state.epoch == epoch {
        state.pause = Some(if let Some((id, x, y)) = landing {
            let [ox, oy, w, h] = geometry(s, &id)?;
            if !(0..w).contains(&x) || !(0..h).contains(&y) {
                return Err("desk-landing".into());
            }
            Some([ox + x, oy + y])
        } else {
            None
        });
    }
    Ok(())
}
impl Desk {
    /// Never cancel a later invitation from a stale UI snapshot.
    pub fn invitation(&self) -> Option<(u64, bool)> {
        let st = self.0.lock().unwrap();
        st.enabled.then_some((st.epoch, st.accepted))
    }
    pub fn armed(&self) -> bool {
        let st = self.0.lock().unwrap();
        st.enabled && st.accepted
    }
    pub fn accept(&self, epoch: u64) {
        let mut st = self.0.lock().unwrap();
        if st.epoch == epoch && st.enabled {
            st.accepted = true;
        }
    }
    pub fn active(&self, epoch: u64) -> bool {
        let st = self.0.lock().unwrap();
        st.enabled && st.epoch == epoch
    }
    pub fn take_pause(&self, epoch: u64) -> Option<Option<[i32; 2]>> {
        let mut st = self.0.lock().unwrap();
        if st.epoch != epoch {
            return None;
        }
        st.pause.take()
    }
    pub fn close(&self, epoch: u64) {
        let mut st = self.0.lock().unwrap();
        if st.epoch == epoch {
            st.enabled = false
        }
    }
    pub fn receive(&self, epoch: u64, data: [i32; 3]) -> Result<(), String> {
        let mut st = self.0.lock().unwrap();
        if !st.enabled || st.epoch != epoch {
            return Ok(());
        }
        let [kind, a, b] = data;
        match kind {
            0 | 7 => {
                st.focused = false;
                if kind == 7 {
                    st.enabled = false
                }
            }
            6 if !st.accepted => st.accepted = true,
            5 if st.accepted
                && !st.focused
                && st
                    .edges
                    .get(a as usize)
                    .is_some_and(|e| (e.2..e.3).contains(&b)) =>
            {
                st.focused = true
            }
            1 if st.focused && a.unsigned_abs() <= 32768 && b.unsigned_abs() <= 32768 => (),
            2 if st.focused && (0..=1).contains(&a) && (0..=1).contains(&b) => (),
            3 if st.focused && (1..=254).contains(&a) && a != 27 && (0..=1).contains(&b) => (),
            4 if st.focused && (0..=1).contains(&a) && b.unsigned_abs() <= 32768 => (),
            _ => return Err("desk-event".into()),
        }
        if st.events.len() >= 256 {
            return Err("desk-overflow".into());
        }
        st.events.push(data);
        Ok(())
    }
    pub(crate) fn drain_into(&self, out: &mut [[i32; 3]; 256]) -> usize {
        let mut st = self.0.lock().unwrap();
        let count = st.events.len();
        out[..count].copy_from_slice(&st.events);
        st.events.clear();
        count
    }
    pub(crate) fn drain(&self) -> Vec<[i32; 3]> {
        std::mem::take(&mut self.0.lock().unwrap().events)
    }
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
    let mut st = s.desk.0.lock().unwrap();
    let epoch = st.epoch;
    let msg = match action {
        1 if !st.enabled => {
            let edges: Vec<Edge> = serde_json::from_str(json).map_err(|_| "desk-json")?;
            if edges.is_empty() {
                return Err("desk-empty".into());
            }
            validate(s, &edges)?;
            *st = State {
                epoch: epoch + 1,
                enabled: true,
                edges: edges.clone(),
                ..Default::default()
            };
            ControlMsg::DeskGrant {
                epoch: epoch + 1,
                edges,
            }
        }
        0 => {
            *st = State {
                epoch,
                ..Default::default()
            };
            ControlMsg::DeskGrant {
                epoch,
                edges: vec![],
            }
        }
        2 if st.enabled => ControlMsg::DeskPause {
            epoch,
            landing: serde_json::from_str(json).map_err(|_| "desk-json")?,
        },
        _ => return Err("desk-state".into()),
    };
    drop(st);
    s.try_enqueue(msg).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn granted() -> Desk {
        Desk(Mutex::new(State {
            enabled: true,
            epoch: 3,
            edges: vec![("screen".into(), 0, 100, 500)],
            ..Default::default()
        }))
    }
    #[test]
    fn only_current_grant_and_focused_pad_can_send_input() {
        let d = granted();
        let key = [3, 65, 1];
        d.receive(2, key).unwrap();
        assert!(d.drain().is_empty());
        assert!(d.receive(3, [5, 0, 100]).is_err());
        d.receive(3, [6, 0, 0]).unwrap();
        assert!(d.receive(3, key).is_err());
        assert!(d.receive(3, [5, 0, 500]).is_err());
        assert!(d.receive(3, [5, -1, 200]).is_err());
        d.receive(3, [5, 0, 100]).unwrap();
        d.receive(3, key).unwrap();
        d.receive(3, [0, 0, 0]).unwrap();
        assert!(d.receive(3, key).is_err());
        d.receive(3, [7, 0, 0]).unwrap();
        d.receive(3, key).unwrap();
        assert_eq!(
            d.drain(),
            vec![[6, 0, 0], [5, 0, 100], key, [0, 0, 0], [7, 0, 0]]
        );
    }
    #[test]
    fn fixed_buffer_preserves_order_and_reuses_storage() {
        let d = granted();
        assert_eq!(d.invitation(), Some((3, false)));
        let mut out = [[0; 3]; 256];
        d.receive(3, [6, 0, 0]).unwrap();
        d.receive(3, [5, 0, 100]).unwrap();
        for i in 0..254 {
            d.receive(3, [1, i, -i]).unwrap()
        }
        let capacity = d.0.lock().unwrap().events.capacity();
        assert_eq!(d.drain_into(&mut out), 256);
        assert_eq!(out[255], [1, 253, -253]);
        assert_eq!(d.drain_into(&mut out), 0);
        assert_eq!(d.0.lock().unwrap().events.capacity(), capacity);
        assert_eq!(d.invitation(), Some((3, true)));
        d.close(2);
        assert!(d.armed());
        d.close(3);
        assert_eq!(d.invitation(), None);
    }
    #[test]
    fn bounded_events_and_queue() {
        let d = granted();
        d.receive(3, [6, 0, 0]).unwrap();
        d.receive(3, [5, 0, 499]).unwrap();
        for event in [
            [1, i32::MIN, 0],
            [2, 3, 1],
            [3, 255, 1],
            [3, 27, 1],
            [4, 1, i32::MAX],
        ] {
            assert!(d.receive(3, event).is_err());
        }
        for _ in 0..254 {
            d.receive(3, [1, 1, -1]).unwrap()
        }
        assert!(d.receive(3, [1, 1, -1]).is_err());
    }
    #[test]
    fn validate_edges_and_landing_against_native_monitor() {
        let s = SessionInner::new("desk".into(), 1, Default::default(), None, None);
        let mut m = crate::reverse::target(1920, 1080).unwrap();
        m.x = -1920;
        s.set_monitors(vec![m]);
        assert!(validate(&s, &[("primary".into(), 0, 0, 1081)]).is_err());
        assert_eq!(
            validate(&s, &[("primary".into(), 2, 0, 1920)]).unwrap(),
            vec![[-1920, 0, 1920, 1080, 2, 0, 1920]]
        );
        assert!(command(&s, 1, "[]").is_err());
        s.desk.0.lock().unwrap().enabled = true;
        assert!(pause(&s, 0, Some(("primary".into(), 1920, 0))).is_err());
        pause(&s, 0, Some(("primary".into(), 100, 300))).unwrap();
        assert_eq!(s.desk.take_pause(0), Some(Some([-1820, 300])));
        assert_eq!(s.desk.take_pause(0), None);
    }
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
        assert_eq!(read(), 3);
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
