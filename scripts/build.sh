#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo +"${WOYM_NIGHTLY:-nightly}" build -Z build-std=core --locked --release --target bpfel-unknown-none --manifest-path ebpf/Cargo.toml
export WOYM_BPF="$CARGO_TARGET_DIR/bpfel-unknown-none/release/woym-ebpf"
cargo build --locked "$@"
