#!/usr/bin/env bash
# Preserve the native GNU/Linux package entry point.
set -euo pipefail
if (( $# != 1 )); then
  echo "Usage: $0 EXISTING_SCRATCH_DIRECTORY" >&2
  exit 2
fi
[[ $(uname -s) == Linux ]] || { echo 'Use the native Linux builder.' >&2; exit 2; }
case "$(uname -m)" in
  x86_64|aarch64) target="$(uname -m)-unknown-linux-gnu" ;;
  *) echo 'Unsupported Linux release architecture.' >&2; exit 2 ;;
esac
exec "$(dirname -- "${BASH_SOURCE[0]}")/build-release-bundle.sh" "$1" "$target"
