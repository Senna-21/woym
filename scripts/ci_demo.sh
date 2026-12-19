#!/usr/bin/env bash
# Run the packaged preview's live tests in a privileged Debian 13 container.
# Usage: ci_demo.sh ARCHIVE. Needs /sys/kernel/tracing and, for the image
# check, the host's Docker socket at /var/run/docker.sock.
set -euo pipefail
archive=$(realpath "$1")
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
  ca-certificates docker-cli figlet python3 python3-yaml sudo >/dev/null
test -r /sys/kernel/tracing/events/syscalls/sys_enter_openat/format
echo "Kernel $(uname -r), Debian $(cat /etc/debian_version)"

# The tracer needs root. The workload and Docker run as an ordinary user.
useradd --create-home --shell /bin/bash demo
echo 'demo ALL=(root) NOPASSWD: ALL' > /etc/sudoers.d/demo
gid=$(stat -c %g /var/run/docker.sock)
getent group "$gid" >/dev/null || groupadd -g "$gid" hostdocker
usermod -aG "$(getent group "$gid" | cut -d: -f1)" demo
cd /home/demo
sudo -u demo tar -xzf "$archive"
cd woym-linux-x86_64
sudo -u demo -H python3 -I scripts/smoke.py ./woym --docker
sudo -u demo -H python3 -I scripts/project_tests.py ./woym
