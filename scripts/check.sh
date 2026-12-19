#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo fmt --check
cargo fmt --manifest-path ebpf/Cargo.toml --check
bash scripts/build.sh
export WOYM_BPF="$CARGO_TARGET_DIR/bpfel-unknown-none/release/woym-ebpf"
python3 scripts/bpf_license.py "$WOYM_BPF"
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
"$CARGO_TARGET_DIR/debug/woym" --help
