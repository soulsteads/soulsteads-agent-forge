# Team-owned workflow and scheduled receipt reference

This is a **test-only** metadata contract for a future optional team control plane. It does not change Forge's PostgreSQL requirement, register or run a workflow, alter a real schedule, start DBOS, call a provider, read a credential, or authorize a real recipient. A team administrator and verified observation are synthetic fixture inputs, not production authentication.

## Current released and source boundary

The original comparison audited Forge main `706e5566` and official [v0.4.0](https://github.com/soulsteads/soulsteads-agent-forge/releases/tag/v0.4.0) commit `c11f3904`. On the reconciled main baseline `fd10c74d`, the referenced native DBOS configuration, admission, effect, schedule-edit and credential modules are unchanged from that earlier audit; the only difference in the referenced core module is a policy snapshot read helper for backup. This fixture remains separate from the current runtime and released product.

Forge already keeps application/actor-owned definitions, admission and effect receipt metadata locally in SQLite. Native durable execution, queue ownership/checkpoints and firing of schedules use DBOS's PostgreSQL system database. The merged [SQLite execution investigation #97](https://github.com/soulsteads/soulsteads-agent-forge/pull/97) documents the locked upstream DBOS 0.6.0 PostgreSQL-only implementation and an actual released-binary SQLite URL refusal without creating a file or starting a service. The desired SQLite-first default needs an upstream execution prerequisite and separate real backend qualification. This metadata fixture must not be mistaken for a replacement database backend.

| Existing source | Current behavior |
| --- | --- |
| [Core](../../src/core.rs) | Actors have configured capabilities and types (43–69, 374–408). Definitions are owner-scoped and rechecked at dispatch (435–468); schedule context includes home, actor, work and name (89–117). Retained exact schedule context and current actor's authority are checked before handoff (1205–1255); admitted occurrence identity and native schedule listing are actor-scoped (1259–1285, 1342–1356). |
| [DBOS admission](../../src/dbos/admission.rs), [schema](../../src/dbos/admission.sql) | Local SQLite retains scoped invocation identity and submission state; unknown submission and actual effect are distinct. |
| [DBOS runtime](../../src/dbos/mod.rs), [configuration](../../src/dbos/config.rs) | Native PostgreSQL system DB and explicit connection identity, no SQLite native executor. |
| [Schedule editing](../../src/schedule_edit.rs) | Retains authorized prior revisions for already queued occurrences; DBOS owns timing and native schedule state. Ordinary timing edits are not authority replacements. |
| [Effect receipts](../../src/dbos/effects.rs) | Exact invocation/action identity, refuses uncertain replay (47–88); a verified late observation can be retained even if the originating authority expired, but reuse must recheck authority (111–135). Reconciliation requires terminality, settled state, current operator authority and exclusive effect ownership (166–185). |
| [Credential policy](../../src/workflow_credentials.rs) | Operator-configured alias scoped to exact actor (68–84, 238–244). The fixture adds no credentials or authority. |

The existing actor/workflow checks do not constitute named team membership with generation-bound schedule, reviewer, or recipient authorization.

## Run the reference

```sh
python3 tests/test_team_schedule_receipt_contract.py -v
```

Requires only Python 3.10+ and SQLite (standard library). The fixture creates a temporary SQLite file, enables foreign keys and full synchronous commits, closes/reopens the file, and removes it after each test. No installed Forge data is read or modified. Metadata operations use explicit transactions. A pure counter is the only side-effect surrogate; no timer, worker, external action, real review or notification is invoked.

## Proposed minimum semantics

- **Teams and definition ownership:** A unique team ID, not a display name, scopes opaque actors, immutable workflow definition digest and its registering actor/generation. A team-owned definition does not automatically confer execution authority: a fixture authority separately grants exact-work execution and independent review to active role generations.
- **Named schedule:** An immutable authority revision binds one exact team workflow to active executor, independent reviewer and recipient generations, with an explicit decision ID. The same schedule/display names in two teams are distinct. New runtime admission needs all three current grants; a queued occurrence retains the exact original revision and unique due key.
- **Review and receipt:** A queued occurrence requires a separately authenticated synthetic reviewer decision at its original grant before claiming one attempt. Verify the exact task/attempt/team observation; a typed known outcome with new receipt ID is terminal. Unknown never permits another dispatch. A recipient reads only its exact historical bound occurrence using current recipient authorization; permission check and lookup share one transaction.
- **Revocation:** Removing a creator/executor or reviewer/recipient authority denies their unstarted occurrence and stops new admission. A possible in-flight effect becomes Unknown, never a new attempt. Confirmed evidence remains stored, not inherited by a revoked/re-enrolled recipient. The removal of one creator does not transfer a schedule to another person.
- **Explicit replacement:** A team authority must name an active replacement execution grant for the same work, active independent reviewer grant, and explicitly chosen active recipient grant; record a fresh schedule decision and revision. Preserve old generation bindings, fence old unstarted occurrences, and do not transplant a previously admitted due key. This specific authority-transfer proposal is not a change to Forge's ordinary timing-edit semantics. A new due occurrence under the new revision is its own explicitly authorized admission.
- **Recovery:** With the synthetic lifecycle owner stopped exclusively, an unacknowledged Attempting row becomes Unknown. A live-owner reset or reconciliation is refused. An exact, still-authorized independent reviewer can record explicit known evidence for the historical attempt without dispatching an effect, even if its original executor was removed. A reviewer re-enrolled at a new generation cannot reconcile an old occurrence. Separately authorized operator reconciliation of revoked historical reviewer grants is a future design, not implicit transfer.

## Acceptance coverage and limits

The actual reference tests exercise two teams with identical display labels and local IDs, same-team wrong recipient/reviewer, immutable definitions and scoped explicit replacement, duplicate admission and receipt alias refusal, real SQLite reopen, explicit review and typed exact evidence, unknown and known-not-applied outcomes without replay, creator removal and replacement only with an explicit new grant and recipient, reviewer re-enrollment/unknown reconciliation refusal, recipient revocation, and confirmed evidence preservation.

This is not actual Forge actor authentication, schedule firing, DBOS queue/worker exclusivity, PostgreSQL or SQLite execution parity, external exactly-once behavior, process-kill/power-loss recovery, provider readback, or delivery to a real user. The shared in-process lifecycle guard is only fixture evidence; production reconciliation must establish actual exclusive effect ownership and stopped prior execution. Existing product authority, grants and effect locks remain unchanged. Keep separate real integration, DBOS recovery, provider-specific settlement, browser, and multiuser qualification gates before production use.
