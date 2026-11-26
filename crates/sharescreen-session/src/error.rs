//! session 錯誤。訊息一律為英文 token／簡短描述，不包含秘密。

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("identity already exists: {0}")]
    AlreadyExists(String),
    #[error("{0}")]
    Identity(String),
    #[error("{0}")]
    Trust(String),
    #[error("i/o: {0}")]
    Io(String),
    #[error("{0}")]
    Transport(String),
    #[error("{0}")]
    Protocol(String),
    #[error("{0}")]
    Input(String),
    #[error("{0}")]
    State(String),
    #[error("{0}")]
    Backend(String),
}
