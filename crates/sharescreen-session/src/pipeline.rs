//! 讀／寫／watchdog 共用任務（client 與 server 端管線）。

use std::sync::Arc;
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
) where
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let mut shutdown = inner.shutdown_rx.clone();
    let mut ticker = tokio::time::interval(inner.limits.heartbeat_interval);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // Clipboard text is checked four times a second and written from here, so a
    // long text never fills the bounded queue that input events share.
    let mut clipboard = tokio::time::interval(std::time::Duration::from_millis(250));
    clipboard.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            frame = rx.recv() => {
                match frame {
                    Some(payload) => {
                        // Allocate sequence numbers in socket-write order, including heartbeats.
                        let bytes = match inner.envelope_for(payload) {
                            Ok(bytes) => bytes,
                            Err(e) => { inner.teardown(Phase::Error { message:e.to_string() }); break; }
                        };
                        if framing::write_all_with_timeout(
                            &mut write, &bytes, inner.limits.write_timeout,
                        )
                        .await
                        .is_err()
                        {
                            inner.teardown(Phase::Error { message: "write-failed".into() });
                            break;
                        }
                    }
                    None => break,
                }
            }
            _ = clipboard.tick() => {
                let agent = inner.backend.is_some();
                let mut failed = false;
                for message in inner.clipboard.drain(agent, inner.limits.clipboard.as_deref()) {
                    let Ok(bytes) = inner.envelope_for(message) else { failed = true; break; };
                    if framing::write_all_with_timeout(&mut write, &bytes, inner.limits.write_timeout)
                        .await
                        .is_err()
                    {
                        failed = true;
                        break;
                    }
                }
                if failed {
                    inner.teardown(Phase::Error { message: "write-failed".into() });
                    break;
                }
            }
            _ = ticker.tick() => {
                if inner.limits.disable_heartbeat {
                    continue;
                }
                let heartbeat = if inner.diagnostics.enabled.load(std::sync::atomic::Ordering::SeqCst) && inner.backend.is_none() {
                    inner.diagnostics.ping().map(|token|ControlMsg::LinkPing {token}).unwrap_or(ControlMsg::Heartbeat { t_ms:now_ms() })
                } else { ControlMsg::Heartbeat { t_ms:now_ms() } };
                if let Ok(bytes) = inner.envelope_for(heartbeat) {
                    if framing::write_all_with_timeout(
                        &mut write, &bytes, inner.limits.write_timeout,
                    )
                    .await
                    .is_err()
                    {
                        inner.teardown(Phase::Error { message: "write-failed".into() });
                        break;
                    }
                }
            }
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
                    if let Some(issue) = check() {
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
    crate::session::spawn_checked(inner.clone(), writer_loop(write, rx, inner.clone()));
    crate::session::spawn_checked(inner.clone(), watchdog_loop(inner));
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
