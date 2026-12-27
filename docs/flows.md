# Workflows and tool-using agents

**[Agent Forge](../README.md)**  /  [All guides](guide.md)

Use a workflow for a planned sequence of steps, or an agent for a model-directed tool loop. Start with one small work item, then inspect the recorded output before adding schedules or external effects.

**On this page:** [Deterministic data flow](#deterministic-data-flow) · [Workflow credentials](#workflow-credentials) · [Real agent tool loops](#real-agent-tool-loops) · [Parameters, schedules and control](#parameters-schedules-and-control) · [Reading workflow results](#reading-workflow-results) · [Durability and effect evidence](#durability-and-effect-evidence)

Choose a `workflow` when you can specify the steps and how data moves between them. Choose an `agent` when a configured model needs to decide which permitted tools to call. Both use immutable work definitions and can run on demand or on a native DBOS schedule. The dashboard, CLI, HTTP API, and MCP use the same actor policy.

The actor needs access to the top-level work type and every nested work type it uses. New operator homes include `workflow` and `agent`, but never install or grant plugins automatically. Operators configure model aliases and trusted executables; a work definition cannot supply new endpoints, paths, credentials, actors, or tool permissions.

## Deterministic data flow

Start with [`report.json` in the quick start](../README.md#2-run-a-two-step-workflow). The first step, `produce`, reads `/params/task`. The second, `consume`, declares `needs: ["produce"]` and reads its output. To author the same definition in the dashboard, select `workflow` and enter the JSON object's `input`.

`{"$ref":"/params/task"}` preserves the referenced JSON type. `${/steps/produce/output/text}` interpolates a JSON Pointer into a string. Scalars use their textual value; objects and arrays use JSON text. Referenced output is data and is never evaluated again as a template. The only reference roots are `/params` and `/steps/ID/output`; a step can read only earlier steps listed in its `needs`. The final output mapping can read all completed steps. Missing paths and invalid resolved input schemas fail before the corresponding action.

Actions can be inline `echo`, `fail`, configured `model`, configured `plugin.*`, `agent`, or nested `workflow` definitions. A reusable named action is `{"work_id":"reviewer","params":{"task":{"$ref":"/steps/produce/output/text"}}}`. Named work must belong to the same actor and remain enabled. Its immutable definition and configured destinations are bound into admission. For inline nested agents/workflows, `action.input.params` is the explicit boundary for parent references; child prompts and steps use the child's fresh parameter/step context. Named ordinary leaves render their authored input once against the passed parameters. Model-selected tool arguments are always literal JSON.

A workflow returns `{"steps":{"produce":{"output":...},"consume":{"output":...}},"output":...}`. Without an output mapping, `output` is the last step's output. All actions run sequentially in authored order; dependencies constrain data access. Unsupported gates, foreach, arbitrary expressions, failure-continuation rules, shell scripts, or legacy reference fields are rejected. Explicit executable plugins remain the extension boundary.

## Workflow credentials

`credential_check` sends a Bearer-authenticated `GET` to a fixed, operator-configured
URL and returns only its successful HTTP status, for example `{"status":200}`.
Use it for a single read-only check, not for publishing, arbitrary HTTP, feeding a
response body into a workflow, or authenticating an agent or plugin. A grant
names one actor, immutable workflow ID, and direct step ID. The workflow supplies
only a literal alias. Request URLs, headers, a body, and template substitutions
are not accepted from work definitions or invocation parameters.

Use a dedicated Forge home with no configured or installed executable plugins
and no native harness runners. Forge refuses to combine them with workflow grants
in the same home. Run the service under an OS account trusted with the credentials;
systemd credentials are **not** isolated from other processes of that same user
or from root. Use a separate service account if other same-user workloads are not
trusted. Homes without grants keep their existing execution behavior; Forge never
passes `CREDENTIALS_DIRECTORY` to executable plugins.

While Forge is stopped, add `credential_check` to the intended actor's `types`
in the private `config.json`. Add an operator-managed `workflow_credentials`
object (this example assumes an existing actor named `operator`):

```json
{
  "release-read": {
    "actor": "operator",
    "work_id": "release-readiness",
    "step_id": "check-api",
    "url": "https://api.example.com/release/status"
  }
}
```

The object above is the **value of** `workflow_credentials`. Each key is also the
systemd credential ID. The URL must use HTTPS with normal certificate validation,
or HTTP to the literal loopback addresses `127.0.0.1` or `[::1]` for a trusted
local endpoint. User info, query strings, fragments, proxies, redirects, and HTTP
retries are not used. Loopback HTTP trusts whichever process binds the configured
port; use it only for a trusted local service. Choose a read-only, narrowly scoped
token for the endpoint. Keep secrets out of the URL path as well: the URL is part
of the grant metadata retained in backups.

Keep both the encrypted files and the systemd credential directory outside the
Forge home, including through bind mounts or alternate paths. Never put the
encrypted files in the repository. For a systemd user service named
`soulsteads-forge`, one way to provision an encrypted file
without putting the token in a command argument or shell history is:

```sh
install -d -m 700 "$HOME/.config/agent-forge-credentials"
systemd-ask-password 'Release API bearer token' |
  systemd-creds encrypt --user --name=release-read - \
    "$HOME/.config/agent-forge-credentials/release-read.cred"
systemctl --user edit agent-forge.service
```

Add the following drop-in, substituting the actual absolute encrypted-file path
(only a path, never a token). Start or restart the service to load it:

```ini
[Service]
LoadCredentialEncrypted=release-read:/absolute/private/path/release-read.cred
```

Save this definition as `release-readiness.json`:

```json
{
  "type": "workflow",
  "input": {
    "steps": [
      {"id": "check-api", "action": {"type": "credential_check", "input": {"credential": "release-read"}}}
    ]
  }
}
```

```sh
soulsteads-forge workflows create release-readiness --file release-readiness.json
soulsteads-forge workflows run release-readiness --key first-check --wait
```

The same grant is enforced when the run starts manually or from a schedule. A
missing file or mismatched grant fails before the outbound request. Audit records
identify the actor, run, step and alias; the credential and response body never
enter run output, workflow exports, or normal Forge backups. A non-success status
or transport failure stops the step; Forge retains the standard unresolved effect
receipt rather than automatically replaying the request. For rotation, replace
the encrypted file safely and restart the unit. For revocation, disable the token
at the upstream service, remove the grant and systemd binding, and restart Forge.
Forge backup and restore preserve grants, not credentials: arrange separate
reprovisioning through the issuer. Encrypted systemd files may be bound to the
original account and host.

## Real agent tool loops

An operator might configure `plugin.lookup` with an input schema accepting a `query` string. An agent definition can then be:

```json
{
  "type": "agent",
  "input": {
    "model": "local",
    "instructions": "Use the lookup tool for evidence. Return a JSON object with a supported summary.",
    "prompt": "Investigate ${/params/task}",
    "params": {"task": "the current status"},
    "tools": [{"name": "lookup", "type": "plugin.lookup"}],
    "max_rounds": 4,
    "max_tool_calls": 8,
    "output_schema": {
      "type": "object",
      "properties": {"summary": {"type": "string"}},
      "required": ["summary"],
      "additionalProperties": false
    }
  }
}
```

Register it as `reviewer`, run it directly, schedule it, or reference it from a workflow action. The model must support OpenAI-compatible function tool calls. The host offers only the explicitly named configured plugins. Every returned name, call ID and JSON argument object is validated before dispatch; the actor must still have execution permission for the agent, model and actual plugin. Duplicate IDs, unknown tools, malformed arguments, schema violations and exhausted budgets stop the flow without dispatching those calls.

Each tool result is sent back with its original tool-call ID. The next model round sees retained assistant/tool history. A final answer returns `text`, optional parsed `json`, served `model`, actual `rounds`, tool-call input/output evidence and `messages`. When `output_schema` is present, final text must parse as JSON and validate. Schema references must remain local; remote schema fetches and `$id` rebasing are refused.

Defaults are no tools, at most 8 model rounds and 32 tool calls. Explicit bounds can lower those maxima. A model asking for more tools on its final permitted round fails before those tools execute. No hidden cloud fallback, autonomous tool installation, prompt repair or automatic effect retry occurs.

## Parameters, schedules and control

```sh
printf '%s\n' '{"task":"new evidence"}' > params.json
soulsteads-forge work run report --key report-request-1 --params params.json
soulsteads-forge runs inspect ACTUAL_RUN_ID
soulsteads-forge schedules create daily-report --work-id report --cron '0 9 * * *' --tz America/Chicago --params params.json
soulsteads-forge schedules list
```

`--params -` reads one JSON object from stdin. Explicit values shallowly override definition defaults. The canonical `run` and `schedule` API/MCP methods accept the same optional `params` object; the dashboard has corresponding JSON fields. Parameter bytes are stored immutably and digest-bound to admission. Reusing a request key with different parameters is refused. Nonempty invocation parameters require a root workflow or agent; ordinary root leaves keep their existing behavior.

Use the canonical schedule name returned by Forge for pause, resume and delete. To verify an actual due run and terminal output:

- CLI: `soulsteads-forge schedules occurrences NAME`
- MCP: `forge_schedule_occurrences`
- API: `schedule_occurrences` with `name` and optional `limit` (1–100)

| Field | Meaning |
| --- | --- |
| `occurrence_id` | Native firing identity: `sched-NAME-TIME` for a due tick; `sched-NAME-trigger-TIME` for a manual trigger in current source. |
| `scheduled_time` | Due time |
| `handoff` | Native firing handoff status |
| `run_id` | String ID of the single admitted run; at most one per occurrence. `null` means no admission exists, for example refusal before admission or not-yet-admitted handoff. |
| `run` | Separate bounded object summarizing the admitted run’s status and output, or `null` when no run was admitted. |

Readback resolves a run from deterministic admission identity, not the handoff acknowledgement. A failed or in-progress handoff after admission still reports the run that maintenance submits and executes. Retained native firings and admissions survive restart, pause and delete. Reading needs `read` authority and is scoped to the schedule's own actor. Creating a schedule or admitting a run does not prove completion.

## Reading workflow results

`inspect` (CLI `runs show RUN_ID --json`, MCP `forge_inspect`) adds `type`, `actions` (`cancel`/`retry`/`reconcile` currently applicable to the status; the service still re-checks every request) and, for workflows, `workflow.steps[]` in authored order with `state` (`completed`, `failed`, `running`, `pending`, `not_reached`, `cancelled`, `unknown`), timing, bounded `output`, and `reason` for the failing step, plus `workflow.failure {location, step, index, reason}`. Reasons are value-free: a step location such as `root/step:consume` and a fixed cause such as `input reference failed: flow reference target is missing` or `explicit flow failure`. A step is `completed` only with a recorded output or published workflow result. `failed` and `not_reached` are asserted only from compatible evidence (an error checkpoint or a located refusal consistent with the native checkpoints); a step with a recorded checkpoint is never `not_reached`. When the checkpoints and refusal audit are missing or contradict each other, the affected steps are `unknown`, `workflow.uncertain` is true, and `failure.location` is `unknown` with no step, the refusal details listed as `unverified_refusals`, and a pointer to the raw native checkpoints and audit; `failure.contradicted` marks a located failure that other native evidence conflicts with.

Invalid definitions are refused before storage with the authored step position and ID, for example `invalid flow definition: step 2 (consume): needs must contain unique earlier step IDs`. `validate` (CLI `workflows validate --file F`, MCP `forge_validate`) runs exactly the registration checks without storing anything.

`runs` (CLI `runs search`, MCP `forge_runs`) searches the actor's own runs newest first with optional `work_id`, `status` and `limit` (1–100, default 25). Each page scans at most 500 admissions; continue with the returned `next_before` cursor. Entries carry the run summary, `type`, `failure` and `actions`.

## Durability and effect evidence

Orchestration runs in the native DBOS workflow body. Every deterministic action, model round and tool call has a stable separate DBOS checkpoint. Echo delays use native durable sleep outside the action step. No parent waits for a child queued behind it; all flows share the existing two-slot native queue.

Each external call has its own immutable effect identity, resolved action/destination digest, intent, receipt and output. Use readback at the level you need:

| Inspect | How |
| --- | --- |
| Work definition | `work show ID` (MCP `forge_work`, API `work`) |
| Run overview | `runs inspect RUN_ID` shows bounded summaries, final output, exact effect IDs and recent audit history (up to 100 entries). Nested definition, parameter, step-output, effect-action and effect-output values larger than 2048 bytes are summarized as `{summary:true,bytes,preview}`. |
| One effect | `runs inspect RUN_ID --effect-id EFFECT_ID` (MCP/API `inspect` parameter `effect_id`) |
| One native step | `runs inspect RUN_ID --step-id NUMBER` (MCP/API `inspect` parameter `step_id`) |

Effect and step selectors are mutually exclusive; selected responses carry run identity/status plus the selected effect or step, without duplicating the entire transcript. Completed checkpoints replay from DBOS and publication verifies retained receipts and current authority. A crash during an external call leaves uncertainty and prevents automatic resend. Cancellation persistently fences future flow calls but cannot undo an active external operation. A completed receipt remains even when cancellation prevents normal publication.

An authorized operator can record settled provider evidence:

```sh
soulsteads-forge runs reconcile RUN_ID --effect-id EFFECT_ID --decision completed --note 'Provider receipt verified after settlement' --settled --output verified-output.json
```

Use `not-applied` only with explicit provider evidence that no operation occurred. An omitted selector is allowed only when exactly one unresolved flow effect exists. Reconciliation records the exact effect decision and permanently fences the parent; it does not resume a cached native failure or change that terminal execution into success. This MVP refuses linked retries of any flow with external-effect history, including completed and reconciled calls. Native recovery of interrupted pending workflows remains supported. This deliberate limit avoids redoing earlier operations when a later action fails.

Bounds: 32 steps per workflow, nested depth 4 beyond the root, and a total budget of 64 authored nodes plus model turns and tool calls. Strings are at most 64 KiB; runtime context is at most 1 MiB. These are safety limits, not performance claims. The pinned DBOS Rust SDK remains pre-production; qualification applies to the tested paths, configured model and fixtures.

## Optional local Vela choice

A `vela_choice` workflow step asks a trusted local Vela service to choose among 2–12 **literal, author-defined** IDs. It returns only the allowed ID and a confidence value. It is data for later, already-authorized workflow steps; it cannot approve an approval gate, grant permissions, select a plugin or executable, or change the workflow. Forge stops the workflow before later steps if Vela abstains. Unavailable, incompatible, malformed or timed-out responses fail the step; Forge never automatically repeats an unresolved call. Cancellation fences result publication and later steps. Inspect the exact effect receipt before deciding how to reconcile an uncertain call.

This feature is off by default. A host operator must explicitly grant `vela_choice` in the intended actor's `types` in the private `config.json`, without changing that actor's other grants. The operator must also enable the local service and choose its port. In **Settings**, set `vela.enabled` to `true` and, if needed, `vela.port` to the trusted local port (default `8080`), then have the operator restart Forge. An actor with `configure` permission can use the same API through the CLI:

```sh
soulsteads-forge settings set vela.port 8080
soulsteads-forge settings set vela.enabled true
```

The service is always contacted at `127.0.0.1` on the host-granted port; a workflow author cannot supply a URL or port. Only the explicit `state` and choice descriptions are sent to the local Vela service. The resolved input and result are also retained in the actor-scoped run evidence. Do not include secrets or sensitive content you would not want in that service or run history.

In the workflow builder choose **Load Vela review example**, or use [the JSON example](../examples/vela-review/workflow.json):

```sh
soulsteads-forge workflows validate --file examples/vela-review/workflow.json
soulsteads-forge workflows create vela-review --file examples/vela-review/workflow.json
soulsteads-forge workflows run vela-review --key example-review
soulsteads-forge approvals list --state pending
```

The example suggests a review lane, then waits at an ordinary human approval gate. Only an authorized owner can approve or reject that gate. Its final, pre-authorized echo step uses the selected lane after approval. A rejected or timed-out gate fails the run. Review the authored task and choices before registration; the model's suggestion is not evidence that a change is safe.

`state` is nonempty text of at most 8192 UTF-8 bytes and may refer to workflow parameters or earlier permitted outputs. Each choice has a unique ID of 1–48 ASCII letters, digits or underscores and a literal, nonempty description of at most 512 bytes. `timeout_ms` is optional (100–12000; default 8000). The configured Vela service and its primary model must already be ready. Forge does not start or modify that service.
