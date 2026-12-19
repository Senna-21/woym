#!/usr/bin/env bash
# Download the release archive, check its checksum and its build provenance.
set -euo pipefail

repo=Senna-21/woym
dir=$RUNNER_TEMP/woym-release
rm -rf "$dir"
mkdir -p "$dir"
cd "$dir"

gh release download "$IN_VERSION" -R "$repo" \
  -p woym-linux-x86_64.tar.gz -p woym-linux-x86_64.tar.gz.sha256
sha256sum -c woym-linux-x86_64.tar.gz.sha256
gh attestation verify woym-linux-x86_64.tar.gz -R "$repo" \
  --signer-workflow "$repo/.github/workflows/verify.yml"

mkdir unpacked
tar -xzf woym-linux-x86_64.tar.gz -C unpacked
test -x unpacked/woym-linux-x86_64/woym
echo "Verified WOYM $IN_VERSION"
