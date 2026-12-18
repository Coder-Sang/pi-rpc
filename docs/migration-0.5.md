# Upgrading from 0.4 to 0.5

- Default builds retain `subprocess`, `pi_1_7` and `pi_1_8`, and enable `pi_1_9` and `pi_1_10`. A host that only runs Pi 1.8 can keep `default-features = false, features = ["subprocess", "pi_1_8"]`.
- The default admission range extends through 1.10.0. Set `expected_version` to `">=1.3.0, <=1.8.0"` to keep the old cap, or use an exact version. Existing explicit ranges and exact versions keep their meaning.
- `AutoConnection` and `AutoProcess` can now return `V1_9` or `V1_10`. Both enums remain non-exhaustive. Update wildcard handling if it should accept the new profiles. Typed Pi17/Pi18 callers keep their existing event types.
- RPC framing, native v3 sessions, and the Rust 1.88 minimum stay the same. This release does not add the separate Bolt Message ID extension.
