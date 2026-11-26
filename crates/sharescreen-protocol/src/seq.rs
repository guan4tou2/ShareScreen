//! 單調序號（防重播／防亂序）。

use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;

/// 帶序列窗規則的序號追蹤。
///
/// 第 1 版只需「嚴格遞增」；不再支援重訂 window（純控制與輸入流都以
/// 遞增序號保證）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seq {
    last: u64,
}

impl Seq {
    /// 初始追蹤器（下一個合法值為 1）。
    pub const fn new() -> Self {
        Seq { last: 0 }
    }

    /// 確認序號；違序回 [`ProtocolError::Sequence`]。
    pub fn accept(&mut self, got: u64) -> Result<u64, ProtocolError> {
        if got <= self.last {
            return Err(ProtocolError::Sequence {
                got,
                last: self.last,
            });
        }
        self.last = got;
        Ok(got)
    }

    /// 目前最後接受之序號。
    pub const fn last(&self) -> u64 {
        self.last
    }
}
