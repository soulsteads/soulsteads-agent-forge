# Install and sign in to Forge

[Back to the project overview](../README.md)

Use this path for your own workflows. Forge needs a dedicated PostgreSQL
database and a private local home. It does not create the database, install
PostgreSQL, or add any workflows for you. No model account or agent is needed
to start the dashboard.

## 1. Install the released CLI

In Bash, install the published CLI without cloning the repository:

```bash
(set -o pipefail; curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/scripts/install-release.sh | bash) &&
export PATH="$HOME/.local/bin:$PATH" &&
soulsteads-forge --version
```

The shared installer verifies the downloaded release. It does not start a
service. If your platform is unsupported, use a [native release package](first-workflow.md#release-packages)
or the [Homebrew guide](https://github.com/soulsteads/soulsteads/blob/main/docs/HOMEBREW.md).

## 2. Set up your home and start Forge

Provision a new PostgreSQL database and login for Forge, or ask your
PostgreSQL administrator for one. Don't point a new home at a database used by
another application or Forge instance. For an existing Forge installation, use
its original home and database instead of initializing a new one.

Run these steps in the same Bash terminal:

```bash
export FORGE_HOME="${XDG_DATA_HOME:-$HOME/.local/share}/forge"
soulsteads-forge init &&
read -r -s -p 'Forge PostgreSQL connection URL: ' FORGE_DATABASE_URL &&
printf '\n' &&
test -n "$FORGE_DATABASE_URL" &&
export FORGE_DATABASE_URL
```

Paste the PostgreSQL connection URL when prompted. The prompt won't echo it.
URL-encode special characters in credentials, and keep the URL out of your
shell history, Git, and logs.

### Install a user service on Linux

With an active systemd user session, save the URL in a private environment
file once, in the private Forge home you initialized above. This creates
`service.env` only if that name is free:

```bash
(
  set -eu
  cd -- "${FORGE_HOME:?Set FORGE_HOME first}"
  test -n "${FORGE_DATABASE_URL:-}"
  umask 077
  stage=$(mktemp -d ./.service-env.XXXXXXXX)
  trap 'rm -f -- "$stage/service.env"; rmdir -- "$stage"' EXIT
  printf 'FORGE_DATABASE_URL=%s\n' "$FORGE_DATABASE_URL" > "$stage/service.env"
  ln -- "$stage/service.env" .
)
```

Before proceeding, make sure `service.env` is a regular file owned by your
account, with mode `0600` and the URL for this home's database. If the file
already exists, check it privately rather than recreating it or printing its
contents. If you already have a working Forge service, keep its settings.

Preview and register the service. If preview or startup fails, fix the
reported problem and retry just this block with the same home and file:

```bash
soulsteads-forge service preview --env-file "$FORGE_HOME/service.env" &&
soulsteads-forge service install --env-file "$FORGE_HOME/service.env" --start
```

The unit starts the installed CLI using the same home and database. No
`sudo` is needed. See [service settings and upgrades](operations.md#runner-probes-definitions-transfer-and-the-service-unit)
before changing an installed unit.

### Start without systemd

On macOS or a Linux host without a systemd user session, run Forge in the
same terminal after setting the URL:

```bash
soulsteads-forge serve --host 127.0.0.1 --port 8110
```

Leave that terminal open. Ctrl-C stops the process without deleting anything.
Restart with the same home and PostgreSQL URL to keep your workflows and
history.

## 3. Sign in and create your own workflow

Open <http://127.0.0.1:8110/> in a browser on the machine running Forge. Look up
`actors.operator.token` in the private file `$FORGE_HOME/config.json`, then
paste that token into the dashboard's **Sign in** form. This is the Forge
operator token, not the PostgreSQL password. Keep the file and the token
private.

Forge exchanges the actor token for a short-lived, browser-only session. Select
**Sign out** to revoke that browser session and clear the dashboard. The
session lasts at most one hour and does not survive the Forge service restarting.
Closing or refreshing a tab clears its local credential, but only **Sign out**
confirms server-side revocation; abandoned sessions expire automatically.
The original configured actor token remains valid for the CLI, HTTP API and MCP;
sign-out does not rotate it. Browser owner-account enrollment is not yet supported.

Your workspace starts empty. Follow the [workflow guide](flows.md) to define
work using your own inputs. Use the dashboard to follow runs and schedules.

For a throwaway development exercise instead of installing your workspace,
see the [separate sample workflow](first-workflow.md).
