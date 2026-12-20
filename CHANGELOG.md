# Changelog

## 0.5.0-bolt.1 (Git-only)

- Port opt-in Bolt Message ID tracking from 0.4.1-bolt.1; exact ID echo and typed queue events remain runtime-only.
- Preserve the official Pi 1.9 and 1.10.0 profiles and native session format. Compose Message ID tracking with a selected Pi profile, without a separate version allowlist. Require an explicit tracking-v1 capability declaration for extension connections; ordinary connections are unchanged.
- Off by default; `publish = false`.

## 0.5.0 — 2026-12-18

- Add independent Pi 1.9 and Pi 1.10.0 protocol profiles, enabled by default alongside Pi17 and Pi18. Exact version locks and the previous explicit 1.8.0 range remain bounded.
- Automatic connections and processes can return the new `V1_9` and `V1_10` variants. Code with a wildcard arm still compiles; handle the new variants if they should be accepted.
- Preserve the existing command/event and native v3 schemas, including open model metadata. No Bolt Message ID extension or Gateway change is included.

## 0.4.1 — 2026-12-16

- Stream native v3 JSONL sessions with `SessionFileWriter`: write entries one at a time without retaining earlier payloads or a full encoded file.
- Add `SessionFile::write_to` for existing in-memory history, preserving the original `encode` API. Staged output is caller-owned and must not be published until successful validation and finish.
- Stream native user-message image blocks from open file ranges through bounded scratch, retaining mixed block order and standard inline Base64.
- Keep the native format, Pi compatibility, default features and Rust 1.88 minimum unchanged.

## 0.4.0 — 2026-12-07

- Extend Pi support through **1.8.0** with independently selectable Pi16, Pi17 and Pi18 profiles. Default protocol features move from Pi14/Pi15 to Pi17/Pi18; Pi13 through Pi16 are opt-in. Keep the 1.3.0 minimum, old fixed ranges (including the former 1.5.2 cap) and exact locks.
- Decode the optional `fullOutputError` diagnostic from Pi 1.6.1+ bash results.
- Add file-backed input and chunked JSONL emission for the single typed submission API. Pi wire framing is unchanged.
- Separate optional inbound and outbound record caps from writer residency and FIFO capacity; skip outbound sizing when disabled.
- Compact small commands and UI replies before enqueue, and delegate pre-open descriptor limits to callers.
- Carry submission deadlines into the writer; distinguish confirmed no delivery, uncertain delivery, and Pi rejection. See the [migration guide](docs/migration-0.4.md).

## 0.3.2 — 2026-11-11

### Changed

- Extend canonical Pi admission through **1.5.2**, using the existing Pi15 profile for 1.5.0, 1.5.1 and 1.5.2. Set `PI_VERSION` to 1.5.2 and pin reviewed source `b4afdddf44e059c67ccf5097e5317d913521b470`; public types, features, dependencies and Rust 1.88 remain unchanged.
- Preserve the previous `>=1.3.0, <=1.5.0` expectation and older fixed ranges with their original upper bounds. Concrete locks remain exact; unreviewed releases above 1.5.2 are rejected.
- Extend Transport, typed/automatic plain and decorated startup, and acceptance-entrypoint regressions to both patches. Cover idle process exit, handled-prompt responses before exit and post-EOF cleanup output with compiled fake processes; retain open provider compatibility fields and cache-usage events after settlement in synthetic protocol tests.
- Record unchanged RPC/event/native-v3 schemas and Pi-owned shutdown, queued-image, busy-operation, provider-thread and idle-cache-warming changes. Refresh the optional manual release-smoke recipe with verified 1.5.2 assets; ordinary verification invokes no real Pi or model.

## 0.3.1 — 2026-11-07

### Fixed

- Recognize complete official Pi-Bolt version-probe output in typed and automatic subprocess startup. Apply existing ranges, legacy caps, exact locks and protocol-feature checks to the underlying Pi version; retain canonical-only declarations, probe bounds and cleanup behavior. Public APIs, features, dependencies, Rust 1.88 and the Pi 1.3.0–1.5.0 range are unchanged. No fork-specific message tracking is added.
- Add strict output parsing, deterministic fake-process startup and acceptance-entrypoint regressions, including official platform/build labels, output limits, disabled protocols and exact-lock prefix collisions. Version 0.3.0 retains its original probe rules.

## 0.3.0 — 2026-11-05

Versioned protocol types for **Pi 1.3.0–1.5.0**, retaining **Rust 1.88**. This minor release changes the public API and default protocol features; follow the [migration guide](docs/migration-0.3.md) when upgrading from 0.2.

### Fixed

- Escape DEL in generated TOML keys and values while preserving non-BMP Unicode, including redirected SDK and other dependency paths. Add renderer and complete README-manifest round-trip regressions.
- Check matching and mismatching README version strings without promoting them to dependency tables. An in-memory override control proves that the regression rejects a silently replaced string constraint.
- Build README caller-test variants from parsed TOML dependencies, accepting path, version-string, version-table and equivalent formatting. Preserve dependency options and the existing cfg/body/feature/version negative controls for every spelling.
- Keep caller feature gates out of the copyable README example. Gate its Rustdoc inclusion in the library, compile an ordinary caller with no local features, and reject restored gates, unchecked example bodies and mismatched dependency features/versions. Packaged consumption checks the archived README separately.
- Align test/example helper feature conditions and check all 32 protocol/subprocess/session_file combinations with all targets, including strict stable Clippy without Pi14. Preserve profile-free codec/native-file coverage.
- Check formatting of macro include! sources and standalone fixtures explicitly, with negative controls that catch files Cargo formatting does not discover. Verify feature-matrix selection and fail-fast behavior without running Pi.
- Reuse the verification entrypoint's absolute Bash executable for Python gates and nested matrices, including Windows native paths. Add Git Bash/WSL coexistence controls and later Pi13 failure injection after successful preceding combinations.
- Emit temporary Shell fixtures with explicit LF on every platform. Check raw bytes under Windows newline translation and reject deliberately corrupted CRLF fixtures before executing them.

### Added

- Sealed `PiProtocol` with Pi13/Pi14/Pi15 implementations, independent per-minor Event/KnownEvent/AssistantEvent types, typed client/events/owners, and additive `pi_1_3`, `pi_1_4`, `pi_1_5` features.
- AutoConnection/AutoProcess dispatch, immutable ConnectionInfo with Probed/Declared sources, and explicit disabled/no-protocol errors. Auto dispatch returns a typed variant and never falls back.
- Caller-declared `PiProcess::<P>::spawn_with_version` and `spawn_auto_with_version` skip the external version probe while retaining admission and exact expected-version checks. Ordinary spawn still probes; startup_timeout applies only to probing.
- Immutable fake-executable aliases with independent sidecars, Linux hard links and macOS symlinks to a stable source inode, avoiding observed pre-main copy startup stalls while retaining Windows copy behavior and existing test deadlines.
- Per-profile wire regressions, feature-combination tests, positive/compile-fail type isolation, Pi 1.5 provider-field preservation and fake-only startup/lifecycle verification.

### Changed

- Support Pi **>=1.3.0, <=1.5.0**, with latest reviewed source `f9a26365568127461c47a07a37dcb42c140a3ac5`. Default protocols are Pi14 and Pi15; Pi13 is optional. Previous range expectations retain their caps and intersect this range; the old range ending in 1.2.0 is rejected.
- This is a source-breaking minor: protocol parameters are required and unversioned event exports are removed. See the [migration guide](docs/migration-0.3.md). Rust **1.88**, edition 2024 and dependency versions remain unchanged.
- Reuse common transport/state/codec/native-v3 implementations, preserving UI admission, bounded exit drain, close deadlines, float/stack protection and terminal order. Provider metadata remains opaque; no cost/error inference is added.
- Organize connection, native-session and contributor guides; document session encoding, Usage and memory budgets. Add crate categories and omit GitHub-only configuration from the archive. These changes and the declared-version API were previously developed as unpublished 0.2.3; no 0.2.3 release exists.

## 0.2.2 — 2026-10-27

- Extend inclusive Pi admission to **1.1.0 through 1.4.0**, retaining Rust **1.88**, public paths, field types and features. The fixed `>=1.1.0, <=1.2.0` and `>=1.1.0, <=1.3.0` expectations keep their original upper bounds; concrete expectations retain exact matching.
- Set the latest reviewed `PI_VERSION` to **1.4.0**, source commit `4a080252f06caf63a525d7873c5d94d3c23887e0`. Keep one shared wire implementation and unchanged dependency versions.
- Extend fake subprocess, Transport lifecycle, public-path and concrete acceptance-entrypoint regressions through 1.4.0, including rejection before probing or RPC startup as appropriate. Acceptance examples still reject every fixed range expression.
- Verify exact locks reject the `1.3.1`/`1.3.10` prefix collision in both directions before RPC startup. Matching-lock controls start RPC; local mutation controls detect either direction of an incorrect prefix comparison.
- Add open compatibility-metadata preservation, fragmented CRLF delivery of larger summaries and paired recovery omissions, and native-v3 history round trips. These synthetic tests preserve the distinction between active context and native history; they do not execute Pi's recovery algorithm.
- Document Pi-owned classifier image inputs, summary budgets, retry/recovery and request-identity changes. No real Pi 1.4.0 or paid-model acceptance is claimed. Published 0.2.1 retains Pi 1.1.0–1.3.0 support.

## 0.2.1 — 2026-10-18

- Extend inclusive Pi admission to **1.1.0 through 1.3.0**, retaining exact version locks and Rust **1.88**. The previous fixed `>=1.1.0, <=1.2.0` configuration keeps its original upper bound. The latest reviewed Pi source is `71023aec1546d6d677a65669c5665c0927ce0dd0`.
- Preserve Pi 1.3.0 tool-call `argumentsError` and model `supportsMidConvoEffort` metadata through existing extension JSON without changing public field types. Add fragmented-stream, history, native-session and three-version admission/lifecycle regressions.
- Preserve ready protocol failures when process-exit draining crosses its 50 ms deadline. Final validation is nonwaiting and byte-bounded, including a single-byte EOF probe for unfinished records at the exact 4 KiB budget; dispatch cutoff, EOF grace and owner close deadlines remain unchanged.
- Add deterministic terminal/resource regressions covering blocked partial writes, flushes, queued records, pending and budget release, and explicit shutdown-call assertions that cannot be hidden by a background panic.
- Require concrete Pi versions in opt-in acceptance entrypoints, rejecting current and legacy range expressions before probing. Verify the `PI_VERSION` default and exact version forwarding with a std-only fake probe, including rejection before RPC startup and local negative controls. Run the entrypoint regressions in normal and Debug/Release gates without real Pi or model requests.
- Keep the shared RPC implementation. Provider behavior changes remain Pi-owned; no real Pi or paid-model acceptance for 1.3.0 is claimed. Published 0.2.0 retains its original Pi 1.1.0–1.2.0 support.

## 0.2.0 — 2026-10-16

- Raise the minimum Rust version from **1.85** to **1.88** and support the inclusive **Pi 1.1.0 through 1.2.0** range, with latest reviewed source commit `06a466935536f8c9bcacb2d5efc0fc021be1bdff`.
- Preserve the existing public Rust paths, fields and features. The reviewed RPC/native v3 session schemas are unchanged; protocol coverage remains 33 commands, 24 events, 12 assistant stream variants and nine UI methods.
- Remove the direct `psm = "=0.1.27"` compatibility workaround; resolve `psm 0.1.32` with `ar_archive_writer 0.5.3`. Retain the existing stack, float, capacity and close protections.
- Add the public `PI_VERSION_REQUIREMENT` constant and default subprocess range admission; retain concrete `expected_version` exact locks. Reject out-of-range, malformed, prerelease and build-metadata versions. Add version admission, model-metadata preservation and startup state/UI/abort multiplexing regressions. Update CI, fresh-consumer and package metadata checks to Rust 1.88.
- Use immutable hard-linked fake executables in Linux subprocess version tests to avoid executable-copy races; retain executable copies on other platforms.
- Correct opt-in fork/switch acceptance to compare compaction-aware context and native history separately, with a no-model Transport regression that also rejects lost context or history.
- Publish per-job candidate evidence outside the crate archive, binding clean source, exact archive bytes, compiler and CI run without private payloads.
- Fix guide/license navigation in generated Rustdoc and add generated-HTML link checks for every feature configuration on stable and Rust 1.88.0.
- Pi 1.2.0 may report a busy run during extension startup before prompt acceptance or `agent_start`. Extensions must discriminate user/custom `before_agent_start` hooks. See the [upgrade notes](docs/compatibility.md#upgrade-from-pi-110-to-120).

Upgrading requires Rust 1.88 and a separately installed Pi release in the supported range; the published 0.1.x line retains its Pi 1.1.0/Rust 1.85 contract. Normal verification remains fake-only. Separately authorized real-Pi endpoint/UI results and hosted Opus 4.6 results are recorded in the [verification supplement](docs/verification.md#real-pi-acceptance).

## 0.1.0 — 2026-10-14

Initial technical preview, pinned to Pi **1.1.0**. See the [stability and release policy](docs/publishing.md#version-and-release-policy).

- Typed access to 33 RPC commands, 24 known events, 12 assistant stream variants and nine extension UI methods, with open custom messages and unknown events preserved.
- Tokio transport injection, default local subprocess ownership, ordered event delivery and deterministic close/terminal handling.
- Optional native v3 session parsing, encoding and indexed message construction through `session_file`.
- Bounded JSONL records, writer/event byte budgets and concurrent encoding admission, including multi-image inputs and image/history responses.
- Explicit 512-container JSON depth, stack-protected conversion and isolated 2 MiB stack regressions for accepted and rejected inputs.
- Bit-exact finite floating-point round trips, including signed zero and subnormal values. Fractional UI timeouts and retry delays decode into the existing integer public fields by truncating toward zero.
- Four-feature testing on Linux, macOS and Windows with stable and exact Rust **1.85.0**; package/source checks and fresh downstream consumer verification.
- Apache-2.0 project license, crates.io-only publishing metadata, all-feature docs.rs configuration and retained Pi MIT notices.

No public API, feature or production behavior was changed by the publication-preparation work. Real Pi and paid-model acceptance remain opt-in; normal validation uses in-memory transports and the test fake.

[0.3.0 changes](https://github.com/Coder-Sang/pi-rpc/compare/v0.2.2...v0.3.0) · [0.2.2 changes](https://github.com/Coder-Sang/pi-rpc/compare/v0.2.1...v0.2.2) · [0.2.1 changes](https://github.com/Coder-Sang/pi-rpc/compare/v0.2.0...v0.2.1) · [0.2.0 changes](https://github.com/Coder-Sang/pi-rpc/compare/v0.1.0...v0.2.0)
