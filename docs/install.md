# Install and sign in to Forge

[Back to the project overview](../README.md)

**Goal:** start a persistent Forge home with one private database and an authenticated dashboard. The installer defaults to the latest stable GitHub release; the walkthrough describes v0.4.0. Current-source features are identified separately below. Choose [Linux user service](#install-a-user-service-on-linux) or [foreground startup](#start-without-systemd) after initializing the home.


Use this path for your own workflows. Forge needs a dedicated PostgreSQL
database and a private local home. It does not create the database, install
PostgreSQL, or add any workflows for you. No model account or agent is needed
to start the dashboard.

## 1. Install the released CLI

In Bash, install the published CLI without cloning the repository:

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

Wait for the installer to report `Installed forge`, `Updated forge`, or `Already installed forge` and the selected release tag before continuing. Verify the installed binary reports that release’s version, then add it to this terminal’s PATH:

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

The installer verifies the downloaded release. A fresh install does not start a
service. Rerun the same command to upgrade the default user executable, or use
an exact published version. It replaces a different safe executable without
keeping a second copy; a matching running Linux `agent-forge.service` is
restarted and verified. This may interrupt running workflows. Stopped,
custom-named, macOS, system and unrelated services are not started or restarted.
An identical install only reports the result; if an old process is still running,
it prints a manual restart command. If a restart fails, the selected CLI stays
installed and the command reports the error. Keep a separate backup of your
Forge home and PostgreSQL database before changing versions, and review the
release notes before rolling back. Custom install locations and source builds
do not replace a different executable. To select the release in this guide or
build official main locally,
use the same entry point with `| bash -s -- --version v0.4.0` or
`| bash -s -- --source` instead of `| bash`. Source builds require Git,
Python 3 for source verification, the supported Rust toolchain and
normal native build prerequisites; they do not provision PostgreSQL. If your platform is unsupported, use a [native release package](first-workflow.md#release-packages)
or the [Homebrew guide](https://github.com/soulsteads/soulsteads/blob/main/docs/HOMEBREW.md).

To try a published prerelease, use its exact tag with `--version`. If builds for other platforms are still pending, the installer needs `jq` to verify GitHub release metadata and install only the available, verified archive for your host. The default remains the latest stable release.

## 2. Set up your home and start Forge

Provision a new PostgreSQL database and login for Forge, or ask your
PostgreSQL administrator for one. Don't point a new home at a database used by
another application or Forge instance. For an existing Forge installation, use
its original home and database instead of initializing a new one.

Run these steps in the same Bash terminal. Keep the explicit `FORGE_HOME`
assignment for the published v0.4.0 CLI; source builds with the new
layout use this path by default:

```bash
export FORGE_HOME="$HOME/.soulsteads/forge"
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

If the selected loopback address is already in use, choose another
`--port` and use the same port in the browser URL and CLI `--url`.

## 3. Sign in and create your own workflow

### Fresh local browser setup from current source

To initialize a new Forge home and open the first-owner registration in one
foreground command, set `FORGE_DATABASE_URL` to a dedicated empty PostgreSQL
database on this computer. Use a literal loopback database address and keep
the URL in the environment.

```sh
soulsteads-forge setup
```

Choose a username and password in the browser, then sign in. If setup cannot
open a browser, open the printed `open-setup.html` file on the Forge host
within 15 minutes. Use `setup --require-setup-code` to enter a code from a
private terminal. To reopen an existing home, use `serve` with its current
database. Existing shared environments use their established setup path.

With the Linux Forge desktop app installed, open the running dashboard with
`soulsteads-forge app`. The CLI looks for the desktop executable beside
itself and in `~/.soulsteads/bin`. It resolves the port from `--port PORT`,
then `~/.soulsteads/forge/desktop.port`, then the pending setup or configured
local endpoint for the selected Forge home. It automatically opens a
pending private launcher when it matches that port. Use `--home` to select
another home or `--open-setup` to select a launcher explicitly.

Open <http://127.0.0.1:8110/> in a browser on the machine running Forge. Look up
`actors.operator.token` in the private file `$FORGE_HOME/config.json`, then
paste that token into the dashboard's **Sign in** form. This is the Forge
operator token, not the PostgreSQL password. Keep the file and the token
private.

The published v0.4.0 dashboard keeps the actor token in browser memory and **Sign out** reloads the page. It does not revoke that actor token.

**Current-source browser-session preview (not in the pinned v0.4.0 CLI):** Forge exchanges the actor token for a short-lived, browser-only session. Select
**Sign out** to request revocation of that browser session and clear the dashboard. The
session lasts at most one hour and does not survive the Forge service restarting.
If Forge cannot confirm revocation in a regular browser, the dashboard locks locally and reloads. The session may remain valid until its fixed expiry. Closing or refreshing a regular browser tab clears its local credential.

The Linux Forge app can restore an active session when you reopen the same
local service port. Its private profile stores the short-lived session in an
HttpOnly cookie. Reopening the app keeps the original expiry. Signing out
revokes the session and clears the cookie before the app shows the sign-in
form. If Forge cannot confirm sign-out, try again when the service is available.
The original configured actor token remains valid for the CLI, HTTP API and MCP;
sign-out does not rotate it.

### Optional: create a browser owner account

This optional owner-account flow is available in current source, not the pinned v0.4.0 CLI. Use a build that includes `--enroll-browser-owner` on a new or existing home when you want a username and password for the dashboard instead of entering an actor token. Stop the Forge service or
foreground process, then start it in an interactive host terminal with the
same home and PostgreSQL settings:

```bash
soulsteads-forge serve --enroll-browser-owner operator
```

`operator` is the explicit existing configured actor name. The command prints
a one-time setup code when the dashboard is ready. Open the dashboard, choose
a username and a password of at least 15 characters, and enter the code under
**Create account**. Sign in using your new credentials. The account has exactly
the permissions of the selected actor, not a new privilege level.

The code expires after 15 minutes or five failed code attempts, and is
invalidated when the process ends. A normal startup never issues a code.
After successful enrollment, start Forge normally; the account persists in its
private admission database and the enrollment command refuses a second
account. If an unused code expires, stop the foreground process and issue a
new code. There is no public registration, password reset, or silent account
replacement. Existing CLI, API and MCP actor credentials remain independent.
Rotating or removing the bound actor credential invalidates this browser
account's access; the independently configured actor-token sign-in remains
available. Back up the private home carefully because it includes the password
verifier. Restoring an older backup restores its account state, but never a
pending code or browser session.

Your workspace starts empty. Follow the [workflow guide](flows.md) to define
work using your own inputs. Use the dashboard to follow runs and schedules.

For a throwaway development exercise instead of installing your workspace,
see the [separate sample workflow](first-workflow.md).
