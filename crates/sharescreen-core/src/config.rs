//! 版本化設定與驗證（F11）。
//!
//! - `version` 欄位決定解析方式；不明版本回 [`ConfigError::UnsupportedVersion`]。
//! - 破損／不可解析時由呼叫端呼叫 [`AppConfig::default_json`] 回復安全預設。
//! - 只保存公開 ID 與幾何設定；pairing secret 屬平台 keychain（不在此）。

use serde::{Deserialize, Serialize};

use crate::lease::WatchdogConfig;
use crate::topology::{DisplayId, Ppi};
use crate::types::Millis;

/// 設定檔版本。
pub const CONFIG_VERSION: u32 = 1;

/// 使用者 UI 狀態（供選單列／Agent 顯示）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiState {
    /// 英數 token：disconnected / unpaired / windows-active / preparing-mac /
    /// mac-active / restoring / error …（供測試斷言用）。
    pub state_token: String,
    /// 人類可讀的繁體訊息。
    pub message: String,
}

/// 實體顯示器 profile（由使用者排列／保存的穩定幾何）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayProfile {
    /// 穩定顯示器 ID。
    pub stable_id: DisplayId,
    /// 名稱（如「Built-in Retina Display」、「DELL SE2722H」）。
    pub name: String,
    /// 全域邏輯矩形。
    pub logical: (i64, i64, i64, i64),
    /// 縮放比 ×100。
    pub ppi: u32,
    /// 是否標記為 Dell（mac mode 的 virtual display 目標）。
    pub dell: bool,
}

impl DisplayProfile {
    /// 轉回 core 的 Display。
    pub fn to_display(&self) -> Result<crate::topology::Display, ConfigError> {
        let (x, y, w, h) = self.logical;
        if w <= 0 || h <= 0 {
            return Err(ConfigError::InvalidProfile(format!(
                "display {} 尺寸非法",
                self.stable_id
            )));
        }
        if self.ppi == 0 {
            return Err(ConfigError::InvalidProfile(format!(
                "display {} ppi 為 0",
                self.stable_id
            )));
        }
        Ok(crate::topology::Display {
            id: self.stable_id.clone(),
            name: self.name.clone(),
            logical: crate::topology::LogicalRect {
                x,
                y,
                size: crate::topology::LogicalSize {
                    width: w,
                    height: h,
                },
            },
            ppi: Ppi { scaled: self.ppi },
        })
    }
}

/// Mac 模式佈局（虛擬顯示器設定）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacModeLayout {
    /// 虛擬顯示器寬。
    pub virtual_width: i64,
    /// 虛擬顯示器高。
    pub virtual_height: i64,
    /// 虛擬顯示器放置（相對 Dell surface 的全域位置）。
    pub at: (i64, i64),
}

impl Default for MacModeLayout {
    fn default() -> Self {
        MacModeLayout {
            virtual_width: 1920,
            virtual_height: 1080,
            at: (0, 0),
        }
    }
}

/// 版本化設定。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    /// 設定版本（僅支援 [`CONFIG_VERSION`]）。
    pub version: u32,
    /// 顯示器 profiles。
    pub displays: Vec<DisplayProfile>,
    /// mac mode 佈局。
    pub mac_layout: MacModeLayout,
    /// watchdog。
    pub watchdog: WatchdogConfig,
    /// 自動啟動（使用者選擇）。
    pub autostart: bool,
    /// 最後保存時間（毫秒； AUDIT 用）。
    #[serde(default)]
    pub saved_at: Option<Millis>,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            version: CONFIG_VERSION,
            displays: Vec::new(),
            mac_layout: MacModeLayout::default(),
            watchdog: WatchdogConfig::default(),
            autostart: false,
            saved_at: None,
        }
    }
}

impl AppConfig {
    /// 標記保存時間。
    pub fn set_saved_at(&mut self, now: Millis) {
        self.saved_at = Some(now);
    }
}

impl AppConfig {
    /// 最小化驗證。
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.version != CONFIG_VERSION {
            return Err(ConfigError::UnsupportedVersion(self.version));
        }
        let mut dell_count = 0;
        for d in &self.displays {
            let _ = d.to_display()?;
            if d.dell {
                dell_count += 1;
            }
        }
        if dell_count > 1 {
            return Err(ConfigError::MultipleDell);
        }
        if !self.watchdog.is_sane() {
            return Err(ConfigError::InvalidProfile("watchdog 設定不安全".into()));
        }
        if self.mac_layout.virtual_width <= 0 || self.mac_layout.virtual_height <= 0 {
            return Err(ConfigError::InvalidProfile("虛擬顯示器尺寸非法".into()));
        }
        Ok(())
    }

    /// 序列化。
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// 安全預設 JSON（破損回復用）。
    pub fn default_json() -> Result<String, serde_json::Error> {
        AppConfig::default().to_json()
    }

    /// 從 JSON 載入；不合法回 Err（呼叫端改用 [`AppConfig::default_json`]）。
    pub fn from_json(s: &str) -> Result<Self, ConfigError> {
        let cfg: AppConfigRaw =
            serde_json::from_str(s).map_err(|e| ConfigError::Json(e.to_string()))?;
        let cfg = cfg.into_versioned()?;
        cfg.validate()?;
        Ok(cfg)
    }
}

/// 內部：解析時先取 version 欄位。
#[derive(Deserialize)]
struct AppConfigRaw {
    version: serde_json::Value,
    #[serde(default)]
    displays: serde_json::Value,
    #[serde(default)]
    mac_layout: Option<MacModeLayout>,
    #[serde(default)]
    watchdog: Option<WatchdogConfig>,
    #[serde(default)]
    autostart: Option<bool>,
    #[serde(default)]
    saved_at: Option<Millis>,
}

impl AppConfigRaw {
    fn into_versioned(self) -> Result<AppConfig, ConfigError> {
        let version = self
            .version
            .as_u64()
            .ok_or_else(|| ConfigError::Json("version 欄位缺失或非法".into()))?;
        if version != CONFIG_VERSION as u64 {
            return Err(ConfigError::UnsupportedVersion(version as u32));
        }
        let displays: Vec<DisplayProfile> = serde_json::from_value(self.displays)
            .map_err(|e| ConfigError::Json(format!("displays：{e}")))?;
        let mac_layout = self.mac_layout.unwrap_or_default();
        let watchdog = self.watchdog.unwrap_or_default();
        let autostart = self.autostart.unwrap_or(false);
        let saved_at = self.saved_at;
        Ok(AppConfig {
            version: CONFIG_VERSION,
            displays,
            mac_layout,
            watchdog,
            autostart,
            saved_at,
        })
    }
}

/// 設定相關錯誤。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// 版本不支援。
    #[error("設定版本不支援：{0}")]
    UnsupportedVersion(u32),
    /// JSON 解析失敗。
    #[error("設定解析失敗：{0}")]
    Json(String),
    /// profile 內容不合規。
    #[error("設定不合規：{0}")]
    InvalidProfile(String),
    /// Dell 標記多筆。
    #[error("僅允許一台 Dell 顯示器標記")]
    MultipleDell,
}
