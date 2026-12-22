//! Queueing delay of the video stream, measured from both ends.
//!
//! The receiver records when each frame finished arriving; the sender records when it started
//! writing the frame. Arrival minus send is the one-way delay plus an unknown, constant clock
//! offset. The lowest value over the last ten seconds stands for an empty path, so the
//! difference above it is time the frame spent queued in socket buffers, Wi-Fi retries or
//! router queues. A rising queue shows a link that cannot carry the bitrate before frames
//! are lost, the same signal WebRTC's delay-based estimator uses. A receiver that stops
//! reading while its decoder is busy also backs frames up, so a slow decoder shows here too;
//! a lower bitrate helps in both cases.
use sharescreen_protocol::VideoArrivals;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// How far back the empty-path delay is taken from.
const BASE_WINDOW_US: u64 = 10_000_000;
/// The queue is reported from frames sent in the last second.
const RECENT_US: u64 = 1_000_000;

#[derive(Default)]
struct Clock {
    stream: u64,
    anchor: Option<Instant>,
}
impl Clock {
    /// Microseconds since this stream's first frame; resets when the stream changes.
    fn stamp(&mut self, stream: u64, now: Instant) -> (u64, bool) {
        let reset = self.stream != stream || self.anchor.is_none();
        if reset {
            self.stream = stream;
            self.anchor = Some(now);
        }
        let anchor = self.anchor.unwrap();
        (
            now.saturating_duration_since(anchor).as_micros() as u64,
            reset,
        )
    }
}

/// Receiver side.
#[derive(Default)]
pub struct Arrivals {
    clock: Clock,
    frames: VecDeque<[u64; 2]>,
}
impl Arrivals {
    pub fn record(&mut self, stream: u64, frame: u64, now: Instant) {
        let (us, reset) = self.clock.stamp(stream, now);
        if reset {
            self.frames.clear();
        }
        if self.frames.len() == VideoArrivals::LIMIT {
            self.frames.pop_front();
        }
        self.frames.push_back([frame, us]);
    }
    /// Frames since the last report.
    pub fn take(&mut self) -> Option<VideoArrivals> {
        (!self.frames.is_empty()).then(|| VideoArrivals {
            stream_id: self.clock.stream,
            frames: self.frames.drain(..).collect(),
        })
    }
}

/// Sender side.
#[derive(Default)]
pub struct QueueEstimator {
    clock: Clock,
    /// `(frame id, send microseconds)` for frames not yet matched, newest last.
    sent: VecDeque<(u64, u64)>,
    /// `(send microseconds, arrival minus send)` for matched frames.
    delays: VecDeque<(u64, i64)>,
    updated: Option<Instant>,
}
impl QueueEstimator {
    pub fn record_send(&mut self, stream: u64, frame: u64, now: Instant) {
        let (us, reset) = self.clock.stamp(stream, now);
        if reset {
            self.sent.clear();
            self.delays.clear();
            self.updated = None;
        }
        if self.sent.len() >= 1024 {
            self.sent.pop_front();
        }
        self.sent.push_back((frame, us));
    }
    pub fn record_arrivals(&mut self, arrivals: &VideoArrivals, now: Instant) {
        if !arrivals.valid()
            || arrivals.stream_id != self.clock.stream
            || self.clock.anchor.is_none()
        {
            return;
        }
        for &[frame, arrived] in &arrivals.frames {
            // Frame ids rise, so anything older than the match is lost or already used.
            let Some(at) = self.sent.iter().position(|(id, _)| *id == frame) else {
                continue;
            };
            let (_, sent) = self.sent[at];
            self.sent.drain(..=at);
            let (Ok(arrived), Ok(sent)) = (i64::try_from(arrived), i64::try_from(sent)) else {
                continue;
            };
            self.delays
                .push_back((sent as u64, arrived.saturating_sub(sent)));
            self.updated = Some(now);
        }
        if let Some(&(latest, _)) = self.delays.back() {
            while self
                .delays
                .front()
                .is_some_and(|(sent, _)| latest - sent > BASE_WINDOW_US)
            {
                self.delays.pop_front();
            }
        }
    }
    /// Median queueing delay of frames sent in the last second, in milliseconds. `None` when
    /// no report arrived in the last three seconds (older receivers never send one).
    pub fn queue_ms(&self, now: Instant) -> Option<f64> {
        if self
            .updated
            .is_none_or(|t| now.saturating_duration_since(t) > Duration::from_secs(3))
        {
            return None;
        }
        let base = self.delays.iter().map(|(_, d)| *d).min()?;
        let latest = self.delays.back()?.0;
        let mut recent = self
            .delays
            .iter()
            .filter(|(sent, _)| latest - sent <= RECENT_US)
            .map(|(_, d)| d.saturating_sub(base))
            .collect::<Vec<_>>();
        recent.sort_unstable();
        Some(recent[recent.len() / 2] as f64 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    /// Send 60 fps for `seconds`; each frame takes `delay(i)` ms to arrive.
    fn run(delay: impl Fn(u64) -> u64, seconds: u64) -> (QueueEstimator, Instant) {
        let start = Instant::now();
        let mut sender = QueueEstimator::default();
        let mut receiver = Arrivals::default();
        let mut now = start;
        for i in 0..seconds * 60 {
            let sent = i * 1000 / 60;
            sender.record_send(7, i + 1, at(start, sent));
            // The receiver clock starts 5 s later; the offset must cancel out.
            receiver.record(7, i + 1, at(start, 5000 + sent + delay(i)));
            now = at(start, sent);
            if i % 60 == 59 {
                sender.record_arrivals(&receiver.take().unwrap(), now);
            }
        }
        (sender, now)
    }

    #[test]
    fn a_steady_path_has_no_queue() {
        let (sender, now) = run(|_| 3, 5);
        assert_eq!(sender.queue_ms(now), Some(0.0));
    }

    #[test]
    fn a_growing_queue_is_measured_against_the_empty_path() {
        // 3 ms for two seconds, then the link backs up by 1 ms per frame.
        let (sender, now) = run(|i| if i < 120 { 3 } else { 3 + (i - 120) }, 4);
        let queue = sender.queue_ms(now).unwrap();
        assert!((60.0..=120.0).contains(&queue), "{queue}");
    }

    #[test]
    fn a_new_stream_and_stale_reports_clear_the_estimate() {
        let (mut sender, now) = run(|_| 3, 2);
        assert!(sender.queue_ms(now + Duration::from_secs(4)).is_none());
        sender.record_send(8, 1, now);
        assert!(sender.queue_ms(now).is_none());
        // A report for the old stream is ignored.
        sender.record_arrivals(
            &VideoArrivals {
                stream_id: 7,
                frames: vec![[1, 10]],
            },
            now,
        );
        assert!(sender.queue_ms(now).is_none());
    }

    #[test]
    fn impossible_arrival_times_are_rejected() {
        let (mut sender, now) = run(|_| 3, 2);
        let before = sender.queue_ms(now);
        sender.record_arrivals(
            &VideoArrivals {
                stream_id: 7,
                frames: vec![[121, i64::MAX as u64]],
            },
            now,
        );
        assert_eq!(sender.queue_ms(now), before);
    }

    #[test]
    fn reports_are_bounded() {
        let mut receiver = Arrivals::default();
        let now = Instant::now();
        for i in 0..500 {
            receiver.record(1, i + 1, now);
        }
        let report = receiver.take().unwrap();
        assert_eq!(report.frames.len(), VideoArrivals::LIMIT);
        assert_eq!(report.frames.last().unwrap()[0], 500);
        assert!(serde_json::to_vec(&report).unwrap().len() < 4096);
        assert!(receiver.take().is_none());
    }
}
