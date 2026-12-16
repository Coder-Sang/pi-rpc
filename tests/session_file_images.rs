#![cfg(feature = "session_file")]

use base64::{Engine, engine::general_purpose::STANDARD};
use pi_rpc::{
    Error,
    protocol::{ContentBlock, EntryData, FileImage, MessageContent, SessionEntry},
    session_file::{
        SessionFile, SessionFileWriter, SessionHeader, SessionLimits, SessionUserContentBlock,
        user_message,
    },
};
use serde_json::json;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};

fn header() -> SessionHeader {
    SessionHeader::new("session", "2026-12-16T00:00:00Z", "/project")
}

fn write_image(image: &FileImage, limits: SessionLimits) -> pi_rpc::Result<Vec<u8>> {
    let mut writer = SessionFileWriter::new(Vec::new(), &header(), limits)?;
    writer.write_user_message(
        "a",
        None,
        "t",
        1,
        &[SessionUserContentBlock::FileImage {
            image,
            mime_type: "image/png",
        }],
    )?;
    writer.finish()
}

fn memory_image(data: &[u8], mime_type: &str) -> ContentBlock {
    ContentBlock::Image {
        data: STANDARD.encode(data),
        mime_type: mime_type.into(),
        extra: Default::default(),
    }
}

#[test]
fn mixed_blocks_ranges_padding_and_mime_match_native_encoder_byte_for_byte() {
    const RAW: usize = 48 * 1024;
    let source: Vec<_> = (0..(RAW + 14)).map(|i| (i % 251) as u8).collect();
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&source).unwrap();
    file.seek(SeekFrom::Start(5)).unwrap();
    let ranges = [
        (2, 0),
        (3, 1),
        (4, 2),
        (5, 3),
        (6, RAW + 1),
        (7, RAW + 2),
        (8, RAW + 3),
    ];
    let images: Vec<_> = ranges
        .iter()
        .map(|&(offset, len)| FileImage {
            file: file.try_clone().unwrap(),
            offset: offset as u64,
            len: len as u64,
        })
        .collect();
    let text = ContentBlock::Text {
        text: "escaped \n\"😀\\".into(),
        text_signature: Some("sig".into()),
        extra: [("example".into(), json!({"nested":["value"]}))]
            .into_iter()
            .collect(),
    };
    let inline = memory_image(b"inline base64", "image/webp");
    let mime_type = "image/例\"\\\n\0";
    let mut blocks = vec![SessionUserContentBlock::Inline(&text)];
    let mut expected_blocks = vec![text.clone()];
    for (i, image) in images.iter().enumerate() {
        blocks.push(SessionUserContentBlock::FileImage { image, mime_type });
        let (offset, len) = ranges[i];
        expected_blocks.push(memory_image(&source[offset..offset + len], mime_type));
        if i == 3 {
            blocks.push(SessionUserContentBlock::Inline(&inline));
            expected_blocks.push(inline.clone());
        }
    }
    blocks.push(SessionUserContentBlock::Inline(&text));
    expected_blocks.push(text.clone());
    let parent = SessionEntry {
        id: "parent".into(),
        parent_id: None,
        timestamp: "t".into(),
        data: EntryData::SessionInfo {
            name: Some("metadata".into()),
        },
    };
    let expected_entry = SessionEntry {
        id: "a\"\n😀".into(),
        parent_id: Some("parent".into()),
        timestamp: "t\"".into(),
        data: EntryData::Message {
            message: user_message(MessageContent::Blocks(expected_blocks), 300).unwrap(),
        },
    };
    let expected = SessionFile {
        header: header(),
        entries: vec![parent.clone(), expected_entry],
    };

    let mut writer =
        SessionFileWriter::new(Vec::new(), &header(), SessionLimits::default()).unwrap();
    writer.write_entry(&parent).unwrap();
    writer
        .write_user_message("a\"\n😀", Some("parent"), "t\"", 300, &blocks)
        .unwrap();
    assert_eq!(file.stream_position().unwrap(), 5);
    let bytes = writer.finish().unwrap();
    assert!(
        bytes == expected.encode(SessionLimits::default()).unwrap(),
        "streamed native JSONL differs from the buffered format"
    );
    assert_eq!(
        SessionFile::parse(&bytes, SessionLimits::default()).unwrap(),
        expected
    );
}

#[test]
fn file_image_byte_limits_are_exact_and_oversized_payload_is_rejected_before_reading() {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(b"abc").unwrap();
    let image = FileImage {
        file,
        offset: 0,
        len: 3,
    };
    let bytes = write_image(&image, SessionLimits::default()).unwrap();
    let longest = bytes.split(|b| *b == b'\n').map(|s| s.len()).max().unwrap();
    let exact = SessionLimits {
        max_file_bytes: bytes.len(),
        max_record_bytes: longest,
        max_entries: 1,
    };
    assert_eq!(write_image(&image, exact).unwrap(), bytes);
    assert_eq!(
        write_image(
            &image,
            SessionLimits {
                max_file_bytes: exact.max_file_bytes - 1,
                ..exact
            }
        ),
        Err(Error::Capacity("session file bytes"))
    );
    assert_eq!(
        write_image(
            &image,
            SessionLimits {
                max_record_bytes: exact.max_record_bytes - 1,
                ..exact
            }
        ),
        Err(Error::Capacity("record bytes"))
    );
    let image = FileImage {
        len: u64::MAX,
        ..image
    };
    assert_eq!(
        write_image(&image, exact),
        Err(Error::Capacity("record bytes"))
    );
    let invalid = FileImage { offset: 1, ..image };
    assert_eq!(write_image(&invalid, exact), Err(Error::InvalidFileRange));
}

#[test]
fn short_range_poison_preserves_alias_cursor_and_never_publishes_staged_file() {
    let mut file = tempfile::tempfile().unwrap();
    // One chunk can be written before encountering the short read.
    file.set_len(48 * 1024 + 3).unwrap();
    file.seek(SeekFrom::Start(19)).unwrap();
    let image = FileImage {
        file: file.try_clone().unwrap(),
        offset: 0,
        len: 96 * 1024,
    };
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("live.jsonl");
    std::fs::write(&live, b"existing").unwrap();
    let mut staged = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    let buf = BufWriter::new(staged.as_file_mut());
    let mut writer = SessionFileWriter::new(buf, &header(), SessionLimits::default()).unwrap();
    let error = writer
        .write_user_message(
            "a",
            None,
            "t",
            1,
            &[SessionUserContentBlock::FileImage {
                image: &image,
                mime_type: "image/png",
            }],
        )
        .unwrap_err();
    assert!(matches!(&error, Error::Transport(message) if message.contains("session image file:")));
    assert_eq!(file.stream_position().unwrap(), 19);
    assert_eq!(
        writer.write_user_message("a", None, "t", 1, &[]),
        Err(error.clone())
    );
    assert_eq!(writer.finish().err(), Some(error));
    drop(staged);
    assert_eq!(std::fs::read(live).unwrap(), b"existing");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn large_image_streams_to_disk_in_chunks_and_is_an_editable_native_message() {
    struct ObserveWrites {
        file: std::fs::File,
        largest: usize,
    }
    impl Write for ObserveWrites {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.largest = self.largest.max(bytes.len());
            self.file.write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.file.flush()
        }
    }
    let bytes = 12 * 1024 * 1024 + 1;
    let file = tempfile::tempfile().unwrap();
    file.set_len(bytes).unwrap();
    let image = FileImage {
        file,
        offset: 0,
        len: bytes,
    };
    let output = ObserveWrites {
        file: tempfile::tempfile().unwrap(),
        largest: 0,
    };
    let mut writer = SessionFileWriter::new(output, &header(), SessionLimits::default()).unwrap();
    writer
        .write_user_message(
            "a",
            None,
            "t",
            1,
            &[SessionUserContentBlock::FileImage {
                image: &image,
                mime_type: "image/png",
            }],
        )
        .unwrap();
    writer
        .write_entry(&SessionEntry {
            id: "edit".into(),
            parent_id: Some("a".into()),
            timestamp: "t".into(),
            data: EntryData::ContextEdit {
                target_id: "a".into(),
                replacement: None,
            },
        })
        .unwrap();
    let mut output = writer.finish().unwrap();
    assert_eq!(output.largest, 64 * 1024);
    output.file.seek(SeekFrom::End(-200)).unwrap();
    let mut tail = String::new();
    output.file.read_to_string(&mut tail).unwrap();
    assert!(tail.contains("AA==\",\"mimeType\":\"image/png\",\"type\":\"image\"}"));
    assert!(tail.contains("\"targetId\":\"a\""));
}

#[test]
fn a_file_image_cannot_bypass_role_reserved_or_entry_checks() {
    let blocks = [
        ContentBlock::Thinking {
            thinking: "hidden".into(),
            thinking_signature: None,
            redacted: None,
            extra: Default::default(),
        },
        ContentBlock::Text {
            text: "text".into(),
            text_signature: None,
            extra: [("type".into(), json!("shadowed"))].into_iter().collect(),
        },
    ];
    for block in &blocks {
        let mut writer =
            SessionFileWriter::new(Vec::new(), &header(), SessionLimits::default()).unwrap();
        let error = writer
            .write_user_message("a", None, "t", 1, &[SessionUserContentBlock::Inline(block)])
            .unwrap_err();
        assert!(matches!(error, Error::Protocol(_)));
        assert_eq!(writer.finish().err(), Some(error));
    }
    let mut writer =
        SessionFileWriter::new(Vec::new(), &header(), SessionLimits::default()).unwrap();
    let error = writer
        .write_user_message("a", Some("not yet"), "t", 1, &[])
        .unwrap_err();
    assert_eq!(
        error,
        Error::Protocol("session parent must precede child".into())
    );
    assert_eq!(writer.finish().err(), Some(error));
}
