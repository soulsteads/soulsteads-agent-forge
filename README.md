# Soulsteads Agent Forge

![Agent Forge product mark](assets/masthead.svg)

<p align="center">
  <strong>Run recurring workflows on your own machine. See exactly what happened.</strong>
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

## Why Agent Forge?

Use Forge when a job needs to run repeatedly and you want more than a scheduler log. Forge gives operators and teams a record of each run: what started it, which steps finished, and what each step returned.

Use [Agent Workboard](https://github.com/soulsteads/soulsteads-agent-workboard) to assign tasks, see who owns them, and review submissions. Use Forge to run a process repeatedly, such as collecting a daily status report, and inspect the result of each step.

- **Define the work once.** Write a workflow with explicit steps and inputs. Run it on demand or on a schedule in your chosen time zone.
- **Inspect the outcome.** Follow a schedule occurrence to its run, read step output, and see where a failure or uncertain effect needs attention.
- **Operate from the interface you prefer.** Use the local web dashboard or CLI, or integrate through the authenticated HTTP API, stdio MCP, or optional Streamable HTTP MCP. They use the same actor permissions.

### See it in action

**Get a release-readiness report every morning.** In the included demo, one step collects a sample input and the next turns it into a report. Schedule it once, then open a run to see the report and the steps behind it. This is a sample checklist, not a real release gate.

**Review a Rust patch without asking an agent to do the same setup each time.** The [Rust PR review example](examples/rust-pr-review/README.md) uses a configured agent and checks that its findings cite changed lines. Keep the review output with the run so a person can decide which findings to act on.

**Find out what stopped instead of starting over blindly.** If a job is interrupted, look at the completed steps first. If it may have changed something in an outside service, check that service before retrying. Forge can show you where the result became uncertain; it cannot undo the change.

**Early preview.** Forge targets Linux, requires PostgreSQL, and listens on loopback only. The example below needs no model, provider key, harness, or plugin.

[![Agent Forge Workflows view showing the two release-readiness steps, a daily schedule, and a successful run](docs/images/forge-dashboard.png)](docs/images/forge-dashboard.png)

*The Workflows view showing the quick-start example, its daily schedule, and a successful manual run.*

## Quick start

On Linux x86-64, [check the prerequisites](docs/first-workflow.md#start-with-one-bash-script) and create a dedicated, empty PostgreSQL database. Set `FORGE_DATABASE_URL` privately in your shell to its connection URL. The script uses that database for a disposable demo. Keep the URL out of your shell history and logs.

Run this command in the same shell.

```bash
(set -o pipefail; curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash -s -- --empty-database)
```

The script starts Forge and runs the two-step release-readiness example once. Open the printed dashboard URL and choose **Runs** to inspect the report.

[![Agent Forge desktop run details: two completed steps and the final report](docs/images/forge-run-steps.png)](docs/images/forge-run-steps.png)

*In the Runs view, you can see what each step returned and the final report from the same successful run.*

To run the example daily, [connect the CLI to the demo](docs/first-workflow.md#use-the-running-demo) and [create a schedule](docs/first-workflow.md#3-put-it-on-a-schedule).

<a name="1-install-and-start-forge"></a><a name="2-run-a-two-step-workflow"></a><a name="3-put-it-on-a-schedule"></a>
<a name="start-with-one-bash-script"></a><a name="manual-setup-from-source"></a>
[Bash setup](docs/first-workflow.md#start-with-one-bash-script) · [Manual setup from source](docs/first-workflow.md#manual-setup-from-source)

<a name="how-forge-works"></a>
[Execution and recovery details](docs/first-workflow.md#how-forge-works)

## Documentation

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

## License

Licensed under [Apache-2.0](LICENSE). See [third-party licenses](THIRD_PARTY_NOTICES.md) for the dependency inventory.
