# Soulsteads Agent Forge

🌐 [English](README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [日本語](README.ja.md) · [Deutsch](README.de.md) · [Bahasa Indonesia](README.id.md) · [Русский](README.ru.md) · [Français](README.fr.md)

![Agent Forge product mark](assets/masthead.svg)

<p align="center">
  <strong>Turn recurring agent work into repeatable workflows. See each run’s results.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="License: Apache 2.0" /></a>
  <a href="docs/support.md#requirements"><img src="https://img.shields.io/badge/Rust-1.97%2B-informational?logo=rust" alt="Requires Rust 1.97 or later" /></a>
  <a href="docs/support.md#tested-preview-path"><img src="https://img.shields.io/badge/status-early%20preview-yellow" alt="Status: early preview" /></a>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="docs/flows.md">Workflow guide</a> ·
  <a href="docs/operations.md">Operations</a> ·
  <a href="docs/recovery.md">Backup and recovery</a> ·
  <a href="docs/guide.md">All guides</a>
</p>

Forge is open-source, self-hosted workflow automation. Define the steps of a recurring job once, run it on demand or on a schedule, and inspect the record of each run. When a step fails or an outside action has an uncertain outcome, you have a record to investigate instead of starting over blindly.

[![Agent Forge starts the release-readiness workflow, opens both completed step outputs in Runs, and shows the final report](docs/images/forge-run-demo.gif)](docs/images/forge-run-demo.gif)

*Run the two-step sample from the dashboard, then inspect each step’s output and the final report in Runs. [Try the sample workflow](docs/first-workflow.md#2-run-a-two-step-workflow) with a separate, empty PostgreSQL database, or [view the static screenshot](docs/images/forge-run-steps.png).*

**For example:** The [Rust PR review example](examples/rust-pr-review/README.md) records the patch identity, the review findings, and their citation checks. A person decides what to do with the report: the example does not approve or merge the PR.

## Why Agent Forge?

Use [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard) to assign tasks, see who owns them, and review submissions. Use Forge to execute the steps of a recurring process and record the result.
The [first-project walkthrough](docs/workboard.md) shows how to attach a Forge run to a Workboard issue for independent review.

- **Define the work once.** Write a workflow with explicit steps and inputs. Run it on demand or on a schedule in your chosen time zone.
- **Inspect the outcome.** Follow a schedule occurrence to its run, read step output, and see where a failure or uncertain effect needs attention.
- **Operate from the interface you prefer.** Use the local web dashboard or CLI, or integrate through the authenticated HTTP API, stdio MCP, or optional Streamable HTTP MCP. They use the same actor permissions.

### What you can do

**Get a release-readiness report every morning.** Define what to check against your own project, set a schedule, and open each run to see the report and the steps behind it.

**Review a Rust patch with a repeatable process.** Use the configured agent to produce findings tied to changed lines, keep them with the run, and inspect the review limitations before acting.

**Find out what stopped instead of starting over blindly.** If a job is interrupted, look at the completed steps first. If it may have changed something in an outside service, check that service before retrying. Forge can show you where the result became uncertain; it cannot undo the change.

**Early preview.** Forge keeps workflow history in a persistent local home
and a dedicated PostgreSQL database. Its dashboard listens only on localhost.

## Quick start

Install the published CLI without cloning or building Forge:

**Linux compatibility** (x86_64)

- **Tested:** Debian 13, Arch Linux and Fedora 45. The Bash installer installed v0.4.0; the v0.5.0 archive was separately verified and its CLI version checked on all three.
- **Requirements:** v0.5.0 needs glibc 2.39 or newer. Use Bash, curl, trusted CA certificates, tar/gzip and standard utilities (diffutils for repeat installs). Running workflows requires a dedicated PostgreSQL database.
- **Omarchy:** Expected to work because it's Arch-based; not directly tested.

```bash
curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash
```

Wait for the installer to report `Installed forge` and the selected stable release tag before continuing. Verify the installed binary reports that release’s version, then add it to this terminal’s PATH:

```bash
"$HOME/.soulsteads/bin/soulsteads-forge" --version
export PATH="$HOME/.soulsteads/bin:$PATH"
```

Then [initialize and start your own workspace](docs/install.md#2-set-up-your-home-and-start-forge).
You'll need a PostgreSQL database dedicated to Forge. Setup gives you a private operator token for the dashboard. Restart with the same home and
database to keep your work and run history.

The setup does not import or run an example, and no other Soulsteads product
or model account is required to start Forge.

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[Install and sign in](docs/install.md) · [Register a user service](docs/install.md#install-a-user-service-on-linux) · [Write a workflow](docs/flows.md)

<a name="how-forge-works"></a>
[Execution and recovery details](docs/first-workflow.md#how-forge-works)

## Documentation

[Use Agent Manager for managed sign-in](docs/manager-sign-in.md)

| I want to… | Start here |
| --- | --- |
| Understand Forge's execution, state, and extension boundaries | [Architecture](docs/ARCHITECTURE.md) |
| Author workflows, pass parameters, or inspect results | [Workflow guide](docs/flows.md) |
| Configure a credential for a specific workflow step | [Workflow credentials](docs/flows.md#workflow-credentials) |
| Configure the service, actor permissions, CLI, API, or MCP | [Operations guide](docs/operations.md) |
| Recover from an interruption, back up a home, or restore it | [Backup and recovery](docs/recovery.md) |
| Connect an agent harness or extend Forge | [Harnesses](docs/harness.md) · [Plugins](docs/plugins.md) · [Agent operating skill](skills/forge-operations/SKILL.md) |
| Check requirements, validate a build, or export source | [Requirements and verification](docs/support.md) · [Source snapshots](docs/source-release.md) |

<a name="debian-package"></a><a name="release-packages"></a>
[Download a release](https://github.com/soulsteads/soulsteads-agent-forge/releases/latest) · [Native archives and Debian packages](docs/first-workflow.md#release-packages) · [Contributing](CONTRIBUTING.md)

*Part of [Soulsteads team agent infrastructure](https://github.com/soulsteads/soulsteads). Forge runs independently; configure each workflow and its agent or other steps yourself.*

### Running without the dashboard

The dashboard is enabled by default when serving Forge. Use `serve --no-web-ui`
or set `SOULSTEADS_WEB_UI=false` (or `0`) to disable browser pages, assets, sign-in/enrollment, desktop launcher, and
browser-only settings while retaining the authenticated HTTP and optional MCP APIs and the separately
configured signed-event preview endpoint.
`true` or `1` enables the default; invalid values are rejected. The flag takes
precedence over the environment. Browser owner enrollment requires the dashboard;
`setup` remains an explicitly interactive browser setup flow.

## License

Licensed under [Apache-2.0](LICENSE). See [third-party licenses](THIRD_PARTY_NOTICES.md) for the dependency inventory.

<!-- Soulsteads project concept and direction: Scott Glover (scottgl@gmail.com). -->
