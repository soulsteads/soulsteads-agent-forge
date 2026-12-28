# Operating Forge

**[Agent Forge](../README.md)**  /  [All guides](guide.md)

Use Forge day to day after creating the private home and dedicated PostgreSQL database. Configure actor access, submit work, inspect results and resolve uncertain outcomes rather than resending requests.

**On this page:** [Install and run](#install-and-run) · [Configuration](#configuration) · [Harness-backed agent workloads](#harness-backed-agent-workloads) · [Operational CLI](#operational-cli) · [MCP and operating skill](#mcp-and-operating-skill) · [Work, schedules, and effects](#work-schedules-and-effects) · [Web dashboard](#web-dashboard) · [Approvals and work-queue slots](#approvals-and-work-queue-slots) · [Doctor](#doctor) · [Runner probes, definitions transfer and the service unit](#runner-probes-definitions-transfer-and-the-service-unit) · [Authority errors and `soulsteads-forge doctor`](#authority-errors-and-soulsteads-forge-doctor)

Use this guide to configure the service and operate it from the dashboard, CLI, HTTP API, or MCP. For a complete first run with no optional integrations, follow the [quick start](../README.md#quick-start).

## Install and run

Use Linux, Rust 1.97 or later (via rustup), a C compiler (`cc`, needed to build the bundled SQLite and TLS crypto), and a dedicated, empty PostgreSQL database. Backup and restore also require `psql`, `pg_dump`, and `pg_restore` matching the database server's major version on `PATH`. The optional token snippet in [Operational CLI](#operational-cli) uses `jq`; any other private way to set `FORGE_TOKEN` works without it. See [tested preview path](support.md#tested-preview-path) for the exact versions exercised.

From the root of a source checkout or extracted source archive:

```sh
cargo install --locked --path .   # installs soulsteads-forge into ~/.cargo/bin (add it to PATH)
export FORGE_HOME=./forge-home     # or pass --home; see Configuration below for the default
soulsteads-forge init
export FORGE_DATABASE_URL='postgresql://user@127.0.0.1:5432/forge'
soulsteads-forge serve --port 8110
```

In source builds with the new layout, the home defaults to `~/.soulsteads/forge`; use an explicit `FORGE_HOME` for the published v0.4.0 CLI. No existing home is searched or moved; there is no default database, and `serve`, `backup` and `restore` refuse to start without one. Set database credentials privately when required (for example in `~/.pgpass` or a private environment). The connection must specify its host, port, user, and database. Do not put credentials in a committed configuration or command history. `serve` runs in the foreground; stop it with Ctrl-C or SIGTERM. Restarting it with the same home and database resumes the same work, runs and schedules.

Open <http://127.0.0.1:8110> and enter the scoped token from the Forge home's private `config.json` (`actors.operator.token` in a new home). The listener accepts numeric loopback addresses only. Every API operation, including reads, requires authentication. Work definitions and run history belong to the actor that owns them.

`config.json` contains the stable `home_id`, `actors`, `models`, `plugins` and harness `runners`. Each actor has a private `token`, `capabilities` and allowed work `types`.

| Capability | What it allows |
| --- | --- |
| `read`, `register`, `execute`, `schedule` | Inspect work, register definitions, dispatch runs and schedule work respectively. |
| `reconcile` | Settle work or effects with the required evidence. |
| `plugins` | Install, enable, disable and uninstall [installed plugins](plugins.md). |
| `approve` | Decide approval steps. |
| `configure` | Edit settings, manage settings storage, and edit model aliases and runner profiles. |
| `transfer` | Start online backups. |

New homes grant all of these, plus the `approval` work type, to `operator`; existing homes add them while the service is stopped. Configure them while stopped and restart to apply changes. Keep the home and files private to the operating user.

A model alias maps to an explicit OpenAI-compatible endpoint:

```json
{"base_url":"http://127.0.0.1:8000/v1","model":"your-model","key_env":null}
```

Set `key_env` to the name of a private environment variable when authentication is required. Authenticated remote endpoints require HTTPS. No provider, model endpoint, or cloud fallback is selected implicitly. Model requests have bounded time and response size; qualify each backend you configure.

## Configuration

For settings that support multiple sources, precedence is **command-line flag → environment variable → `config.json` → default**. The home is resolved before `config.json` is read.

| Setting | Flag | Environment | `config.json` | Default |
| --- | --- | --- | --- | --- |
| Home | `--home` | `FORGE_HOME` | n/a (it locates the file) | `~/.soulsteads/forge` (new source default) |
| Database URL | `--database-url` | `FORGE_DATABASE_URL` | `database.url`, or `database.url_env` (name of a variable holding the URL) | none: refused with instructions |
| Pool / connect timeout | | | `database.max_connections` (2 to 100), `database.connect_timeout_seconds` (1 to 300) | 8 / 5 |
| Listener | `serve --host`, `serve --port` | `FORGE_HOST`, `FORGE_PORT` | `server.host`, `server.port` | `127.0.0.1`, `8110` (loopback only) |
| Client service URL | `--url` | `FORGE_URL` | `server.url` | `http://<host>:<port>` of the listener settings |
| DBOS identity | | | `dbos.application_prefix`, `dbos.schema_prefix` | `forge`, `forge` (names are `<prefix>-<home_id>` and `<prefix>_<home_id>`) |
| DBOS capacity | | | `dbos.work_concurrency`, `dbos.model_concurrency`, `dbos.server_concurrency` | 2, 2, 1 |
| Harness default `PATH` | | `FORGE_HARNESS_PATH` | `harness.default_path` | `/usr/local/bin:/usr/bin:/bin` |
| cgroup root for containment | | `FORGE_CGROUP_ROOT` | `containment.cgroup_root` | `/sys/fs/cgroup` |

The `harness.default_path` applies only to a runner that neither passes `PATH` through nor sets `env.PATH`. Prefer `database.url_env` so the credential stays out of `config.json`; a literal `database.url` works but makes `config.json` a secret of its own (it already holds actor tokens, so keep it private). Prefer the environment to `--database-url`, because command-line values are visible to other local users. `database.url` and `database.url_env` are mutually exclusive, and error messages name a setting but never print its value.

Use `paths` when you need to place runtime directories on different local storage.

- Relative paths resolve against the home; absolute paths are used as given. `..` is refused.
- `init` creates only the home and `config.json`. It deliberately leaves no `state/owner.lock`.
- `serve` creates runtime directories privately (mode 0700), including missing intermediate levels inside or outside the home. Symbolic links or non-directories anywhere on a configured path are refused, naming the setting.
- The first `serve` records the state location in `.state-location`. A later change to `paths.state` / `FORGE_STATE_DIR` on that home is refused with recorded/configured locations because admission and DBOS identity live there. Move the directory yourself, then replace the marker.

| `paths` key | Environment | Default |
| --- | --- | --- |
| `state` | `FORGE_STATE_DIR` | `<home>/state` |
| `outputs` | `FORGE_OUTPUTS_DIR` | `<state>/outputs` |
| `effect_locks` | `FORGE_EFFECT_LOCKS_DIR` | `<state>/effect-locks` |
| `harness` | `FORGE_HARNESS_DIR` | `<state>/harness` |
| `logs` | `FORGE_LOGS_DIR` | `<home>/logs` |
| `plugins` | `FORGE_PLUGINS_DIR` | `<home>/plugins` (installed plugin releases under `releases/`, install staging under `staging/`; archived by backup, so it must lie inside the home) |
| `cache` | `FORGE_CACHE_DIR` | `<home>/cache` (disposable; excluded from backups) |
| `dbos_identity` | | `<state>/dbos-identity.json` |
| `dbos_admission` | | `<state>/dbos-admission.sqlite` |

Dependent defaults follow a relocated `state`. `config.json` itself and the `.restore-incomplete` marker always sit directly in the home. An existing `config.json` without any of these sections loads and behaves as before; the sections are strict, so unknown keys are refused. Example:

```json
{"database":{"url_env":"MY_FORGE_DB","max_connections":6},
 "server":{"port":8201},
 "paths":{"state":"data","logs":"/var/log/forge","cache":"/var/cache/forge"},
 "harness":{"default_path":"/opt/tools/bin:/usr/bin:/bin"}}
```

Behavior changes from earlier previews: the home default is no longer `./forge-home` (pass `--home ./forge-home` or set `FORGE_HOME` to keep it), and `--url` no longer has a built-in default flag value (the same address is used when nothing is configured). Plugins are executed directly from their configured absolute `command` argv; Forge never wraps them in a shell, so a plugin that needs one names it explicitly as `command[0]`.

## Harness-backed agent workloads

A `harness` workload runs an agent in an operator-approved native harness (Codex CLI, Claude Code, OpenCode, Soulsteads) as a durable step: typed inputs in, output validated against a declared schema, results receipted and never re-run on replay. Runners are configured in `config.json` `runners` and selected by name only. See the [harness guide](harness.md) for capabilities and limits; `soulsteads-forge runners list` shows profiles read-only.

## Operational CLI

Supply a scoped bearer token through `FORGE_TOKEN` in the caller's environment. Never put it in command arguments or a prompt. For the operator actor of a new home, one way that keeps the value out of history and output is `export FORGE_TOKEN="$(jq -r .actors.operator.token "$FORGE_HOME/config.json")"`. Global `--url` overrides `FORGE_URL`, which overrides the `server` section of the home's `config.json` (default `http://127.0.0.1:8110`); `--token-env NAME` selects another environment variable. These options work before or after a subcommand. The CLI starts no executor and opens no database; it reads only the `server` section of `config.json` to find the service when neither `--url` nor `FORGE_URL` is set: a running service handles every operation with the same actor policy as the dashboard and MCP.

An agent with shell access can define, execute, inspect, and schedule work:

```sh
soulsteads-forge snapshot
printf '%s\n' '{"type":"echo","input":{"text":"scheduled check"}}' |
  soulsteads-forge work register daily-check --definition -
soulsteads-forge work run daily-check --key first-check
# Use the actual run_id returned above; inspect until terminal and verify output.
soulsteads-forge runs inspect RUN_ID
soulsteads-forge schedules create daily-check --work-id daily-check --cron '0 9 * * *' --tz America/Chicago
# Returns the actor's schedule list; the new entry's canonical schedule_name
# is actor-qualified, for example operator.daily-check.
soulsteads-forge schedules list
# After a due time, read each occurrence's admitted run and output.
soulsteads-forge schedules occurrences CANONICAL_SCHEDULE_NAME
# Pause/delete a test schedule when finished.
soulsteads-forge schedules pause CANONICAL_SCHEDULE_NAME
```

Operators get readable output for multi-step workflows and their runs. These commands print text by default; add `--json` for the canonical API result (stable machine contract):

```sh
soulsteads-forge workflows validate --file report.json       # registration checks, nothing stored
soulsteads-forge workflows create report --file report.json
soulsteads-forge workflows show report
soulsteads-forge workflows run report --param task='new evidence' --wait
soulsteads-forge runs search --work report --status ERROR    # newest first; --before CURSOR pages
soulsteads-forge runs show RUN_ID                            # status, failed step + reason, per-step output, next actions
```

`workflows run` prints the request key it used (generated when `--key` is omitted); reuse it with `--key` after a lost response. With `--wait` it exits nonzero unless the run ends `SUCCESS`. The older `work`, `runs list` and `runs inspect` commands keep printing raw JSON.

Commands that return structured results write JSON to stdout; the human-readable commands above support `--json` for scripts. Errors are sanitized on stderr and return a nonzero exit status. `work list` returns the first 100 scoped work identities; `work show ID` reads the full definition. `runs list` covers the latest 100 scoped runs. Run history and default inspection mark large nested values as summaries. Use an exact effect or step selector to retrieve a complete individual record.

Requests and input files are limited to 1 MiB and responses to 4 MiB. Redirects are refused. JSON files contain one value; `-` reads stdin where supported. A timeout may follow acceptance: inspect state and reuse the same request key instead of submitting a new operation.

| Command | Purpose |
| --- | --- |
| `work list` / `work show ID` | List scoped metadata or read one complete immutable definition |
| `work register ID --definition FILE` | Register an immutable definition (`-` reads stdin) |
| `work enable ID` / `work disable ID` | Control subsequent dispatch |
| `work run ID --key KEY [--params FILE]` | Admit work with an explicit stable request key |
| `runs list` / `runs inspect ID` | Read run summaries, final output and bounded step/effect previews |
| `runs inspect ID --effect-id EFFECT` / `runs inspect ID --step-id NUMBER` | Read one exact effect or native step without duplicated history |
| `runs cancel ID` | Request cooperative cancellation |
| `runs retry ID --key KEY` | Request an explicit linked retry of a definite failure |
| `runs reconcile ID --decision completed --note TEXT --settled --output FILE` | Record settled provider evidence and output |
| `runs reconcile ID --decision not-applied --note TEXT --settled` | Record explicit evidence that no external effect occurred |
| `schedules create NAME --work-id ID --cron EXPR --tz IANA [--params FILE]` | Create an explicitly zoned schedule |
| `schedules create ... [--tag T]...` | Tags (lowercase, at most 16, `letters digits _ . - :`) group schedules; filter with `schedules list --tag T` or `schedules status --tag T` |
| `schedules edit NAME [--cron EXPR] [--tz IANA] [--params FILE \| --clear-params] [--enable \| --disable] [--tag T]... [--clear-tags]` | Edit a schedule **in place** (API/MCP `schedule_update`). The creation checks run again; the previous revision and all occurrence history are kept; DBOS's `update_schedule` changes the native schedule while `last_fired_at` and the per-tick admission key stay, so a tick that already fired never fires again and no tick fires twice. Omitted fields are unchanged; an edit that changes nothing is a no-op. The schedule's work is fixed (a different work needs a new name); plugin-owned schedules are managed by their plugin |
| `schedules list` / `schedules pause NAME` / `schedules resume NAME` / `schedules delete NAME` | Inspect or control the canonical schedule name returned by the service. These print the stable JSON schedule list on stdout (unchanged for scripts) and a one-line confirmation on stderr |
| `schedules occurrences NAME [--limit N]` | Read recent due occurrences (newest first, default 10, max 100) with each admitted run's status and output; readable after pause, delete or restart |
| `schedules status [--json]` | Table of owned schedules: status, cron, zone, last fired tick and next due tick |
| `schedules show NAME [--limit N] [--json]` | One schedule: retained immutable intent, native status (`ACTIVE`, `PAUSED` or `DELETED`), catch-up policy, upcoming ticks, outcome counts, recent occurrences linked to runs, and next actions |
| `schedules history NAME [--limit N] [--json]` | Recent due occurrences as a table: native handoff status versus the admitted run's own outcome (`succeeded`, `failed`, `cancelled`, `running`, `not_admitted`, `handoff_pending`) |
| `schedules run NAME [--json]` | Run a saved schedule once now with its frozen work and params. Each call starts a **new** manual run, with a native trigger ID and no request-key idempotency, and it is never retried automatically. It also works on a paused schedule, which stays paused; cron, params and last-fired tick are unchanged |
| `schedules check --cron EXPR --tz IANA [--count N] [--json]` | Validate timing exactly as `create` would and preview due ticks (local and UTC); stores nothing |
| `queues status [--json]` | Every native DBOS queue: stored limits, running/waiting counts, and your running and waiting runs with why each waits |
| `queues show work\|models\|internal [--limit N] [--json]` | One queue: what holds the slots (for example a durable sleep), your waiting runs and reason, and your recent results with measured wait and run time |
| `plugins list` | Discover plugin work types (configured and enabled installed) and input schemas (JSON) |
| `plugins show TYPE\|ID [--json] [--check]` | Cached description/schema and authoring guidance, or an installed plugin's manifest summary (`--check` re-verifies and re-describes) |
| `plugins installed [--json]`, `plugins check DIR`, `plugins install DIR`, `plugins enable ID`, `plugins disable ID`, `plugins uninstall ID` | [Installed plugin lifecycle](plugins.md#lifecycle) (installs start disabled) |
| `plugins run ID COMMAND...` | Run a manifest-declared plugin CLI command through the service; exits with the plugin's status |
| `plugins validate TYPE --input FILE [--json]` | Check input under registration policy without execution |
| `runners list` | Read-only harness runner profiles, observed versions and capability matrix |
| `overview` | Health (service, DBOS, database, runner and plugin availability), upcoming scheduled work, recent failures |
| `agents [--limit N]` | Active and recent harness/ACP runs by runner, adapter, model, status and duration (cancel with `runs cancel`) |
| `runs logs ID [--source audit\|harness:STEP] [--after N] [--limit N]` | Bounded, paginated, redacted logs; without `--source` the index of sources with per-attempt diagnostics, tool calls and ACP permission decisions |
| `schedules stats` | Per-schedule last fired, next due and succeeded/failed/cancelled/running counts over the latest occurrences |
| `approvals list [--state S]` / `approvals approve ID --note TEXT` / `approvals reject ID --note TEXT` | Durable approval requests and final decisions (needs `approve`) |
| `skills list` / `skills show NAME` | Read-only catalog of compiled-in skills |
| `settings show` / `settings set KEY JSON` / `settings unset KEY` | Effective settings with sources (secrets redacted); validated config.json edits (needs `configure`), restart required |
| `providers list` / `providers set-model NAME --definition FILE` / `providers set-runner NAME --definition FILE` / `providers remove-model NAME` / `providers remove-runner NAME` | Model aliases and runner profiles: saved versus running, validated edits (needs `configure`), restart required |
| `backups list` / `backups start [--name N]` | Archives in `paths.backups`, latest job state and the restore instruction; start an online backup (needs `transfer`) |

Reconciliation requires the literal `--settled` flag and operator authority. A cancellation or timeout does not establish that an external operation settled. For flow reconciliation, add `--effect-id ID` from inspection; omit it only for one unambiguous unresolved effect. Flow reconciliation records evidence without resuming terminal work, and flow retry is refused after any external-effect history. The existing `init`, `serve`, `backup`, `restore`, `mcp`, and `skill` commands retain their lifecycle roles.

## Optional settings storage

Forge can keep a reviewed copy of these saved capacity settings in its local
SQLite store or in a shared PostgreSQL scope. A home starts with its existing
`config.json` as the source of its startup settings. Choose **Settings →
Settings storage** in the dashboard with a session that has the `configure`
capability, or use `soulsteads-forge storage` as the local owner of the Forge home.

| Portable field | Default |
| --- | ---: |
| `database.max_connections` | 8 |
| `database.connect_timeout_seconds` | 5 |
| `dbos.work_concurrency` | 2 |
| `dbos.model_concurrency` | 2 |
| `dbos.server_concurrency` | 1 |

A pull or merge stages reviewed fields in `config.json`. Restart Forge to
activate the saved capacity settings. Review or restore different queue
limits before the Forge home's first startup. Once the home has a workflow
layout, reviews that would change its queue limits are refused. Reviews can
still change the two database connection settings. Actors, credentials,
service bindings, workflow definitions, execution history, and DBOS identity
stay with their original installation. Use [a reviewed native queue
update](#review-a-native-queue-capacity-change) for an established home. Forge
continues to require its own workflow PostgreSQL database.

In a terminal, review and confirm the SQLite copy interactively. Use
`--home PATH` to select a different initialized home. For scripts, use
`--preview` or `--json` to get a receipt and repeat the command with
`--confirm REVIEW` to apply it.

```sh
soulsteads-forge storage status
soulsteads-forge storage sqlite
soulsteads-forge storage sqlite --preview
soulsteads-forge storage sqlite --confirm REVIEW
```

For sharing, have your database administrator provision a dedicated PostgreSQL
settings database with TLS and SCRAM channel binding. Use schema
`soulsteads_forge_settings` and the login role `soulsteads_forge_settings_owner`.
The role owns only this schema and has CONNECT on the settings database.
Revoke public database privileges and public access to the default public
schema, and give this role no role memberships, database creation privileges,
or access to other schemas. Use the hostname or IP covered by the certificate.
The dashboard accepts the connection details and an optional private CA PEM.
Run `soulsteads-forge storage postgres` in a terminal for guided entry and
review. The review shows the verified host, database, role, and proposed changes.
Type `yes` to confirm or press Enter to cancel. The CLI can also read a mode-0600 JSON file
containing `host`, `port`, `database`,
`password`, and optional `ca_pem` (PEM text).

```sh
soulsteads-forge storage postgres
soulsteads-forge storage postgres --profile /private/settings.json --scope team --preview
soulsteads-forge storage postgres --profile /private/settings.json --scope team --confirm REVIEW
```

The first installation creates an empty scope from its settings. Each later
installation reviews the changes it would make by joining that same scope.
After editing settings through Forge, use `storage sync` to review a merge.
Use `storage pull` to take the stored copy or `storage publish` to take the
current installation's copy when automatic merge reports a conflict. Repeat
the reviewed command with `--confirm REVIEW` to apply it. Every command
supports `--json` for automation.

The dashboard and `storage status` can inspect the local binding without the
settings database. To keep the current saved settings and disconnect an
unreachable shared database, review and confirm `storage sqlite`. Treat
Forge home backups as private because they include any saved connection
profile.

### Review a native queue capacity change

From **Queues** or `soulsteads-forge queues status`, check the existing
limits and let the home's work finish. Pause incoming work and any schedules
that could admit more work while you prepare the change. Save the desired
`dbos.work_concurrency`, `dbos.model_concurrency`, and
`dbos.server_concurrency` values with `settings set` while Forge is still
available. Stop Forge once its admitted and native work has settled.

On the Forge host, the home owner can review one existing queue at a time.
`work` covers worker jobs. `models` reviews the global model and per-server
limits together.

```sh
soulsteads-forge queue-policy work
soulsteads-forge queue-policy work --confirm REVIEW
```

Use `queue-policy models` when model capacity also changed. Restart once
the registered queues match the saved capacities. An interrupted command
can be reviewed again to see which capacity DBOS saved.

Forge continues to refuse startup when the registered queues differ from the
saved configuration. If review reports unfinished work after the executor
stops, it shows the registered values. Restore those values in the private
`config.json`, restart Forge to finish the work, and try the review after
draining and stopping the executor again.

## MCP and operating skill

Configure a stdio MCP server with command `soulsteads-forge`, arguments `["mcp", "--url", "http://127.0.0.1:8110"]`, and a privately supplied `FORGE_TOKEN`. `--token-env NAME` selects another variable. This Rust process forwards operations to the authenticated API; it opens no database and starts no executor. Mutation tools declare that they write state, so the harness's normal approval rules apply.

Enable a native Streamable HTTP MCP endpoint by setting `server.mcp_http` to
`true` in the private `config.json` and restarting Forge. Configure the
MCP client to use the `/mcp` URL and send its Forge bearer token as
`Authorization: Bearer TOKEN` on each request. The same actor permissions apply
to tools and plugin discovery across both transports.

### Serve MCP over HTTPS

Configure the listener with the PEM certificate chain and owner-only PEM
private key. Example private `config.json` section:

```json
{
  "server": {
    "mcp_http": true,
    "tls": {
      "certificate": "/private/forge/forge-fullchain.pem",
      "private_key": "/private/forge/forge-key.pem"
    }
  }
}
```

Restart Forge and use `https://127.0.0.1:8110/mcp` with the default bind address
and port. Use a certificate that covers the client URL and configure the
client to trust the issuing CA. The CLI uses HTTPS automatically for the
default service URL when TLS is enabled. A certificate for `localhost`
can use `server.url` set to `https://localhost:8110`. Restart to load new
certificate or key files.

Forge listens on loopback for both HTTP and HTTPS. For remote access, use an
authenticating proxy that forwards the loopback Host and preserves the bearer
header. The native endpoint uses stateless MCP requests and accepts
non-browser clients from the configured loopback Host or `localhost`.


Copy `../skills/forge-operations` from this checkout into your harness's supported skills directory, or use `soulsteads-forge skill` to print the embedded `SKILL.md` from an installed binary. `cargo install` installs the binary; it does not modify native harness configuration or install skills into an existing home. Follow the skill's registration, execution, scheduled-run observation, and failure diagnosis workflow. Home and other Soulsteads products are optional.

The API is `POST /api` with bearer authentication and JSON `{"method":"snapshot","params":{}}`. The dashboard, operational CLI and MCP use that same contract. The MCP tools are `forge_overview`, `forge_agents`, `forge_run_logs`, `forge_schedule_stats`, `forge_approvals`, `forge_approve`, `forge_reject`, `forge_skills`, `forge_skill_show`, `forge_settings`, `forge_settings_set`, `forge_providers`, `forge_provider_set`, `forge_provider_remove`, `forge_backups`, `forge_backup_start`, `forge_snapshot`, `forge_work`, `forge_validate`, `forge_runs`, `forge_register`, `forge_enable`, `forge_run`, `forge_inspect`, `forge_schedule`, `forge_schedule_action`, `forge_schedule_occurrences`, `forge_schedule_show`, `forge_schedule_preview`, `forge_schedule_trigger`, `forge_queues`, `forge_cancel`, `forge_retry`, and `forge_reconcile`.

## Work, schedules, and effects

### Browser operator workflows

- **Workflows and Transfer:** Find existing work, build and validate a definition, then register it. Enable, disable, or run the registered work. Use Transfer to export definitions and schedules or validate a definitions bundle before importing it. Definition transfer is not a database restore.
- **Schedules:** Search owned schedules by name, work, or tag; filter by status or tag. Pause and resume from the list when the service permits the action. Open a schedule to preview timing, edit it, or inspect occurrences and their runs. Automatic detail refresh will not replace unsaved edits. Save them or use the schedule's Refresh button to discard them before taking another schedule action.
- **Runs, Queues, Agents, and Approvals:** Follow active work into a run, inspect retained output and logs, and cancel, retry, or record a decision only where the service permits it. Retry creates a new linked run; it does not replay an unknown effect. Resolving an unknown effect requires evidence from the provider.
- **Providers, Settings, and Plugins:** Authorized operators can save validated model and runner definitions and supported settings, and manage trusted plugins staged on the service host. A saved value is not necessarily effective until restart. The browser does not issue actor credentials, change actor grants, provision upstream secrets, or restart Forge. Run stopped-service restore and host maintenance on the service host.

Core work types are `echo`, controlled `fail`, `model`, `workflow`, and `agent`. Workflows compose ordered deterministic actions and reusable named work with typed data references. Agents perform a bounded model/tool loop using explicitly allowed configured plugins. Both run manually or on native schedules; see [flow definitions, parameters and recovery](flows.md). Definitions are immutable: register a new ID when intent changes. Disable work to prevent later dispatch. Reuse a manual request key after a lost response; a new key requests a new operation.

Cron expressions accept **five fields, minutes first**, or **six fields, seconds first**, with an explicit IANA time zone. Five-field input is normalized to a leading zero-second field before native scheduling. DBOS owns the schedule: it fires each due tick on the zone's wall clock (DST-aware) and Forge admits exactly one run per tick under a deterministic identity. Schedules do not automatically backfill missed occurrences: ticks missed while paused or while no service runs are skipped, and resuming fires from the next tick. A schedule's *work* is fixed once created. Its cron, zone, params, enabled state and tags are edited in place with `schedules edit` (see below); re-creating an existing name with different intent is still rejected. To change the work, create a replacement under a new name, then pause or delete the original (the dashboard's *Create replacement* pre-fills this). To run a saved schedule once outside its timing, use *Run once now* on its dashboard page, `schedules run NAME` or MCP `forge_schedule_trigger`. DBOS's native trigger enqueues one firing under a clock-derived `sched-NAME-trigger-TIME` ID, and Forge admits a new manual run for it with the schedule's frozen work and params. History marks it `kind: manual`, separate from `due` ticks. Because each call is a new run, nothing retries it: if a request fails or times out, check the schedule's history for a manual occurrence before running again. Manual and scheduled work share a native DBOS queue with two global execution slots. Scheduled dispatch admits the actual work and releases its slot without waiting on another queued workflow. The dashboard's *Operations* view shows definitions, schedules and their next occurrence, recent due occurrences with each admitted run's status and output, runs, steps, outputs, and failure evidence. Its *Schedules* view lists schedules with last fired and next due ticks, checks timing before creation, creates, pauses, resumes and deletes them, and shows each schedule's occurrence history: the native handoff status separately from the admitted run's own outcome, linked to that run. Its *Workflows* view builds, validates, creates and runs multi-step workflows; its *Runs* view searches runs by work and status and explains each run step by step (state, output, the failing step and its reason) with cancel and retry.

**Queues.** DBOS owns Forge's queues, their limits and the order and time at which queued work starts. Every run, manual, retried or scheduled, executes on the home's *work* queue, which has two global slots shared by all actors. The *models* queue (two slots, one per provider partition) is registered but not used in this release: model calls run as checkpointed steps inside work-queue runs. DBOS also has an internal queue where Forge's submission maintenance runs. The dashboard's *Queues* view, `soulsteads-forge queues status|show` and MCP `forge_queues` show the stored native limits; home-local running and waiting counts; and, for your own work only, what holds each slot (a run in a durable sleep keeps its slot) and why each waiting run waits. A waiting run shows `queue_capacity` when every slot is held, `native_delay` or `rate_limited` when DBOS recorded that hold, and `not_determined` otherwise. Other actors' work is counted but never identified. Forge does not report a queue position or start estimate, because DBOS does not expose one. Counts come from a bounded read of native records: up to 500 nonterminal workflows per queue, oldest first. If the read is incomplete, counts are lower bounds. Free slots and saturation are then `null` (unknown) unless the observed running count already reaches the limit. `members_listing` reports whether your listed running and waiting work is complete, overall and per state. When the native read or the `limit` (1–100, default 50) leaves some out, the views do not claim you have no work there; use Runs to find it. Recent results are a sample: of the newest 100 finished workflows on the work queue (all actors), at most 10 of yours are shown. `recent_window.complete` is false when older results of yours may exist, or when `recent_window.unavailable` of your finished runs could not be read for display; find them in Runs. The dashboard's Waiting list covers waiting and delayed work, and it says none only when both are complete. Cancelling a run before DBOS dequeues it means it never starts. The view does not change limits, priorities or order.

Forge's private SQLite store holds immutable admissions, ownership, reconciliation evidence, and effect receipts. PostgreSQL holds DBOS execution state. DBOS provides durable execution, step checkpoints and recovery, native schedules and queues, and the workflow/step records behind run inspection. Forge adds actor permissions, immutable admission, authored-workflow interpretation, and external-effect receipts and fences; DBOS checkpoints alone do not make external effects exactly-once. DBOS Rust 0.6.0 provides only a PostgreSQL system database, so PostgreSQL is required today; a SQLite default for durable state is a requested future option and is not implemented. Stored model/plugin outputs have integrity-checked receipts. `SUCCESS` means the workflow completed; `model.expect` is only a substring assertion, not a general assessment of task quality.

Cancellation is cooperative and cannot undo an external call. A timeout, crash, or cancelled DBOS status does not prove that a provider stopped. Unresolved effect intents surface as `RECOVERY_REQUIRED` and refuse automatic replay. Reconciliation requires explicit settled provider evidence and appropriate authority; it is refused while the local effect call is active. Completed effects remain recorded and cannot be replayed through retry. A confirmed `not_applied` outcome permits an explicit linked replacement; the original invocation remains fenced. See [recovery and backup](recovery.md).

## Web dashboard

Enter an actor token at the service URL. The published v0.4.0 dashboard keeps the actor token in tab memory, not in storage, cookies or the URL. In current source, the dashboard exchanges the actor token for a short-lived `ForgeSession` credential and keeps only that session in tab memory. See [Install and sign in](install.md) for the version-specific behavior and sign-out limits. Use the view that matches the task:

| View | What to check or do |
| --- | --- |
| **Overview** | Service health, upcoming work, and links to recent failures |
| **Runs** | Steps, outputs, effects, approvals, and bounded, redacted logs by step and attempt. Harness/ACP runs also expose a live transcript and permission decisions. |
| **Agents**, **Approvals**, **Schedules** | Inspect or cancel harness runs, decide workflow approvals, and check schedule health and run history. |
| **Skills**, **Plugins** | Read the skills catalog, or check, install, enable, disable, and uninstall trusted local plugins. Install and lifecycle refusals are shown in the dashboard. |
| **Providers**, **Settings** | Edit validated configuration and see where each effective setting comes from, with secrets redacted. Restart Forge yourself to apply changes. |
| **Transfer** | Start an online backup and list archives. [Restore](recovery.md#explicit-restore) is CLI-only. |

On a run's **Steps** timeline, **Checkpoint time** is the elapsed span from the
earliest recorded checkpoint start to the latest recorded checkpoint completion
for that step. It can omit waits such as a durable delay before a checkpoint.
A dash means the service lacks usable timestamps, and the timeline has no
per-step attempt counts. See **Native step checkpoints** for the underlying
records. Open **Authored input** or **Output** on a step to inspect the recorded
payload. In a bounded **Output preview**, choose **Load complete** when
available. A successful load replaces the preview with **Complete output**.

### First workflow and schedule

1. Open the dashboard URL from the foreground `serve` command. Use the scoped actor token from your administrator or from `actors.<actor>.token` in your Forge home’s `config.json`.
2. Open **Schedules**. In an empty home, choose **Create a workflow**, then **Load example**. Give it an ID and choose **Validate**, then **Create workflow**. Validation checks the current definition without registering it.
3. Open **Add schedule** on the workflow and name the schedule. Choose hourly, daily, weekdays or weekly timing, or choose **Advanced cron** for an expression. Select the IANA time zone that should govern the schedule and choose **Check timing**. The scheduler preview shows the next ticks in the schedule’s time zone and in UTC, including any offset change among those ticks. Choose **Create schedule** and use **Occurrence history** to verify execution.

Workflow and new schedule drafts stay in the current tab when you switch views, use Back, or press the dashboard’s **Refresh** button. Choose **Discard draft** to start over. The browser asks before a full reload or sign-out would remove either unsaved draft.

#### Operator checks

Use an empty disposable PostgreSQL database and a disposable Forge home. Follow the steps above through the installed dashboard. Repeat at 320 and 390 CSS pixels, a tablet width and a desktop width, using keyboard and touch where available. Check focus on the connection form, builder controls and the queue navigation.

1. Submit a rejected token, then a valid token. The rejected attempt should return focus to the empty token field and leave the requested view available after a successful sign-in.
2. Validate an example definition, change its parameters and confirm the success message clears. Hold a validation response, enter invalid JSON, and validate again. When the held response arrives, the current error should remain. The installed browser smoke test exercises the delay using a real Forge response.
3. Edit the workflow and schedule forms, navigate away, use Back, and press the dashboard’s **Refresh**. Check that the values survive. Decline **Discard draft** and check them again. Confirm discard and check that the form resets.
4. Delay an all-queues refresh while opening **Work queue only**. When the refresh arrives, the work-queue URL, heading and results should agree. Compare the work queue with `soulsteads-forge queues show work --json` or MCP `forge_queues`.
5. Create a schedule for one imminent synthetic echo run in the disposable home. Check the exact occurrence and its run ID through the browser, CLI and MCP. Stop the fixture and confirm it left no active service.
6. Preview each recurrence preset and an advanced expression. Use a time zone that differs from your browser’s, and an expression whose next ticks cross that zone’s daylight-saving change. Compare the local and UTC timestamps with `soulsteads-forge schedules check --cron EXPR --tz IANA --json` and observe that changing the time or time zone clears the earlier preview.

If the dashboard cannot confirm creation, choose **Check saved schedules**. Forge compares the submitted values with its saved record. A matching or conflicting record stays available for inspection while the request remains unconfirmed and your draft stays open.

The dashboard preserves the draft if a JSON number would change when the browser sends it. Submit the original JSON through Forge CLI or MCP. If saved schedule parameters contain a number the browser cannot display exactly, those interfaces can show the original values. Timing and tag changes in the dashboard preserve the saved parameters.

For a run in `RECOVERY_REQUIRED`, **Runs** offers reconciliation. Record `applied` (API `completed`) or `not_applied` only after independently verifying the outcome. Provide an evidence note and confirm the effect has settled. Reconciliation does not replay the call.

In **Runs**, expand **Full run ID** to select the exact identifier for CLI or MCP lookup. Each step shows its state and duration when available, with its action and recorded output or failure beneath it. Expand **Authored input** to see what a workflow step was defined to receive. Use **External effect receipts** for recorded effect states. **Reconcile unknown effect** moves keyboard focus to the evidence form when the actor can reconcile the run.

**Live events.** `POST /api/stream` with body `{"run_id":...}` and the `Authorization: Bearer` header returns server-sent events (`state`, `effect`, `approval`, and the harness `agent_message_chunk`, `tool_call`, `tool_call_update`, `permission` events, then `end`), each with a stable id, redacted and bounded. The token is never accepted in a URL. A connection lasts at most ten minutes; the dashboard falls back to polling the paginated `run_logs` if the stream is unavailable.

**Approvals.** Add a workflow step `{"type":"approval","input":{"title":"...","description":"...","timeout_seconds":3600}}` (workflow step only). The step waits durably on a native DBOS message (it holds a work-queue slot, like a durable sleep, so size `dbos.work_concurrency` for the number of simultaneous waits). The `forge_approvals` row is the decision record: one atomic decision by the owning actor with the `approve` capability and a note; a second decision is refused; a restart keeps pending approvals and redelivers a decision whose wake-up was lost. Rejection or timeout fails the step. ACP permission requests are never routed to a human: they are always answered by the deny-by-default policy. Human-in-the-loop ACP permission is deferred.

**Backups.** `paths.backups` (default `<home>-backups`, a sibling of the home; `FORGE_BACKUPS_DIR`) must lie outside the home. An online backup runs in the service: the PostgreSQL dump first, then the home while the admission store is held, so it equals a crash at the dump instant: work in flight restores as recoverable and unknown effects stay unresolved. It requires `pg_dump` matching the server on the service's `PATH`. The offline `backup` command still requires the service stopped.

**Security headers.** Every core response carries `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer` and `Cache-Control: no-store`. The page has no inline script or style, and the scripts render data only with `textContent` and DOM nodes. Plugin dashboard modules run under this policy.

## Approvals and work-queue slots

A workflow `approval` step waits durably (a DBOS message wait) and, while it waits, **holds one work-queue slot**, exactly as a durable sleep does. The work queue defaults to **2** concurrent runs (`dbos.work_concurrency`). Two undecided approvals therefore occupy every slot: further runs wait in the queue (reported as `queue_capacity` in `queues status`), and a queued run whose approval step has not started yet has **no approval record and does not appear in `approvals`** until a slot frees. A waiting approval releases its slot when it is approved, rejected, or reaches its `timeout_seconds` (default and maximum seven days).

Sizing: set `dbos.work_concurrency` (`settings set dbos.work_concurrency 8`, restart) to at least the number of approvals you expect to be undecided at once **plus** the number of ordinary runs you want executing in parallel. Give approval steps a `timeout_seconds` so abandoned requests release their slots. A dedicated approval queue (so waiting approvals never compete with work) is a deferred improvement.

## Doctor

`soulsteads-forge doctor [--json] [--offline]` is **read-only**: it never writes a row or a file, never starts a workflow and never repairs anything. With the service running it asks the service (API/MCP `doctor`, and the **Run doctor** button in the Overview) and checks: config validity (`config.json` on disk versus what the service runs), settings and their sources, PostgreSQL reachability and the DBOS schema, `psql`/`pg_dump`/`pg_restore` on `PATH`, an uncached probe of every runner profile, plugin release integrity (digests and configured executables), validation of **every work definition** against current authority and configuration, every schedule against its admitted definition, **lost runs** (an admission with no native workflow), **orphan workflows** (a native workflow with no admission), runs waiting in `RECOVERY_REQUIRED`, and authority gaps for newer operations. With the service stopped (or `--offline`) it runs the subset that needs only the home and the database (config, settings, database, schema, runners, plugins, lost runs, authority) and reports definitions as skipped. A home whose config does not load fails at the first check and names the field. The exit status is 1 when any check fails; `warn` does not fail.

A home upgraded from before the approval/configure/transfer milestone has operator actors without the `approve`, `configure` and `transfer` capabilities and the `approval` work type. Doctor prints the exact change for each such actor (never a token); the operator merges it into `config.json` while the service is stopped, then restarts:

```json
{"actors":{"operator":{"capabilities":["read","register","execute","schedule","reconcile","plugins","approve","configure","transfer"],"types":["echo","fail","model","agent","workflow","harness","approval"]}}}
```

(Keep the actor's existing `token` and any other capabilities or types it already has; the printed snippet already includes them.) A deliberately narrow actor (for example `read` only) is not flagged. `authority.you` lists what the calling actor itself lacks.

## Runner probes, definitions transfer and the service unit

* `soulsteads-forge runners test NAME` (API/MCP `runner_test`, the **Test** button in Providers) probes one runner profile now, bypassing the 30-second listing cache: the executable, the sandbox launcher (Pi), the harness version, and whether each passed-through environment variable is set (names only). It runs the harness with `--version` only: it sends no prompt and uses no model.
* `soulsteads-forge definitions export [--output FILE]` and `definitions import FILE [--replace] [--dry-run]` (API/MCP `definitions_export`/`definitions_import`, the Transfer view) move your work and schedule definitions as one JSON document (plugin-owned ones are excluded). Import validates **everything first** with your authority (the same checks as `work register` and `schedules create`) and refuses the whole document on any problem, listing each; it is idempotent (re-importing changes nothing); an existing identity with a different definition is a collision, refused unless `--replace`, which replaces work only if it has no unsettled run and edits a schedule in place (a schedule's work is never changed). Replacing work makes old failed runs of it non-retryable (their admitted definition no longer matches).
* `soulsteads-forge service preview|install|uninstall|status [--name NAME] [--env-file FILE] [--start]` (API/MCP `service`, the Settings panel) generates a **systemd `--user` unit** from the resolved settings: the binary that ran the command, `--home`, and the resolved listener host and port. The unit never contains the database credential. When the database comes from `FORGE_DATABASE_URL` or `database.url_env`, `--env-file` must name a private (0600) file that defines that variable; the unit refers to it with `EnvironmentFile=` (names are checked, values are never read out). A literal `database.url` in the private `config.json` needs no env file. An existing unit with different content is never overwritten; uninstall removes only a unit carrying this tool's marker **and** this home. Without `systemd --user`, `preview` still prints the unit text. Start/stop/restart are `systemctl --user`'s job.

### Install a system service (Linux)

Install `soulsteads-forge` under a root-owned path, such as `/usr/local/bin`.
Create a dedicated non-root account and initialize a private Forge home as
that account, for example at `/var/lib/soulsteads/forge`. Forge currently
keeps its config, layout and restore markers, and backup-bound files together
in this private durable home. Do not set its home to `/etc/soulsteads/forge`;
separating the system config from the durable home requires additional support.
The root-owned service environment file can live in `/etc/soulsteads/forge`.
The system unit runs with the permissions of that account;
Forge reads the home and resolves its listener and database settings at startup.
It does not copy the installer shell's environment. If the database URL is
provided through the environment, put it in a root-owned, mode-0600 file in a
root-owned directory and pass `--env-file /etc/soulsteads/forge/db.env` to both commands.

```sh
/usr/local/bin/soulsteads-forge --home /var/lib/soulsteads/forge service preview --system --run-as forge
sudo /usr/local/bin/soulsteads-forge --home /var/lib/soulsteads/forge service install --system --run-as forge
```

The installer writes the fixed `/etc/systemd/system/agent-forge.service`
unit (`--name` is only for user units), but does not reload systemd, enable
the unit, or start it. Once you have inspected the unit
and confirmed no other Forge instance is using that home or database, run
`sudo systemctl daemon-reload` and `sudo systemctl enable --now agent-forge.service`.
Manage system units with `systemctl`; the CLI's `service status` and
`service uninstall` still operate on user units only.

**Upgrading an existing user unit:** the default unit name does not change.
The unit retains its explicitly selected home; a new invocation without an
explicit home uses the new source default. Before retiring the old executable,
schedule a stop, save the
existing unit and drop-ins, and preview the new `ExecStart`. Update the
existing unit to use the new executable while preserving its settings and
drop-ins, then reload and start it. The installer does not overwrite a
different unit or migrate it between systemd managers.

## Authority errors and `soulsteads-forge doctor`

A refusal reads `operation outside actor authority: actor NAME lacks capability `X`` or `lacks work type `T``, and points at `soulsteads-forge doctor` for the exact `config.json` change. Capabilities and types are edited only by the operator in `config.json`, followed by a restart; no operation grants authority.
