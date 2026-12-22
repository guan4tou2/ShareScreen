//! Monotonic round-trip samples and actual socket endpoints. No reachability guesses.
use sharescreen_protocol::NetworkInventory;
use std::{
    collections::VecDeque,
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Diagnostics {
    pub enabled: AtomicBool,
    data: Mutex<Data>,
}
#[derive(Default)]
struct Data {
    local: Option<SocketAddr>,
    peer: Option<SocketAddr>,
    next: u64,
    pending: Option<(u64, Instant)>,
    rtt: Option<(f64, Instant)>,
    inventory: Option<(NetworkInventory, Instant)>,
    last_report: Option<Instant>,
    // Coalesce into 100ms buckets, retain two seconds (bounded even at high frame rates).
    video: VecDeque<(Instant, u64, u32)>,
    receiver: Option<(sharescreen_protocol::VideoStats, Instant)>,
    input: Option<(sharescreen_protocol::InputStats, Instant)>,
    input_samples: VecDeque<(Instant, u32)>,
    /// Time to hand each video frame to the socket, in microseconds, over the last two seconds.
    video_writes: VecDeque<(Instant, u32)>,
    arrivals: crate::queue_delay::Arrivals,
    queue: crate::queue_delay::QueueEstimator,
}
impl Diagnostics {
    pub fn configure(&self, enabled: bool, inventory: Option<NetworkInventory>) {
        self.enabled.store(enabled, Ordering::SeqCst);
        if let Some(inventory) = inventory {
            self.data.lock().unwrap().inventory = Some((inventory, Instant::now()));
        }
    }
    pub fn set_endpoints(&self, local: SocketAddr, peer: SocketAddr) {
        let mut data = self.data.lock().unwrap();
        data.local = Some(local);
        data.peer = Some(peer);
    }
    pub fn ping(&self) -> Option<u64> {
        let mut data = self.data.lock().unwrap();
        if data
            .pending
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() < Duration::from_secs(2))
        {
            return None;
        }
        data.next = data.next.checked_add(1)?;
        data.pending = Some((data.next, Instant::now()));
        Some(data.next)
    }
    pub fn pong(&self, token: u64, network: Option<NetworkInventory>) -> Result<(), String> {
        self.pong_with_video(token, network, None)
    }
    pub fn pong_with_video(
        &self,
        token: u64,
        network: Option<NetworkInventory>,
        video: Option<sharescreen_protocol::VideoStats>,
    ) -> Result<(), String> {
        self.pong_full(token, network, video, None, None)
    }
    pub fn pong_full(
        &self,
        token: u64,
        network: Option<NetworkInventory>,
        video: Option<sharescreen_protocol::VideoStats>,
        input: Option<sharescreen_protocol::InputStats>,
        arrivals: Option<sharescreen_protocol::VideoArrivals>,
    ) -> Result<(), String> {
        let mut data = self.data.lock().unwrap();
        // Arrival times stay valid even when the pong itself is late.
        if let Some(arrivals) = arrivals {
            data.queue.record_arrivals(&arrivals, Instant::now());
        }
        if let Some((sent, t)) = data.pending {
            if sent == token {
                data.pending = None;
                if t.elapsed() < Duration::from_secs(3) {
                    data.rtt = Some((t.elapsed().as_secs_f64() * 1000.0, Instant::now()));
                    data.receiver = video.filter(|v| v.valid()).map(|v| (v, Instant::now()));
                    data.input = input.filter(|v| v.valid()).map(|v| (v, Instant::now()));
                    if let Some(network) = network {
                        data.inventory = Some((network, Instant::now()));
                    }
                }
            }
        }
        Ok(()) // Late/duplicate replies cannot change a newer measurement or inventory.
    }
    pub fn record_input(&self, elapsed: Duration) {
        let mut data = self.data.lock().unwrap();
        let now = Instant::now();
        while data
            .input_samples
            .front()
            .is_some_and(|(t, _)| t.elapsed() > Duration::from_secs(2))
        {
            data.input_samples.pop_front();
        }
        if data.input_samples.len() >= 512 {
            data.input_samples.pop_front();
        }
        data.input_samples
            .push_back((now, elapsed.as_micros().min(2_000_000) as u32));
    }
    pub fn input_stats(&self) -> Option<sharescreen_protocol::InputStats> {
        let data = self.data.lock().unwrap();
        let samples = data
            .input_samples
            .iter()
            .filter(|(t, _)| t.elapsed() < Duration::from_secs(2))
            .map(|(_, us)| u64::from(*us))
            .collect::<Vec<_>>();
        if samples.is_empty() {
            return None;
        }
        Some(sharescreen_protocol::InputStats {
            samples: samples.len() as u32,
            mean_us: (samples.iter().sum::<u64>() / samples.len() as u64) as u32,
            max_us: *samples.iter().max()? as u32,
        })
    }
    pub fn report_due(&self) -> bool {
        let mut data = self.data.lock().unwrap();
        if data
            .last_report
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            data.last_report = Some(Instant::now());
            true
        } else {
            false
        }
    }
    pub fn record_video(&self, bytes: usize) {
        let mut data = self.data.lock().unwrap();
        while data
            .video
            .front()
            .is_some_and(|(t, _, _)| t.elapsed() > Duration::from_secs(2))
        {
            data.video.pop_front();
        }
        if let Some((_, n, count)) = data
            .video
            .back_mut()
            .filter(|(t, _, _)| t.elapsed() < Duration::from_millis(100))
        {
            *count = count.saturating_add(1);
            *n = n.saturating_add(bytes as u64);
        } else {
            data.video.push_back((Instant::now(), bytes as u64, 1));
        }
    }
    /// Receiver: a video frame finished arriving.
    pub fn record_arrival(&self, stream: u64, frame: u64) {
        self.data
            .lock()
            .unwrap()
            .arrivals
            .record(stream, frame, Instant::now());
    }
    /// Receiver: arrival times since the last report, for the next pong.
    pub fn take_arrivals(&self) -> Option<sharescreen_protocol::VideoArrivals> {
        self.data.lock().unwrap().arrivals.take()
    }
    /// Sender: a video frame is about to be written.
    pub fn record_send(&self, stream: u64, frame: u64) {
        self.data
            .lock()
            .unwrap()
            .queue
            .record_send(stream, frame, Instant::now());
    }
    pub fn record_video_write(&self, took: Duration) {
        let mut data = self.data.lock().unwrap();
        while data
            .video_writes
            .front()
            .is_some_and(|(t, _)| t.elapsed() > Duration::from_secs(2))
        {
            data.video_writes.pop_front();
        }
        if data.video_writes.len() >= 512 {
            data.video_writes.pop_front();
        }
        let us = u32::try_from(took.as_micros()).unwrap_or(u32::MAX);
        data.video_writes.push_back((Instant::now(), us));
    }
    /// Average time to write one video frame over the last two seconds, in milliseconds.
    fn video_write_ms(data: &Data) -> Option<f64> {
        let recent = data
            .video_writes
            .iter()
            .filter(|(t, _)| t.elapsed() < Duration::from_secs(2))
            .map(|(_, us)| f64::from(*us))
            .collect::<Vec<_>>();
        (!recent.is_empty()).then(|| recent.iter().sum::<f64>() / recent.len() as f64 / 1000.)
    }
    pub fn snapshot(&self) -> serde_json::Value {
        let data = self.data.lock().unwrap();
        let rtt = data
            .rtt
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(3));
        let video = data
            .video
            .iter()
            .filter(|(t, _, _)| t.elapsed() < Duration::from_secs(2))
            .collect::<Vec<_>>();
        let fps = video.first().map(|(t, _, _)| {
            video.iter().map(|(_, _, n)| f64::from(*n)).sum::<f64>()
                / t.elapsed().as_secs_f64().clamp(1., 2.)
        });
        let mbps = video.first().map(|(t, _, _)| {
            video.iter().map(|(_, n, _)| *n as f64).sum::<f64>() * 8.0
                / 1_000_000.0
                / t.elapsed().as_secs_f64().clamp(1.0, 2.0)
        });
        serde_json::json!({"supported":self.enabled.load(Ordering::SeqCst),"local_endpoint":data.local.map(|a|a.to_string()),"peer_endpoint":data.peer.map(|a|a.to_string()),"rtt_ms":rtt.map(|(ms,_)|ms),"rtt_age_ms":data.rtt.map(|(_,t)|t.elapsed().as_millis() as u64),"remote":data.inventory.as_ref().map(|(i,_)|i),"report_age_ms":data.inventory.as_ref().map(|(_,t)|t.elapsed().as_millis() as u64),"video_written_fps":fps,"video_mbps":mbps,"video_write_ms":Self::video_write_ms(&data),"video_queue_ms":data.queue.queue_ms(Instant::now()),"receiver":data.receiver.as_ref().filter(|(_,t)|t.elapsed()<Duration::from_secs(3)).map(|(v,_)|v),"input":data.input.as_ref().filter(|(_,t)|t.elapsed()<Duration::from_secs(3)).map(|(v,_)|v)})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_measurements_are_bounded_probe_bound_and_expire() {
        let server = Diagnostics::default();
        for _ in 0..600 {
            server.record_input(Duration::from_micros(400));
        }
        let sample = server.input_stats().unwrap();
        assert_eq!(sample.samples, 512);
        assert_eq!(sample.mean_us, 400);
        assert_eq!(sample.max_us, 400);
        let client = Diagnostics::default();
        let token = client.ping().unwrap();
        client
            .pong_full(token + 1, None, None, Some(sample.clone()), None)
            .unwrap();
        assert!(client.snapshot()["input"].is_null());
        client
            .pong_full(token, None, None, Some(sample), None)
            .unwrap();
        assert_eq!(client.snapshot()["input"]["mean_us"], 400);
        client.data.lock().unwrap().input.as_mut().unwrap().1 =
            Instant::now() - Duration::from_secs(4);
        assert!(client.snapshot()["input"].is_null());
        for (time, _) in &mut server.data.lock().unwrap().input_samples {
            *time = Instant::now() - Duration::from_secs(3);
        }
        assert!(server.input_stats().is_none());
        let token = client.ping().unwrap();
        client
            .pong_full(
                token,
                None,
                None,
                Some(sharescreen_protocol::InputStats {
                    samples: 1,
                    mean_us: 5000,
                    max_us: 10,
                }),
                None,
            )
            .unwrap();
        assert!(client.snapshot()["input"].is_null());
    }
    #[test]
    fn stale_pongs_do_not_replace_live_report() {
        let d = Diagnostics::default();
        let id = d.ping().unwrap();
        assert!(d.ping().is_none());
        d.pong(id + 1, Some(NetworkInventory::default())).unwrap();
        assert!(d.snapshot()["remote"].is_null());
        d.pong(id, Some(NetworkInventory::default())).unwrap();
        assert!(d.snapshot()["rtt_ms"].is_number());
        let newer = d.ping().unwrap();
        assert_ne!(newer, id);
        d.pong(
            id,
            Some(NetworkInventory {
                error: Some("old".into()),
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(d.snapshot()["remote"]["error"].is_null());
    }
    #[test]
    fn receiver_measurements_require_live_matching_probe_and_expire() {
        let d = Diagnostics::default();
        let sample = sharescreen_protocol::VideoStats {
            stream_id: 4,
            received_fps_milli: 30000,
            painted_fps_milli: 20000,
            decode_us: 1000,
            convert_us: 12000,
            paint_us: 4000,
            width: 1920,
            height: 1080,
            overwritten_fps_milli: 10000,
            cursor_received_hz_milli: 125_000,
            cursor_painted_hz_milli: 60_000,
            cursor_latency_us: 4000,
            cursor_latency_max_us: 21_000,
            gpu_presenting: None,
        };
        let token = d.ping().unwrap();
        d.pong_with_video(token + 1, None, Some(sample.clone()))
            .unwrap();
        assert!(d.snapshot()["receiver"].is_null());
        d.pong_with_video(token, None, Some(sample.clone()))
            .unwrap();
        assert_eq!(d.snapshot()["receiver"]["width"], 1920);
        d.data.lock().unwrap().receiver.as_mut().unwrap().1 =
            Instant::now() - Duration::from_secs(4);
        assert!(d.snapshot()["receiver"].is_null());
        let token = d.ping().unwrap();
        let mut invalid = sample;
        invalid.width = 0;
        d.pong_with_video(token, None, Some(invalid)).unwrap();
        assert!(d.snapshot()["receiver"].is_null());
    }
    #[test]
    fn rate_counts_delivered_payload_and_expires() {
        let d = Diagnostics::default();
        d.record_video(1_000_000);
        d.record_video(200);
        assert_eq!(d.snapshot()["video_written_fps"], 2.0);
        assert!(d.snapshot()["video_mbps"].as_f64().unwrap() > 0.0);
        d.data.lock().unwrap().video[0].0 = Instant::now() - Duration::from_secs(3);
        assert!(d.snapshot()["video_mbps"].is_null());
        assert!(d.snapshot()["video_written_fps"].is_null());
    }
    #[test]
    fn video_write_time_is_averaged_and_expires() {
        let d = Diagnostics::default();
        assert!(d.snapshot()["video_write_ms"].is_null());
        d.record_video_write(Duration::from_millis(2));
        d.record_video_write(Duration::from_millis(6));
        assert_eq!(d.snapshot()["video_write_ms"], 4.0);
        for entry in d.data.lock().unwrap().video_writes.iter_mut() {
            entry.0 = Instant::now() - Duration::from_secs(3);
        }
        assert!(d.snapshot()["video_write_ms"].is_null());
    }
}
