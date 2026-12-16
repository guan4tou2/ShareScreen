//! Bounded handoff to the macOS main thread. No injection before explicit consent.
use crate::backend::{InputBackend, MouseButton};
use sharescreen_protocol::MonitorInfo;
use std::sync::Mutex;

pub fn target(w: u32, h: u32) -> Option<MonitorInfo> {
    ((1..=32768).contains(&w) && (1..=32768).contains(&h)).then(|| MonitorInfo {
        id: "primary".into(),
        name: "Mac".into(),
        x: 0,
        y: 0,
        width: w.into(),
        height: h.into(),
        scale: 100,
        stable_id: None,
        connector: None,
        is_internal: None,
    })
}

// [kind, argument, value] — 0 reset, 1 absolute move, 2 button, 3 key, 4 wheel
#[derive(Default)]
pub struct Queue(Mutex<Vec<[i64; 3]>>);
impl Queue {
    fn push(&self, event: [i64; 3]) -> Result<(), String> {
        let mut queue = self.0.lock().unwrap();
        if event[0] == 1 && queue.last().is_some_and(|e| e[0] == 1) {
            queue.pop();
        }
        if queue.len() >= 256 {
            return Err("reverse-queue-full".into());
        }
        queue.push(event);
        Ok(())
    }
    pub fn drain(&self) -> Vec<[i64; 3]> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}
impl InputBackend for Queue {
    fn move_to(&self, _: &MonitorInfo, x: i64, y: i64) -> Result<(), String> {
        self.push([1, x, y])
    }
    fn button(&self, button: MouseButton, down: bool) -> Result<(), String> {
        self.push([2, (button == MouseButton::Right) as i64, down as i64])
    }
    fn key(&self, vk: u32, down: bool) -> Result<(), String> {
        self.push([3, vk.into(), down as i64])
    }
    fn scroll(&self, horizontal: bool, delta: i64) -> Result<(), String> {
        self.push([4, horizontal as i64, delta.clamp(-1200, 1200)])
    }
    fn release_all(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = vec![[0, 0, 0]];
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesce_only_contiguous_motion_and_clear_on_release() {
        let q = Queue::default();
        let m = target(100, 90).unwrap();
        for i in 0..100 {
            q.move_to(&m, i, 4).unwrap();
        }
        q.key(65, true).unwrap();
        q.move_to(&m, 8, 9).unwrap();
        assert_eq!(q.drain(), vec![[1, 99, 4], [3, 65, 1], [1, 8, 9]]);
        for _ in 0..256 {
            q.key(65, true).unwrap()
        }
        assert!(q.key(65, true).is_err());
        q.release_all().unwrap();
        assert_eq!(q.drain(), vec![[0, 0, 0]]);
        assert!(target(0, 100).is_none());
    }
}
