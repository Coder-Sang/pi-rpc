# Migrate from pi-rpc 0.3 to 0.4

This changes the Rust API and expands the supported Pi releases without changing stdin/stdout JSONL framing. It does not add the Pi-Bolt Message ID tracking extension.

- Submit a `Command` with `client.command(command, CallOptions::default())`. To override its deadline, set `CallOptions::timeout`. Decode a success payload with `Response::decode`.
- `Prompt`, `Steer`, and `FollowUp` take `UserInput`. Command is a local input type, not a serializable or cloneable wire value. `ImageSource::Base64` takes an existing Base64 string. For a file, pass an opened readable file and an explicit byte range. The file must remain stable until its write completes; do not seek a clone of the handle concurrently. Native message and session types are unchanged. Request `InputImage` exposes only MIME type and image source; it does not carry the previous `ImageContent.extra` extension fields.
- The global Pi compatibility range is 1.3.0–1.8.0; a build can connect only to versions whose features it enables. The former explicit `>=1.3.0, <=1.5.2` range keeps its cap. The default protocol features are now `pi_1_7` and `pi_1_8` (with `subprocess` still enabled). Explicitly enable the matching feature for Pi 1.3–1.6; auto dispatch selects only compiled profiles. Exhaustive `BashResult` struct literals must set the new optional `full_output_error` field.
- Replace `max_record_bytes` with `max_inbound_record_bytes` and `max_outbound_record_bytes`. Both default to `Some(32 * 1024 * 1024)`; `None` turns off only that direction's record byte limit. `Some(0)` is rejected. Disabling the outbound limit bypasses size preflight and never causes an attribute lookup.
- Replace `max_writer_bytes` with `max_writer_resident_bytes`. This is now retained input and serialized-buffer memory, not the aggregate wire size. The default is 64 MiB, charged to retained allocations rather than reserved up front. The SDK has no separate file-count cap; enforce any descriptor budget before opening files. File streaming bounds the sender's encoding scratch, not the receiver's memory: Pi still accumulates and parses a complete JSON line.
- Handle `RecordTooLarge`, `NotSent`, and `OutcomeUnknown` separately; the old `Timeout` variant is removed. The first is a local preflight rejection. A deadline may expire while queued without a write. For uncertain delivery, reconcile with the host's session policy rather than retrying automatically.

```rust,no_run
# #[cfg(feature = "pi_1_8")]
# async fn send(client: &pi_rpc::PiClient<pi_rpc::Pi18>, file: std::fs::File, len: u64) -> pi_rpc::Result<()> {
use pi_rpc::{CallOptions, protocol::{Command, FileImage, ImageSource, InputImage, UserInput}};

client.command(
    Command::Prompt {
        input: UserInput {
            message: "Describe this image.".into(),
            images: Some(vec![InputImage {
                mime_type: "image/png".into(),
                source: ImageSource::File(FileImage { file, offset: 0, len }),
            }]),
        },
        streaming_behavior: None,
    },
    CallOptions::default(),
).await?;
# Ok(()) }
```

For a separately authorized local native smoke, use an absolute path to the matching Pi executable. The `native_file_streaming` target requires `subprocess`; enable the profile for the selected release. The harness accepts exactly 1.4.0, 1.6.0, 1.6.1, 1.7.0 or 1.8.0 and defaults to 1.8.0. A disabled or unsupported profile fails explicitly; the native test does not depend on the separate Pi14 in-memory test suite.

For Pi 1.8.0, first confirm the exact test is present. This listing does not start Pi:

```sh
cargo test --locked --no-default-features --features subprocess,pi_1_8 \
  --test native_file_streaming local_pi_accepts_file_input_without_a_model_call \
  -- --ignored --exact --list
```

Require `local_pi_accepts_file_input_without_a_model_call: test` in the output. Then rerun without `--list`, setting `PI_RPC_LOCAL_PI` to the absolute executable path and `PI_RPC_LOCAL_VERSION=1.8.0`. The test clears the child environment, uses an isolated temporary Pi home, and consumes fixture inputs before inference. It requires a successful process exit and exactly one matching, orderly transport termination; a late protocol error fails the smoke.
