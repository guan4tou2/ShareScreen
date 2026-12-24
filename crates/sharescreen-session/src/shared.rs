//! One pointer for both computers: the agent's own mouse and keyboard drive the controller's
//! pointer. The controller says when this is on and where the pointer is (SharedPointer); the
//! agent sends its physical input (SharedInput), which the controller routes like its own.
use crate::session::SessionInner;
use sharescreen_protocol::{ControlMsg, MouseButton, SharedInput};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

/// An agent that hears no SharedPointer for this long gives its input back to itself.
pub const STALE: Duration = Duration::from_secs(3);
const INBOX_LIMIT: usize = 512;

pub struct Shared {
    /// Controller: the agent advertised `shared_input`.
    pub peer_supported: AtomicBool,
    /// Controller: the last SharedPointer it sent said active.
    sent_active: AtomicBool,
    /// Controller: received input, `[kind, a, b]`: 1 move (dx, dy), 2 button (right, down),
    /// 3 key (vk, down), 4 scroll (horizontal, delta).
    inbox: Mutex<Vec<[i64; 3]>>,
    /// Agent: the last SharedPointer and when it came.
    pointer: Mutex<Option<(bool, bool, Instant)>>,
    /// Controller: a pipe the app reads to learn that input arrived, or -1. The app keeps the
    /// pipe open for its whole life; the lock keeps a write from outliving a change.
    notify: Mutex<i32>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            peer_supported: AtomicBool::new(false),
            sent_active: AtomicBool::new(false),
            inbox: Mutex::default(),
            pointer: Mutex::default(),
            notify: Mutex::new(-1),
        }
    }
}

impl Shared {
    /// Controller: write one byte to `fd` whenever input arrives into an empty inbox; -1 stops.
    pub fn set_notify(&self, fd: i32) {
        *self.notify.lock().unwrap() = fd;
    }
    #[cfg(unix)]
    fn wake(&self) {
        use std::io::Write;
        use std::os::fd::FromRawFd;
        let fd = self.notify.lock().unwrap();
        if *fd >= 0 {
            // Borrowed, never closed here. A full pipe already holds a wake-up.
            let mut pipe = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(*fd) });
            let _ = pipe.write(&[1]);
        }
    }
    #[cfg(not(unix))]
    fn wake(&self) {}
    /// Agent: where the shared pointer is, while the controller keeps sharing it fresh:
    /// `Some(true)` on this computer, `Some(false)` on the controller, `None` when not shared.
    pub fn pointer(&self) -> Option<bool> {
        match *self.pointer.lock().unwrap() {
            Some((true, on_peer, at)) if at.elapsed() < STALE => Some(on_peer),
            _ => None,
        }
    }
    pub(crate) fn on_pointer(&self, active: bool, on_peer: bool) {
        *self.pointer.lock().unwrap() = Some((active, on_peer, Instant::now()));
    }
    /// Agent: hands one physical input to the controller. Moves may be dropped under
    /// congestion; buttons and keys may not, so a full queue ends the session instead.
    pub fn send(&self, inner: &SessionInner, input: SharedInput) -> bool {
        if self.pointer().is_none() {
            return false;
        }
        let message = ControlMsg::SharedInput(input);
        match input {
            SharedInput::Move { .. } | SharedInput::Scroll { .. } => {
                inner.enqueue_droppable(message)
            }
            _ => inner.try_enqueue(message).is_ok(),
        }
    }

    /// Controller: tells the agent; false when it cannot take part.
    pub fn announce(&self, inner: &SessionInner, active: bool, on_peer: bool) -> bool {
        if !self.peer_supported.load(Ordering::SeqCst) {
            return false;
        }
        let sent = inner
            .try_enqueue(ControlMsg::SharedPointer { active, on_peer })
            .is_ok();
        self.sent_active.store(sent && active, Ordering::SeqCst);
        if !active {
            self.inbox.lock().unwrap().clear();
        }
        sent
    }
    pub(crate) fn on_input(&self, input: SharedInput) -> Result<(), String> {
        // Input the controller did not ask for is dropped, not applied.
        if !self.sent_active.load(Ordering::SeqCst) {
            return Ok(());
        }
        let mut inbox = self.inbox.lock().unwrap();
        let was_empty = inbox.is_empty();
        let mut push = |event: [i64; 3]| {
            if event[0] == 1 {
                if let Some(last) = inbox.last_mut().filter(|e| e[0] == 1) {
                    last[1] = (last[1] + event[1]).clamp(-100_000, 100_000);
                    last[2] = (last[2] + event[2]).clamp(-100_000, 100_000);
                    return Ok(());
                }
            }
            if inbox.len() >= INBOX_LIMIT {
                return Err("shared-input-full".to_string());
            }
            inbox.push(event);
            Ok(())
        };
        let result = match input {
            SharedInput::Move { dx, dy } => push([1, dx.into(), dy.into()]),
            SharedInput::Button { button, down } => {
                push([2, (button == MouseButton::Right) as i64, down as i64])
            }
            SharedInput::Key { vk, down } => {
                if vk == 0 || vk > 0xFF {
                    return Err("shared-input-key".into());
                }
                push([3, vk.into(), down as i64])
            }
            SharedInput::Scroll { dx, dy } => {
                if dy != 0 {
                    push([4, 0, i64::from(dy).clamp(-1200, 1200)])?;
                }
                if dx != 0 {
                    push([4, 1, i64::from(dx).clamp(-1200, 1200)])?;
                }
                Ok(())
            }
        };
        let woke = was_empty && !inbox.is_empty();
        drop(inbox);
        if woke {
            self.wake();
        }
        result
    }
    /// Controller: everything received since the last call.
    pub fn drain(&self) -> Vec<[i64; 3]> {
        std::mem::take(&mut *self.inbox.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moves_add_up_until_something_else_comes_and_unasked_input_is_dropped() {
        let shared = Shared::default();
        shared.on_input(SharedInput::Move { dx: 1, dy: 1 }).unwrap();
        assert!(shared.drain().is_empty());
        shared.sent_active.store(true, Ordering::SeqCst);
        for _ in 0..10 {
            shared
                .on_input(SharedInput::Move { dx: 2, dy: -1 })
                .unwrap();
        }
        shared
            .on_input(SharedInput::Key {
                vk: 0x41,
                down: true,
            })
            .unwrap();
        shared.on_input(SharedInput::Move { dx: 3, dy: 4 }).unwrap();
        shared
            .on_input(SharedInput::Scroll { dx: 0, dy: -120 })
            .unwrap();
        assert_eq!(
            shared.drain(),
            vec![[1, 20, -10], [3, 0x41, 1], [1, 3, 4], [4, 0, -120]]
        );
        assert!(shared
            .on_input(SharedInput::Key {
                vk: 0x1FF,
                down: true
            })
            .is_err());
    }
    #[cfg(unix)]
    #[test]
    fn the_first_input_into_an_empty_inbox_wakes_the_app_once() {
        use std::io::Read;
        use std::os::fd::{AsRawFd, FromRawFd};
        let mut fds = [0; 2];
        assert_eq!(unsafe { libc_pipe(fds.as_mut_ptr()) }, 0);
        let mut read = unsafe { std::fs::File::from_raw_fd(fds[0]) };
        let write = unsafe { std::fs::File::from_raw_fd(fds[1]) };
        let shared = Shared::default();
        shared.sent_active.store(true, Ordering::SeqCst);
        shared.set_notify(write.as_raw_fd());
        shared.on_input(SharedInput::Move { dx: 1, dy: 0 }).unwrap();
        shared.on_input(SharedInput::Move { dx: 1, dy: 0 }).unwrap();
        shared.set_notify(-1);
        drop(write);
        let mut bytes = Vec::new();
        read.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, [1]);
    }
    #[cfg(unix)]
    extern "C" {
        #[link_name = "pipe"]
        fn libc_pipe(fds: *mut i32) -> i32;
    }
    #[test]
    fn the_agent_shares_only_while_the_controller_keeps_saying_so() {
        let shared = Shared::default();
        assert_eq!(shared.pointer(), None);
        shared.on_pointer(true, false);
        assert_eq!(shared.pointer(), Some(false));
        shared.on_pointer(true, true);
        assert_eq!(shared.pointer(), Some(true));
        shared.on_pointer(false, true);
        assert_eq!(shared.pointer(), None);
        *shared.pointer.lock().unwrap() = Some((true, true, Instant::now() - STALE));
        assert_eq!(shared.pointer(), None);
    }
}
