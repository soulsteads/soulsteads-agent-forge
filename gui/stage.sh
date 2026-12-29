#!/usr/bin/env bash
# Build-time staging only; no installation, service activation or runtime fetch.
set -euo pipefail
root=$1
stage=$2
pin=b52cc5b819d23e0af8194ae15b901fdd048addef
digest=c4bf68bb9e755aca035ced02ecae1df03e2d68b35692f994dbc7a951b2e577bd
[[ -d $stage && ! -L $stage && -O $stage && $(stat -c '%a' "$stage") == 700     && $(cd -P -- "$stage" && pwd -P) == "$stage" ]] ||
    { echo 'Expected a private physical staging directory.' >&2; exit 1; }
git -C "$root" diff --quiet HEAD -- || { echo 'Native desktop build requires a clean tracked Git checkout.' >&2; exit 1; }
mkdir "$stage/forge" "$stage/platform-git"
git -C "$root" archive HEAD | tar -xf - -C "$stage/forge"
git -C "$stage/platform-git" init --quiet
GIT_TERMINAL_PROMPT=0 git -C "$stage/platform-git" -c credential.helper= fetch --quiet --depth=1 --no-tags \
    https://github.com/soulsteads/soulsteads-platform.git "$pin"
[[ $(git -C "$stage/platform-git" rev-parse FETCH_HEAD) == "$pin" ]]
git -C "$stage/platform-git" -c tar.umask=0002 archive --format=tar "$pin" > "$stage/platform-source.tar"
printf '%s  %s\n' "$digest" "$stage/platform-source.tar" | sha256sum -c -
git -C "$stage/platform-git" show "$pin:desktop/stage_source.py" > "$stage/stage_source.py"
python3 -B "$stage/stage_source.py" "$stage/platform-source.tar" "$pin" "$digest" "$stage/platform"
python3 -B "$stage/platform/desktop/stage_assets.py"
python3 -B "$stage/platform/desktop/stage_assets.py" --check
python3 -B "$stage/forge/gui/overlay.py" "$stage/forge"
