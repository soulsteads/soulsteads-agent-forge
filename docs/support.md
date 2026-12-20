# Requirements and verification

**[Agent Forge](../README.md)**  /  [All guides](guide.md)

## Requirements

| What you are doing | What you need |
| --- | --- |
| Build `soulsteads-forge` | Linux or macOS, Rust 1.97 or later, and a C compiler |
| Start a new home | An empty, dedicated PostgreSQL database for DBOS and a writable private home |
| Back up or restore | `psql`, `pg_dump`, and `pg_restore` on `PATH`, matching the server's major version |
| Run the documentation and source checks | Git and Python 3 |

The Forge home's SQLite file stores local admissions and effect records; it is not a PostgreSQL alternative. See [configuration](operations.md#configuration) for database and home settings.

## Tested preview path

The exercised setup is Linux x86-64 with Rust/Cargo 1.100.0 and PostgreSQL 18. The no-model smoke builds and installs Forge, registers a deterministic two-step workflow, completes manual and due runs, compares CLI and MCP results, and checks that restart preserves history without duplicating those runs. Chromium is the browser used for optional dashboard readback. The declared Rust minimum, other platforms, and other browser families are not implied by those checks.

The preview is not a production support commitment. Qualify your optional [harness](harness.md), [plugin](plugins.md), and model combinations before relying on them. Plugin executables are trusted code, and native harness permission modes are not a general sandbox. Do not assume an existing PostgreSQL home can be migrated: see [supported upgrades](recovery.md#supported-upgrades).

On macOS, the no-model PostgreSQL smoke covers native start, manual and
scheduled workflows, MCP readback, and restart. Forge uses process-group and
ancestry/marker scanning on macOS. Cgroup v2 and bubblewrap require Linux.
macOS can hide the environment of protected binaries, so a detached process
outside the original group and ancestry whose marker is unreadable can escape
scan cleanup. Use a Linux environment with cgroup containment if that guarantee
is required. Use physical paths for private directories, such as
`/private/tmp` in place of the macOS `/tmp` symlink.

## Verification

From the root of a committed source checkout:

```sh
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --all -- --check
python3 -m unittest discover -s tests -p 'test_*.py' -v
python3 scripts/check_public_source.py --revision HEAD --scope public
python3 scripts/check_notices.py --revision HEAD
```

Set `TMPDIR` to a writable directory outside the source tree before running the Python tests. Git objects supply the paths, links and third-party notice checks. [Source snapshots](source-release.md) describes the export format. Tooling and tests are not part of the installed runtime.

For the Rust fixtures on macOS, use a physical temporary directory and set
`FORGE_TEST_PYTHON` to the absolute path to Python 3.11 or newer.

## Installed smoke test

Use an empty, dedicated PostgreSQL database. Set `FORGE_DATABASE_URL` privately. Set `FORGE_BINARY` to the absolute path of the newly installed binary and `FORGE_TEST_STATE` to a nonexistent directory outside the checkout. Then run:

```sh
python3 scripts/smoke_installed.py
```

The driver uses only the Python standard library by default. Set `FORGE_BROWSER=1` to add dashboard checks; this also requires Python Playwright, `CHROMIUM_EXECUTABLE`, and a short external `TMPDIR`. Use `FORGE_NESTED_WORKFLOW_UI=1` with a separate empty database and fresh state directory to run the browser operator journey instead. It uses synthetic work and a trusted test plugin from this checkout. It does not call a model or change a real service. Local results do not establish hosted CI results.

## Streamable HTTP multi-actor qualification

Use a separate empty PostgreSQL database and a new state directory for the durable
HTTP MCP network journey. It enables only the existing loopback `/mcp` endpoint in
that disposable home, creates two synthetic scoped actors, admits echo work and
reads it concurrently through separate bearer credentials, then restarts Forge and
reconnects to read the retained outcomes. It does not exercise a model, Codex,
separate hosts, remote ingress, or clustered execution.

```sh
FORGE_BINARY=/absolute/path/to/soulsteads-forge \
FORGE_DATABASE_URL='postgresql://…/forge_network_fixture' \
FORGE_TEST_STATE=/outside/source/forge-network \
python3 scripts/qualify_network.py
```

The driver writes redacted `evidence.json`, `partial-evidence.json`, and the server
log under `FORGE_TEST_STATE`; it refuses a pre-existing state directory. An operator
must provide the dedicated database. The driver neither provisions Docker nor uses
an incumbent Forge home or service.

See [source provenance](reference.md) and the [third-party notices](../THIRD_PARTY_NOTICES.md) for source and dependency licensing.
