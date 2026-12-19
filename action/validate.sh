#!/usr/bin/env bash
# Check every input before anything uses it. Inputs arrive as environment variables.
set -euo pipefail

fail() { echo "::error::$1"; exit 1; }

# A relative path of plain characters, no "..", not starting with "-" or "/".
check_path() {
  local p=$1 what=$2
  [[ $p =~ ^[A-Za-z0-9_][A-Za-z0-9._/-]*$ ]] || fail "$what has an unsupported path: $p"
  [[ $p != /* ]] || fail "$what must be relative: $p"
  case "/$p/" in */../*) fail "$what must not contain '..': $p" ;; esac
}

[[ -n ${IN_SCRIPT:-} ]] || fail "script is required"
check_path "$IN_SCRIPT" script
[[ $IN_SCRIPT == *.py ]] || fail "script must end in .py"

while IFS= read -r line; do
  line=${line%$'\r'}
  [[ -z $line ]] && continue
  check_path "$line" include
done <<< "${IN_INCLUDE:-}"

for pkg in ${IN_PACKAGES:-}; do
  [[ $pkg =~ ^[a-z0-9][a-z0-9+.-]*$ ]] || fail "invalid package name: $pkg"
done

[[ ${IN_VERSION:-} =~ ^v[0-9][A-Za-z0-9.+-]*$ ]] || fail "version must be a release tag such as v0.1.0-preview.2"

case "${IN_OPEN_PR:-false}" in true | false) ;; *) fail "open-pr must be true or false" ;; esac
if [[ -n ${IN_OUTPUT_DIR:-} ]]; then check_path "$IN_OUTPUT_DIR" output-dir; fi

[[ -f $GITHUB_WORKSPACE/$IN_SCRIPT ]] || fail "script not found in the workspace: $IN_SCRIPT (did you run actions/checkout?)"
[[ ! -L $GITHUB_WORKSPACE/$IN_SCRIPT ]] || fail "script must not be a symlink"
