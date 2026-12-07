# Consuming versioned Pi 1.3.0–1.8.0 events

`PiConnection::<P>::connect` returns `PiClient<P>`, a single `PiEvents<P>` consumer and the connection owner. `PiEvents<P>::recv().await` returns `Option<Result<P::Event>>`. Select events from the matching module, `protocol::v1_3` through `protocol::v1_8`; each namespace has distinct nominal Event, KnownEvent and AssistantEvent types. AutoConnection/AutoProcess preserve these typed handles in their version variant. The default protocol features are `pi_1_7` and `pi_1_8`; older profiles are opt-in. See the [0.4 migration guide](migration-0.4.md) for feature selection. Events remain ordered across the whole session and are not scoped to the latest prompt. The host adapter owns conversation/SSE correlation and run-outcome policy. See the [README](../README.md) for connection ownership and the [compatibility contract](compatibility.md) for the supported version range, reviewed sources and limits.

## Event families

| Outer variant | Meaning |
|---|---|
| `Event::Known` | One of the 24 supported ordinary audited Pi 1.3.0–1.8.0 event types |
| `Event::Ui` | An extension UI request, including one-way notifications |
| `Event::Unknown` | A record with an unrecognized string `type`; its complete JSON is preserved |
| `Event::UncorrelatedResponse` | A validated command response with no ID |

The ordinary types are:

| Family | RPC types |
|---|---|
| Run/turn | `agent_start`, `agent_end`, `agent_settled`, `turn_start`, `turn_end` |
| Message | `message_start`, `message_update`, `message_end` |
| Tool execution | `tool_execution_start`, `tool_execution_update`, `tool_execution_end` |
| Session/state | `queue_update`, `entry_appended`, `session_info_changed`, `thinking_level_changed` |
| Compaction | `compaction_start`, `compaction_end` |
| Retry | `auto_retry_start`, `auto_retry_end`, `summarization_retry_scheduled`, `summarization_retry_attempt_start`, `summarization_retry_finished` |
| Other | `bash_execution_update`, `extension_error` |

Matching-ID command responses resolve their command futures. Valid responses with an ID but no pending waiter, including late responses after cancellation/timeout, are ignored. A wrong command for a pending ID is a terminal protocol error. Ordinary events generally carry no originating command ID; bash output may carry one.

Pi 1.2.0 marks a run busy while `before_agent_start` hooks prepare it, before prompt acceptance and before `agent_start`. A `get_state` response can therefore report `isStreaming=true` with no start event yet. State commands, UI requests and abort remain multiplexed with the pending prompt. The extension hook itself is not an RPC event; its new user/custom discriminator does not add a `KnownEvent` variant. Pi applies an abort requested during startup when the agent begins. Hosts must use the actual responses/events and retain admission policy during this interval.

## Text, thinking and tool calls

Pi's [wire transformation](https://github.com/earendil-works/pi/blob/b4afdddf44e059c67ccf5097e5317d913521b470/packages/coding-agent/src/modes/json-event.ts) removes cumulative assistant `message` and `partial` snapshots from `message_update`. The wire retains cumulative `usage` and an `assistantMessageEvent` with `contentIndex` and the current block update.

Maintain separate content blocks by `contentIndex`, including multiple text blocks in the same message:

- `text_start` / `thinking_start` starts that block. `text_delta` / `thinking_delta` appends its text. The corresponding `*_end.content` is authoritative and replaces reconstructed content.
- `toolcall_start` provides the block's `id` and `toolName`. `toolcall_delta` appends serialized argument fragments; each fragment need not be valid standalone JSON. `toolcall_end.toolCall` replaces the reconstructed tool-call block with its complete arguments and metadata.
- `message_end.message` replaces the complete accumulated message. Preserve native content fields such as text/thinking signatures, redaction flags, tool namespace and provider metadata. The SDK delivers these records and does not assemble an application-level response.

The exported Assistant update enum admits 12 shapes: `start`, the three text shapes, the three thinking shapes, the three tool-call shapes, `done` and `error`. The normal [agent loop](https://github.com/earendil-works/pi/blob/b4afdddf44e059c67ccf5097e5317d913521b470/packages/agent/src/agent-loop.ts) translates provider `start`/`done`/`error` into native message boundaries. Most normal streamed updates are the nine block shapes. A provider can fail before its first delta and still produce `message_start` followed by `message_end`.

Tool-call content and actual tool execution have separate lifecycles. Tool execution events preserve `toolCallId`, optional `parentToolCallId`, open args/results and extension fields. Execution completion order may differ from tool-call content order. Correlate by IDs rather than adjacency. `tool_execution_end.isError` reports a tool outcome; it does not end the connection. Tool result payloads can include images and opaque details.

## Custom messages

Pi's [custom-message ingestion](https://github.com/earendil-works/pi/blob/b4afdddf44e059c67ccf5097e5317d913521b470/packages/coding-agent/src/core/agent-session.ts) emits native `message_start` and `message_end` records for appended custom messages. Read `Message.role == "custom"` and its open `fields`: `customType`, `content`, `display`, `details`, `timestamp` and extension metadata. Content may be a string or an array of text/image blocks, including an empty array.

The SDK delivers both `display=true` and `display=false` messages. The host chooses its presentation policy; `display=false` is not a transport filter. Additional extension-defined message roles are preserved as native messages too.

`entry_appended` carries native session entries. A `custom` entry stores extension data; a `custom_message` entry stores a custom message. Handle these entry variants separately from the message boundary events, and use entry IDs when maintaining history. The SDK forwards only records actually emitted by Pi; it does not synthesize an entry event for every message.

## Active context and native history

`get_messages` returns Pi's active agent context. After compaction it can contain a `compactionSummary` and the retained recent turns while omitting older user messages. `get_entries` and `get_tree` expose native session history, including those summarized inputs and the compaction entry. An absent older user message in the active context does not imply its native history was deleted. When checking fork/switch restoration, compare the saved active-context snapshot and native entries independently.

## UI requests

The four dialog methods are `select`, `confirm`, `input` and `editor`. Default `UiPolicy::Cancel` sends cancellation for dialogs and still delivers the requests as events. `UiPolicy::Manual` leaves responses to the host. `respond_ui` validates the answer and waits for local flush, with no RPC acknowledgement or pending-command slot.

The five one-way methods are `notify`, `setStatus`, `setWidget`, `setTitle` and `set_editor_text`; receive them without sending a reply. All nine methods preserve their request IDs and extension fields.

Closing skips automatic replies while continuing to deliver late UI events and following command responses. Public manual replies after close begins return `Closed`, or the already published terminal reason. Choose the policy at connection creation and avoid duplicate replies. Pi's own dialog timeout/signal can resolve the dialog before a host answer arrives.

## Millisecond fields

The public integer types remain `UiMethod.timeout: Option<u64>`, `KnownEvent::AutoRetryStart.delay_ms: u64` and `KnownEvent::SummarizationRetryScheduled.delay_ms: u64`. Pi can emit fractional milliseconds: dialog options use `number`, and a fractional retry delay cap can be returned by [retryDelayMs](https://github.com/earendil-works/pi/blob/b4afdddf44e059c67ccf5097e5317d913521b470/packages/ai/src/utils/retry.ts).

| Wire value | Public integer value |
|---|---|
| `1500.5` | `1500` |
| `0.75` | `0` |
| `0` / `-0.0` | `0` |
| Integer above 2^53, up to `u64::MAX` | Exact integer; no intermediate f64 conversion |
| Missing/null UI timeout | `None`, preserving existing behavior |
| Missing/null retry delay | Protocol error |
| Negative, nonnumeric or out-of-range number | Protocol error |

Finite nonnegative fractions are truncated toward zero, including exponent notation. Floating-point values must be strictly below 2^64; that bound prevents a rounded `u64::MAX` float from becoming a saturating cast. A numeric timeout below 1 remains `Some(0)`, distinct from `None`. These are informational integer values: Pi schedules the actual timeout/backoff using its own original number and runtime. Hosts should not replace Pi's timer with a timer based on the truncated field. `UiRequest.extra` retains original method fields, including the original wire timeout, through the existing flattening behavior.

Serializing a `UiMethod` or a retry event emits its stored integer duration. This normalization intentionally discards sub-millisecond precision in those integer fields. Other floating-point fields, such as tool `durationMs`, usage and cost, keep their existing exact finite-f64 roundtrip behavior. Record/event byte budgets continue to use the original wire record size.

## Model outcomes and connection termination

For assistant `message_end`, inspect `message.fields["stopReason"]`:

- `error` and `aborted` are model/run outcomes, with `errorMessage` or diagnostics when present. They arrive as `Ok(Event::Known(...))` and leave the connection usable.
- `deferred` is a native deferred outcome and also remains an ordinary message event.
- `toolUse`, `length` and `stop` likewise describe that assistant message rather than connection termination.

Do not wait only for `AssistantEvent::Error` or a top-level `Err` to detect a failed model attempt. `agent_end.willRetry` indicates possible recovery, and `agent_settled.aborted` describes settlement. The host decides when an API request is complete across retries, tools and queued continuations. Settlement alone does not prove queues are empty.

`extension_error`, compaction errors and retry failure fields also remain ordinary events. Command rejection is returned by the corresponding command future as `Error::Rejected` and is nonterminal.

Connection failures arrive through `recv()` as one `Err`: transport failure, EOF/process exit, malformed known records, configured capacity overflow or close termination. The consumer drains already buffered events first, receives exactly one authoritative terminal reason, then receives `None` on subsequent calls. Cancelling a pending receive does not consume that reason. The connection owner and outstanding commands observe the same published terminal error. The [connection guide's consume example](connections.md#commands-acceptance-and-errors) returns terminal errors to the caller; the host can treat orderly `Closed` according to its lifecycle policy.

## Pi 1.3.0 tool argument diagnostics

Pi 1.3.0 can attach `argumentsError` to a tool call when its completed arguments are not a valid JSON object; `arguments` is then `{}`. `ContentBlock::ToolCall.extra` retains that diagnostic, including in `toolcall_end`; native messages and history retain it too. It is a tool-argument failure, not by itself a terminal connection error. The SDK forwards the record and does not execute or repair tool arguments. The existing required-object validation for `arguments` still applies. Model metadata such as `compat.supportsMidConvoEffort` remains open JSON.

## Pi 1.4.0 recovery and metadata

Pi 1.4.0 uses the same RPC event and native-v3 schemas. New classifier `compat.imageInput` and `compat.sendImageOptInHeader` fields belong to Pi's model/provider APIs; the Rust SDK preserves open metadata and does not add a classifier command. Provider request identity and TypeScript telemetry changes likewise do not add RPC event variants.

Compaction and branch summaries use the model's output limit rather than a fixed summary cap; `reserveTokens` controls when compaction starts. Configured SDK record/event byte limits still apply. Retry classification and tool restoration also change inside Pi, so retry frequency and the next model request can differ across versions even with identical wire shapes.

Recovery can append separate `context_edit` records with `replacement: null` for the failed assistant attempt and its matching tool results. Those messages remain in native history while disappearing from projected `get_messages` context. Forward `entry_appended`, retry and compaction events in order, and preserve raw history independently; do not apply another SDK-side projection. Synthetic fragmented CRLF and native-file regressions cover this shape and larger summaries. They test transport/preservation, not live Pi recovery behavior. See the [fixed source review](compatibility.md#pi-140-source-review-2026-10-27).

## Pi 1.5.0 and provider metadata

The reviewed 1.5.0 RPC types, event declarations, JSON event transformation and native-v3 schema match 1.4.0. They have distinct Rust protocol types in 0.3, while sharing audited implementation templates. This separates version contracts without promising identical provider outputs, retry sequences or tool-error text.

Optional `Usage.cost.totalFromProvider` is retained in `Cost.extra`, including absent/false/true distinctions. `Message.fields["responseModel"]` remains open and may equal the requested model. Provider total cost is preserved independently of component estimates; the SDK does not recompute it or infer its origin. Tool argument diagnostics from Pi's pi-schema validation remain opaque strings/data. See the [1.5 source review](compatibility.md#pi-150-source-review-2026-11-04).

## Pi 1.5.1 and 1.5.2 behavior

These patches use the same Pi15 event schema. Pi now normalizes queued steering/follow-up images before message events and persistence; preserve the delivered content, including image hints, rather than equating it with the submitted bytes. Cache warming defaults to `idle` instead of `streaming`, so eligible sessions can append `usage` entries with kind `cache_warm` after `agent_settled`. Such `entry_appended` events are session activity, not a new prompt or assistant response. The host configures warming and accounts for its cost; the SDK neither schedules nor suppresses it. See the [source review](compatibility.md#pi-151-and-152-source-review-2026-11-11).

## Pi 1.6–1.8 event behavior

These releases retain the audited RPC event shapes. The SDK keeps separate Pi16, Pi17 and Pi18 types without adding an event variant for the Pi 1.8 extension API [`appendUsage()`](https://github.com/earendil-works/pi/blob/867444aa64f64a5dd69efe74a620530fa5fd37ea/packages/coding-agent/src/core/agent-session.ts#L3632-L3635). That API delivers an existing `entry_appended` event with an `EntryData::Usage` payload. It is session accounting, not an assistant message or per-request total. Optional metadata such as `note` is retained.

During session replacement, Pi can [subscribe to the new session before binding extensions](https://github.com/earendil-works/pi/blob/867444aa64f64a5dd69efe74a620530fa5fd37ea/packages/coding-agent/src/modes/rpc/rpc-mode.ts#L324-L338). An `entry_appended` from a session-start hook can therefore arrive **before** the response to `new_session`, `switch_session`, `fork` or `clone`. Consume session events while awaiting the command and correlate the response by RPC ID; do not interpret that response as the first possible event for the replacement session. See [the pinned source review](compatibility.md#pi-160180-source-review).
