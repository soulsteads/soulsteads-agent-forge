#!/usr/bin/env bash
# Fresh trusted checkout only; review the Platform revision and manifest pin together.
set -euo pipefail
PLATFORM_COMMIT=8a04f3085ed33b589180eb2d1be0e52c64a152fe
PLATFORM_MANIFEST_SHA=169e89624a5c28aa352b4d21c9d88bf712baeb5c3f29571f1b06ab71ba182229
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
  --component rust-desktop-session \
  --component rust-product-app \
  --component rust-user-layout \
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

# Independently reviewed source-only developer build helper (not the runtime gitlink).
# Platform cc6410ff3541553e01b439a13b464e6fe24d865a; manifest SHA-256:
# 3acb9dde07738eebe58d3f11fbcb55e620de1c2619c4439c6dd1fc27977f0f2e
printf '%s  %s\n' '63f909549c59d375affb37ab40a3cf3dc72198af565256afda91589af4079866' 'vendor/soulsteads-build.sha256' | shasum -a 256 -c -
(cd vendor && shasum -a 256 -c soulsteads-build.sha256)

# Self-contained root installer generated from separately reviewed Platform
# 147755eab640fb8271acab05cb8f6dd97f81062c (not the runtime gitlink).
[[ -f install.sh && ! -L install.sh && -x install.sh ]]
# Verify the product-owned wrapper and the unchanged canonical generated fragment.
printf '%s  %s\n' '24aedf03ea19d3b45f85070bcbddb1b69c148711ab2d57ff835143d4e4b442bf' 'install.sh' | shasum -a 256 -c -
generated_installer_sha=$(awk '$0 == "# BEGIN PLATFORM GENERATED RELEASE INSTALLER" { inside=1; next } $0 == "# END PLATFORM GENERATED RELEASE INSTALLER" { inside=0; next } inside { print }' install.sh | shasum -a 256)
[[ ${generated_installer_sha%% *} == '554207ca019e1aab2561a90527ca2e8cc06ce641882985a9514e36fcf735c95d' ]]
