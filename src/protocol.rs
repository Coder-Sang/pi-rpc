//! Wire types from the pinned Pi sources listed in docs/compatibility.md.
//! Tool, provider and extension payloads remain open JSON. Unknown events retain
//! their complete record. Known event decoding never falls back to Unknown.
#![doc = include_str!("../docs/migration-0.3.md")]
use serde::Deserialize;
use serde_json::{Map, Value};
pub type Extra = Map<String, Value>;
// Optional TypeScript numbers may be absent, but explicit null is not a number.
#[cfg(any(
    feature = "pi_1_3",
    feature = "pi_1_4",
    feature = "pi_1_5",
    feature = "pi_1_6",
    feature = "pi_1_7",
    feature = "pi_1_8",
    feature = "pi_1_9",
    feature = "pi_1_10"
))]
fn optional_number<'de, D>(d: D) -> std::result::Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    f64::deserialize(d).map(Some)
}
// deserialize_with (without default) makes absence invalid while allowing null.
fn required_nullable<'de, D, T>(d: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d)
}

mod command;
mod decode;
mod event;
mod message;
mod milliseconds;
mod profile;
mod response;
mod session;
mod ui;

#[cfg(feature = "bolt_message_id")]
pub mod bolt_message_id_v1;

pub use command::{
    Command, FileImage, ImageSource, InputImage, PromptDisposition, QueueMode,
    QueuedInputDisposition, StreamingBehavior, ThinkingLevel, UserInput,
};
pub use decode::{Event, Record, decode_record};
pub use event::{CompactionReason, SummarySource};
pub use profile::PiProtocol;
pub(crate) use profile::Sealed;
#[cfg(feature = "pi_1_3")]
profile::protocol_version!(v1_3, Pi13, 3);
#[cfg(feature = "pi_1_4")]
profile::protocol_version!(v1_4, Pi14, 4);
#[cfg(feature = "pi_1_5")]
profile::protocol_version!(v1_5, Pi15, 5);
#[cfg(feature = "pi_1_6")]
profile::protocol_version!(v1_6, Pi16, 6);
#[cfg(feature = "pi_1_7")]
profile::protocol_version!(v1_7, Pi17, 7);
#[cfg(feature = "pi_1_8")]
profile::protocol_version!(v1_8, Pi18, 8);
#[cfg(feature = "pi_1_9")]
profile::protocol_version!(v1_9, Pi19, 9);
#[cfg(feature = "pi_1_10")]
profile::protocol_version!(v1_10, Pi110, 10);
pub use message::{ContentBlock, Cost, ImageContent, ImageType, Message, MessageContent, Usage};
pub use response::{
    BashResult, Commands, CompactionResult, Disposition, ExportPath, ForkMessage, ForkMessages,
    ForkResult, LastAssistantText, Level, Levels, Messages, ModelCycle, Models, Queue, Response,
    SessionChange, SessionState, SessionStats, SlashCommand, SourceInfo, TokenTotals,
};
pub use session::{ContextReplacement, Entries, EntryData, SessionEntry, SessionTreeNode, Tree};
pub use ui::{UiAnswer, UiMethod, UiRequest};
