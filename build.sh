#!/usr/bin/env bash
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
source "$root/vendor/soulsteads-build/build-common.sh"
platform_build_parse "$@"
if [[ "$PLATFORM_BUILD_HELP" = 1 ]]; then
    printf '%s\n' 'Usage: ./build.sh [--install-dir PATH]' 'Build soulsteads-forge with the locked release profile and incremental cache. No installation by default.'
    exit 0
fi
cd -- "$root"
platform_build_cargo_binary soulsteads-forge
