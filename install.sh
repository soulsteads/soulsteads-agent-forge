#!/usr/bin/env bash
main() {
# Start a standalone loopback Forge demo against your own empty PostgreSQL database.
set +x
set -euo pipefail
umask 077
usage() {
  cat <<'EOF'
Usage: bash install.sh --empty-database [--port PORT] [--smoke]
Set FORGE_DATABASE_URL privately to a dedicated empty PostgreSQL database first.
This starts Forge on 127.0.0.1 and runs a no-model workflow. --smoke stops Forge
after verification. A fresh private directory is kept for the log and state.
If FORGE_BINARY is unset, downloads and verifies Forge v0.3.0 for Linux x86_64.
EOF
}
die() { printf 'Forge quickstart: %s\n' "$*" >&2; exit 1; }
port=8110
smoke=0
confirmed=0
while (($#)); do
  case $1 in
    --help|-h) usage; exit 0;;
    --empty-database) confirmed=1; shift;;
    --port) (($# >= 2)) || die 'supply a port'; port=$2; shift 2;;
    --smoke) smoke=1; shift;;
    *) usage >&2; die 'unknown option';;
  esac
done
((confirmed)) || { usage >&2; die 'confirm a dedicated empty database'; }
[[ -n ${FORGE_DATABASE_URL:-} ]] || die 'set FORGE_DATABASE_URL privately first'
[[ $port =~ ^[0-9]{1,5}$ ]] && ((10#$port >= 1024 && 10#$port <= 65535)) ||
  die 'port must be 1024 through 65535'
port=$((10#$port))
for cmd in curl jq timeout mktemp; do command -v "$cmd" >/dev/null || die "missing $cmd"; done
root=$(mktemp -d "${TMPDIR:-/tmp}/forge-quickstart.XXXXXXXX")
printf 'Private Forge state and logs: %s\n' "$root"
home=$root/home
binary=${FORGE_BINARY:-}
if [[ -z $binary ]]; then
  [[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || die 'set FORGE_BINARY to an installed Forge executable for this platform'
  command -v sha256sum >/dev/null && command -v tar >/dev/null || die 'need sha256sum and tar'
  asset=soulsteads-agent-forge-linux-x86_64
  curl -fsSL --proto '=https' --max-time 90 "https://github.com/soulsteads/soulsteads-agent-forge/releases/download/v0.3.0/$asset.tar.gz" -o "$root/forge.tar.gz"
  printf '%s  %s\n' 3670f3f203f9f269f19b26af14a4e0b755b04988878bb3fecc2df2c38530e42f "$root/forge.tar.gz" | sha256sum -c --status || die 'release checksum mismatch'
  tar -xzf "$root/forge.tar.gz" -C "$root" "$asset/soulsteads-forge"
  binary=$root/$asset/soulsteads-forge
fi
[[ -x $binary ]] || die 'FORGE_BINARY must point to an executable'
url=http://127.0.0.1:$port
export FORGE_DATABASE_URL
cleanup() {
  if [[ -n ${pid:-} ]]; then
    kill "$pid" 2>/dev/null || :
    wait "$pid" 2>/dev/null || :
  fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
timeout 10 "$binary" --home "$home" init >"$root/init.log" 2>&1 || die 'initialization failed; inspect private init.log'
FORGE_TOKEN=$(jq -er '.actors.operator.token | strings | select(length > 0)' "$home/config.json") || die 'operator token missing'
"$binary" --home "$home" serve --host 127.0.0.1 --port "$port" >"$root/server.log" 2>&1 &
pid=$!
ready=0
for ((i=0; i<45; i++)); do
  kill -0 "$pid" 2>/dev/null || die 'Forge exited; check the dedicated database and private server.log'
  if FORGE_TOKEN="$FORGE_TOKEN" timeout 1 "$binary" --home "$home" --url "$url" snapshot >/dev/null 2>&1; then
    ready=1; break
  fi
  sleep .25
done
((ready)) || die 'Forge did not become ready; inspect private server.log'
FORGE_TOKEN="$FORGE_TOKEN" timeout 15 "$binary" --home "$home" --url "$url" definitions import - >"$root/import.log" 2>&1 <<'JSON' || die 'could not import sample; inspect private import.log'
{"format":"forge-definitions/v1","work":[{"id":"release-readiness","enabled":true,"definition":{"type":"workflow","input":{"params":{"task":"example checklist ready"},"steps":[{"id":"produce","action":{"type":"echo","input":{"text":{"$ref":"/params/task"}}}},{"id":"consume","needs":["produce"],"action":{"type":"echo","input":{"text":"Observed: ${/steps/produce/output/text}"}}}],"output":{"report":{"$ref":"/steps/consume/output/text"}}}}}]}
JSON
FORGE_TOKEN="$FORGE_TOKEN" timeout 45 "$binary" --home "$home" --url "$url" workflows run release-readiness --key quickstart-echo-v1 --wait --timeout 35 --json >"$root/run.json" 2>"$root/run.log" || die 'sample did not finish; inspect private run.json and run.log'
jq -e 'any(.. | strings; . == "Observed: example checklist ready")' "$root/run.json" >/dev/null || die 'sample reply was not found; inspect private run.json'
unset FORGE_TOKEN
printf 'No-model workflow passed. Open %s and privately read actors.operator.token from %s/config.json.\n' "$url" "$home"
if ((smoke)); then exit 0; fi
printf 'Press Ctrl-C to stop Forge.\n'
wait "$pid"
}

main "$@"
