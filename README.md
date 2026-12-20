# pi-rpc

[![crates.io](https://img.shields.io/crates/v/pi-rpc.svg)](https://crates.io/crates/pi-rpc)
[![API documentation](https://docs.rs/pi-rpc/badge.svg)](https://docs.rs/pi-rpc)
[![Verify](https://github.com/Coder-Sang/pi-rpc/actions/workflows/verify.yml/badge.svg?branch=main)](https://github.com/Coder-Sang/pi-rpc/actions/workflows/verify.yml)

A bounded, asynchronous Tokio JSONL client with versioned protocol types for Pi. It provides typed commands, ordered session events, local process ownership, injected transports and optional native v3 session files. Install Pi separately; Rust imports use `pi_rpc`.

| Version | Pi support | Minimum Rust |
|---|---|---|
| **0.5.0** | **>=1.3.0, <=1.10.0**, independent Pi19/Pi110 profiles | **1.88**, edition 2024 |
| **0.4.1** | **>=1.3.0, <=1.8.0**, streaming RPC input and native session output | **1.88**, edition 2024 |
| **0.3.2** | **>=1.3.0, <=1.5.2**, previous versioned API | **1.88**, edition 2024 |
| **0.2.2** | **>=1.1.0, <=1.4.0**, previous API | **1.88**, edition 2024 |

Version **0.5.0** adds Pi 1.9 and 1.10 support. See the [0.5 migration notes](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/docs/migration-0.5.md). Version **0.4.1** adds incremental native session JSONL writing without changing the format. Version **0.4.0** introduced the typed streaming RPC input API. See the [migration guide](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/docs/migration-0.4.md) and [changelog](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/CHANGELOG.md). The badges describe registry packages, hosted API documentation and CI on main.

## Git-only Pi-Bolt variant

`0.5.0-bolt.1` is based on the published 0.5.0. It adds the opt-in
`bolt_message_id` feature for explicitly declared tracking-v1 capable runtimes, composed with the selected Pi profile.
This fork variant is not published to crates.io. Defaults remain `subprocess`,
`pi_1_7`, `pi_1_8`, `pi_1_9`, and `pi_1_10`. See the [Message ID guide](docs/bolt-message-id.md)
for a local path dependency and the submission API.

## Installation and features

Use Rust **1.88+** and install a supported Pi release separately. Add the registry package to your project's manifest:

```toml
[dependencies]
pi-rpc = "0.5.0"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

For the published 0.3 API, use `pi-rpc = "0.3.2"` and the [0.3.2 README](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/README.md). Applications retaining the 0.2 API or Pi 1.1/1.2 support can use `pi-rpc = "0.2.2"`; its [release evidence](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/docs/verification.md#022-release-2026-10-27) and immutable tag retain their original contract.

| Feature | Default | Enables |
|---|---|---|
| `subprocess` | Yes | Local process APIs and supervision |
| `pi_1_3` | No | `Pi13` and `protocol::v1_3` for Pi 1.3.x |
| `pi_1_4` | No | `Pi14` and `protocol::v1_4` for Pi 1.4.x |
| `pi_1_5` | No | `Pi15` and `protocol::v1_5`, Pi 1.5.x |
| `pi_1_6` | No | `Pi16` and `protocol::v1_6`, Pi 1.6.x |
| `pi_1_7` | Yes | `Pi17` and `protocol::v1_7`, Pi 1.7.x |
| `pi_1_8` | Yes | `Pi18` and `protocol::v1_8`, Pi 1.8.0 |
| `pi_1_9` | Yes | Pi19 and protocol::v1_9 for Pi 1.9.x |
| `pi_1_10` | Yes | Pi110 and protocol::v1_10 for Pi 1.10.0 |
| `session_file` | No | Native v3 parsing, encoding and streaming |

Protocol features are additive. All connections must satisfy the SDK's global range (1.3.0–1.10.0). For a local Pi 1.8 process, compile only that profile with `default-features = false, features = ["subprocess", "pi_1_8"]`. For Transport-only Pi 1.4, use `default-features = false, features = ["pi_1_4"]`. Auto selection considers only enabled profiles; `expected_version` does not control compilation. Native sessions and JSONL codec utilities work without a protocol feature; connecting requires one. No protocol feature changes another version's event type.

## Typed local process

The following example uses the **0.5 API** and the dependency's default features. Your application does not need a local `[features]` table. Select the protocol explicitly; consume events before submitting commands:

```rust,no_run
async fn inspect_session() -> pi_rpc::Result<()> {
    use pi_rpc::{Pi18, PiProcess, ProcessOptions};
    use pi_rpc::protocol::v1_8::{Event, KnownEvent};

    let (client, mut events, mut process) = PiProcess::<Pi18>::spawn(ProcessOptions {
        executable: "/absolute/path/to/pi".into(),
        args: vec!["--no-session".into()],
        ..Default::default()
    }).await?;
    let consumer = tokio::spawn(async move {
        while let Some(record) = events.recv().await {
            match record {
                Ok(Event::Known(KnownEvent::AgentStart)) => { /* Pi18 event */ }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });
    let state = client.get_state().await;
    process.close().await;
    consumer.await.expect("event consumer");
    state?;
    Ok(())
}
```

`spawn` runs the bounded `--version` probe, then checks the actual version against `Pi18` and `expected_version` before starting RPC. The default expectation is `">=1.3.0, <=1.10.0"`. Previous explicit ranges ending in 1.3.0, 1.4.0, 1.5.0, 1.5.2 or 1.8.0 retain their upper bounds and intersect the new supported range; the former range ending in 1.2.0 is rejected. A concrete expectation remains an exact lock.

Since **0.3.1**, probe-based startup also recognizes complete official Pi-Bolt output, such as `1.5.0 (Pi-Bolt 1.1.1, linux-x64, JIT off)`. Admission, protocol selection and `info().version()` use the underlying Pi version (`1.5.0`), independently of the Bolt version (`1.1.1`). Version 0.3.0 retains its original probe rules. No fork-specific message tracking is added. See “Pi-Bolt version output” in `docs/connections.md`.

When the host already knows the installed release, `PiProcess::<Pi18>::spawn_with_version(options, "1.8.0")` skips the probe. The caller guarantees the declaration is accurate; all admission checks still apply. `startup_timeout` controls only probing. Neither entrypoint sends initialization RPCs or waits for application readiness.

For automatic selection, `subprocess::spawn_auto(options)` probes and returns an `AutoProcess` variant containing the corresponding typed client, event stream and process owner. `spawn_auto_with_version(options, version)` selects from a trusted declaration. Match the variant once to obtain static types; unavailable protocol features cause an explicit error, never fallback. Every handle exposes immutable `info()` with the concrete version and `Probed`/`Declared` source.

Pi inherits the process environment. The host owns installation, credentials, isolation and access policy. Pi can persist settings or refresh authentication. See `docs/connections.md` in the same checkout for lifecycle, diagnostics, capacity and Manual UI configuration.

## Injected transport

Create `Transport::new(reader, writer, concrete_version)`, then call `PiConnection::<Pi18>::connect(transport, config)` for a statically selected profile, or `client::connect_auto(transport, config)` for an `AutoConnection`. The remote host supplies the installed version and owns remote stderr, delivery and termination. There is no remote handshake.

Run `cargo run --example injected --no-default-features --features pi_1_8` for a complete in-memory example using no Pi or model.

## Events, ownership and limits

- `PiEvents<P>` returns only `P::Event`. Each supported minor has distinct `Event`, `KnownEvent` and `AssistantEvent` types. Provider, tool and extension payloads remain open JSON; the SDK does not infer provider semantics.
- All 33 commands have typed methods. Prompt acceptance means started, queued or handled; it does not mean completion. Events form one ordered session stream, generally without originating command IDs. See [event consumption](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/docs/events.md).
- Choose `UiPolicy::Manual` before connecting to answer dialogs. The default cancels dialogs and still delivers their events. One-way UI notifications receive no reply.
- Keep the connection/process owner alive. Dropping a client clone is inert; dropping an owner stops I/O and a local process owner also signals child termination. Explicit close/termination waits for cleanup while the runtime lives.
- `clear_queue`, `abort`, orderly `close` and forced `terminate` have separate meanings. Cancelled or timed-out commands can have uncertain outcomes; the SDK does not automatically retry them.
- Inbound and outbound JSON records have independent 32 MiB defaults; either can be disabled with `None`. The writer separately bounds retained inputs (64 MiB) and queued records; callers own file-handle limits. File input is encoded in chunks without creating a complete Base64 copy; Pi still parses a complete JSONL record. JSON depth is fixed at 512 containers. These budgets do not bound process memory.
- Malformed/oversized inbound records and event overflow terminate the connection. Buffered events drain before one terminal error, followed by `None`. Model errors remain ordinary message outcomes.

## Native sessions

With `session_file`, build native v3 JSONL with `SessionFileBuilder`, or parse caller-supplied bytes with `SessionFile::parse`. Native roles, Usage, images, custom fields and branches are preserved. Session files are format-based and do not select a Pi protocol type.

Use `SessionFileWriter` to rebuild native JSONL one record at a time, or `SessionFile::write_to` to stream an existing session. Native user entries can stream inline image data from open file ranges without materializing it as Base64 first. `encode()` still returns a complete `Vec<u8>`. `SessionLimits` bounds record bytes, file bytes and entry counts during parsing, encoding and streaming. In-memory builder appends do not enforce cumulative budgets. Stage output in a temporary file and publish it only after successful finish; syncing, permissions and atomic replacement belong to the host. See [native sessions](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/docs/native-sessions.md).

## Stability and development

Version 0.5 retains the versioned protocol profiles and requires Rust 1.88 or later. PI_VERSION and SOURCE_COMMIT identify the latest reviewed protocol baseline. Version 0.5.0 stops at 1.10.0; 0.4.1 retains its 1.8.0 cap. Admission does not establish live acceptance.

Development uses current stable Rust with rustfmt/Clippy and exact Rust 1.88.0, Bash, Git, Python 3.11+ and a native C/assembly compiler. Windows requires Git Bash, MSVC and the Windows SDK. Normal verification uses only in-memory transports and compiled fake processes.

Read `CONTRIBUTING.md`, `docs/verification.md` and `docs/publishing.md` in this checkout. [Real acceptance](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/docs/acceptance.md) is separately opt-in and may persist settings or incur charges. Synthetic verification does not establish real-Pi or paid-model acceptance; candidate evidence is recorded separately.

Project code and documentation use [Apache-2.0](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/LICENSE), with [third-party notices](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/THIRD_PARTY_NOTICES.md). See [provenance](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/docs/provenance.md) and [security reporting](https://github.com/Coder-Sang/pi-rpc/blob/v0.5.0/SECURITY.md).
