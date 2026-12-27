# SQLite-first Forge execution: compatibility and qualification plan

**Status: investigation, not implemented.** Forge still requires a dedicated
PostgreSQL database for durable execution. The desired Soulsteads install
experience is local SQLite by default, with PostgreSQL an explicit choice.
Forge is an exception until that experience can preserve its recovery contract.
Do not change the installer, service defaults, or existing databases based on
this document.

## Why Forge is different

Forge already keeps its application records in SQLite. Moving those records
to SQLite is not the missing work.

| Store today | Responsibility |
| --- | --- |
| Private SQLite admission store | Actor-owned work definitions, immutable invocation identities, submission and projection metadata, effect intents and receipts, audit and other Forge records. |
| DBOS system database in PostgreSQL | Workflow and step checkpoints, queue claims, execution ownership, native schedules, recovery and workflow results. |

One service owns the home and both stores. Multiple actors can use that
service; giving each actor separate access and history is not the same as
running multiple executors. See [Architecture](ARCHITECTURE.md) and
[Recovery and backup](recovery.md).

Replacing the DBOS URL with a SQLite filename would not give Forge a durable
SQLite executor. An admission record cannot recover a missing native
checkpoint, establish that an external effect completed, or recreate a native
schedule firing safely.

## Compatibility evidence

This investigation examined Forge main at
[f10fad1](https://github.com/soulsteads/soulsteads-agent-forge/commit/f10fad150aef1a01b49a3ae4dde4721b686d5b33)
and the **exact locked upstream Rust DBOS 0.6.0** source distribution. The
findings were rechecked against Forge main
[706e5566](https://github.com/soulsteads/soulsteads-agent-forge/commit/706e55666cde828106518766c8b2696a761a68bc):
the same DBOS lockfile checksum, PostgreSQL runtime and bootstrap, private
SQLite application store, and PostgreSQL backup contract remain unchanged.
The
[official crate archive](https://static.crates.io/crates/dbos/dbos-0.6.0.crate)
matched its Cargo.lock SHA-256
`52002b63cc5090beac80d464aa659e1332b93e20ce6ae4756a9cd3c8e1d57488`.
Its packaged VCS metadata identifies upstream commit
[d4bdb1a](https://github.com/dbos-inc/dbos-transact-rust/tree/d4bdb1a6024b79f86f298c023a8b490bb1e0515b).

| Evidence | Consequence |
| --- | --- |
| Forge [Cargo manifest](../Cargo.toml) pins DBOS 0.6.0 with `engine`, `macros`, and `runtime-tokio`; SQLx 0.9.0 selects PostgreSQL. Forge separately uses bundled rusqlite 0.30.0 with backup support. | These are independent stores; adding a SQLite SQLx feature would not change the execution backend. |
| The pinned [upstream manifest](https://github.com/dbos-inc/dbos-transact-rust/blob/d4bdb1a6024b79f86f298c023a8b490bb1e0515b/crates/dbos/Cargo.toml) always selects SQLx PostgreSQL. Runtime features choose the async runtime, not a storage backend. | There is no SQLite feature to enable. |
| Upstream's [system database trait](https://github.com/dbos-inc/dbos-transact-rust/blob/d4bdb1a6024b79f86f298c023a8b490bb1e0515b/crates/dbos/src/sysdb/mod.rs) anticipates additional implementations. The packaged source has only [PostgresSystemDatabase](https://github.com/dbos-inc/dbos-transact-rust/blob/d4bdb1a6024b79f86f298c023a8b490bb1e0515b/crates/dbos/src/sysdb/postgres.rs), including its PostgreSQL-compatible dialect handling. | An abstraction is not a shipped SQLite implementation. Queue claims, transaction semantics, durable step identity, native schedule operations and notifications still need a real supported backend. |
| Both engine and client connect through the private [upstream connection implementation](https://github.com/dbos-inc/dbos-transact-rust/blob/d4bdb1a6024b79f86f298c023a8b490bb1e0515b/crates/dbos/src/connection.rs), which constructs PostgresSystemDatabase directly. The public [configuration](https://github.com/dbos-inc/dbos-transact-rust/blob/d4bdb1a6024b79f86f298c023a8b490bb1e0515b/crates/dbos/src/config.rs) configures a URL, not a backend factory. | Implementing the trait in Forge alone would not make the current SDK launch or client use it. A supported upstream execution and client entrypoint is required. |
| Forge's [runtime configuration](../src/dbos/config.rs) accepts only explicit PostgreSQL URLs, and [startup](../src/dbos/mod.rs) uses the PostgreSQL bootstrap before validating native queues and admitted backlog. [Backup and restore](../src/backup.rs) use PostgreSQL utilities and identity binding. | Forge's backend selection, migration, identity, startup, diagnostics and backup interfaces would also need deliberate changes. |

The pinned upstream [README](https://github.com/dbos-inc/dbos-transact-rust/blob/d4bdb1a6024b79f86f298c023a8b490bb1e0515b/README.md)
describes PostgreSQL-based durable execution and identifies Rust 0.6 as
pre-production. This is a finding about the pinned Rust version, not a claim
about other SDK languages or a later upstream release.

A local release check separately downloaded the published Linux x86_64
Forge v0.4.0 archive, verified SHA-256
`9100dfbe1f1452fe43e4f156d0d1dc4954677692df93dd9eb91b008a48003e4c`
against the pinned installer, and ran the extracted CLI in a disposable home.
`init` created only the private configuration. Passing a synthetic
`sqlite://` URL to `doctor --offline --json` returned exit 1 and a failed
database check: “an explicit PostgreSQL database URL is required”.
The proposed SQLite file was not created; the home file inventory and
configuration SHA-256 were unchanged. No service or database was started.
This verifies refusal in the published binary, not native SQLite execution.

**Conclusion:** no supported SQLite execution backend is available through
this pinned Rust SDK. No scheduler, ad-hoc checkpoint mechanism, driver
substitution, implicit embedded PostgreSQL daemon or alternate engine should
be introduced as a workaround. Keep the current PostgreSQL requirement
explicit until upstream support and Forge qualification exist.

## Target design and implementation order

1. **Upstream prerequisite.** Obtain an explicitly supported SQLite system
   database implementation and public constructor/configuration for both the
   DBOS executor and client. Review its exact release, lockfile, license and
   storage guarantees separately. Do not use an unreleased or incompatible
   SDK as a default. Prove real DBOS checkpoints, native schedules and restart
   recovery using a temporary SQLite file and no external service.
2. **Explicit backend seam.** Only after that prerequisite, separate Forge's
   existing PostgreSQL-specific connection setup, identity binding, native
   DBOS bootstrap, diagnostics and backup mechanism behind backend-aware
   configuration. The same Forge admission, execution handlers, actor policy,
   and effect fencing must remain authoritative. Use explicit backend
   selection, never fallback from one backend to another. Existing homes
   stay bound to their backend; a refused or unavailable database is not an
   invitation to create an empty replacement.
3. **Local SQLite preview.** Qualify a new private owner-controlled local
   filesystem home with SQLite execution and admission state. Keep one
   executor per home, separate actor identities, bounded concurrent
   requests, and safe writer coordination; no network filesystem or shared
   database-file deployment is implied. Define consistent snapshot/restore
   semantics covering both stores even if both are SQLite. Do not just copy
   live database files while writes are in flight.
4. **Default switch.** Only after the acceptance matrix below passes, make
   fresh user/system setups SQLite-first and allow explicit PostgreSQL
   selection. Update installers, services, headless and web setup, diagnostics,
   packaging and guides together. Do not auto-convert or overwrite existing
   PostgreSQL homes; cross-backend migration would require its own reviewed
   export/import and recovery qualification.

## Acceptance matrix before a default change

Every case must use an actual installed candidate or real DBOS-backed Forge
process, disposable files, independent actor credentials, and local synthetic
effects. Record commit, binary hash, backend, platform, expected and observed
results, and retained run/effect/checkpoint IDs. Run equivalent regressions on
PostgreSQL so its explicit option remains supported.

| Scenario | Pass criteria |
| --- | --- |
| Fresh SQLite-only install and first run | A new private home initializes, starts and completes an ordinary two-step workflow without PostgreSQL packages, daemon, URL, credentials or traffic. The result and durable steps are inspectable after restart. |
| Explicit PostgreSQL selection | Existing qualified startup, native queues and workflow results continue to work; invalid or unavailable PostgreSQL does not create SQLite state or silently change the backend. |
| Two authorized actors and independent sessions | Two identities can submit and read their own history from CLI, MCP and dashboard; another actor's private work, schedules and receipts cannot be read or altered. Revoked authority is refused at execution/readback, not silently inherited. |
| Concurrent admission and queue claims | Same request identity is admitted/executed once; changed input under the same key is refused. Distinct permitted runs respect queue capacity, and contention neither drops work nor creates duplicate execution. |
| Checkpoint and restart | Stop/crash after a completed deterministic step, then reopen the same store; the same run ID resumes from the completed checkpoint and retains the same output. Repeated request or recovery does not execute an already checkpointed operation again. |
| Native scheduling | A real due tick admits at most one deterministic run; manual trigger has a distinct identity; pause/resume/delete and process restart preserve retained occurrence history. Unconfirmed handoff resolves the actual admission rather than dispatching a second run. |
| External effect uncertainty | Interrupt after intent and before receipt, and after confirmed receipt but before publication. Uncertain effects are fenced and require independent reconciliation; retained successful receipts never trigger an automatic resend. Cancellation fences subsequent calls without claiming to undo an active external operation. |
| Exclusive executor and identity | A second process cannot open the same home as an executor. Wrong backend/path, mismatched identity, missing/corrupt state and unsupported schema are refused without initializing a substitute or replaying unknown work. |
| Coherent backup and restore | For stopped and online supported modes, create a consistent archive while activity is occurring as appropriate. Restore to a separate new home, verify definitions, native schedules, run IDs, checkpoints and effect receipts, and refuse incomplete/corrupt archives. Never launch restored and original executors concurrently. |
| Startup reconciliation and diagnostics | Missing workflow with a submitted admission is reported for recovery, not replayed; orphan native workflow is not executed on Forge's behalf. Doctor identifies actual backend and failure without secrets or state mutation. |
| Linux and macOS packaging | Actual fresh standalone package, user service or foreground setup, restart, backup and ordinary first result pass on supported Linux/macOS architectures. SQLite state remains private on a local filesystem. Container replacement retains the intended store and private state. |

Existing qualification provides useful PostgreSQL baseline cases in
[scripts/qualify_flows.py](../scripts/qualify_flows.py),
[scripts/qualify_m3.py](../scripts/qualify_m3.py),
[scripts/qualify_network.py](../scripts/qualify_network.py),
[scripts/qualify_recovery.py](../scripts/qualify_recovery.py),
[scripts/qualify_effects.py](../scripts/qualify_effects.py),
[scripts/qualify_backup.py](../scripts/qualify_backup.py) and
[scripts/qualify_upgrade.py](../scripts/qualify_upgrade.py). Adapt their fixtures
to both supported backends when available; their current PostgreSQL-only
success is not SQLite execution proof.

No SQLite-native execution test can pass against the present pinned API, and
no new SQL backend, scheduler or default change is included in this plan.
