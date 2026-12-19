#!/usr/bin/env bash
# Runs inside the debian:13 container. Expects the repository at /work and the
# unpacked WOYM release at /opt/woym. Inputs were validated by the caller.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

test -r /sys/kernel/tracing/events/syscalls/sys_enter_openat/format
[[ $WOYM_UID =~ ^[0-9]+$ && $WOYM_GID =~ ^[0-9]+$ && $WOYM_UID -gt 0 ]]

read -r -a extra <<< "${IN_PACKAGES:-}"
apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates python3 sudo "${extra[@]}" >/dev/null

getent group "$WOYM_GID" >/dev/null || groupadd -g "$WOYM_GID" runner
useradd -M -u "$WOYM_UID" -g "$WOYM_GID" -d /tmp/woym-home -s /bin/bash woymuser
mkdir -p /tmp/woym-home
chown "$WOYM_UID:$WOYM_GID" /tmp/woym-home
echo 'woymuser ALL=(root) NOPASSWD: ALL' > /etc/sudoers.d/woymuser
chmod 440 /etc/sudoers.d/woymuser

woym=/opt/woym/woym-linux-x86_64/woym
script=$IN_SCRIPT
cd "/work/$(dirname "$script")"

args=()
while IFS= read -r line; do
  line=${line%$'\r'}
  [[ -z $line ]] && continue
  args+=(--include "$line")
done <<< "${IN_INCLUDE:-}"

# Hand anything the privileged run created back to the workspace owner, also on failure.
# shellcheck disable=SC2317 # called through the EXIT trap
handback() {
  local d
  for d in .woym __pycache__; do
    if [[ -e $d ]]; then chown -R "$WOYM_UID:$WOYM_GID" "$d"; fi
  done
}
trap handback EXIT

status=0
sudo -u woymuser -H env HOME=/tmp/woym-home sudo "$woym" capture "${args[@]}" -- python3 "$(basename "$script")" || status=$?

exit "$status"
