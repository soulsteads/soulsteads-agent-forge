# Architecture

**[Agent Forge](../README.md)**  /  [All guides](guide.md)

Use this guide to understand which service owns the run, how callers reach it under distinct actor identities, and why recovery and effect receipts matter.

**On this page:** [Many agents, one execution owner](#many-agents-one-execution-owner) · [Components and ownership](#components-and-ownership) · [A representative lifecycle](#a-representative-lifecycle) · [Extension boundary and operator cautions](#extension-boundary-and-operator-cautions)

Soulsteads Agent Forge is a native Rust service for admitting, executing, scheduling, and inspecting work. The design goal is for authorized agents on different machines to use the same Forge service at the same time. A shared service does not mean shared credentials or unrestricted access to each other's work. Forge owns the durable run lifecycle; agents use its interfaces rather than accessing its databases directly.

## Many agents, one execution owner

**Supported topology today.** Multiple callers can submit and inspect work through the same Forge service, each under its configured actor identity and permissions. Forge listens on loopback; agents on other machines can reach it through an operator-configured [authenticating proxy](operations.md#serve-mcp-over-https). The proxy preserves the caller's bearer credential so Forge can apply its own policy. Admitted runs share the home's DBOS work queue, so simultaneous requests do not imply that every run starts immediately. For example, two agents can submit work at the same time and track their own runs while DBOS queues any work beyond the configured capacity.

**What is not supported today.** Distributing the agents does not distribute Forge's executor. One active Forge service owns a home and its paired DBOS/PostgreSQL execution state. Running multiple Forge servers against that same home or execution database is not a supported way to add capacity or failover.

```mermaid
flowchart TD
  A[Remote agent A] --> Proxy[Authenticating proxy]
  B[Remote agent B] --> Proxy
  Proxy --> API[Forge HTTP API or HTTP MCP on loopback]
  Local[Local CLI, stdio MCP, or dashboard] --> API
  API --> Core[Forge: actor policy and work admission]
  Core --> SQLite[(SQLite admissions and receipts)]
  Core --> DBOS[DBOS work queue and schedules]
  DBOS --> PG[(PostgreSQL execution state)]
  DBOS --> Ext[Configured models, harnesses, and plugins]
```

## Components and ownership

The `soulsteads-forge` binary separates offline home operations from client operations in [`src/main.rs`](../src/main.rs). `serve` resolves the private home, policy, paths, and database configuration, then constructs the runtime and HTTP router in [`src/server.rs`](../src/server.rs). The dashboard is compiled into the executable; it is not a second backend or a filesystem-hosted web application. Its API requests, CLI client requests, and MCP requests all reach the same `Core` operation boundary. The HTTP service uses a bearer token to identify the actor. Core checks what the actor is allowed to do and applies work-type grants to operations that require them ([`src/server.rs`](../src/server.rs), [`src/core.rs`](../src/core.rs)).

There are two durable stores with separate responsibilities. DBOS, backed by PostgreSQL, owns native workflow execution, checkpoints, queueing, and native schedules. Forge's private SQLite admission store records immutable invocation envelopes, submitted/projection metadata, effect receipts, work definitions, and audit-oriented domain records; it is explicitly not a second execution engine ([`src/dbos/admission.rs`](../src/dbos/admission.rs), [`docs/reference.md`](reference.md)). The runtime validates a fixed queue topology, registers the two Forge workflow handlers, and holds an exclusive home lock and home/database identity seal before DBOS can recover work ([`src/dbos/mod.rs`](../src/dbos/mod.rs), [`src/server.rs`](../src/server.rs)).

Work definitions are immutable, actor-owned records. A workflow is a sequential, bounded graph of declared actions and data references; an agent is a configured model loop with explicitly named tools. Model endpoints, runner profiles, plugins, credentials, and actor authority come from operator configuration, not from submitted definitions. The detailed structural and tool-loop rules are in [`docs/flows.md`](flows.md) and the execution code is split across [`src/workflows.rs`](../src/workflows.rs), [`src/flow_runtime.rs`](../src/flow_runtime.rs), and [`src/flow_effects.rs`](../src/flow_effects.rs).

## A representative lifecycle

A manual caller supplies a work ID and request key. Core validates the current actor, enabled immutable definition, and parameter shape, then derives one canonical invocation identity. The admission store accepts that exact envelope once; the submission bridge hands the same identity to DBOS and reads it back before treating submission as confirmed. Reusing the same key with changed parameters or action identity is refused rather than becoming a new run. A schedule follows the same path: a native due occurrence derives a deterministic per-tick key, and its handoff admits at most one Forge run.

```mermaid
sequenceDiagram
  participant Caller as CLI, API, MCP, or dashboard
  participant Core
  participant Store as SQLite admission store
  participant DBOS as DBOS/PostgreSQL
  participant External as configured action
  Caller->>Core: run(work, request key, params)
  Core->>Store: admit immutable envelope
  Core->>DBOS: submit same derived run ID
  DBOS->>DBOS: durable checkpoints and schedule handoff
  DBOS->>External: authorized action with effect key
  External-->>DBOS: result or uncertain outcome
  DBOS->>Store: receipt or unresolved effect record
  Caller->>Core: inspect, cancel, retry, or reconcile
```

Within a DBOS workflow, deterministic actions, model rounds, and tool calls have separate checkpoints. Before an external action, Forge records an effect intent keyed to the admitted identity and resolved action; a completed receipt can be reused only after verification. A crash, timeout, or cancellation around an outbound call leaves an uncertain effect rather than authorizing an automatic resend. After independent provider evidence, an authorized operator can reconcile it as completed or not applied. This is the boundary implemented in [`src/dbos/effects.rs`](../src/dbos/effects.rs); [recovery guidance](recovery.md) explains the operational procedure.

On startup, Forge reconciles the submission metadata with native workflows and reports rather than blindly runs mismatches. Native workflows without an admission are reported; admissions lacking their native workflow become `RECOVERY_REQUIRED`. DBOS can resume valid pending checkpoints, but Forge fences uncertain external effects. Backups pair the Forge home and its dedicated PostgreSQL database; a restored executor must not run alongside the source because the identities and effect keys overlap ([`docs/recovery.md`](recovery.md)).

## Extension boundary and operator cautions

Configured executable plugins and installed manifest plugins are trusted local code, not sandboxed extensions. Installed plugins are staged, digest-verified, made read-only, then explicitly enabled; their jobs and workflows are materialized into normal Forge work and DBOS schedules. Plugin calls inside a workflow inherit the checkpoint/effect path. By contrast, direct plugin CLI, API, and MCP calls are audited and contained but are not DBOS-journaled, so a mutating plugin must supply its own idempotency. See [`docs/plugins.md`](plugins.md), [`src/plugin.rs`](../src/plugin.rs), and [`src/plugin_registry.rs`](../src/plugin_registry.rs).

An operator might also mistake admission, schedule creation, or a DBOS checkpoint for proof that an external operation completed. They are not: inspect the run and receipts, and reconcile uncertain effects with provider evidence. Likewise, pausing or deleting a schedule does not erase retained occurrence history, and restoring a home does not automatically pause schedules. Finally, an optional model, harness, MCP endpoint, or plugin is not installed or granted by a work definition; it must already be explicitly configured and authorized. These limits keep the execution owner, authority decision, and recovery record in one inspectable local system.
