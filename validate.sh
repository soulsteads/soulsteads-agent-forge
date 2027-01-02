#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

git diff --check
git diff --cached --check
bash -n validate.sh
bash -n build.sh
bash -n install.sh
(cd vendor && shasum -a 256 -c managed-sign-in.sha256)
(cd vendor && shasum -a 256 -c soulsteads-build.sha256 soulsteads-platform.sha256)
cargo metadata --locked --no-deps --format-version 1 >/dev/null

if [[ $# == 1 && $1 == --quick ]]; then exit 0; fi
if [[ $# != 0 ]]; then echo "Usage: $0 [--quick]" >&2; exit 2; fi

python3 -B -m unittest discover -s tests
node --test tests/dashboard-*.test.cjs examples/manager-qa/qa.test.cjs examples/live-qa/plugin.test.cjs
cargo test --locked
