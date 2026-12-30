#!/bin/sh
# Disposable native-Linux host-network smoke with an in-memory PostgreSQL fixture.
set -eu
engine=${1:-docker}
image=${2:-localhost/soulsteads-agent-forge:smoke}
postgres_image=${POSTGRES_IMAGE:-docker.io/library/postgres:16-alpine}
"$engine" image inspect "$postgres_image" >/dev/null
suffix=$(od -An -N 8 -tx1 /dev/urandom | tr -d ' \n')
forge="soulsteads-forge-smoke-$suffix"
postgres="soulsteads-forge-db-$suffix"
forge_volume=$("$engine" volume create "soulsteads-forge-home-$suffix")
cleanup() {
  "$engine" rm -f "$forge" "$postgres" >/dev/null 2>&1 || :
  "$engine" volume rm "$forge_volume" >/dev/null
}
trap cleanup EXIT
run() {
  "$engine" run --rm --network none --mount "type=volume,source=$forge_volume,target=/data" "$@"
}
run "$image" init >/dev/null
# The private fixture may run on a busy CI host; permit a bounded database startup.
run --entrypoint cat "$image" /data/forge/config.json |
  python3 -c 'import json,sys; x=json.load(sys.stdin); x["database"]={"connect_timeout_seconds":60}; x["server"]={"mcp_http":True}; json.dump(x,sys.stdout)' |
  run -i --entrypoint sh "$image" -ec 'umask 077; cat > /data/forge/config.new; mv /data/forge/config.new /data/forge/config.json'
SMOKE_FORGE_TOKEN=$(run --entrypoint cat "$image" /data/forge/config.json | python3 -c 'import json,sys; print(json.load(sys.stdin)["actors"]["operator"]["token"])')
export SMOKE_FORGE_TOKEN
POSTGRES_PASSWORD=$(od -An -N 24 -tx1 /dev/urandom | tr -d ' \n')
export POSTGRES_PASSWORD
"$engine" run -d --name "$postgres" --tmpfs /var/lib/postgresql/data:rw,size=256m \
  -p 127.0.0.1::5432 -e POSTGRES_USER=forge -e POSTGRES_DB=forge -e POSTGRES_PASSWORD \
  "$postgres_image" >/dev/null
pg_port=$("$engine" port "$postgres" 5432/tcp | head -n 1 | awk -F: '{print $NF}')
ready=0
for attempt in $(seq 1 120); do
  # The initdb server accepts Unix sockets before the final TCP listener starts.
  if "$engine" exec "$postgres" pg_isready -h 127.0.0.1 -U forge -d forge >/dev/null 2>&1; then ready=1; break; fi
  sleep .5
done
[ "$ready" = 1 ] || { echo 'PostgreSQL fixture did not become ready' >&2; exit 1; }
SMOKE_PORT=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')
FORGE_DATABASE_URL="postgresql://forge:$POSTGRES_PASSWORD@127.0.0.1:$pg_port/forge"
export FORGE_DATABASE_URL SMOKE_PORT
start_forge() {
  ui_env=$1
  shift
  set -- "$image" serve --host 127.0.0.1 --port "$SMOKE_PORT" "$@"
  if [ "$ui_env" != unset ]; then
    set -- -e "SOULSTEADS_WEB_UI=$ui_env" "$@"
  fi
  "$engine" run -d --name "$forge" --network host --mount "type=volume,source=$forge_volume,target=/data" \
    -e FORGE_DATABASE_URL "$@" >/dev/null
}
stop_forge() {
  "$engine" stop -t 30 "$forge" >/dev/null
  "$engine" rm "$forge" >/dev/null
}
check_forge() {
  SMOKE_UI="$1" python3 - <<'PY'
import json, os, time, urllib.error, urllib.request
base = 'http://127.0.0.1:' + os.environ['SMOKE_PORT']
client = urllib.request.build_opener(urllib.request.ProxyHandler({}))
def request(path, token=None, data=None, method=None, extra_headers=None):
    headers = {'Authorization': 'Bearer ' + token} if token else {}
    if data is not None: headers['Content-Type'] = 'application/json'
    headers.update(extra_headers or {})
    try:
        with client.open(urllib.request.Request(base + path, headers=headers, data=data, method=method), timeout=2) as response:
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
assert request('/api/browser/account') == (200 if ui else 404)
assert request('/api/browser/session', data=b'{}') == (401 if ui else 404)
assert request('/api/settings/storage') == (401 if ui else 404)
# Wrong method checks the hook is registered without submitting an event.
assert request('/hooks/github') == 405
rpc = json.dumps({'method': 'snapshot'}).encode()
assert request('/api', data=rpc) == 403
assert request('/api', token=os.environ['SMOKE_FORGE_TOKEN'], data=rpc) == 200
initialize = json.dumps({'jsonrpc':'2.0','id':1,'method':'initialize','params':{'protocolVersion':'2025-06-18','capabilities':{},'clientInfo':{'name':'forge-smoke','version':'1'}}}).encode()
mcp_headers = {'Accept':'application/json, text/event-stream','MCP-Protocol-Version':'2025-06-18'}
assert request('/mcp', data=initialize, extra_headers=mcp_headers) == 401
assert request('/mcp', token=os.environ['SMOKE_FORGE_TOKEN'], data=initialize, extra_headers=mcp_headers) == 200
PY
}
start_forge false
check_forge false
[ "$("$engine" exec "$forge" id -u)" = 10001 ]
stop_forge
start_forge true --no-web-ui
check_forge false
stop_forge
start_forge unset
check_forge true
printf '%s\n' 'Verified Forge dashboard opt-out, API/MCP authentication, and restart.'
