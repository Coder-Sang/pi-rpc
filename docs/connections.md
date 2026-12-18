# Connections, capacity and lifecycle

The 0.4 SDK binds each connection to a PiProtocol type and manages transport admission and lifecycle. The host application owns conversation correlation, business policy and remote process control. Start with the README in this checkout and use the [event guide](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/docs/events.md) for streamed content.

## Modules and ownership

- `protocol`: sealed Pi13 through Pi18 profiles with independent event types, all 33 normal commands, success-data types, 24 session/RPC event kinds, streaming deltas, nine extension UI methods, native messages and entries.
- `codec`: strict LF JSONL, CRLF decoding, fragmented/coalesced byte streams, bounded records. Unicode U+2028/U+2029 inside strings do not split records. Nonempty unterminated EOF is an error.
- `transport`: inject any ordered `AsyncRead + AsyncWrite` pair without an SDK dependency. The remote host **declares** its Pi version. There is no RPC version handshake.
- `client`: cloneable command handle, ID-correlated responses, one continuous reader, one serialized writer, one single-consumer ordered event stream.
- `subprocess` (default): non-PTY local Pi with separate stdout/stderr, bounded diagnostics, version-probed or caller-declared startup and lifecycle ownership.
- `session_file` (optional): build/parse native v3 session JSONL and inspect raw branches. Not a vendor history converter or model-context replay engine.

Requires a live Tokio runtime. Owners should be explicitly closed/terminated before shutting down that runtime. Dropping a `PiClient` clone is inert. Dropping `PiConnection` aborts its I/O tasks and drops the transport, with remaining clients receiving `Closed`. Dropping `PiProcess` also signals child termination, and its supervisor reaps the child. Explicit termination waits for cleanup. This manages the direct child, not arbitrary detached descendant process trees.

Local child exit is monitored independently of stdout EOF. After observing exit the reader drains available records for at most 50 ms, then reports `ProcessExit`, even when a descendant holds stdout open. Stdout EOF allows up to 100 ms for the child-exit status to arrive. If the child remains alive, unexpected EOF reports `Eof` and supervision kills/reaps it. Orderly caller-initiated close remains distinct. At the cutoff, a nonwaiting validation checks buffered records and up to 4 KiB of immediately readable input, preserving `Protocol` for malformed records and a ready unterminated EOF. An unfinished record at that byte boundary permits one additional byte of nonwaiting EOF lookahead; any lookahead data is retained without extending validation. This validation does not dispatch events/responses or enqueue UI replies. It cannot wait for EOF from a still-open pipe; output beyond the bounded drain is not guaranteed to be delivered.

## Injected transport

```rust,no_run
# #[cfg(feature = "pi_1_8")]
# mod example {
use pi_rpc::{Config, Pi18, PiConnection, Transport};
# async fn example<R, W>(reader: R, writer: W, declared_version: &str) -> pi_rpc::Result<()>
# where R: tokio::io::AsyncRead + Unpin + Send + 'static,
# W: tokio::io::AsyncWrite + Unpin + Send + 'static {
// The host supplies the actual concrete Pi version, "1.8.0" for this Pi18 connection.
let transport = Transport::new(reader, writer, declared_version)?;
let (client, mut events, mut owner) = PiConnection::<Pi18>::connect(transport, Config::default())?;
// The event channel is already installed, and reading has started.
let consumer = tokio::spawn(async move {
    while let Some(record) = events.recv().await {
        match record {
            Ok(event) => { /* host handles session event, no invented prompt ID */ }
            Err(terminal) => break,
        }
    }
});
let messages = client.get_messages().await?;
let reason = owner.close().await;
consumer.await.expect("event task");
# Ok(()) }
# }
```

Use `cargo run --example injected --no-default-features --features pi_1_8` for a runnable in-memory version with no Pi or paid requests. A remote Sandbox integration adapts its binary stdout/stdin streams here, drains stderr separately, and owns remote termination/delivery outside this crate.

## Protocol selection and version information

`PiClient<P>`, `PiEvents<P>`, `PiConnection<P>` and `PiProcess<P>` bind their event type to P. Use the profile for the actual Pi minor; each requires its additive protocol feature. Defaults enable Pi17 and Pi18; Pi13 through Pi16 are opt-in. To compile only one profile, disable default features, enable the matching protocol feature, and add `subprocess` only for local process APIs. `client::connect_auto` and subprocess `spawn_auto`/`spawn_auto_with_version` return non-exhaustive enums whose variants contain typed handles. Match once; no event contents are used to guess the version. All handles expose immutable `info()` with the concrete version and Probed/Declared source. See [migration](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/docs/migration-0.3.md).

Published 0.4.1 supports >=1.3.0, <=1.8.0. Version 0.5.0 extends the global range through 1.10.0; Pi19 and Pi110 select Pi 1.9.x and 1.10.0. The separate nominal profiles select their respective minors. An explicit range ending at 1.8.0 retains its former upper bound. The previous `>=1.3.0, <=1.5.2` expectation and older fixed ranges keep their original caps. Missing features produce an explicit error before the RPC loop starts and never select a different protocol. Probe-based startup may run `--version` first. Transport itself validates a canonical global version and records a declaration; connection admission selects the enabled profile.

## Local process and diagnostics

`PiProcess::<P>::spawn` probes `--version` before RPC startup. The probe defaults to five seconds and bounds stdout and stderr separately to 4 KiB. Exact `expected_version` locks still probe. The 0.3 API `spawn_with_version` skips that process and trusts the caller's concrete declaration while enforcing the same supported-version/expectation policy. Its `startup_timeout` is unused. Neither entrypoint sends initialization commands or waits for Pi readiness.

Both startup paths share CLI arguments, cwd, inherited environment, stderr draining, process supervision and cleanup. The host owns executable installation and configuration. There is no PTY. `examples/local.rs` accepts an optional executable path, including the compiled test fake.

Stderr is drained to a bounded ring, 64 KiB by default; zero disables retention. `process.diagnostics().snapshot()` is explicit access and can expose sensitive Pi diagnostics. The library does not log diagnostics, prompts, history or credentials automatically. Pi itself may persist settings after configuration commands or refresh authentication. The opt-in examples have their own documented scratch-file behavior.

## Pi-Bolt version output

**Since 0.3.1; version 0.3.0 retains its original probe rules.** `PiProcess::<P>::spawn` and `subprocess::spawn_auto` recognize the complete official output, for example:

```text
1.5.0 (Pi-Bolt 1.1.1, linux-x64, JIT off)
```

The underlying Pi version is `1.5.0`; Bolt's separate version is `1.1.1`. Both versions must have three canonical ASCII u64 components, without leading zeros, prerelease or build metadata. The suffix uses the exact ` (Pi-Bolt VERSION, TARGET, JIT on)` or `off` spelling. TARGET consists of at least two nonempty lowercase ASCII alphanumeric segments separated by single hyphens. Surrounding whitespace is trimmed, including LF/CRLF; extra lines, unknown suffixes and trailing text are rejected. Platform/build labels and JIT status do not select a protocol or have to match the host running the probe.

The existing Pi range, legacy caps, exact expectations and enabled protocol features still apply to the underlying Pi release. For the example above, use `expected_version: "1.5.0".into()` for an exact lock and enable `pi_1_5` for this older runtime (Pi15 for static selection). `info().version()` returns `1.5.0` and `info().source()` is `Probed`. No Bolt build metadata is exposed. The five-second default probe deadline and separate 4 KiB stdout/stderr bounds are unchanged.

The caller-declared `spawn_with_version`, `spawn_auto_with_version` and `Transport::new` APIs still require a canonical underlying Pi version such as `1.5.0`; they reject decorated output. A decorated string is also invalid as `expected_version`. Declaration-based startup skips probing and trusts the caller. This change recognizes the official output format and adds no message-ID/tracking extension. See [source review and scope](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/docs/compatibility.md#pi-bolt-probe-output-031).

## Commands, acceptance and errors

Every command has a typed convenience method, including `prompt_with`, `steer`, `follow_up`, `abort`, `clear_queue`, state/model/thinking/configuration queries, compaction, bash, and session/tree operations. `clone_session` names the wire `clone` command. `command(Command, CallOptions)` returns the validated envelope; call `Response::decode` for a selected success payload. Provider model metadata and tool/extension payloads remain open JSON, rather than a hardcoded provider SDK schema.

`PromptDisposition::{Started, Queued, Handled}` and `QueuedInputDisposition::{Queued, Handled}` mean acceptance, **not completion**. Handled input need not start a run. New/switch/fork/clone results retain `cancelled`; success is not an unconditional session change.

Session events generally have **no command ID**. Only direct bash output can repeat its originating ID. There are no per-prompt event streams or `prompt_and_wait` convenience that pretends unrelated session events belong to a prompt. `agent_end` is a low-level run boundary, not `agent_settled`. `agent_settled.aborted` reports whether that run ended because it was aborted. Settlement is a session-run continuation boundary, **not evidence the queues are empty**. Optional `durationMs` on tool completion and native assistant/tool-result messages preserves Pi's monotonic execution timing. Observe `queue_update` and `get_state` separately.

`Error` also distinguishes unsupported/mismatched versions, supported but disabled protocol features and no protocol enabled. It distinguishes Pi rejection, uncertain-outcome timeout, protocol errors, transport errors, process exit, capacity, event overflow, EOF, explicit close, close timeout and forced termination. Known malformed records fail the connection, never become `Unknown`. Unknown event types retain their complete JSON. Rejection text comes from Pi and is not automatically logged. The owner exposes `terminal_reason()` and `wait_terminal()`. Events drain accepted buffered records, then deliver the terminal error once, then return `None`.

Event-channel closure can race ahead of the I/O supervisor's terminal publication. `PiEvents::recv` waits for the authoritative terminal watch after draining the channel, rather than returning premature `None`. This wait is cancellation-safe. Reader-task panic, transport EOF and owner drop all publish terminal reasons, so consumers do not need to call `wait_terminal` first. If the terminal authority itself disappears without publishing, the defensive fallback is one `Closed` error, then `None`.

Model failures are native message outcomes: inspect `message_end.message.fields["stopReason"]` and `errorMessage`. Pi's normal agent loop turns provider `done`/`error` into message boundaries; waiting only for a nested `AssistantEvent::Error` or a connection error misses model failures. Keep consuming through retries and `agent_settled`:

```rust,no_run
# #[cfg(feature = "pi_1_8")]
# mod example {
use pi_rpc::{Pi18, PiEvents};
use pi_rpc::protocol::v1_8::{AssistantEvent, Event, KnownEvent};

async fn consume(mut events: PiEvents<Pi18>) -> pi_rpc::Result<()> {
    while let Some(record) = events.recv().await {
        match record? {
            Event::Known(KnownEvent::MessageUpdate {
                assistant_message_event: AssistantEvent::TextDelta { content_index, delta }, ..
            }) => println!("block {content_index}: {delta}"),
            Event::Known(KnownEvent::MessageEnd { message }) => {
                let reason = message.fields.get("stopReason").and_then(|value| value.as_str());
                if message.role == "assistant" && matches!(reason, Some("error" | "aborted")) {
                    eprintln!("model outcome: {reason:?}"); // The connection remains usable.
                }
                // Replace the accumulated message with this authoritative snapshot.
            }
            _ => { /* Handle thinking, tools, custom messages and UI in the host. */ }
        }
    }
    Ok(())
}
# }
```

See the [event consumption guide](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/docs/events.md) for all event families, content-block reconstruction, custom-message display policy and the integer millisecond compatibility rules.

Dropping an awaiting command future removes its response waiter, but does not withdraw an already submitted record. Each record carries an absolute deadline from the first poll of the command. The writer skips expired queued records and will not start them later. `NotSent` means no bytes were sent; `OutcomeUnknown` means delivery cannot be ruled out. Failure after a possible partial write retires the connection. A complete JSON body may be processed by Pi when stdin reaches EOF even if LF or flush failed. None of these cases retries automatically. An explicit Pi response still gives its own acceptance or rejection.

## Bounds and backpressure

JSON objects and arrays have an explicit maximum nesting depth of **512 containers** (`codec::MAX_JSON_DEPTH`); the root container counts as one. Strings, including escaped quotes and brackets, do not add nesting. This supports ordinary session trees of at least 200 entries along a branch, within the record byte limit; deeply nested entry metadata also counts toward the limit. Wire depth is checked iteratively before parsing, and Serde conversions use `serde_stacker` rather than the default 128-container parser limit. Over-depth inbound records fail the connection with a `Protocol` error. Native session parsing and direct `Value` decoding use the same limit. Encoding checks depth incrementally as bytes are written, stopping at the first excess container; native construction counts the complete entry/message envelope. Cloning, serialization and cleanup at the boundary are exercised on a 2 MiB thread stack in an isolated test process. This is a bounded-depth contract, not arbitrary-depth JSON support.

Inbound and outbound `Config` record limits are separate and default to 32 MiB each (excluding LF and, on input, the optional CR). `None` disables only the selected record limit. The reader still assembles and parses a whole record. An inbound limit protects the SDK; the outbound limit is a local policy to avoid sending oversized records to Pi.

The writer defaults to 64 MiB of retained heap data across queued and in-flight records and 128 queued records. This does not allocate 64 MiB up front. Pending commands default to 128; events default to 1,024 records and 128 MiB of original wire bytes. File ranges count for retained command metadata, not their expanded Base64 size. Callers own descriptor limits before opening files. Small commands and UI replies are encoded once into compact buffers and release the original inputs before queueing; larger inline Base64 counts towards the resident budget while held. The current encoder uses an 8 KiB coalescing buffer and up to 48 KiB of raw file scratch plus 64 KiB of encoded scratch for the active record. Actual process memory includes other allocations, transport buffers and file I/O. A timed-out blocking file read retains the writer resource permits until it returns. Multiple file commands may queue; the writer reads only the active record.

The writer retains typed fields, computes an outbound bound from file lengths and JSON framing, and scans text for exact escapes only when required. With no outbound limit it skips the size preflight. For each file range of length `n`, the wire record includes `4 * ceil(n / 3)` Base64 bytes before JSON fields and framing. Attachments are padded independently; the 32 MiB default is therefore not a 32 MiB raw-file allowance. The SDK does not look up paths, fetch URLs, inspect file metadata, resize images, or run attachment policy. The host must supply a stable, valid file range and should avoid materializing the entire file or its Base64 representation before submitting it. See the 0.4 migration guide (`docs/migration-0.4.md` in this checkout).

Pi can resize or omit images after receiving a record, so a write or an RPC queue acknowledgement does not prove that the model received the image. Complete history responses can exceed the inbound limit independently of prompt sizes. Reader and writer run independently, but one outbound record's bytes cannot be interleaved with an `abort` or any other command.

Event byte accounting uses the original serialized UTF-8 record size, excluding LF/CR. Count limits also bound per-event representation overhead. The reader adds at most one parsed record and a bounded framing chunk beyond the configured queues. If event count or bytes overflow, or the event consumer disappears, the connection fails explicitly with `EventOverflow`, notifies the owner and pending commands, closes I/O, and local process supervision terminates/reaps the child. There are no silent drops, blocking the continuous reader on the consumer, or infinite buffers.

## Extension UI

Default `UiPolicy::Cancel` enqueues `cancelled: true` for **every dialog**, including confirm. It never approves unattended actions. `Manual` leaves select/confirm/input/editor decisions to the consumer:

```rust,no_run
# #[cfg(feature = "pi_1_8")]
# mod example {
use pi_rpc::{Config, Error, Pi18, PiConnection, Transport, UiPolicy};
use pi_rpc::protocol::{v1_8::Event, UiAnswer};
# async fn example<R, W>(reader: R, writer: W, declared_version: &str) -> pi_rpc::Result<()>
# where R: tokio::io::AsyncRead + Unpin + Send + 'static,
# W: tokio::io::AsyncWrite + Unpin + Send + 'static {
let config = Config { ui_policy: UiPolicy::Manual, ..Config::default() };
// The host supplies the actual concrete Pi version, "1.8.0" for this Pi18 connection.
let transport = Transport::new(reader, writer, declared_version)?;
let (client, mut events, mut owner) = PiConnection::<Pi18>::connect(transport, config)?;
let responder = client.clone();
let consumer = tokio::spawn(async move {
    while let Some(record) = events.recv().await {
        match record {
            Ok(Event::Ui(request)) if request.method.is_dialog() => {
                // Replace Cancel with the host user's answer, once per dialog.
                match responder.respond_ui(&request, UiAnswer::Cancel).await {
                    Ok(()) | Err(Error::Closed) => {} // Drain late dialogs during close.
                    Err(error) => return Err(error),
                }
            }
            Ok(_) => { /* Handle ordinary events and one-way UI notifications. */ }
            Err(_) => break,
        }
    }
    Ok::<(), pi_rpc::Error>(())
});
let state = client.get_state().await?;
owner.close().await;
consumer.await.expect("event task")?;
# Ok(()) }
# }
```

For local subprocesses, pass the same manual configuration in `ProcessOptions.connection` before calling `PiProcess::spawn`. Set the policy when connecting; the default Cancel policy already sends automatic replies and should not be combined with manual dialog responses.

`respond_ui` uses the received request ID, validates response kind and select choices, writes exactly one UI response, and awaits local flush only. Text answers are serialized directly within the record byte budget, without first copying the full text into JSON. Once closing begins, replies are rejected before validation or encoding; an already published terminal error takes precedence. Admission checks the state again after encoding, so a concurrent close cannot enqueue a late reply. It **does not enter the normal pending map or wait for an ack**. Host UI policy should avoid duplicate replies and respect Pi-side timeouts. notify/setStatus/setWidget/setTitle/set_editor_text are one-way and must not be replied to. They are delivered as UI events in both policies.

Once orderly close starts, automatic dialog replies are skipped atomically with submission admission. Late dialogs remain observable events, and reading continues through subsequent command responses and peer EOF. Public `respond_ui` calls after close starts still return `Closed`. Close does not enqueue replies behind the stdin shutdown marker.

## Stop, close and terminate are different

Pi 1.5.1/1.5.2 can exit after an idle extension requests shutdown without waiting for another command. An extension command requesting shutdown writes its prompt response before exiting. Pi also completes shutdown cleanup when stdin EOF and one SIGTERM/SIGHUP overlap; a repeated signal forces exit. SDK process-exit observation, response/event draining and the caller-configured close deadline still apply. Synthetic tests exercise idle exit, handled-response delivery before exit and cleanup output after stdin EOF; they do not execute Pi extensions or credential refresh.

- `clear_queue`: RPC removes queued texts and returns them.
- `abort`: RPC interrupts current work and awaits Pi's handling response. Does not implicitly clear queues.
- `PiConnection::close` / `PiProcess::close`: exclude all submissions, drain locally queued writes, close stdin, keep reading until peer EOF/process exit or close deadline. Does not send abort/clear_queue. On close timeout I/O is stopped and a local child is killed by supervision. Remote close cannot terminate a remote process.
- `PiProcess::terminate`: explicitly signal forced local termination and await reaping. Not an abort RPC.

The host application owns conversation/SSE correlation, input versus resume versus new-session policy, remote delivery and business stopping policy. To stop: exclude new submissions at the host, **await `clear_queue`, then await `abort`**, optionally terminate. This sequence is **not atomic**. In-flight inputs, extensions and Pi can enqueue between calls. Track returned texts and subsequent queue updates, and enforce admission before stopping. The pinned docs and implementation disagree about queued continuation after abort. Race tests intentionally show a nonempty queue after settlement. Do not promise automatic drain.
