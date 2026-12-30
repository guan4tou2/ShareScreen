//! ShareScreen 版本化有界協定（編碼與防呆）。詳見 docs/PROTOCOL.md。

pub mod codec;
pub mod error;
pub mod frames;
pub mod roles;
pub mod seq;

pub use codec::{decode, encode, encode_with_limit, LEN_PREFIX, MAX_FRAME};
pub use error::ProtocolError;
pub use frames::{
    Capabilities, CodecConfig, CommitMode, ControlMsg, Envelope, InputEvent, InputKind, InputStats,
    MonitorInfo, MouseButton, PrepareMode, ProtoVersion, SharedInput, VideoArrivals,
    VideoCapabilities, VideoFrame, VideoMsg, VideoStats, PROTOCOL_CURRENT,
};
pub use seq::Seq;

pub mod network;
pub use network::{NetworkAdapter, NetworkInventory};
