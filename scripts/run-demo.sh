#!/usr/bin/env bash
main() {
# Start a standalone loopback Forge demo against your own empty PostgreSQL database.
set +x
set -euo pipefail
umask 077
usage() {
  cat <<'EOF'
Usage: bash scripts/run-demo.sh --empty-database [--port PORT] [--smoke]
Set FORGE_DATABASE_URL privately to a dedicated empty PostgreSQL database first.
A PostgreSQL client (psql) verifies it before Forge starts.
This starts Forge on 127.0.0.1 and runs a no-model workflow. --smoke stops Forge
after verification. A fresh private directory is kept for the log and state.
If FORGE_BINARY is unset, downloads and verifies Forge v0.3.0 for Linux x86_64.
EOF
}
die() { printf 'Forge quickstart: %s\n' "$*" >&2; exit 1; }
decode_component() {
  local rest=$1 decoded='' hex byte
  while [[ $rest == *%* ]]; do
    decoded+=${rest%%\%*}
    rest=${rest#*%}
    hex=${rest:0:2}
    [[ $hex =~ ^[0-9A-Fa-f]{2}$ && $hex != 00 ]] || return 1
    printf -v byte '%b' "\x$hex"
    decoded+=$byte
    rest=${rest:2}
  done
  decoded+=$rest
  [[ $decoded != *[[:cntrl:]]* ]] || return 1
  printf '%s' "$decoded"
}

pgpass_field() {
  local value=${1//\\/\\\\}
  printf '%s' "${value//:/\\:}"
}

check_empty_database() {
  local uri='^(postgres|postgresql)://([^:@/?#]+):([^@/?#]+)@([0-9.]+):([0-9]{1,5})/([^/?#]+)(\?([^#]+))?$'
  local host db_port db_user db_name db_password raw_query option sslmode='' sslroot='' output
  local part
  local -a octets options

  [[ $FORGE_DATABASE_URL =~ $uri ]] ||
    die 'use a PostgreSQL URL with one numeric IPv4 address and explicit port, database, user and password'
  host=${BASH_REMATCH[4]}
  db_port=${BASH_REMATCH[5]}
  raw_query=${BASH_REMATCH[8]}
  local raw_user=${BASH_REMATCH[2]} raw_password=${BASH_REMATCH[3]} raw_database=${BASH_REMATCH[6]}
  unset BASH_REMATCH
  db_user=$(decode_component "$raw_user") && db_password=$(decode_component "$raw_password") &&
    db_name=$(decode_component "$raw_database") || die 'invalid PostgreSQL URL encoding'
  [[ -n $db_password && $db_user =~ ^[A-Za-z0-9_.+%-]+$ && $db_name =~ ^[A-Za-z0-9_.+%-]+$ ]] ||
    die 'use explicit PostgreSQL database and user names and a nonempty password'
  ((10#$db_port >= 1 && 10#$db_port <= 65535)) && [[ $db_port == "$((10#$db_port))" ]] ||
    die 'invalid or ambiguous PostgreSQL port'

  IFS=. read -r -a octets <<<"$host"
  ((${#octets[@]} == 4)) && [[ $host != *. ]] || die 'invalid IPv4 address'
  for part in "${octets[@]}"; do
    [[ $part =~ ^[0-9]{1,3}$ ]] && ((10#$part <= 255)) &&
      [[ $part == "$((10#$part))" ]] || die 'invalid or ambiguous IPv4 address'
  done

  if [[ -n $raw_query ]]; then
    [[ $raw_query != \&* && $raw_query != *\& && $raw_query != *\&\&* ]] ||
      die 'invalid PostgreSQL URL options'
    IFS='&' read -r -a options <<<"$raw_query"
    for option in "${options[@]}"; do
      case $option in
        sslmode=disable|sslmode=verify-full)
          [[ -z $sslmode ]] || die 'duplicate PostgreSQL TLS option'
          sslmode=${option#*=}
          ;;
        sslrootcert=*)
          [[ -z $sslroot ]] || die 'duplicate PostgreSQL CA certificate option'
          part=${option#*=}
          sslroot=$(decode_component "${part//+/ }") || die 'invalid PostgreSQL CA certificate encoding'
          [[ $sslroot == /* && -f $sslroot && -r $sslroot ]] ||
            die 'sslrootcert must be a readable absolute certificate file'
          ;;
        *) die 'unsupported or ambiguous PostgreSQL URL option';;
      esac
    done
  fi
  if [[ $sslmode == verify-full ]]; then
    [[ -n $sslroot ]] || die 'sslmode=verify-full requires an explicit sslrootcert'
  elif [[ $host == 127.* && -z $sslroot ]]; then
    sslmode=${sslmode:-prefer}
  else
    die 'non-loopback PostgreSQL requires sslmode=verify-full and a certificate valid for its address'
  fi

  pgpass=$root/preflight.pgpass
  printf '%s:%s:%s:%s:%s\n' "$(pgpass_field "$host")" "$db_port" \
    "$(pgpass_field "$db_name")" "$(pgpass_field "$db_user")" "$(pgpass_field "$db_password")" >"$pgpass"
  unset db_password raw_password
  output=$(
    for part in "${!PG@}"; do unset "$part"; done
    unset FORGE_DATABASE_URL
    export PGHOST="$host" PGPORT="$db_port" PGDATABASE="$db_name" PGUSER="$db_user"
    export PGSSLMODE="$sslmode" PGPASSFILE="$pgpass" PGSERVICEFILE=/dev/null PGCONNECT_TIMEOUT=5
    export PGSSLCERT="$root/no-client-cert.pem" PGSSLKEY="$root/no-client-key.pem"
    if [[ -n $sslroot ]]; then export PGSSLROOTCERT="$sslroot"; fi
    timeout 10 psql -X -w -qAt -v ON_ERROR_STOP=1 2>/dev/null <<'SQL'
BEGIN READ ONLY;
SET LOCAL statement_timeout = '5s';
SELECT CASE WHEN
  NOT EXISTS (
    SELECT FROM pg_catalog.pg_namespace WHERE nspname NOT IN ('public', 'information_schema') AND nspname !~ '^pg_'
  ) AND NOT EXISTS (
    SELECT FROM pg_catalog.pg_depend d
    JOIN pg_catalog.pg_namespace n ON n.oid = d.refobjid
    WHERE d.refclassid = 'pg_catalog.pg_namespace'::pg_catalog.regclass AND n.nspname = 'public'
  ) AND NOT EXISTS (
    -- Built-in objects occupy PostgreSQL's reserved OID range. This
    -- catches user-created dependencies even in a built-in schema.
    SELECT FROM pg_catalog.pg_depend WHERE objid >= 16384
  ) AND NOT EXISTS (
    SELECT FROM pg_catalog.pg_extension WHERE extname <> 'plpgsql'
    UNION ALL SELECT FROM pg_catalog.pg_largeobject_metadata
    UNION ALL SELECT FROM pg_catalog.pg_publication
    UNION ALL SELECT FROM pg_catalog.pg_foreign_data_wrapper
    UNION ALL SELECT FROM pg_catalog.pg_foreign_server
    UNION ALL SELECT FROM pg_catalog.pg_event_trigger
    UNION ALL SELECT FROM pg_catalog.pg_subscription s
       JOIN pg_catalog.pg_database d ON d.oid = s.subdbid
       WHERE d.datname = pg_catalog.current_database()
    UNION ALL SELECT FROM pg_catalog.pg_replication_slots
       WHERE database = pg_catalog.current_database()
    UNION ALL SELECT FROM pg_catalog.pg_class WHERE oid >= 16384
    UNION ALL SELECT FROM pg_catalog.pg_cast WHERE oid >= 16384
    UNION ALL SELECT FROM pg_catalog.pg_language WHERE oid >= 16384
    UNION ALL SELECT FROM pg_catalog.pg_am WHERE oid >= 16384
  )
  THEN 'empty' ELSE 'occupied'
END;
COMMIT;
SQL
  ) || die 'could not verify the configured PostgreSQL target; check access and TLS'
  rm -f -- "$pgpass"
  pgpass=''
  case $output in
    empty) ;;
    occupied) die 'target PostgreSQL database is not empty; use a fresh dedicated database';;
    *) die 'could not verify the configured PostgreSQL target';;
  esac
}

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
for cmd in curl jq timeout mktemp psql; do command -v "$cmd" >/dev/null || die "missing $cmd"; done
root=$(mktemp -d "${TMPDIR:-/tmp}/forge-quickstart.XXXXXXXX")
printf 'Private Forge state and logs: %s\n' "$root"
cleanup() {
  if [[ -n ${pgpass:-} ]]; then rm -f -- "$pgpass"; fi
  if [[ -n ${pid:-} ]]; then
    kill "$pid" 2>/dev/null || :
    wait "$pid" 2>/dev/null || :
  fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
check_empty_database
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
