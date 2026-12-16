//! One owned wire plan for admission and emission. Large fields stay in their original storage.
use crate::protocol::{
    Command, FileImage, ImageSource, QueueMode, StreamingBehavior, ThinkingLevel, UiAnswer,
    UiRequest, UserInput,
};
use crate::{Error, Result};
use std::mem::size_of;

const SMALL_BYTES: usize = 8 * 1024;
const MIN_IMAGE_BYTES: usize = b"{\"type\":\"image\",\"data\":\"\",\"mimeType\":\"\"}".len();

pub(super) enum Part {
    Literal(&'static [u8]),
    Text(String),
    SharedText(std::sync::Arc<String>),
    File(FileImage),
}

pub(in crate::client) struct Record {
    pub(super) parts: Vec<Part>,
    pub(super) has_file: bool,
}

impl Part {
    fn string(&self) -> Option<&String> {
        match self {
            Self::Text(s) => Some(s),
            Self::SharedText(s) => Some(s.as_ref()),
            _ => None,
        }
    }
}

impl Record {
    pub(super) fn command(
        id: String,
        cmd: Command,
        max_resident: usize,
        message_id: Option<std::sync::Arc<String>>,
    ) -> Result<Self> {
        let mut r = Self {
            parts: Vec::new(),
            has_file: false,
        };
        r.literal(b"{\"id\":\"");
        r.text(id);
        r.literal(b"\",\"type\":\"");
        r.literal(cmd.name().as_bytes());
        r.literal(b"\"");
        match cmd {
            Command::Prompt {
                input,
                streaming_behavior,
            } => {
                r.input(input, max_resident)?;
                if let Some(behavior) = streaming_behavior {
                    r.literal(match behavior {
                        StreamingBehavior::Steer => b",\"streamingBehavior\":\"steer\"",
                        StreamingBehavior::FollowUp => b",\"streamingBehavior\":\"followUp\"",
                    });
                }
            }
            Command::Steer { input } | Command::FollowUp { input } => {
                r.input(input, max_resident)?
            }
            Command::NewSession {
                parent_session: Some(s),
            } => r.field(b",\"parentSession\":\"", s),
            Command::SetModel { provider, model_id } => {
                r.field(b",\"provider\":\"", provider);
                r.field(b",\"modelId\":\"", model_id);
            }
            Command::SetThinkingLevel { level } => {
                r.literal(b",\"level\":\"");
                r.literal(match level {
                    ThinkingLevel::Off => b"off",
                    ThinkingLevel::Minimal => b"minimal",
                    ThinkingLevel::Low => b"low",
                    ThinkingLevel::Medium => b"medium",
                    ThinkingLevel::High => b"high",
                    ThinkingLevel::Xhigh => b"xhigh",
                    ThinkingLevel::Max => b"max",
                });
                r.literal(b"\"");
            }
            Command::SetSteeringMode { mode } | Command::SetFollowUpMode { mode } => {
                r.literal(match mode {
                    QueueMode::All => b",\"mode\":\"all\"",
                    QueueMode::OneAtATime => b",\"mode\":\"one-at-a-time\"",
                });
            }
            Command::Compact {
                custom_instructions: Some(s),
            } => r.field(b",\"customInstructions\":\"", s),
            Command::SetAutoCompaction { enabled } | Command::SetAutoRetry { enabled } => {
                r.flag(b",\"enabled\":", enabled);
            }
            Command::Bash {
                command,
                exclude_from_context,
            } => {
                r.field(b",\"command\":\"", command);
                if let Some(enabled) = exclude_from_context {
                    r.flag(b",\"excludeFromContext\":", enabled);
                }
            }
            Command::ExportHtml {
                output_path: Some(s),
            } => r.field(b",\"outputPath\":\"", s),
            Command::SwitchSession { session_path } => {
                r.field(b",\"sessionPath\":\"", session_path)
            }
            Command::Fork { entry_id } => r.field(b",\"entryId\":\"", entry_id),
            Command::GetEntries { since: Some(s) } => r.field(b",\"since\":\"", s),
            Command::SetSessionName { name } => r.field(b",\"name\":\"", name),
            Command::NewSession {
                parent_session: None,
            }
            | Command::Compact {
                custom_instructions: None,
            }
            | Command::ExportHtml { output_path: None }
            | Command::GetEntries { since: None }
            | Command::Abort
            | Command::ClearQueue
            | Command::GetState
            | Command::CycleModel
            | Command::GetAvailableModels
            | Command::CycleThinkingLevel
            | Command::GetAvailableThinkingLevels
            | Command::AbortRetry
            | Command::AbortBash
            | Command::GetSessionStats
            | Command::Clone
            | Command::GetForkMessages
            | Command::GetTree
            | Command::GetLastAssistantText
            | Command::GetMessages
            | Command::GetCommands => {}
        }
        if let Some(message_id) = message_id {
            r.literal(b",\"message_id\":\"");
            r.parts.push(Part::SharedText(message_id));
            r.literal(b"\"");
        }
        r.literal(b"}");
        Ok(r)
    }

    pub(super) fn ui(request: &UiRequest, answer: UiAnswer) -> Result<Self> {
        answer.validate(request)?;
        let mut r = Self {
            parts: Vec::new(),
            has_file: false,
        };
        r.literal(b"{\"type\":\"extension_ui_response\"");
        r.field(b",\"id\":\"", request.id.clone());
        match answer {
            UiAnswer::Value(text) => r.field(b",\"value\":\"", text),
            UiAnswer::Confirmed(value) => r.flag(b",\"confirmed\":", value),
            UiAnswer::Cancel => r.flag(b",\"cancelled\":", true),
        }
        r.literal(b"}");
        Ok(r)
    }

    /// Use lengths only to choose a bounded small path. The actual cap is
    /// checked against the resulting bytes, not a separate escaping pass.
    pub(super) fn small(&self, limit: Option<usize>) -> Result<Option<Vec<u8>>> {
        if self.has_file {
            return Ok(None);
        }
        let bound = self.parts.iter().try_fold(1usize, |total, part| {
            let size = match part {
                Part::Literal(bytes) => bytes.len(),
                Part::Text(_) | Part::SharedText(_) => {
                    part.string().unwrap().len().checked_mul(6)?
                }
                Part::File(_) => return None,
            };
            total.checked_add(size).filter(|n| *n <= SMALL_BYTES)
        });
        let Some(bound) = bound else { return Ok(None) };
        let mut buffer = [0u8; SMALL_BYTES];
        let mut cursor = std::io::Cursor::new(&mut buffer[..bound]);
        use std::io::Write;
        for part in &self.parts {
            match part {
                Part::Literal(bytes) => cursor.write_all(bytes),
                Part::Text(_) | Part::SharedText(_) => {
                    let value = part.string().unwrap();
                    let mut start = 0;
                    let raw = value.as_bytes();
                    let mut escaped = [0; 6];
                    for (i, &b) in raw.iter().enumerate() {
                        if let Some(piece) = escaped_bytes(b, &mut escaped) {
                            cursor.write_all(&raw[start..i]).map_err(small_error)?;
                            cursor.write_all(piece).map_err(small_error)?;
                            start = i + 1;
                        }
                    }
                    cursor.write_all(&raw[start..])
                }
                Part::File(_) => unreachable!("only memory-backed records enter small encoding"),
            }
            .map_err(small_error)?;
        }
        let size = cursor.position() as usize;
        if let Some(limit) = limit
            && size > limit
        {
            return Err(Error::RecordTooLarge { limit });
        }
        cursor.write_all(b"\n").map_err(small_error)?;
        Ok(Some(buffer[..size + 1].to_vec()))
    }

    fn input(&mut self, input: UserInput, max_resident: usize) -> Result<()> {
        self.field(b",\"message\":\"", input.message);
        if let Some(images) = input.images {
            // Preserve small compaction even when its temporary plan would
            // exceed the retained budget. Bound construction if neither
            // representation can fit.
            let max_planned_images = max_resident / size_of::<Part>() / 7;
            let max_small_images = max_resident.min(SMALL_BYTES) / MIN_IMAGE_BYTES;
            if images.len() > max_planned_images.max(max_small_images) {
                return Err(Error::Capacity("writer bytes"));
            }
            self.literal(b",\"images\":[");
            for (index, image) in images.into_iter().enumerate() {
                if index != 0 {
                    self.literal(b",");
                }
                self.literal(b"{\"type\":\"image\",\"data\":\"");
                match image.source {
                    ImageSource::Base64(s) => self.text(s),
                    ImageSource::File(range) => {
                        range
                            .offset
                            .checked_add(range.len)
                            .ok_or(Error::InvalidFileRange)?;
                        self.has_file = true;
                        self.parts.push(Part::File(range));
                    }
                }
                self.literal(b"\"");
                self.field(b",\"mimeType\":\"", image.mime_type);
                self.literal(b"}");
            }
            self.literal(b"]");
        }
        Ok(())
    }
    fn literal(&mut self, value: &'static [u8]) {
        self.parts.push(Part::Literal(value));
    }
    fn text(&mut self, value: String) {
        self.parts.push(Part::Text(value));
    }
    fn field(&mut self, prefix: &'static [u8], value: String) {
        self.literal(prefix);
        self.text(value);
        self.literal(b"\"");
    }
    fn flag(&mut self, prefix: &'static [u8], value: bool) {
        self.literal(prefix);
        self.literal(if value { b"true" } else { b"false" });
    }

    pub(super) fn check_size(&self, limit: Option<usize>) -> Result<()> {
        let Some(limit) = limit else { return Ok(()) };
        // Base64 groups are padded independently. Each text byte can expand to at
        // most six bytes (JSON control escape), without inspecting its contents.
        let mut min = 0_u128;
        let mut max = 0_u128;
        for part in &self.parts {
            let (lo, hi) = match part {
                Part::Literal(s) => (s.len() as u128, s.len() as u128),
                Part::Text(_) | Part::SharedText(_) => {
                    let s = part.string().unwrap();
                    (s.len() as u128, 6 * s.len() as u128)
                }
                Part::File(f) => {
                    let n = 4 * u128::from(f.len).div_ceil(3);
                    (n, n)
                }
            };
            min += lo;
            max += hi;
            if min > limit as u128 {
                return Err(Error::RecordTooLarge { limit });
            }
        }
        if max <= limit as u128 {
            return Ok(());
        }
        let mut exact = min;
        for part in &self.parts {
            if let Some(s) = part.string() {
                for &byte in s.as_bytes() {
                    exact += u128::from(match escape(byte) {
                        Escape::None => 0_u8,
                        Escape::Short(_) => 1,
                        Escape::Unicode => 5,
                    });
                    if exact > limit as u128 {
                        return Err(Error::RecordTooLarge { limit });
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn retained_bytes(&self) -> Result<usize> {
        let error = Error::Capacity("writer bytes");
        let mut acc = self
            .parts
            .capacity()
            .checked_mul(size_of::<Part>())
            .ok_or(error.clone())?;
        for part in &self.parts {
            if let Some(s) = part.string() {
                acc = acc.checked_add(s.capacity()).ok_or(error.clone())?;
            }
        }
        Ok(acc)
    }
}

pub(super) enum Escape {
    None,
    Short(u8),
    Unicode,
}
pub(super) fn escape(b: u8) -> Escape {
    match b {
        b'"' | b'\\' => Escape::Short(b),
        8 => Escape::Short(b'b'),
        9 => Escape::Short(b't'),
        10 => Escape::Short(b'n'),
        12 => Escape::Short(b'f'),
        13 => Escape::Short(b'r'),
        0..=31 => Escape::Unicode,
        _ => Escape::None,
    }
}

fn small_error(_: std::io::Error) -> Error {
    Error::Protocol("small record exceeded its encoding bound".into())
}

pub(super) fn escaped_bytes(byte: u8, output: &mut [u8; 6]) -> Option<&[u8]> {
    match escape(byte) {
        Escape::None => None,
        Escape::Short(b) => {
            output[..2].copy_from_slice(&[b'\\', b]);
            Some(&output[..2])
        }
        Escape::Unicode => {
            const HEX: &[u8] = b"0123456789abcdef";
            *output = [
                b'\\',
                b'u',
                b'0',
                b'0',
                HEX[(byte >> 4) as usize],
                HEX[(byte & 15) as usize],
            ];
            Some(output)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_cap_uses_actual_id_escaping_and_padding_per_image() {
        let cases = ["", "中文", "x\n\u{1}\r\"\\"];
        for text in cases {
            let plan = |id: &str| {
                Record::command(
                    id.into(),
                    Command::Steer {
                        input: UserInput {
                            message: text.into(),
                            images: Some(
                                (1..=2)
                                    .map(|len| crate::protocol::InputImage {
                                        mime_type: "image/png".into(),
                                        source: ImageSource::File(FileImage {
                                            file: tempfile::tempfile().unwrap(),
                                            offset: 0,
                                            len,
                                        }),
                                    })
                                    .collect(),
                            ),
                        },
                    },
                    4096,
                    None,
                )
                .unwrap()
            };
            let expected = serde_json::to_vec(&serde_json::json!({
                "id":"pi-rpc-9","type":"steer","message":text,"images":[
                    {"type":"image","mimeType":"image/png","data":"AA=="},
                    {"type":"image","mimeType":"image/png","data":"AAA="}
                ]
            }))
            .unwrap()
            .len();
            let ninth = plan("pi-rpc-9");
            assert!(ninth.check_size(Some(expected)).is_ok());
            assert_eq!(
                ninth.check_size(Some(expected - 1)),
                Err(Error::RecordTooLarge {
                    limit: expected - 1
                })
            );
            assert_eq!(
                plan("pi-rpc-10").check_size(Some(expected)),
                Err(Error::RecordTooLarge { limit: expected })
            );
            assert!(plan("pi-rpc-10").check_size(None).is_ok());
        }
    }
}
