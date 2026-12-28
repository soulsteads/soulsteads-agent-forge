# Developer example: run a sample workflow

[Back to the project overview](../README.md)

**Goal:** verify a simple workflow and inspect its step output before connecting a real agent. This is a development exercise with disposable state, not an installer for a production service.

For a persistent installation and your own workflows, start with [the install guide](install.md).
The example below uses a separate, disposable PostgreSQL database. Do not run it against your Forge workspace.

## Quick start

Prefer Docker or Podman? See the [container deployment guide](../docs/containers.md).
For systemd setup or migration from `agent-forge`, see the
[service installation guide](../docs/operations.md#runner-probes-definitions-transfer-and-the-service-unit).

### Run the optional example with Bash

<a name="start-with-one-bash-script"></a>

On Linux x86-64, install Bash, curl, jq, timeout, tar, sha256sum, and the
PostgreSQL client `psql`. Set `FORGE_DATABASE_URL` privately to a **dedicated,
empty PostgreSQL database**. For a local fixture, the URL can look like
`postgresql://forge:fixture-password@127.0.0.1:5432/forge_demo`. The script
checks the database before it starts Forge. Use a fresh database without user
objects, including objects outside schemas such as large objects, publications
and foreign-data wrappers. The check applies to the configured database.

Use one numeric IPv4 address, an explicit port, database name, user, and password.
URL-encode special characters in the password. For a non-loopback address,
include `sslmode=verify-full&sslrootcert=/absolute/path/to/ca.pem` and use a
server certificate valid for that address. The quickstart accepts only these
connection options. Use the manual setup below for other connection forms.
Never use a production database for this example. Run:

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/scripts/run-demo.sh | bash -s -- --empty-database
```

You can [inspect the demo script](../scripts/run-demo.sh) first, or run
`bash scripts/run-demo.sh --empty-database` from a checkout.

The script verifies and downloads Forge v0.3.0, starts it on `127.0.0.1`,
and runs the two-step example. No model, agent login, or other Soulsteads
product is needed. It prints the local dashboard URL and the private
configuration path, not the operator token. Press Ctrl-C to stop Forge.
Use `--smoke` to stop automatically after the example passes, or
`FORGE_BINARY=/absolute/path/to/soulsteads-forge` to use an already installed
compatible executable instead of the pinned download. Use a fresh database
for each new quickstart directory. The script does not provision PostgreSQL.

### Use the running demo

Leave the first terminal open. In another terminal, set `demo` to the
directory printed after `Private Forge state and logs`. With the default
download and port, use the demo's CLI and operator account.

```bash
read -r -p 'Private Forge state directory> ' demo
export FORGE_HOME="$demo/home"
export PATH="$demo/soulsteads-agent-forge-linux-x86_64:$PATH"
FORGE_TOKEN=$(jq -er '.actors.operator.token' "$FORGE_HOME/config.json") && export FORGE_TOKEN
soulsteads-forge snapshot
```

If you supplied `FORGE_BINARY`, use that executable instead. The demo
already imported and ran `release-readiness`. Go directly to
[creating a schedule](#3-put-it-on-a-schedule). When you finish, pause
the schedule, close the second terminal and press Ctrl-C in the first.

### Manual setup from source

You need **Rust 1.97 or later**, a **C compiler**, an **empty, dedicated PostgreSQL database**, and `jq` for the token command below. See the [tested setup](../docs/support.md#tested-preview-path) for what has been exercised.

#### 1. Install and start Forge

From the root of this checkout, with the Cargo bin directory on your `PATH`:

```sh
cargo install --locked --path . -j 1
export FORGE_HOME="$HOME/.local/share/agent-forge-example"
soulsteads-forge init
```

Set `FORGE_DATABASE_URL` privately to the connection URL for your dedicated database. Then start Forge in the foreground:

```sh
soulsteads-forge serve --port 8110
```

Open <http://127.0.0.1:8110> and sign in with the operator token at `actors.operator.token` in `$FORGE_HOME/config.json`. Keep that file private. To use the CLI, open a second terminal and load the same token without printing it:

```sh
export FORGE_HOME="$HOME/.local/share/agent-forge-example"
FORGE_TOKEN=$(jq -er '.actors.operator.token' "$FORGE_HOME/config.json") && export FORGE_TOKEN
```

#### 2. Run a two-step workflow

Use the included [release-readiness import bundle](../examples/release-readiness/import.json). The first step echoes a parameter; the second reads that step's output and returns a report. From the root of the Git checkout or the unpacked Cargo source package, preview, import, and run it:

```sh
soulsteads-forge definitions import examples/release-readiness/import.json --dry-run
soulsteads-forge definitions import examples/release-readiness/import.json
soulsteads-forge workflows run release-readiness --key first-report --wait
```

A successful run returns `Observed: example checklist ready`. Open **Runs** in the dashboard, or run `soulsteads-forge runs show RUN_ID` with the ID returned by the CLI. If you lose the submission response, repeat the same command with the same request key and parameters instead of using a new key.

See [runnable examples](../examples/README.md) for more, including a [Rust PR reviewer](../examples/rust-pr-review/README.md) with structured findings and a changed-line citation check.

#### 3. Put it on a schedule

This schedule runs `release-readiness` every day at 09:00 UTC:

```sh
soulsteads-forge schedules create daily-report --work-id release-readiness --cron '0 9 * * *' --tz UTC
soulsteads-forge schedules occurrences operator.daily-report
```

The history can be empty until the first due time. After that, follow the occurrence to its run and check the output; creating a schedule does not show that its work succeeded. Pause the example with `soulsteads-forge schedules pause operator.daily-report`. Stop the foreground server with Ctrl-C; restart it with the same home and database to keep the definitions and history.

## How Forge works

- **Execution and schedules:** DBOS uses PostgreSQL for execution, checkpoints, schedules, and queues. A separate SQLite store in the Forge home records admissions and effect receipts; it does not replace PostgreSQL.
- **Permissions and extensions:** The dashboard, CLI, API, and MCP use the same actor policy. Models, native agent harnesses, and executable plugins are optional and must be configured explicitly. Only install plugins you trust: they run with the service user's permissions.
- **Recovery:** A checkpoint is not proof that an external action happened exactly once. If a run stops with an uncertain effect, verify what happened at the provider before reconciling it. Forge cannot undo an external action.

<a name="debian-package"></a>

## Release packages

[Download a stable release](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest)
for your platform. Linux and macOS archives contain the portable CLI. Native
Debian packages are available for amd64 and arm64 Linux. Verify the package
against the same release's `SHA256SUMS` before extraction or installation.
Run `soulsteads-forge --version` after installation.

The [optional developer script](#start-with-one-bash-script) defaults to the verified v0.3.0
Linux x86_64 build. Set `FORGE_BINARY` to use a separately verified CLI.
The developer script requires a separate, empty PostgreSQL database. The Mac archive
contains the CLI and requires a separate PostgreSQL instance. It has no
Developer ID signature or notarization.

Use the shared [Soulsteads Homebrew guide](https://github.com/soulsteads/soulsteads/blob/main/docs/HOMEBREW.md)
for available checksum-pinned formulas. Use an archive until a Forge formula
for your host is listed there. CLI installation leaves service and database
setup to the operator.

Build a native amd64 or arm64 `.deb` from a checkout on Debian 13 or Ubuntu 24.04.
Install `build-essential`, `binutils`, `pkg-config`, `cmake`, `libssl-dev`,
`dpkg`, Python 3.11 or newer, and Rust 1.100.0, then run:

```sh
scripts/build-deb.sh dist/debian
```

The Debian package installs `soulsteads-forge` in `/usr/bin` and includes the
license and dependency notices. Install it with `sudo apt install ./dist/debian/*.deb`.
It does not create or start a service.
