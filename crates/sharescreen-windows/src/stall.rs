//! Find where the receiver stops reporting progress.
//!
//! The manager stops a receiver that stays silent for 6 seconds. Each step of the receiver loop
//! calls `mark`. A separate thread writes a log line when one step takes longer than
//! `LIMIT_MS`, and again when it ends, so a stall can be traced to one step.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Steps longer than this are logged.
pub const LIMIT_MS: u64 = 2500;
/// The log is cut back to empty when it grows past this size.
const MAX_LOG_BYTES: u64 = 256 * 1024;

static STEP: AtomicUsize = AtomicUsize::new(0);
static SINCE_MS: AtomicU64 = AtomicU64::new(0);
static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn index(step: &'static str) -> usize {
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = names.iter().position(|n| *n == step) {
        return i;
    }
    names.push(step);
    names.len() - 1
}

/// Record that the receiver starts `step` now.
pub fn mark(step: &'static str) {
    STEP.store(index(step), Ordering::SeqCst);
    SINCE_MS.store(now_ms(), Ordering::SeqCst);
}

fn name(i: usize) -> &'static str {
    NAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(i)
        .copied()
        .unwrap_or("?")
}

/// A stalled step as the watcher sees it: (step, how long so far).
pub fn stalled(now: u64) -> Option<(&'static str, u64)> {
    let since = SINCE_MS.load(Ordering::SeqCst);
    let held = now.saturating_sub(since);
    (held > LIMIT_MS).then(|| (name(STEP.load(Ordering::SeqCst)), held))
}

fn write(path: &PathBuf, line: &str) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = std::fs::write(path, b"");
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        let _ = writeln!(file, "{wall} {line}");
    }
}

/// Write one line to the watcher's log, for work outside the marked loop. Does nothing before
/// `watch` starts.
pub fn note(line: &str) {
    if let Some(path) = PATH.get() {
        write(path, line);
    }
}

/// Send `note` lines to `path` without the stall watcher, for a process that has no marked
/// loop (the window). Does nothing when a log is already set.
pub fn log_only(path: PathBuf) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = PATH.set(path);
}

/// Start the watcher thread. It writes to `path` and never blocks the receiver.
pub fn watch(path: PathBuf) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    mark("start");
    write(&path, "receiver started");
    let _ = PATH.set(path.clone());
    std::thread::spawn(move || {
        let mut open: Option<(usize, u64)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let now = now_ms();
            let step = STEP.load(Ordering::SeqCst);
            let since = SINCE_MS.load(Ordering::SeqCst);
            match (open, stalled(now)) {
                (None, Some((name, held))) => {
                    write(&path, &format!("stalled step={name} for {held} ms"));
                    open = Some((step, since));
                }
                (Some((s, t)), _) if s != step || t != since => {
                    write(
                        &path,
                        &format!("resumed after step={} took {} ms", self::name(s), since - t),
                    );
                    open = None;
                }
                _ => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_step_is_reported_with_its_name() {
        mark("pulse:guardian");
        let since = SINCE_MS.load(Ordering::SeqCst);
        assert_eq!(stalled(since + 100), None);
        assert_eq!(
            stalled(since + LIMIT_MS + 1),
            Some(("pulse:guardian", LIMIT_MS + 1))
        );
        mark("pulse:print");
        assert_eq!(stalled(SINCE_MS.load(Ordering::SeqCst)), None);
    }
}
