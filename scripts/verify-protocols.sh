#!/usr/bin/env bash
# Legacy combinations plus new profiles independently and together, for both transports.
set -euo pipefail
cd "$(dirname "$0")/.."
strict_clippy=false
if [ "$#" -eq 1 ] && [ "$1" = --clippy ]; then
  strict_clippy=true
elif [ "$#" -ne 0 ]; then
  echo 'usage: bash scripts/verify-protocols.sh [--clippy]' >&2
  exit 2
fi
python_command=python3
if ! command -v "$python_command" >/dev/null 2>&1; then
  python_command=python
fi
feature_names=(pi_1_3 pi_1_4 pi_1_5 pi_1_6 pi_1_7 pi_1_8 pi_1_9 pi_1_10 subprocess session_file)
# Retain the complete previous matrix. Exercise each additional profile alone,
# add the new pair together, and retain both old and expanded all-profile rows.
for profiles in 0 1 2 3 4 5 6 7 8 16 32 56 63 64 128 192 255; do
  for ((transport = 0; transport < 4; transport++)); do
    mask=$(( profiles | (transport << 8) ))
    features=
    for ((offset = 0; offset < 10; offset++)); do
      if (( mask & (1 << offset) )); then
        features="${features:+$features,}${feature_names[offset]}"
      fi
    done
    flags=(--locked --no-default-features)
    if [ -n "$features" ]; then
      flags+=(--features "$features")
    fi
    echo "Feature combination: ${features:-none}"
    cargo check "${flags[@]}" --all-targets
    if "$strict_clippy"; then
      cargo clippy "${flags[@]}" --all-targets -- -D warnings
    fi
    if (( (mask & 255) == 0 )); then
      # Codec/native-file utilities must work without any protocol profile.
      cargo test "${flags[@]}"
    else
      cargo test "${flags[@]}" --test protocol --test public_paths --test versioned
    fi
  done
done
"$python_command" scripts/check-protocol-types.py
