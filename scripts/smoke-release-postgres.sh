#!/usr/bin/env bash
# Exercise the installed CLI with completely disposable PostgreSQL and Forge homes.
set -euo pipefail
umask 077

binary=${1:?absolute path to the installed Forge CLI}
pg_bin=${2:?absolute path to PostgreSQL binaries}
fixture=$(mktemp -d "${RUNNER_TEMP:-/tmp}/forge-release-pg.XXXXXXXX")
cleanup() {
  if [[ -f "$fixture/db/postmaster.pid" ]]; then
    "$pg_bin/pg_ctl" -D "$fixture/db" -m fast -w stop
  fi
  find "$fixture" -xdev -depth -delete
}
trap cleanup EXIT
repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
password=$(python3 -c 'import secrets; print(secrets.token_hex(18))')
printf '%s\n' "$password" > "$fixture/password"
"$pg_bin/initdb" -D "$fixture/db" -U fixture --pwfile="$fixture/password" \
  -A scram-sha-256 --encoding=UTF8 --no-locale > "$fixture/initdb.log"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
forge_port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
"$pg_bin/pg_ctl" -D "$fixture/db" -l "$fixture/postgres.log" \
  -o "-h 127.0.0.1 -p $port -c unix_socket_directories='' -c max_connections=24" -w start
export FORGE_BINARY="$binary" FORGE_TEST_STATE="$fixture/forge" FORGE_TEST_PORT="$forge_port"
export FORGE_DATABASE_URL="postgresql://fixture:$password@127.0.0.1:$port/postgres"
python3 -IB "$repo/scripts/smoke_installed.py"
home="$FORGE_TEST_STATE/home"
backup="$fixture/backup"
PATH="$pg_bin:$PATH" "$binary" --home "$home" backup "$backup"
test -s "$backup/manifest.json"
test ! -e "$backup/INCOMPLETE"
cmp "$home/config.json" "$backup/home/config.json"
"$pg_bin/pg_restore" --list "$backup/database.dump" > "$fixture/dump.list"
test -s "$fixture/dump.list"
