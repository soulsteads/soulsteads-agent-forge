#!/usr/bin/env bash
# Fresh trusted checkout only; review the Platform revision and manifest pin together.
set -euo pipefail
PLATFORM_COMMIT=d45f494e2de6eb812d187f6564effc0ad38fd187
PLATFORM_MANIFEST_SHA=14682a69fd956bc49b5d481a7b33f5b3caf5d37da2ba84f4644d2c4354c765fd
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
export GIT_TERMINAL_PROMPT=0 GIT_ALLOW_PROTOCOL=https
[[ "$PLATFORM_COMMIT" =~ ^[0-9a-f]{40}$ ]]
[[ -f .gitmodules && ! -L .gitmodules ]]
modules=$(git rev-parse HEAD:.gitmodules)
[[ "$(git ls-tree HEAD -- .gitmodules)" == "100644 blob $modules"$'\t.gitmodules' ]]
[[ "$(git ls-files --stage -- .gitmodules)" == "100644 $modules 0"$'\t.gitmodules' ]]
[[ "$(git hash-object --no-filters .gitmodules)" == "$modules" ]]
git config --no-includes --blob HEAD:.gitmodules -z --list |
  cmp -s - <(printf '%s\0' $'submodule.platform.path\nplatform' \
    $'submodule.platform.url\nhttps://github.com/soulsteads/soulsteads-platform')
[[ "$(git ls-tree HEAD -- platform)" == "160000 commit $PLATFORM_COMMIT"$'\tplatform' ]]
[[ "$(git ls-files --stage -- platform)" == "160000 $PLATFORM_COMMIT 0"$'\tplatform' ]]
# Fresh checkout: no pre-existing local submodule URL override.
if git config --local --get-all submodule.platform.url >/dev/null; then
  exit 1
fi
git -c submodule.recurse=false -c credential.helper= submodule update --init --checkout -- platform
python3 -B platform/tooling/component_bundle.py verify-consumer \
  --consumer . \
  --bundle vendor/soulsteads-platform \
  --commit "$PLATFORM_COMMIT" \
  --component python-release \
  --component python-json-pairs \
  --component rust-owner-input \
  --component rust-strict-json \
  --component rust-local-decision \
  --component rust-database \
  --component rust-config-store \
  --component rust-config-sqlite \
  --component rust-config-postgres \
  --component rust-config-cli \
  --component rust-config-reviews \
  --component rust-product-settings \
  --component rust-product-json-fields \
  --component ui-config-storage \
  --component ui-config-storage-css \
  --component rust-local-registration \
  --component s \
  --component t \
  --component - \
  --component o \
  --component d \
  --component c \
  --component a \
  --component rust-user-service \
  --component rust-service-control \
  --component rust-systemd-literal \
  --component rust-service-systemd \
  --component rust-service-launchd \
  --manifest-sha256 "$PLATFORM_MANIFEST_SHA"
# Exact shared Apache terms; preserve the upstream attribution in the root NOTICE.
python3 -B - <<'PYLEGAL'
from pathlib import Path
def terms(path):
    raw, marker, _ = Path(path).read_bytes().partition(b'END OF TERMS AND CONDITIONS')
    if not marker:
        raise SystemExit(f"missing Apache terms in {path}")
    return raw.strip()
if terms("LICENSE") != terms("platform/LICENSE"):
    raise SystemExit("root Apache terms differ from Platform")
if Path("NOTICE").read_bytes().count(Path("platform/NOTICE").read_bytes()) != 1:
    raise SystemExit("root NOTICE must retain the Platform attribution exactly once")
PYLEGAL
(cd vendor && shasum -a 256 -c soulsteads-platform.sha256)
