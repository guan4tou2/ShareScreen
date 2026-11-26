//! 基本識別與時間型別。全部皆可比較、可序列化、長度有界。

use serde::{Deserialize, Serialize};

/// 有界字串（最長 [`Ident::MAX_LEN`] 位元組，UTF-8）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Ident(String);

impl Ident {
    /// 最長位元組數。
    pub const MAX_LEN: usize = 64;

    /// 建立 Ident；超長或為空則拒絕。
    pub fn new(s: impl Into<String>) -> Result<Self, IdentError> {
        let s = s.into();
        if s.is_empty() {
            return Err(IdentError::Empty);
        }
        if s.len() > Self::MAX_LEN {
            return Err(IdentError::TooLong(s.len()));
        }
        Ok(Ident(s))
    }

    /// 建立內部用的靜態 Ident（僅供內部常數；呼叫端須保證長度合法）。
    pub fn from_static(s: &'static str) -> Self {
        debug_assert!(s.len() <= Self::MAX_LEN && !s.is_empty());
        Ident(s.to_owned())
    }

    /// 借出字串內容。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Ident {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<Ident> for String {
    fn from(v: Ident) -> Self {
        v.0
    }
}

impl TryFrom<String> for Ident {
    type Error = IdentError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Ident::new(s)
    }
}

/// Ident 驗證錯誤。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdentError {
    /// 空字串。
    #[error("識別字不可為空")]
    Empty,
    /// 超過長度上限。
    #[error("識別字過長：{0} bytes")]
    TooLong(usize),
}

/// 單調遞增的邏輯時間（毫秒；由宿主提供，核心不代表牆鐘）。
pub type Millis = u64;
