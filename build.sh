#!/usr/bin/env bash
set -e
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
source "$root/vendor/soulsteads-build/build-common.sh"
native_desktop=0
explicit_headless=0
build_args=()
while [[ $# -gt 0 ]]; do
    case "$1" in
        --native-desktop)
            [[ $native_desktop == 0 && $explicit_headless == 0 ]] || { echo 'Choose one --native-desktop or --headless.' >&2; exit 2; }
            native_desktop=1
            shift;;
        --headless)
            [[ $native_desktop == 0 && $explicit_headless == 0 ]] || { echo 'Choose one --native-desktop or --headless.' >&2; exit 2; }
            explicit_headless=1
            shift;;
        --install-dir)
            build_args+=("$1")
            shift
            if [[ $# -gt 0 ]]; then build_args+=("$1"); shift; fi;;
        *)
            build_args+=("$1")
            shift;;
    esac
done
platform_build_parse "${build_args[@]}"
if [[ "$PLATFORM_BUILD_HELP" == 1 ]]; then
    cat <<'HELP'
Usage: ./build.sh [--native-desktop | --headless] [--install-dir PATH]

Build the native Agent Forge using its ordinary default features.
Locked release build; reuse Cargo's build cache. No installation by default.
--install-dir PATH copies only soulsteads-forge to that directory.
An existing different file is not replaced. No service is started.
--headless explicitly selects the ordinary default.
--native-desktop explicitly builds the same Linux executable with GTK/WebKit.
See gui/README.md for prerequisites and the preview scope.
HELP
    exit 0
fi
if [[ $native_desktop == 1 ]]; then
    [[ $(uname -s) == Linux ]] || { echo 'Native desktop preview currently requires Linux.' >&2; exit 1; }
    pkg-config --exists 'webkit2gtk-4.1 >= 2.40' gtk+-3.0 libsoup-3.0 ||
        { echo 'Native desktop requires GTK 3, WebKitGTK 4.1 (2.40+) and libsoup 3 development files.' >&2; exit 1; }
    command -v python3 >/dev/null
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/native-desktop}"
    case "$CARGO_TARGET_DIR" in /*) ;; *) export CARGO_TARGET_DIR="$(pwd -P)/$CARGO_TARGET_DIR";; esac
    (
        umask 077
        stage=$(mktemp -d)
        trap 'rm -rf -- "$stage"' EXIT
        bash "$root/gui/stage.sh" "$root" "$stage"
        cd "$stage/forge"
        platform_build_cargo_binary soulsteads-forge --features native-desktop
    )
else
    cd "$root"
    platform_build_cargo_binary soulsteads-forge
fi
