# Recovery and backup

**[Agent Forge](../README.md)**  /  [All guides](guide.md)

**Goal:** recover durable work without launching a competing executor or replaying uncertain external effects. Keep the original home and database as a coherent backup, then verify the restored copy before allowing new work.

**On this page:** [Offline backup](#offline-backup) · [Explicit restore](#explicit-restore) · [Failed or uncertain work](#failed-or-uncertain-work) · [Verify a restored home](#verify-a-restored-home) · [Supported upgrades](#supported-upgrades) · [Diagnosing with doctor](#diagnosing-with-doctor) · [Online backup consistency and lost runs](#online-backup-consistency-and-lost-runs)

Back up the **Forge home and its dedicated PostgreSQL database together**. The home contains configuration, local admissions, and effect receipts; PostgreSQL contains DBOS execution state. An offline backup requires Forge to be stopped. If you need to keep the source running during backup, use the [online backup command](#online-backup-consistency-and-lost-runs).

Never run a restored executor alongside its source. Both retain the same workflow, schedule, and external-effect identities.

## Offline backup

Leave PostgreSQL running and stop Forge. Point Forge at the source database (`FORGE_DATABASE_URL`, `--database-url`, or the home's `database` configuration; see [Configuration](operations.md#configuration)), then run:

```sh
soulsteads-forge --home "$FORGE_HOME" backup ./forge-backup
```

The destination must not exist and must be outside the source home. Its parent must exist. The command holds the same exclusive home lock used by the service, validates the source's sealed database identity and SQLite admission store, copies the private home, and saves a custom-format dump of its exact DBOS schema. A manifest records file digests. Configuration, prompts, outputs, receipts, and credentials in the home remain private operational data.

Harness workspace regular files are copied with private permissions, preserving bytes but not original modes. Workspace symlinks, special files, and entries that cannot be opened are skipped rather than followed. The known native `result.txt` output is also normalized. Other state must satisfy strict private-file checks. Compare required artifacts and invocation journals against a retained inventory; a successful backup does not promise to include every filesystem entry. Files outside Forge home, including an optional Home controller's configuration, journal and receipt, need their own recovery procedure.

The PostgreSQL client tools on `PATH` must match the server's major version. Connection fields come from the explicit database URL, with inherited `PG*` settings removed. Passwords are passed through the child environment rather than command arguments. Backup supports standard libpq URL options; native-driver-specific aliases must be replaced with their standard equivalents.

A failed backup retains an `INCOMPLETE` marker and is not accepted for restoration. Do not remove that marker to manufacture a complete backup.

## Explicit restore

Provide a new, nonexistent home path and an empty dedicated database on the same PostgreSQL major version. Resolve the destination database the same way (for example `FORGE_DATABASE_URL`) before running:

```sh
soulsteads-forge --home ./restored-home restore ./forge-backup
```

The archive preserves the home's layout. Check what will move before restoring:

- **Required inside the home:** `state`, `outputs`, `effect_locks`, `harness`, `plugins`, `dbos_identity`, and `dbos_admission`. Backup refuses an outside path for any of these instead of creating a partial archive.
- **Not included:** `cache`, unfinished installs in `plugins/staging`, and files outside the home. Backup reports external `logs` or `cache` paths; preserve external files separately if you need them.
- **Installed plugins:** releases are copied with the home and registry rows with the admission store. Backup refuses changed release bytes. Restore rechecks each manifest digest and restores read-only release permissions.

Restore reads `paths` from the archived `config.json`; relative paths now resolve against the new home. Database resolution is the same as for `serve`. **An archived literal `database.url` still points at the source.** Select the empty destination explicitly, preferably through a private `FORGE_DATABASE_URL`. If the archived config uses `database.url_env`, supply the destination through that named variable instead.

Restore verifies the manifest, validates SQLite identity and integrity, copies and verifies the home, and stages a verified private database dump. PostgreSQL restoration uses one transaction. The destination home is sealed to its exact new path and database before the completion marker is cleared. The archive is preserved.

Restore does not start work. Inspect actor authority and model/plugin configuration before running `serve`. Starting the restored service can resume pending DBOS work and future scheduled occurrences. A wrong database or copied home path is refused by the identity seal.

For a recovery qualification that must not dispatch new work, pause every user schedule through the public service before stopping the source. Confirm the archived/restored schedules remain paused and inspect pending work before starting the restored executor. Forge's internal submission-maintenance schedule is separate from user schedules and must remain active; it reconciles admission metadata. Restore does not automatically pause schedules or cancel pending work. Keep the source stopped until the restored executor and its children have closed.

An interrupted restore retains `.restore-incomplete`; initialization and service startup refuse that home. Preserve it for diagnosis, and repeat restoration into another fresh home/database from the verified archive. Do not remove the marker or identity seal to bypass recovery checks. Qualify a real restored run before relying on a backup.

## Failed or uncertain work

After process loss, native DBOS resumes checkpoints. Forge reconciles admissions using the original workflow IDs, avoiding a second execution engine. An external intent without a verified receipt is uncertain and cannot be resent automatically. Cancellation, timeout, and local process death do not establish provider quiescence.

Use **Overview → Needs attention**, `soulsteads-forge doctor`, or
`soulsteads-forge runs search --status RECOVERY_REQUIRED`. These views find your
actor's outstanding recovery records independently of recent ordinary failures.
Follow the filtered Runs link or `--before` cursor for older results. If the
read is incomplete or unavailable, an empty list does not establish that there
is nothing to reconcile.

Inspect the run and provider independently. Once the operation has settled, an authorized operator can reconcile through the dashboard or `forge_reconcile` with a decision, evidence note, and explicit `settled: true`:

- `completed` records the verified result and permanently prohibits a fresh-effect retry.
- `not_applied` records evidence that the action did not occur and permits an explicit linked retry with its own key.
- This linked-retry exception does not apply to workflows: a workflow with any external-effect history remains ineligible for retry, even after an effect is reconciled as `not_applied`. Inspect its retained receipts; see [Durability and effect evidence](flows.md#durability-and-effect-evidence).

Neither decision reopens the original invocation for dispatch. A locally active effect lock blocks reconciliation. Preserve receipts and history; do not edit databases, resume/fork workflows directly, or evade uncertainty by submitting a new manual key.

## Verify a restored home

Before resuming schedules, compare the restored definitions, schedule state, run IDs, checkpoints, outputs and effect receipts against the backup inventory. Use the CLI, dashboard or MCP under the original actor policy. A restored `RECOVERY_REQUIRED` attempt still needs independent evidence; a missing output does not prove a call did not happen. Do not submit new work or change a request key to test whether a past effect happened.

## Supported upgrades

Use this order for a compatible-home upgrade:

1. Pause user schedules and inspect pending work and uncertain effects. Stop the source service and its owned children.
2. Take an offline backup with the old installed binary. Preserve the archive and inventory.
3. To qualify on an isolated copy, use the public `restore` command with a new home and empty database, inspect policy, stop the old binary and start the candidate against the copy. A restored copy has a new binding; never copy or edit identity files to bypass it.
4. Stop the isolated restored candidate and confirm its process and owned children have closed before restarting the original home. Never run both executors. For a compatible schema, install the reviewed new binary and restart the original stopped home with its existing database. Use matching PostgreSQL major/client tools.
5. Compare definitions, scheduled intent, run IDs, checkpoints, admissions and effect receipts. Replay only a retained completed request key after verifying effects. A new request key is new work.

The current admission database uses application ID `0x46444231`; the backup and
invocation envelope formats are version 1. There is no general schema-version
conversion command. Startup validates identity and creates absent Forge extension
tables with `CREATE TABLE IF NOT EXISTS`; DBOS owns its PostgreSQL initialization.
An older binary's home with the same schema qualifies as a **compatible-home
restart**, not a schema migration. Unsupported formats, identity mismatches and
incomplete backups must not be hand-edited to pass validation. PostgreSQL-to-SQLite
conversion is not supported. Preserve the original home/backup unchanged and keep
its executor stopped while inspecting the restored copy.

## Diagnosing with doctor

Before and after any recovery, `soulsteads-forge doctor` (read-only; see [operations](operations.md#doctor)) reports lost runs (an admission without a native workflow), orphan native workflows, runs in `RECOVERY_REQUIRED`, definitions that no longer validate and broken plugin releases, with the exact next command. It works with the service stopped (`--offline`) for the database and home checks.

## Online backup consistency and lost runs

An online backup (`backups start`, MCP `forge_backup_start`) takes one consistent cut: the admission store's single writer is held across **both** the PostgreSQL dump and the copy of the home, so no admission, submission confirmation, receipt or audit write commits in between. New admissions therefore pause for the duration of the dump (typically seconds; bounded at 300 seconds, after which the backup is aborted and admissions resume). A submission acknowledged by PostgreSQL after the dump began is recorded in the copied store as not yet confirmed, and the submission bridge confirms it idempotently after a restore.

Restore and every service start compare admissions with native workflows to detect lost or inconsistent execution state.

| Evidence | What Forge does | Operator action |
| --- | --- | --- |
| A submitted admission has no native workflow | Marks it `RECOVERY_REQUIRED` with a reachable reconcile action; never replays it. | Use evidence to reconcile. Cancel is refused because there is nothing to cancel. |
| Evidence confirms completion | `runs reconcile ID --decision completed --settled --note ... [--output FILE]` settles it as `SUCCESS`. | Retain the evidence and output. |
| Evidence confirms no effect | `not_applied` settles it as `ERROR`. | An explicit linked `runs retry` becomes possible. |
| Native workflow has no Forge admission | Reports audit action `orphan_native_workflow` and a startup line; does not run it on Forge's behalf. | Examine the inconsistent state. |

Missing workflows can come from an older backup, a database restored from a different point or manual damage. Do not assume a missing workflow means no effect.