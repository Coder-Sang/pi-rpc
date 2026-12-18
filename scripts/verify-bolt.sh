#!/usr/bin/env bash
# Git-only variant checks; never invoke the crates.io publication flow.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 - <<'PY'
import json
import subprocess

metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--no-deps", "--format-version", "1",
]))
[package] = metadata["packages"]
assert package["name"] == "pi-rpc"
assert package["version"] == "0.5.0-bolt.1"
assert package["publish"] == [], "Git-only build must explicitly disable publication"
assert package["features"]["default"] == ["subprocess", "pi_1_7", "pi_1_8", "pi_1_9", "pi_1_10"]
assert package["features"]["bolt_message_id"] == ["pi_1_5"]
PY
python3 scripts/check-docs.py
cargo test --locked "$@"
cargo test --locked --all-features "$@"
cargo test --locked --no-default-features --features bolt_message_id --lib --test bolt_message_id "$@"
