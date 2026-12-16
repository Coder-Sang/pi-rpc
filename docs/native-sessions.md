# Native session files

Enable `session_file` to construct and parse **Pi-native v3 JSONL**. This module operates on caller-supplied native records and supports incremental output. The host owns file paths, delivery, permissions, `--session` selection and atomic replacement. There is no automatic session discovery, vendor-message conversion, `import_history` RPC or model-context replay.

## Constructing history

Use `SessionFileBuilder::new(id, timestamp, cwd)?` for a new session, or `from_session_file(file)?` to take ownership of validated history. The caller supplies entry IDs, parent IDs and timestamps. Entry/header timestamps are strings; message timestamps are Unix milliseconds. Validation checks presence rather than calendar correctness.

```rust
use pi_rpc::{
    protocol::MessageContent,
    session_file::{SessionFileBuilder, SessionLimits, user_message},
};

fn build_history() -> pi_rpc::Result<Vec<u8>> {
    let mut builder = SessionFileBuilder::new(
        "example-native", "2026-10-02T12:00:00.000Z", "/project",
    )?;
    builder.append_message(
        "entry-1", None, "2026-10-02T12:00:00.000Z",
        user_message(MessageContent::Text("Hello".into()), 1790942400000)?,
    )?;
    builder.finish()?.encode(SessionLimits::default())
}
```

Each append validates the new message, ID and already-existing parent. Rejection leaves records and the ID index unchanged. `finish` performs full validation and transfers ownership without cloning history. Pure-message bulk construction is O(n) overall. The public mutable `SessionFile::append_message` still validates the complete history on every call because callers can mutate earlier entries.

Run `cargo run --example native_session --features session_file` for a complete in-memory round trip including assistant usage. It invokes no Pi or model.

## Streaming history to a file

Use `SessionFileWriter` to generate the header and append records one at a time in source order. The source can produce a fallible iterator without collecting it. Each successful `write_entry` permits the caller to drop that entry, including inline image data. The writer retains IDs, branch metadata and unresolved label targets, not earlier message bodies or a complete encoded buffer. Use `SessionFile::write_to` when you already have a `SessionFile`; that avoids a second whole-file allocation, but the input entries are already in memory.

Write into a **private temporary file in the destination directory**, not into the live session. This example uses the host application's `tempfile` dependency:

```rust,no_run
use pi_rpc::{
    protocol::SessionEntry,
    session_file::{SessionFileWriter, SessionHeader, SessionLimits},
};
use std::{io::BufWriter, path::Path};

fn rebuild(
    dir: &Path,
    destination: &Path,
    entries: impl IntoIterator<Item = pi_rpc::Result<SessionEntry>>,
) -> Result<(), Box<dyn std::error::Error>> {
    // The caller supplies destination in dir, IDs, timestamps and entries.
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    let header = SessionHeader::new(
        "example-native", "2026-10-02T12:00:00.000Z", "/project",
    );
    let output = BufWriter::new(staged.as_file_mut());
    let mut writer = SessionFileWriter::new(output, &header, SessionLimits::default())?;
    for entry in entries {
        writer.write_entry(&entry?)?;
    }
    drop(writer.finish()?); // validates deferred references and flushes the buffer
    staged.as_file().sync_all()?; // host durability policy
    staged.persist(destination)?; // only now replace the live path
    Ok(())
}
```

An input, validation, capacity or I/O failure can leave partial bytes in the staging file; the host discards it on any failure. An entry error also permanently poisons its writer: later calls and `finish` return the first error. Dropping a writer is not a substitute for a successful `finish`. The SDK does not open, rename, or sync files, and does not select permissions or an overwrite policy. If crash durability requires syncing the parent directory after rename, handle that separately. The caller must also coordinate concurrent readers or writers. This is synchronous I/O; an async host should use a blocking worker as appropriate.

### Stream images from open files

For native **user-role** history, `SessionFileWriter::write_user_message` accepts ordered text and image blocks. A file-backed block borrows a `FileImage` (an open file with a byte offset and length) and a MIME string:

```rust,no_run
use pi_rpc::{
    protocol::FileImage,
    session_file::{SessionFileWriter, SessionUserContentBlock},
};
use std::{fs::File, io::Write};

fn append_image<W: Write>(
    writer: &mut SessionFileWriter<W>,
    file: File,
    offset: u64,
    len: u64,
    parent: Option<&str>,
) -> pi_rpc::Result<()> {
    let image = FileImage { file, offset, len };
    writer.write_user_message(
        "new-entry", parent, "2026-10-02T12:00:01.000Z", 1790942401000,
        &[SessionUserContentBlock::FileImage { image: &image, mime_type: "image/png" }],
    )
}
```

Mix multiple file ranges with `SessionUserContentBlock::Inline(&block)` for native text or an already encoded image. Order is preserved. File ranges become ordinary inline, padded Base64 image blocks: no file path, handle, range or source metadata enters JSONL. Empty ranges encode as an empty string. Text and MIME characters are JSON-escaped. The writer does not verify the actual image format or transform its bytes.

The writer reuses 48 KiB of raw scratch and 64 KiB of encoding scratch per record with nonempty file ranges, independently of image size. Record and file budgets still count the full encoded bytes. The host must keep each range unchanged during the call. Unix uses positional reads without changing the cursor. On platforms without position-preserving offset reads (including Windows), the writer saves and restores the cursor; callers must not concurrently use the same cursor, including cloned file handles. Treat range overflow, early EOF, cursor or sink errors as a failed rebuild: discard staged output. No partial record is safe to publish.

This typed path supports user block arrays only. For other roles, text-string content, or top-level user extension fields, keep using `write_entry` with existing native entries. This is separate from file-backed **RPC** input and does not change the Pi transport protocol.

## JSONL shape and Usage

The first line is a session header. Every following line is a complete entry; encoding ends each line with LF. CRLF input is accepted, but missing final LF is rejected. The example values below are illustrative, not a model invocation or billing estimate:

```jsonl
{"type":"session","version":3,"id":"session-1","timestamp":"2026-10-02T12:00:00.000Z","cwd":"/project"}
{"id":"entry-1","parentId":null,"timestamp":"2026-10-02T12:00:00.000Z","type":"message","message":{"role":"user","content":"Hello","timestamp":1790942400000}}
{"id":"entry-2","parentId":"entry-1","timestamp":"2026-10-02T12:00:01.000Z","type":"message","message":{"role":"assistant","content":[{"type":"text","text":"Hello!"}],"api":"example-api","provider":"example-provider","model":"example-model","usage":{"input":100,"output":20,"cacheRead":0,"cacheWrite":0,"totalTokens":120,"cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"total":0}},"stopReason":"stop","timestamp":1790942401000}}
```

`protocol::Usage` contains `input`, `output`, `cacheRead`, `cacheWrite`, `totalTokens` and a `Cost` breakdown. These public numeric fields are f64. Supply Usage as the complete native assistant message's `usage` field; assistant decoding requires it alongside content, API/provider/model, stop reason and timestamp. For an already constructed message:

```rust
fn attach_usage(
    message: &mut pi_rpc::protocol::Message,
    usage: pi_rpc::protocol::Usage,
) -> Result<(), serde_json::Error> {
    message.fields.insert("usage".into(), serde_json::to_value(usage)?);
    Ok(())
}
```

Then pass that message to `append_message`. The SDK preserves supplied usage and checks its structure; it does not tokenize content, derive fees, verify usage totals against content, or generate a session-wide total. User messages do not require usage. Independent `EntryData::Usage` records are also supported for operation usage, with `kind`, provider, model and usage fields.

Image content uses native blocks such as `{"type":"image","data":"BASE64_DATA","mimeType":"image/png"}`. The data stays inline in the JSON; the SDK does not resize images or open paths. For native user entries with an opened file, the streaming writer can encode a selected byte range directly. Base64 and the surrounding message/envelope count toward byte limits. See [RPC image budgets](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/docs/connections.md#bounds-and-backpressure) for transport limits, which are configured separately.

## Limits and memory

| SessionLimits field | Default | Scope |
|---|---|---|
| `max_record_bytes` | 32 MiB | One header/entry JSON record, excluding LF or CRLF |
| `max_file_bytes` | 64 MiB | Entire encoded/input file, including line endings |
| `max_entries` | 100,000 | Entries after the header |

Pass custom limits when parsing, encoding or streaming. JSON nesting is fixed at **512 containers**, including the root and entry/message envelope; it is not a SessionLimits setting.

`SessionFileBuilder` has no cumulative byte/count budget. Append and finish validate semantics and depth, but can retain more data than a later encode permits. The host must bound incoming history while constructing it.

`encode()` remains the compatibility API that returns a complete `Vec<u8>`. It encodes one record at a time into a temporary buffer and appends it to the complete output, then performs full semantic validation. Writing that returned slice in chunks does not remove this earlier allocation. `SessionFileWriter` and `SessionFile::write_to` instead serialize each record directly to a synchronous `Write` sink, checking actual escaped bytes and JSON depth before passing data to the sink.

Peak memory on the streaming path includes the current entry and its validation temporaries, the caller's buffers, and compact metadata for previously seen IDs/parents and pending labels. Known message field validation can still temporarily copy fields such as textual or inline image content of the current entry. File/record quotas bound serialized bytes, not process memory. Finite f64 values round-trip exactly, including signed zero and subnormals; nonfinite usage/cost/compaction numbers are rejected.

`encode()` checks entry count and byte budgets before full semantic validation; if both fail, a capacity error may be returned first. Streaming checks each entry as it arrives, and may report semantic errors before byte overflow. File bytes include each LF.

## Validation and branches

Validation checks the v3 header, nonempty IDs/timestamps/cwd, unique entry IDs, append-order parent links, reserved field collisions, known native message shapes, depth and branch-relative references. Compaction references must stay on the parent branch; context edits target editable messages on that branch; labels reference IDs that must exist by the end of the file. Multiple roots are valid. The streaming writer checks compaction and context-edit targets on append, and verifies unresolved forward label targets at finish. Native tool-call and tool-result shapes are validated, but no new pairing, replay, or matching against another entry is inferred.

The supported entries are message, thinking/model changes, usage, compaction, branch summaries, custom/custom-message entries, context edits, labels and session information. Unknown persisted entry types and legacy v1/v2 files are rejected. Extension JSON and custom message roles remain open. Required-but-nullable fields such as `parentId` and context-edit `replacement` distinguish absence from explicit null.

`branch` returns raw root-to-leaf entries. It does not rebuild Pi's compacted model context. Keep active context and native history separate; see [the event guide](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/docs/events.md#active-context-and-native-history).

## Informational measurements

The Release examples `session_builder_bench` and `session_validation_bench` report median construction/validation times. They do not impose machine-specific unit-test thresholds or measure process RSS. Run them with `--no-default-features --features session_file`; see [CONTRIBUTING](https://github.com/Coder-Sang/pi-rpc/blob/main/CONTRIBUTING.md) for current development requirements.
