#!/bin/sh
# Disposable native-Linux host-network smoke with an isolated PostgreSQL volume.
set -eu
engine=${1:-docker}
image=${2:-localhost/soulsteads-agent-forge:smoke}
postgres_image=${POSTGRES_IMAGE:-docker.io/library/postgres:16-alpine}
"$engine" image inspect "$postgres_image" >/dev/null
suffix=$(od -An -N 8 -tx1 /dev/urandom | tr -d ' \n')
forge="soulsteads-forge-smoke-$suffix"
postgres="soulsteads-forge-db-$suffix"
forge_volume=$("$engine" volume create "soulsteads-forge-home-$suffix")
postgres_volume=''
cleanup() {
  "$engine" rm -f "$forge" "$postgres" >/dev/null 2>&1 || :
  "$engine" volume rm "$forge_volume" >/dev/null
  if [ -n "$postgres_volume" ]; then "$engine" volume rm "$postgres_volume" >/dev/null; fi
}
trap cleanup EXIT
postgres_volume=$("$engine" volume create "soulsteads-forge-db-$suffix")
run() {
  "$engine" run --rm --network none --mount "type=volume,source=$forge_volume,target=/data" "$@"
}
run "$image" init >/dev/null
# The private fixture may run on a busy CI host; permit a bounded database startup.
run --entrypoint cat "$image" /data/forge/config.json |
  python3 -c 'import json,sys; x=json.load(sys.stdin); x["database"]={"connect_timeout_seconds":60}; json.dump(x,sys.stdout)' |
  run -i --entrypoint sh "$image" -ec 'umask 077; cat > /data/forge/config.new; mv /data/forge/config.new /data/forge/config.json'
SMOKE_FORGE_TOKEN=$(run --entrypoint cat "$image" /data/forge/config.json | python3 -c 'import json,sys; print(json.load(sys.stdin)["actors"]["operator"]["token"])')
export SMOKE_FORGE_TOKEN
POSTGRES_PASSWORD=$(od -An -N 24 -tx1 /dev/urandom | tr -d ' \n')
export POSTGRES_PASSWORD
"$engine" run -d --name "$postgres" --mount "type=volume,source=$postgres_volume,target=/var/lib/postgresql/data" \
  -p 127.0.0.1::5432 -e POSTGRES_USER=forge -e POSTGRES_DB=forge -e POSTGRES_PASSWORD \
  "$postgres_image" >/dev/null
pg_port=$("$engine" port "$postgres" 5432/tcp | head -n 1 | awk -F: '{print $NF}')
ready=0
for attempt in $(seq 1 120); do
  if "$engine" exec "$postgres" pg_isready -U forge -d forge >/dev/null 2>&1; then ready=1; break; fi
  sleep .5
done
[ "$ready" = 1 ] || { echo 'PostgreSQL fixture did not become ready' >&2; exit 1; }
SMOKE_PORT=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')
FORGE_DATABASE_URL="postgresql://forge:$POSTGRES_PASSWORD@127.0.0.1:$pg_port/forge"
export FORGE_DATABASE_URL SMOKE_PORT
start_forge() {
  "$engine" run -d --name "$forge" --network host --mount "type=volume,source=$forge_volume,target=/data" \
    -e FORGE_DATABASE_URL "$@" "$image" serve --host 127.0.0.1 --port "$SMOKE_PORT" >/dev/null
}
check_forge() {
  SMOKE_UI="$1" python3 - <<'PY'
import json, os, time, urllib.error, urllib.request
base = 'http://127.0.0.1:' + os.environ['SMOKE_PORT']
client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
def request(path, token=None, data=None):
    headers = {'Authorization': 'Bearer ' + token} if token else {}
    if data is not None: headers['Content-Type'] = 'application/json'
    try:
        with client.open(urllib.request.Request(base + path, headers=headers, data=data), timeout=2) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code
for attempt in range(180):
    try:
        status = request('/')
        break
    except (OSError, urllib.error.URLError, TimeoutError):
        time.sleep(.5)
else:
    raise SystemExit('Forge listener did not become ready')
ui = os.environ['SMOKE_UI'] == 'true'
assert status == (200 if ui else 404), ('index', status)
assert request('/assets/forge-ui.js') == (200 if ui else 404)
rpc = json.dumps({'method': 'snapshot'}).encode()
assert request('/api', data=rpc) == 403
assert request('/api', token=os.environ['SMOKE_FORGE_TOKEN'], data=rpc) == 200
PY
}
start_forge -e SOULSTEADS_WEB_UI=false
check_forge false
[ "$("$engine" exec "$forge" id -u)" = 10001 ]
"$engine" stop -t 30 "$forge" >/dev/null
"$engine" rm "$forge" >/dev/null
start_forge
check_forge true
