//! 讀／寫／watchdog 共用任務（client 與 server 端管線）。

use std::collections::VecDeque;
use std::sync::{atomic::Ordering, Arc};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::MissedTickBehavior;

use sharescreen_protocol::ControlMsg;

use crate::framing;
use crate::framing::Accum;
use crate::session::{dispatch_body, EnvironmentIssue, Outbound, Phase, SessionInner};

fn framing_token(e: sharescreen_protocol::ProtocolError) -> String {
    format!("transport: {e}")
}

/// writer：drain 佇列 + 心跳；全部走單一 socket write half。
pub async fn writer_loop<W>(
    mut write: W,
    mut rx: mpsc::Receiver<Outbound>,
    inner: Arc<SessionInner>,
    agent: bool,
) where
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let mut shutdown = inner.shutdown_rx.clone();
    let mut ticker = tokio::time::interval(inner.limits.heartbeat_interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // Clipboard text is checked four times a second and written from here, so a
    // long text never fills the bounded queue that input events share.
    let mut clipboard = tokio::time::interval(Duration::from_millis(250));
    clipboard.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut pending_clipboard = VecDeque::new();
    let mut clipboard_epoch = 0;
    let mut attachment = None;
    let mut attachment_epoch = 0;
    let mut transfer_tick = tokio::time::interval(Duration::from_millis(150));
    transfer_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        if !inner.clipboard.active(agent) || inner.clipboard.send_epoch() != clipboard_epoch {
            pending_clipboard.clear();
        }
        if !inner.clipboard.active(agent) || inner.clipboard.send_epoch() != attachment_epoch {
            attachment = None;
        }
        let payload = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            _ = ticker.tick(), if !inner.limits.disable_heartbeat => {
                if inner.diagnostics.enabled.load(std::sync::atomic::Ordering::SeqCst) && !agent {
                    inner.diagnostics.ping().map(|token|ControlMsg::LinkPing {token}).unwrap_or(ControlMsg::Heartbeat { t_ms:now_ms() })
                } else { ControlMsg::Heartbeat { t_ms:now_ms() } }
            }
            frame = rx.recv() => match frame { Some(payload) => payload, None => break },
            _ = clipboard.tick(), if pending_clipboard.is_empty() => {
                clipboard_epoch = inner.clipboard.send_epoch();
                pending_clipboard = inner.clipboard.drain(agent, inner.limits.clipboard.as_deref()).into();
                continue;
            }
            // Finish one framed write before checking control traffic again.
            // Cancelling a write mid-frame would corrupt the TLS byte stream.
            _ = std::future::ready(()), if !pending_clipboard.is_empty() => {
                if !inner.clipboard.active(agent) || inner.clipboard.send_epoch() != clipboard_epoch {
                    pending_clipboard.clear();
                    continue;
                }
                pending_clipboard.pop_front().expect("pending clipboard chunk")
            }
            // An installer for an older agent, one piece per pass like attachments.
            _=std::future::ready(()),if inner.update.sending()=>{
                match inner.update.next_chunk(){Some(msg)=>msg,None=>continue}
            }
            _=transfer_tick.tick(),if attachment.is_none()=>{
                attachment_epoch=inner.clipboard.send_epoch();
                if inner.clipboard.active(agent)&&crate::clipboard::modern(&inner){
                    attachment=inner.clipboard.attachments.start(inner.limits.clipboard.as_deref(),crate::clipboard::file_limit(&inner));
                }
                continue
            }
            _=std::future::ready(()),if attachment.is_some()=>{
                if attachment_epoch!=inner.clipboard.send_epoch()||!inner.clipboard.active(agent){attachment=None;continue}
                match attachment.as_mut().and_then(Iterator::next){Some(msg)=>msg,None=>{attachment=None;continue}}
            }
        };
        // Allocate sequence numbers in socket-write order, including heartbeats.
        let bytes = match inner.envelope_for(payload) {
            Ok(bytes) => bytes,
            Err(e) => {
                inner.teardown(Phase::Error {
                    message: e.to_string(),
                });
                break;
            }
        };
        if framing::write_all_with_timeout(&mut write, &bytes, inner.limits.write_timeout)
            .await
            .is_err()
        {
            inner.teardown(Phase::Error {
                message: "write-failed".into(),
            });
            break;
        }
    }
}

/// reader：分兩段 deadline 讀幀 → dispatch（安全違規即 teardown）。
pub async fn reader_loop<R>(mut read: R, inner: Arc<SessionInner>, role_client: bool)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    let mut accum = Accum::default();
    loop {
        match accum
            .next_frame(
                &mut read,
                inner.limits.heartbeat_timeout,
                inner.limits.frame_body_timeout,
            )
            .await
        {
            Ok(Some(body)) => {
                if dispatch_body(&inner, &body, role_client).is_err() {
                    break;
                }
            }
            Ok(None) => {
                inner.teardown(Phase::Disconnected {
                    reason: Some("peer-closed".into()),
                });
                break;
            }
            Err(e) => {
                inner.teardown(Phase::Error {
                    message: framing_token(e),
                });
                break;
            }
        }
    }
}

/// watchdog：heartbeat timeout（3s 無 peer frame）與環境檢查
/// （Windows runtime：lock／螢幕變更 → 撤銷 session + release all）。
pub async fn watchdog_loop(inner: Arc<SessionInner>) {
    let mut shutdown = inner.shutdown_rx.clone();
    let mut env_ticker = tokio::time::interval(Duration::from_millis(500));
    env_ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            _ = env_ticker.tick() => {
                if inner.is_breaking_down() {
                    break;
                }
                let local_stale=inner.local_poll.lock().unwrap().as_ref().is_some_and(|last|last.elapsed()>inner.limits.heartbeat_timeout);
                if local_stale {
                    inner.teardown(Phase::Error {message:"controller-unresponsive".into()});
                    break;
                }
                let stale = inner.last_inbound.lock().unwrap().elapsed();
                if stale > inner.limits.heartbeat_timeout {
                    inner.teardown(Phase::Error { message: "heartbeat-timeout".into() });
                    break;
                }
                if let Some(check) = &inner.limits.environment_check {
                    let issue = check();
                    if inner.peer_lock_aware.load(Ordering::SeqCst)
                        && matches!(issue, None | Some(EnvironmentIssue::WorkstationLocked))
                    {
                        // A controller that knows about locks keeps the session: it pauses
                        // control while this computer is locked.
                        if set_locked(&inner, issue.is_some()).is_err() {
                            break;
                        }
                    } else if let Some(issue) = issue {
                        inner.teardown(Phase::Disconnected {
                            reason: Some(environment_token(issue)),
                        });
                        break;
                    }
                }
            }
        }
    }
}

/// Tells the controller when this computer is locked or unlocked, releasing held input first.
fn set_locked(inner: &SessionInner, locked: bool) -> Result<(), ()> {
    if inner.agent_locked.swap(locked, Ordering::SeqCst) == locked {
        return Ok(());
    }
    if locked {
        let _input = inner.input_lock.lock().unwrap();
        if let Some(backend) = inner.backend.as_ref() {
            let _ = backend.release_all();
        }
    }
    inner
        .try_enqueue(sharescreen_protocol::ControlMsg::AgentLocked { locked })
        .map_err(|_| ())
}

fn environment_token(issue: EnvironmentIssue) -> String {
    match issue {
        EnvironmentIssue::WorkstationLocked => "workstation-locked".into(),
        EnvironmentIssue::DisplayChanged => "display-changed".into(),
        EnvironmentIssue::Other(token) => token,
    }
}

/// 啟動三項任務（含 panic 防護；teardown 時 abort）。
pub fn start<R, W>(inner: Arc<SessionInner>, read: R, write: W, role_client: bool)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let rx = inner
        .outbound_rx
        .lock()
        .unwrap()
        .take()
        .expect("outbound receiver must be consumed once");
    crate::session::spawn_checked(inner.clone(), reader_loop(read, inner.clone(), role_client));
    crate::session::spawn_checked(
        inner.clone(),
        writer_loop(write, rx, inner.clone(), !role_client),
    );
    crate::session::spawn_checked(inner.clone(), watchdog_loop(inner));
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clipboard, session::SessionLimits};
    use std::sync::atomic::Ordering;
    use tokio::io::{AsyncReadExt, DuplexStream};

    fn start_slow_clipboard_writer(
    ) -> (Arc<SessionInner>, DuplexStream, tokio::task::JoinHandle<()>) {
        let limits = SessionLimits {
            disable_heartbeat: true,
            ..Default::default()
        };
        let inner = SessionInner::new("test".into(), 1, limits, None, None);
        inner.clipboard.peer_supported.store(true, Ordering::SeqCst);
        inner.clipboard.enabled.store(true, Ordering::SeqCst);
        assert!(inner
            .clipboard
            .offer(&"x".repeat(clipboard::MAX_TEXT_BYTES)));
        // A clipboard frame cannot finish writing until the reader drains it.
        let (writer, reader) = tokio::io::duplex(64);
        let rx = inner.outbound_rx.lock().unwrap().take().unwrap();
        let task = tokio::spawn(writer_loop(writer, rx, inner.clone(), false));
        (inner, reader, task)
    }

    async fn read_started_frame(
        reader: &mut DuplexStream,
        size: u32,
    ) -> sharescreen_protocol::Envelope {
        let mut body = vec![0; size as usize];
        reader.read_exact(&mut body).await.unwrap();
        sharescreen_protocol::codec::decode(&body).unwrap()
    }

    #[tokio::test]
    async fn input_release_gets_the_next_write_during_a_slow_clipboard_transfer() {
        tokio::time::timeout(Duration::from_secs(3), async {
            let (inner, mut reader, task) = start_slow_clipboard_writer();
            let size = reader.read_u32_le().await.unwrap();
            let release = ControlMsg::ReleaseAll { generation: 0, returning_to_mac: true };
            inner.try_enqueue(release.clone()).unwrap();
            let first = read_started_frame(&mut reader, size).await;
            assert!(matches!(first.payload, ControlMsg::ClipboardChunk { index: 0, .. }));
            let size = reader.read_u32_le().await.unwrap();
            let next = read_started_frame(&mut reader, size).await;
            assert_eq!(next.payload, release);
            assert_eq!(next.seq, first.seq + 1);
            for index in 1..clipboard::MAX_CHUNKS as u16 {
                let size = reader.read_u32_le().await.unwrap();
                let frame = read_started_frame(&mut reader, size).await;
                assert!(matches!(frame.payload, ControlMsg::ClipboardChunk { index: actual, .. } if actual == index));
                assert_eq!(frame.seq, next.seq + u64::from(index));
            }
            inner.shutdown_tx.send(true).unwrap();
            task.await.unwrap();
        }).await.unwrap();
    }

    #[tokio::test]
    async fn turning_clipboard_off_and_back_on_does_not_resume_the_old_transfer() {
        tokio::time::timeout(Duration::from_secs(3), async {
            let (inner, mut reader, task) = start_slow_clipboard_writer();
            let size = reader.read_u32_le().await.unwrap();
            assert!(clipboard::set_enabled(&inner, false));
            assert!(clipboard::set_enabled(&inner, true));
            assert!(inner.clipboard.offer("new text"));
            let first = read_started_frame(&mut reader, size).await;
            assert!(matches!(first.payload, ControlMsg::ClipboardChunk { index: 0, .. }));
            for enabled in [false, true] {
                let size = reader.read_u32_le().await.unwrap();
                assert_eq!(read_started_frame(&mut reader, size).await.payload, ControlMsg::ClipboardState { enabled });
            }
            let size = reader.read_u32_le().await.unwrap();
            let next = read_started_frame(&mut reader, size).await;
            assert!(matches!(next.payload, ControlMsg::ClipboardChunk { index: 0, count: 1, data, .. } if data == b"new text"));
            inner.shutdown_tx.send(true).unwrap();
            task.await.unwrap();
        }).await.unwrap();
    }
}
