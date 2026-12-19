#!/usr/bin/env bash
# Mount tracefs on the host and run capture.sh in a privileged Debian 13 container.
# Usage: run.sh ACTION_PATH
set -euo pipefail

action_path=$1
if ! mountpoint -q /sys/kernel/tracing; then
  sudo mount -t tracefs nodev /sys/kernel/tracing
fi

owner_uid=$(stat -c %u "$GITHUB_WORKSPACE")
owner_gid=$(stat -c %g "$GITHUB_WORKSPACE")

docker run --rm --privileged \
  -v /sys/kernel/tracing:/sys/kernel/tracing \
  -v "$GITHUB_WORKSPACE:/work" \
  -v "$RUNNER_TEMP/woym-release/unpacked:/opt/woym:ro" \
  -v "$action_path/action/capture.sh:/capture.sh:ro" \
  -e IN_SCRIPT -e IN_INCLUDE -e IN_PACKAGES \
  -e WOYM_UID="$owner_uid" -e WOYM_GID="$owner_gid" \
  debian:13 bash /capture.sh
