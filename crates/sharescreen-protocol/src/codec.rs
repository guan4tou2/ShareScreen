//! 長度前綴 JSON 幀編碼。
//!
//! Frame = 4-byte little-endian length + JSON bytes of [`Envelope`]。
//! 所有編解碼都檢查上限；上限見 [`MAX_FRAME`]、[`MAX_FRAME_VIDEO`]。
//! 第一版以 JSON（可讀、穩定）而非 binary：效能 margin 允許，
//! 控制訊息極小；視訊 frame 的 data base64 為 1.33×，首版可接受，
//! 之後可切換 `codec` 協商為 CBOR（標記為未實作，記於 PROTOCOL.md）。

use serde::de::DeserializeOwned;

use crate::error::{check_size, ProtocolError};
use crate::frames::{Envelope, ProtoVersion, VideoMsg, PROTOCOL_CURRENT};

/// 單個 control frame 最大位元組（防 DoS）。
pub const MAX_FRAME: usize = 16 * 1024;

/// 單個 video frame 最大位元組（encode 過後）。
pub const MAX_FRAME_VIDEO: usize = 6 * 1024 * 1024;

/// Frame 長度前綴寬度。
pub const LEN_PREFIX: usize = 4;

/// 編譯 Envelope 為 frame bytes，強制 [`MAX_FRAME`] 上限。
pub fn encode(env: &Envelope) -> Result<Vec<u8>, ProtocolError> {
    encode_with_limit(env, MAX_FRAME, false)
}

/// 編譯帶上限；`video` 為 true 時檢查 [`MAX_FRAME_VIDEO`]。
pub fn encode_with_limit(
    env: &Envelope,
    _limit: usize,
    _video: bool,
) -> Result<Vec<u8>, ProtocolError> {
    let body =
        serde_json::to_vec(env).map_err(|e| ProtocolError::Malformed(format!("encode: {e}")))?;
    let max = if _video { MAX_FRAME_VIDEO } else { MAX_FRAME };
    check_size(body.len(), max)?;
    // 版本檢查在編碼端也執行，避免誤送不符版本。
    if env.protocol.0 != PROTOCOL_CURRENT.0 || env.protocol.1 > PROTOCOL_CURRENT.1 {
        return Err(ProtocolError::VersionMismatch {
            got: env.protocol,
            want: PROTOCOL_CURRENT,
        });
    }
    let mut out = Vec::with_capacity(LEN_PREFIX + body.len());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// 首三步 decode：讀出一整帧（caller 負責先湊夠 buffer）。
pub fn split_frame(buf: &[u8]) -> Result<Option<Vec<u8>>, ProtocolError> {
    if buf.len() < LEN_PREFIX {
        return Ok(None); // 未滿 header，等待更多
    }
    let len = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    check_size(len, MAX_FRAME)?;
    if buf.len() < LEN_PREFIX + len {
        return Ok(None);
    }
    Ok(Some(buf[LEN_PREFIX..LEN_PREFIX + len].to_vec()))
}

/// 解碼一個 frame body 為 Envelope，檢查版本。
pub fn decode(body: &[u8]) -> Result<Envelope, ProtocolError> {
    check_size(body.len(), MAX_FRAME)?;
    let env: Envelope =
        serde_json::from_slice(body).map_err(|e| ProtocolError::Malformed(format!("json: {e}")))?;
    if env.protocol.0 != PROTOCOL_CURRENT.0 || env.protocol.1 > PROTOCOL_CURRENT.1 {
        return Err(ProtocolError::VersionMismatch {
            got: env.protocol,
            want: PROTOCOL_CURRENT,
        });
    }
    Ok(env)
}

/// 解碼完整 frame bytes（含 length prefix）。
pub fn decode_wire(buf: &[u8]) -> Result<Envelope, ProtocolError> {
    let body = split_frame(buf)?.ok_or(ProtocolError::Truncated)?;
    decode(&body)
}

/// 通用 typed decode（tests 用）。
pub fn decode_unchecked<T: DeserializeOwned>(body: &[u8]) -> Result<T, ProtocolError> {
    serde_json::from_slice(body).map_err(|e| ProtocolError::Malformed(format!("json: {e}")))
}

/// video frame 之編碼（無 length prefix — 由視訊 channel 邊界處理；
/// 這裡提供 JSON bytes 並檢查上限）。
pub fn encode_video(msg: &VideoMsg) -> Result<Vec<u8>, ProtocolError> {
    let body = serde_json::to_vec(msg)
        .map_err(|e| ProtocolError::Malformed(format!("encode video: {e}")))?;
    check_size(body.len(), MAX_FRAME_VIDEO)?;
    if msg.protocol.0 != PROTOCOL_CURRENT.0 || msg.protocol.1 > PROTOCOL_CURRENT.1 {
        return Err(ProtocolError::VersionMismatch {
            got: msg.protocol,
            want: PROTOCOL_CURRENT,
        });
    }
    Ok(body)
}

/// video 的 decode。
pub fn decode_video(body: &[u8]) -> Result<VideoMsg, ProtocolError> {
    check_size(body.len(), MAX_FRAME_VIDEO)?;
    let msg: VideoMsg = serde_json::from_slice(body)
        .map_err(|e| ProtocolError::Malformed(format!("json video: {e}")))?;
    if msg.protocol.0 != PROTOCOL_CURRENT.0 || msg.protocol.1 > PROTOCOL_CURRENT.1 {
        return Err(ProtocolError::VersionMismatch {
            got: msg.protocol,
            want: PROTOCOL_CURRENT,
        });
    }
    Ok(msg)
}

#[inline]
pub fn protocol_version(v: ProtoVersion) -> bool {
    v == PROTOCOL_CURRENT
}
