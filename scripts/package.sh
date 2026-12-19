#!/usr/bin/env bash
# Build a local preview archive using an explicit file list.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
bash scripts/build.sh --release
name=woym-linux-x86_64
out=$(mktemp -d "$CARGO_TARGET_DIR/preview.XXXXXX")
stage="$out/$name"
mkdir -p "$stage/examples/report" "$stage/scripts"
install -m 755 "$CARGO_TARGET_DIR/release/woym" "$stage/woym"
install -m 644 README.md LICENSE "$stage/"
install -m 644 ebpf/LICENSE-GPL-2.0 "$stage/"
python3 scripts/notices.py > "$stage/THIRD-PARTY-NOTICES.txt"
install -m 644 "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$stage/"
install -m 644 examples/report/{message.txt,report.py} "$stage/examples/report/"
install -m 644 scripts/{smoke,project_tests}.py "$stage/scripts/"
cd "$out"
tar --owner=0 --group=0 --numeric-owner --sort=name --mtime=@0 -czf "$name.tar.gz" "$name"
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
sha256sum -c "$name.tar.gz.sha256" >&2
printf '%s\n' "$out"
