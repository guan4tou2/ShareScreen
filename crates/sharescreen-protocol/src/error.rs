//! 協定錯誤。所有錯誤都是防呆級，可序列化為字串（不洩漏內容本身）。

use thiserror::Error;

/// 解碼／驗證失敗。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProtocolError {
    /// 版本不符。
    #[error("protocol version {got:?} incompatible (expected {want:?})")]
    VersionMismatch {
        /// 收到的版本主.minor。
        got: (u16, u16),
        /// 本端支援。
        want: (u16, u16),
    },
    /// 訊息過大（防 DoS）。
    #[error("frame too large: {got} > {max}")]
    TooLarge {
        /// 實際大小。
        got: usize,
        /// 上限。
        max: usize,
    },
    /// 用戶攻抬 frame 截斷。
    #[error("frame truncated")]
    Truncated,
    /// 序號未單調遞增（重播或亂序）。
    #[error("sequence violation: got {got}, expected > {last}")]
    Sequence {
        /// 收到的序號。
        got: u64,
        /// 最後接受的序號。
        last: u64,
    },
    /// malformed。
    #[error("malformed frame: {0}")]
    Malformed(String),
    /// 未知訊息類型。
    #[error("unknown message type: {0}")]
    UnknownType(String),
    /// 非法欄位。
    #[error("invalid field: {0}")]
    InvalidField(&'static str),
}

/// 大小上限判準。
pub fn check_size(len: usize, max: usize) -> Result<(), ProtocolError> {
    if len > max {
        Err(ProtocolError::TooLarge { got: len, max })
    } else {
        Ok(())
    }
}
