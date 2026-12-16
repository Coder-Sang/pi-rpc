//! Native user entries with borrowed inline blocks and file-backed image ranges.
use super::fields;
use crate::{
    Error, Result,
    codec::JsonlOutput,
    protocol::{ContentBlock, FileImage},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Serialize, Serializer, ser::SerializeMap};
use std::{fmt, fs::File, io::Write};

const RAW_BYTES: usize = 48 * 1024; // Multiple of three, so only the final chunk is padded.
const ENCODED_BYTES: usize = RAW_BYTES / 3 * 4;

/// A borrowed content block for an image-capable native user entry.
pub enum SessionUserContentBlock<'a> {
    /// A native text block or an image already supplied as Base64.
    Inline(&'a ContentBlock),
    /// An opened stable range emitted as a native inline Base64 image.
    ///
    /// No file path or range metadata enters the session. On Unix, reads do
    /// not move the file cursor. Elsewhere, the cursor is saved and restored;
    /// callers must not use its cursor concurrently, including through aliases.
    FileImage {
        image: &'a FileImage,
        mime_type: &'a str,
    },
}

impl SessionUserContentBlock<'_> {
    pub(super) fn validate(&self) -> Result<()> {
        match self {
            Self::Inline(block @ (ContentBlock::Text { .. } | ContentBlock::Image { .. })) => {
                fields::block(block)
            }
            Self::Inline(_) => Err(Error::Protocol(
                "content block not allowed for native user role".into(),
            )),
            Self::FileImage { image, .. } => image
                .offset
                .checked_add(image.len)
                .map(|_| ())
                .ok_or(Error::InvalidFileRange),
        }
    }
}

pub(super) fn write_user_entry(
    line: &mut JsonlOutput<'_, impl Write>,
    id: &str,
    parent_id: Option<&str>,
    timestamp: &str,
    timestamp_ms: u64,
    blocks: &[SessionUserContentBlock<'_>],
) -> Result<()> {
    line.fragment(b"{\"id\":")?;
    line.value(id)?;
    line.fragment(b",\"parentId\":")?;
    line.value(&parent_id)?;
    line.fragment(b",\"timestamp\":")?;
    line.value(timestamp)?;
    line.fragment(b",\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":[")?;
    let mut scratch = None;
    for (index, block) in blocks.iter().enumerate() {
        if index != 0 {
            line.fragment(b",")?;
        }
        match block {
            SessionUserContentBlock::Inline(block) => line.value(&InlineBlock(block))?,
            SessionUserContentBlock::FileImage { image, mime_type } => {
                line.fragment(b"{\"data\":\"")?;
                write_base64(line, image, &mut scratch)?;
                line.fragment(b"\",\"mimeType\":")?;
                line.value(*mime_type)?;
                line.fragment(b",\"type\":\"image\"}")?;
            }
        }
    }
    line.fragment(b"],\"timestamp\":")?;
    line.value(&timestamp_ms)?;
    line.fragment(b"}}")
}

// Serialize the same native inner object keys as user_message in the crate's
// default serde_json map ordering, without constructing a Value/body copy.
struct InlineBlock<'a>(&'a ContentBlock);

enum Field<'a> {
    Text(&'a str),
    Value(&'a serde_json::Value),
}
impl Serialize for Field<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Self::Text(s) => serializer.serialize_str(s),
            Self::Value(value) => value.serialize(serializer),
        }
    }
}

impl Serialize for InlineBlock<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let (extra, mut fields) = match self.0 {
            ContentBlock::Text {
                text,
                text_signature,
                extra,
            } => {
                let mut fields = vec![("type", Field::Text("text")), ("text", Field::Text(text))];
                if let Some(signature) = text_signature {
                    fields.push(("textSignature", Field::Text(signature)));
                }
                (extra, fields)
            }
            ContentBlock::Image {
                data,
                mime_type,
                extra,
            } => (
                extra,
                vec![
                    ("type", Field::Text("image")),
                    ("data", Field::Text(data)),
                    ("mimeType", Field::Text(mime_type)),
                ],
            ),
            _ => return Err(serde::ser::Error::custom("unsupported native user block")),
        };
        fields.extend(
            extra
                .iter()
                .map(|(key, value)| (key.as_str(), Field::Value(value))),
        );
        fields.sort_unstable_by(|a, b| a.0.cmp(b.0));
        let mut map = serializer.serialize_map(Some(fields.len()))?;
        for (key, value) in fields {
            map.serialize_entry(key, &value)?;
        }
        map.end()
    }
}

struct Scratch {
    raw: Vec<u8>,
    encoded: Vec<u8>,
}

fn write_base64(
    line: &mut JsonlOutput<'_, impl Write>,
    image: &FileImage,
    scratch: &mut Option<Scratch>,
) -> Result<()> {
    if image.len == 0 {
        return Ok(());
    }
    line.require_room(u128::from(image.len).div_ceil(3) * 4)?;
    let scratch = scratch.get_or_insert_with(|| Scratch {
        raw: vec![0; RAW_BYTES],
        encoded: vec![0; ENCODED_BYTES],
    });
    read_image_range(&image.file, image.offset, |read| {
        let mut remaining = image.len;
        let mut offset = image.offset;
        while remaining != 0 {
            let n = remaining.min(RAW_BYTES as u64) as usize;
            read(&mut scratch.raw[..n], offset).map_err(file_error)?;
            let written = STANDARD
                .encode_slice(&scratch.raw[..n], &mut scratch.encoded)
                .expect("fixed output scratch has room for its full input");
            line.fragment(&scratch.encoded[..written])?;
            remaining -= n as u64;
            offset += n as u64; // Entire range was checked before any entry output.
        }
        Ok(())
    })
}

fn file_error(error: impl fmt::Display) -> Error {
    Error::Transport(format!("session image file: {error}"))
}

type ReadChunk<'a> = dyn FnMut(&mut [u8], u64) -> std::io::Result<()> + 'a;

#[cfg(unix)]
fn read_image_range(
    file: &File,
    _offset: u64,
    consume: impl FnOnce(&mut ReadChunk<'_>) -> Result<()>,
) -> Result<()> {
    use std::os::unix::fs::FileExt;
    consume(&mut |bytes, offset| file.read_exact_at(bytes, offset))
}

#[cfg(not(unix))]
fn read_image_range(
    file: &File,
    offset: u64,
    consume: impl FnOnce(&mut ReadChunk<'_>) -> Result<()>,
) -> Result<()> {
    read_and_restore_cursor(file, offset, consume)
}

#[cfg(any(not(unix), test))]
fn read_and_restore_cursor(
    file: &File,
    offset: u64,
    consume: impl FnOnce(&mut ReadChunk<'_>) -> Result<()>,
) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom};

    // The Windows std offset-read operation changes the cursor too. An
    // exclusive cursor borrow (including aliases) from the caller lets us
    // restore it on success, read failure, write failure, or unwind.
    struct Restore<'a> {
        file: &'a File,
        position: u64,
        active: bool,
    }
    impl Restore<'_> {
        fn seek_back(&mut self) -> std::io::Result<()> {
            self.file.seek(SeekFrom::Start(self.position))?;
            self.active = false;
            Ok(())
        }
    }
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            if self.active {
                let _ = self.seek_back();
            }
        }
    }

    let mut cursor = file;
    let position = cursor.stream_position().map_err(file_error)?;
    let mut restore = Restore {
        file,
        position,
        active: true,
    };
    let result = cursor
        .seek(SeekFrom::Start(offset))
        .map_err(file_error)
        .and_then(|_| consume(&mut |bytes, _offset| cursor.read_exact(bytes)));
    let restored = restore.seek_back().map_err(file_error);
    result.and(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom};

    #[test]
    fn portable_cursor_fallback_restores_position_on_success_and_failure() {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"prefix-image-suffix").unwrap();
        file.seek(SeekFrom::Start(3)).unwrap();
        for fail in [false, true] {
            let result = read_and_restore_cursor(&file, 7, |read| {
                let mut bytes = [0; 5];
                read(&mut bytes, 7).map_err(file_error)?;
                assert_eq!(&bytes, b"image");
                if fail {
                    return Err(Error::Transport("simulated sink failure".into()));
                }
                Ok(())
            });
            assert_eq!(result.is_err(), fail);
            assert_eq!(file.stream_position().unwrap(), 3);
        }
        assert!(matches!(
            read_and_restore_cursor(&file, 7, |read| {
                read(&mut [0; 50], 7).map_err(file_error)
            }),
            Err(Error::Transport(_))
        ));
        assert_eq!(file.stream_position().unwrap(), 3);
    }
}
