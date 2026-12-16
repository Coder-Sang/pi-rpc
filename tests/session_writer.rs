#![cfg(feature = "session_file")]

use pi_rpc::{
    Error,
    protocol::{EntryData, MessageContent, SessionEntry},
    session_file::{SessionFile, SessionFileWriter, SessionHeader, SessionLimits, user_message},
};
use serde_json::json;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};

fn entry(id: &str, parent: Option<&str>, data: EntryData) -> SessionEntry {
    SessionEntry {
        id: id.into(),
        parent_id: parent.map(str::to_owned),
        timestamp: "2026-12-16T00:00:00Z".into(),
        data,
    }
}

fn simple(id: &str, parent: Option<&str>) -> SessionEntry {
    entry(id, parent, EntryData::SessionInfo { name: None })
}

fn user(id: &str, parent: Option<&str>, text: String) -> SessionEntry {
    entry(
        id,
        parent,
        EntryData::Message {
            message: user_message(MessageContent::Text(text), 1).unwrap(),
        },
    )
}

fn header() -> SessionHeader {
    SessionHeader::new("s", "2026-12-16T00:00:00Z", "/project")
}

fn limits() -> SessionLimits {
    SessionLimits::default()
}

#[test]
fn streams_file_record_by_record_and_matches_existing_encoder() {
    let header = header();
    let output = BufWriter::with_capacity(1024, tempfile::tempfile().unwrap());
    let mut writer = SessionFileWriter::new(output, &header, limits()).unwrap();
    let mut id = None;
    for i in 0..12 {
        let next_id = format!("entry-{i}");
        let message = format!("title \"with Unicode 中文\"\n{}", "x".repeat(64 * 1024));
        let current = user(&next_id, id.as_deref(), message);
        writer.write_entry(&current).unwrap();
        // No accumulator collects the entry's body: it is dropped each loop.
        id = Some(next_id);
    }
    let mut file = writer.finish().unwrap().into_inner().unwrap();
    file.seek(SeekFrom::Start(0)).unwrap();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    let parsed = SessionFile::parse(&bytes, limits()).unwrap();
    assert_eq!(parsed.header, header);
    assert_eq!(parsed.entries.len(), 12);
    assert_eq!(parsed.entries[11].parent_id.as_deref(), Some("entry-10"));
    assert_eq!(bytes, parsed.encode(limits()).unwrap());

    let mut convenience = Vec::new();
    parsed.write_to(&mut convenience, limits()).unwrap();
    assert_eq!(convenience, bytes);
}

#[test]
fn preserves_branching_self_compaction_forward_labels_and_native_tool_results() {
    // A persisted native tool result's shape is checked, but the writer does not
    // invent a tool call or require adjacency/ancestry the original API did not.
    let tool_message = serde_json::from_value(json!({
        "role":"toolResult","content":[{"type":"text","text":"result"}],
        "toolCallId":"rpc-tool-1","toolName":"read","isError":false,"timestamp":1
    }))
    .unwrap();
    let entries = vec![
        user("a", None, "root".into()),
        entry(
            "b",
            Some("a"),
            EntryData::Message {
                message: tool_message,
            },
        ),
        simple("c", Some("a")),
        entry(
            "d",
            Some("b"),
            EntryData::ContextEdit {
                target_id: "b".into(),
                replacement: None,
            },
        ),
        entry(
            "e",
            Some("d"),
            EntryData::Compaction {
                summary: "summary".into(),
                first_kept_entry_id: "e".into(),
                tokens_before: 100.,
                extra: Default::default(),
            },
        ),
        entry(
            "f",
            Some("e"),
            EntryData::Label {
                target_id: "g".into(),
                label: Some("forward reference to another root".into()),
            },
        ),
        simple("g", None),
    ];
    let input = SessionFile {
        header: header(),
        entries,
    };
    let mut writer = SessionFileWriter::new(Vec::new(), &input.header, limits()).unwrap();
    for entry in &input.entries {
        writer.write_entry(entry).unwrap();
    }
    let bytes = writer.finish().unwrap();
    assert_eq!(bytes, input.encode(limits()).unwrap());
    assert_eq!(SessionFile::parse(&bytes, limits()).unwrap(), input);
}

#[test]
fn poison_blocks_finish_and_later_writes_after_structure_errors() {
    let good = user("a", None, "root".into());
    let other = simple("b", Some("a"));
    let missing_tool_fields = pi_rpc::protocol::Message {
        role: "toolResult".into(),
        fields: Default::default(),
    };
    for (bad, message) in [
        (simple("a", None), "invalid or duplicate session entry ID"),
        (
            simple("x", Some("later")),
            "session parent must precede child",
        ),
        (simple("x", Some("x")), "session parent must precede child"),
        (
            entry(
                "x",
                Some("a"),
                EntryData::Compaction {
                    summary: "".into(),
                    first_kept_entry_id: "b".into(),
                    tokens_before: 0.,
                    extra: Default::default(),
                },
            ),
            "compaction firstKeptEntryId is not on branch",
        ),
        (
            entry(
                "x",
                Some("b"),
                EntryData::ContextEdit {
                    target_id: "b".into(),
                    replacement: None,
                },
            ),
            "context edit target is not editable",
        ),
        (
            entry(
                "x",
                None,
                EntryData::ContextEdit {
                    target_id: "a".into(),
                    replacement: None,
                },
            ),
            "context edit target is not on branch",
        ),
        (
            entry(
                "x",
                None,
                EntryData::Message {
                    message: missing_tool_fields,
                },
            ),
            "invalid native message",
        ),
    ] {
        let expected = Error::Protocol(message.into());
        let mut writer = SessionFileWriter::new(Vec::new(), &header(), limits()).unwrap();
        writer.write_entry(&good).unwrap();
        writer.write_entry(&other).unwrap();
        assert_eq!(writer.write_entry(&bad), Err(expected.clone()));
        assert_eq!(
            writer.write_entry(&simple("z", None)),
            Err(expected.clone())
        );
        assert_eq!(writer.finish().err(), Some(expected));
    }
}

#[test]
fn unresolved_label_fails_at_finish_but_self_label_is_allowed() {
    let mut writer = SessionFileWriter::new(Vec::new(), &header(), limits()).unwrap();
    writer
        .write_entry(&entry(
            "x",
            None,
            EntryData::Label {
                target_id: "x".into(),
                label: None,
            },
        ))
        .unwrap();
    writer
        .write_entry(&entry(
            "y",
            None,
            EntryData::Label {
                target_id: "missing".into(),
                label: None,
            },
        ))
        .unwrap();
    assert_eq!(
        writer.finish().err(),
        Some(Error::Protocol("label target missing".into()))
    );
}

#[test]
fn exact_limits_include_file_line_endings_but_not_record_line_endings() {
    let header = header();
    let entry = user("a", None, "中\n".repeat(40));
    let input = SessionFile {
        header: header.clone(),
        entries: vec![entry.clone()],
    };
    let bytes = input.encode(limits()).unwrap();
    let longest = bytes.split(|b| *b == b'\n').map(|s| s.len()).max().unwrap();
    let exact = SessionLimits {
        max_record_bytes: longest,
        max_file_bytes: bytes.len(),
        max_entries: 1,
    };
    let mut writer = SessionFileWriter::new(Vec::new(), &header, exact).unwrap();
    writer.write_entry(&entry).unwrap();
    assert_eq!(writer.finish().unwrap(), bytes);
    for (limits, message) in [
        (
            SessionLimits {
                max_record_bytes: longest - 1,
                ..exact
            },
            "record bytes",
        ),
        (
            SessionLimits {
                max_file_bytes: bytes.len() - 1,
                ..exact
            },
            "session file bytes",
        ),
        (
            SessionLimits {
                max_entries: 0,
                ..exact
            },
            "session entries",
        ),
    ] {
        let mut writer = SessionFileWriter::new(Vec::new(), &header, limits).unwrap();
        assert_eq!(writer.write_entry(&entry), Err(Error::Capacity(message)));
        assert_eq!(writer.finish().err(), Some(Error::Capacity(message)));
    }
    assert_eq!(
        SessionFileWriter::new(
            Vec::new(),
            &header,
            SessionLimits {
                max_file_bytes: 0,
                ..exact
            }
        )
        .err(),
        Some(Error::Capacity("session file bytes")),
    );
}

struct FailWriter {
    left: usize,
    fail_flush: bool,
}
impl Write for FailWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::Error::other("sink rejects next byte"));
        }
        let n = bytes.len().min(self.left).min(3);
        self.left -= n;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if self.fail_flush {
            return Err(std::io::Error::other("sink flush failed"));
        }
        Ok(())
    }
}

#[test]
fn short_writes_partial_errors_header_errors_and_flush_failures_are_not_success() {
    let header = header();
    let header_bytes = pi_rpc::codec::encode(&header, 4096).unwrap().len();
    let start = |left, fail_flush| {
        SessionFileWriter::new(FailWriter { left, fail_flush }, &header, limits())
    };
    assert!(matches!(
        start(header_bytes - 1, false),
        Err(Error::Transport(_))
    ));
    let mut writer = start(header_bytes + 8, false).unwrap();
    let error = writer.write_entry(&simple("a", None)).unwrap_err();
    assert!(matches!(error, Error::Transport(_)));
    assert_eq!(writer.finish().err(), Some(error));
    assert!(matches!(
        start(4096, true).unwrap().finish(),
        Err(Error::Transport(_))
    ));
    let mut direct = FailWriter {
        left: 4096,
        fail_flush: true,
    };
    let input = SessionFile {
        header,
        entries: vec![],
    };
    assert!(matches!(
        input.write_to(&mut direct, limits()),
        Err(Error::Transport(_))
    ));
}

#[test]
fn writer_enforces_reserved_fields_and_wire_depth() {
    let mut invalid = header();
    invalid.extra.insert("type".into(), json!("ignored"));
    assert!(matches!(
        SessionFileWriter::new(Vec::new(), &invalid, limits()),
        Err(Error::Protocol(_))
    ));

    let deep = (0..512).fold(json!(null), |value, _| {
        serde_json::Value::Array(vec![value])
    });
    let record = entry(
        "a",
        None,
        EntryData::Custom {
            custom_type: "nested".into(),
            extra: [("payload".into(), deep)].into_iter().collect(),
        },
    );
    let mut writer = SessionFileWriter::new(Vec::new(), &header(), limits()).unwrap();
    let error = writer.write_entry(&record).unwrap_err();
    assert!(matches!(&error, Error::Protocol(message) if message.contains("nesting")));
    assert_eq!(writer.finish().err(), Some(error));
}

#[test]
fn staged_rebuild_only_replaces_destination_after_successful_finish() {
    let directory = tempfile::tempdir().unwrap();
    let live = directory.path().join("session.jsonl");
    std::fs::write(&live, b"old session").unwrap();
    let run = |valid| -> Result<(), Box<dyn std::error::Error>> {
        let mut staged = tempfile::NamedTempFile::new_in(directory.path())?;
        let mut writer =
            SessionFileWriter::new(BufWriter::new(staged.as_file_mut()), &header(), limits())?;
        writer.write_entry(&entry(
            "a",
            None,
            EntryData::Label {
                target_id: "b".into(),
                label: None,
            },
        ))?;
        if valid {
            writer.write_entry(&simple("b", None))?;
        }
        drop(writer.finish()?);
        staged.persist(&live)?;
        Ok(())
    };
    assert!(run(false).is_err());
    assert_eq!(std::fs::read(&live).unwrap(), b"old session");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    run(true).unwrap();
    let session = SessionFile::parse(&std::fs::read(&live).unwrap(), limits()).unwrap();
    assert_eq!(session.entries.len(), 2);
}
