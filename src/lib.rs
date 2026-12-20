//! Async, bounded Pi 1.3.0–1.10.0 RPC with statically versioned events.
//!
//! See the [README](https://github.com/Coder-Sang/pi-rpc/blob/v0.4.0/README.md)
//! for the default-feature local-process example. It is included below when
//! `subprocess` and `pi_1_8` are enabled; other builds document their enabled APIs.
#![cfg_attr(
    all(feature = "subprocess", feature = "pi_1_8"),
    doc = include_str!("../README.md")
)]
#![forbid(unsafe_code)]
pub mod client;
pub mod codec;
mod json;
#[cfg(feature = "session_file")]
mod owned;
pub mod protocol;
#[cfg(feature = "session_file")]
pub mod session_file;
#[cfg(feature = "subprocess")]
pub mod subprocess;
pub mod transport;
mod version;

pub use client::{AutoConnection, CallOptions, Config, PiClient, PiConnection, PiEvents, UiPolicy};
#[cfg(feature = "pi_1_3")]
pub use protocol::Pi13;
#[cfg(feature = "pi_1_4")]
pub use protocol::Pi14;
#[cfg(feature = "pi_1_5")]
pub use protocol::Pi15;
#[cfg(feature = "pi_1_6")]
pub use protocol::Pi16;
#[cfg(feature = "pi_1_7")]
pub use protocol::Pi17;
#[cfg(feature = "pi_1_8")]
pub use protocol::Pi18;
#[cfg(feature = "pi_1_9")]
pub use protocol::Pi19;
#[cfg(feature = "pi_1_10")]
pub use protocol::Pi110;
pub use protocol::PiProtocol;
#[cfg(feature = "bolt_message_id")]
pub use protocol::bolt_message_id_v1::BoltMessageIdV1;
#[cfg(feature = "subprocess")]
pub use subprocess::{AutoProcess, PiProcess, ProcessOptions};
pub use transport::{ConnectionInfo, Transport, VersionSource};

/// Latest reviewed Pi release; not the entire supported version range.
pub const PI_VERSION: &str = "1.10.0";
/// Inclusive supported range of canonical three-component Pi releases.
pub const PI_VERSION_REQUIREMENT: &str = ">=1.3.0, <=1.10.0";
/// Upstream commit of the latest reviewed release, [`PI_VERSION`].
pub const SOURCE_COMMIT: &str = "23b38e60d3506a7fefc2b31db65e680f4d7a8350";

/// The connection owner observes the terminal cause. A waiting command may instead
/// receive its own delivery status with that cause.
/// Error messages never include inbound records or submitted prompts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Pi rejected {command}: {message}")]
    Rejected { command: String, message: String },
    #[error("command was not sent: {0}")]
    NotSent(String),
    #[error("command delivery outcome is unknown: {0}")]
    OutcomeUnknown(String),
    #[error("outbound JSON record exceeds {limit} bytes")]
    RecordTooLarge { limit: usize },
    #[error("invalid file range")]
    InvalidFileRange,
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("transport error: {0}")]
    Transport(String),
    #[error("process exited with code {0:?}")]
    ProcessExit(Option<i32>),
    #[error("bounded capacity exceeded: {0}")]
    Capacity(&'static str),
    #[error("event buffer overflow")]
    EventOverflow,
    #[error("peer reached EOF")]
    Eof,
    #[error("connection closed")]
    Closed,
    #[error("close deadline elapsed")]
    CloseTimeout,
    #[error("process terminated by owner")]
    Terminated,
    #[error("unsupported or mismatched Pi version (supported {PI_VERSION_REQUIREMENT})")]
    Version,
    #[error("Pi {version} requires the {feature} feature")]
    VersionNotEnabled {
        version: String,
        feature: &'static str,
    },
    #[error("no Pi protocol feature is enabled")]
    NoProtocolEnabled,
    #[cfg(feature = "bolt_message_id")]
    #[error("runtime capability {0} has not been confirmed by the caller")]
    MissingCapability(&'static str),
}
pub type Result<T> = std::result::Result<T, Error>;
