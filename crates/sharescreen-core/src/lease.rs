//! 租約（control lease）與 watchdog 設定。
//!
//! ARCHITECTURE.md：游標跨入新 surface 即移轉 lease；watchdog 獨立於
//! 影像解碼。watchdog 逾時撤銷租約、解除游標限制、SendInput key-up。

use serde::{Deserialize, Serialize};

use crate::types::Millis;

/// 租約識別；每次轉移遞增（每 session 重置為 1 亦可，取單調即可）。
pub type LeaseId = u64;

/// 目前游標／輸入控制權屬於誰。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LeaseState {
    /// 尚無（未配對／未連線）。
    Idle,
    /// Mac 本機內建面板。
    MacLocal,
    /// 遠端（Windows Agent 注入中），帶租約編號。
    Remote(LeaseId),
    /// 放棄中（斷線重整）。
    Suspended,
}

/// Watchdog 參數（可由設定覆寫，須落在安全範圍）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchdogConfig {
    /// 間 1 秒。
    pub heartbeat_interval: Millis,
    /// 逾時 3 秒未收到室友心跳。
    pub lease_timeout: Millis,
    /// 模式切換各階段容忍上限（prepare/first-frame/commit 各自）。
    pub prepare_deadline: Millis,
    /// 首幀等待上限。
    pub first_frame_deadline: Millis,
    /// commit-ack 上限。
    pub commit_deadline: Millis,
}

impl Default for WatchdogConfig {
    fn default() -> Self {
        WatchdogConfig {
            heartbeat_interval: 1000,
            lease_timeout: 3000,
            prepare_deadline: 1500,
            first_frame_deadline: 2000,
            commit_deadline: 800,
        }
    }
}

impl WatchdogConfig {
    /// heartbeat 合理上限（60 秒已不再有意義）。
    pub const MAX_INTERVAL: Millis = 60_000;
    /// 各種 deadline 的合理上限（5 分鐘）。
    pub const MAX_DEADLINE: Millis = 300_000;

    /// 檢查設定是否安全。
    ///
    /// - heartbeat ≥ 200ms 且 ≤ [`MAX_INTERVAL`]
    /// - lease_timeout ≥ 2 × heartbeat（心跳至少允許掉一包），
    ///   以 checked 運算避免 i64 溢位
    /// - 各 deadline ≥ 100ms 且 ≤ [`MAX_DEADLINE`]
    pub fn is_sane(&self) -> bool {
        let beat = self.heartbeat_interval;
        if !(200..=Self::MAX_INTERVAL).contains(&beat) {
            return false;
        }
        match beat.checked_mul(2) {
            Some(twice) if self.lease_timeout >= twice => {}
            _ => return false,
        }
        if self.lease_timeout > Self::MAX_DEADLINE {
            return false;
        }
        for d in [
            self.prepare_deadline,
            self.first_frame_deadline,
            self.commit_deadline,
        ] {
            if !(100..=Self::MAX_DEADLINE).contains(&d) {
                return false;
            }
        }
        true
    }
}
