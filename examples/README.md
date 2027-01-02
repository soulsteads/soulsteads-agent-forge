# Runnable workflow examples

**[Agent Forge](../README.md)**  /  [All guides](../docs/guide.md)

Choose an example to match the behavior you want to test. Importing a definition does not start work, schedule it or authorize new work types.

Each `import.json` is an Agent Forge `forge-definitions/v1` bundle. Use a running Forge instance and an actor that can read, register and execute the listed work types. Start with [the quick start](../README.md#quick-start) if you do not have a Forge home yet.

- [Manager enrollment QA (qualification pending)](manager-qa/README.md) describes a local synthetic comparison of two pinned Manager builds; activation and scheduling remain unqualified.
- **[Release readiness](release-readiness/import.json):** a two-step, no-model example. The second step consumes the first step's output and publishes a named result. It checks the workflow wiring, not whether a real release is ready.
- **[Rust PR reviewer](rust-pr-review/README.md)** ([import JSON](rust-pr-review/import.json)): reviews the Git patch for a pinned PR, returns prioritized findings with file/line citations, and includes a local citation verifier. Requires a configured model; no GitHub write access or executable plugin.
- **[Live model QA](live-qa/README.md)** runs release installs and checks Router and Messaging in Chromium with a local model. Requires a configured Linux worker.

In the dashboard, open **Transfer → Work and schedule definitions**, choose the `import.json` file, leave replacement off, and select **Validate (dry run)**. Check the preview, then select **Import**. These bundles create no schedules and do not start a run.

Run the no-model example from the source checkout:

```sh
soulsteads-forge definitions import examples/release-readiness/import.json --dry-run
soulsteads-forge definitions import examples/release-readiness/import.json
soulsteads-forge workflows run release-readiness --key readiness-demo-1 --wait
```

The `report` output is `Observed: example checklist ready`. Reuse the same key and parameters after an uncertain submission; use a new key for a genuinely new invocation. Open **Workflows** or **Runs** in the dashboard to inspect the saved definition and step evidence.

## Release-readiness report collector

See [the pinned release-readiness collector example](release-readiness-report/README.md) for a configured plugin workflow that collects evidence for one pinned repository revision and release tag.

- [Vela review workflow](vela-review/workflow.json) suggests a review lane locally, then waits for an authorized human approval before its final step. See [local Vela choice setup](../docs/flows.md#optional-local-vela-choice).
