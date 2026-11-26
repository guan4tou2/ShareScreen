//! 長度前綴 frame 讀寫（含 deadline），基於 sharescreen-protocol codec。
//!
//! 每幀讀取分兩段 deadline：
//! - header idle：等下一幀起點的靜默（心跳應 1s 內有一幀）→
//!   `read-idle-timeout`；
//! - body：header 收齊後等待剩餘 → `frame-body-timeout`（半包／慢連線
//!   不得凍結 watchdog）。
//! - 宣告長度超過 `MAX_FRAME`（16KiB）直接拒絕（不囤積緩衝）。

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub type FramingError = sharescreen_protocol::ProtocolError;

/// frame 累積器（保留跨幀殘餘；讀取去重由單一讀者擁有）。
#[derive(Debug, Default)]
pub struct Accum {
    buf: Vec<u8>,
    /// 目前幀總長（header 之後；None = 尚未收齊 header）。
    want: Option<usize>,
}

impl Accum {
    /// 讀出下一幀：`Ok(Some(body))`；EOF（無任何位元組）→ `Ok(None)`；
    /// timeout／過大／io → Err。
    pub async fn next_frame<IO>(
        &mut self,
        stream: &mut IO,
        idle_deadline: Duration,
        body_deadline: Duration,
    ) -> Result<Option<Vec<u8>>, FramingError>
    where
        IO: tokio::io::AsyncRead + Unpin,
    {
        if self.want.is_none() {
            let header_end = tokio::time::Instant::now() + idle_deadline;
            while self.buf.len() < sharescreen_protocol::LEN_PREFIX {
                let mut chunk = [0u8; 4096];
                let take = sharescreen_protocol::LEN_PREFIX - self.buf.len();
                let n = tokio::time::timeout_at(header_end, stream.read(&mut chunk[..take]))
                    .await
                    .map_err(|_| {
                        sharescreen_protocol::ProtocolError::Malformed("read-idle-timeout".into())
                    })?
                    .map_err(|e| {
                        sharescreen_protocol::ProtocolError::Malformed(format!("io: {e}"))
                    })?;
                if n == 0 {
                    return Ok(None); // EOF 於 frame 邊界
                }
                self.buf.extend_from_slice(&chunk[..n]);
            }
            let len =
                u32::from_le_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
            if len > sharescreen_protocol::MAX_FRAME {
                return Err(sharescreen_protocol::ProtocolError::TooLarge {
                    got: len,
                    max: sharescreen_protocol::MAX_FRAME,
                });
            }
            self.want = Some(len + sharescreen_protocol::LEN_PREFIX);
        }
        let want = self.want.unwrap_or_default();
        let body_end = tokio::time::Instant::now() + body_deadline;
        while self.buf.len() < want {
            let mut chunk = [0u8; 4096];
            let take = (want - self.buf.len()).min(chunk.len());
            let n = tokio::time::timeout_at(body_end, stream.read(&mut chunk[..take]))
                .await
                .map_err(|_| {
                    sharescreen_protocol::ProtocolError::Malformed("frame-body-timeout".into())
                })?
                .map_err(|e| sharescreen_protocol::ProtocolError::Malformed(format!("io: {e}")))?;
            if n == 0 {
                return Err(sharescreen_protocol::ProtocolError::Truncated);
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
        let body = self.buf[sharescreen_protocol::LEN_PREFIX..want].to_vec();
        self.buf.drain(..want);
        self.want = None;
        Ok(Some(body))
    }
}

/// 寫出完整已編碼 frame（含長度前綴）＋ flush，帶時限。
pub async fn write_all_with_timeout<IO>(
    stream: &mut IO,
    frame: &[u8],
    deadline: Duration,
) -> Result<(), FramingError>
where
    IO: tokio::io::AsyncWrite + Unpin,
{
    let write = async {
        stream.write_all(frame).await?;
        stream.flush().await?;
        Ok::<(), std::io::Error>(())
    };
    tokio::time::timeout(deadline, write)
        .await
        .map_err(|_| sharescreen_protocol::ProtocolError::Malformed("write-timeout".into()))?
        .map_err(|e| sharescreen_protocol::ProtocolError::Malformed(format!("io: {e}")))
}
