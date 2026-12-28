"""Test-only SQLite reference for named team schedule/receipt metadata.

No Forge runtime, DBOS, workflow/scheduler, host/credential access, or external
effect. Fixture authority and grants are synthetic, not public authentication.
"""
from contextlib import contextmanager
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
import sqlite3
import tempfile
import threading
import unittest


SCHEMA = """
CREATE TABLE IF NOT EXISTS team (
    id TEXT PRIMARY KEY, label TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS grant_epoch (
    team TEXT NOT NULL REFERENCES team(id), actor TEXT NOT NULL, label TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('define','execute','review','receive')),
    generation INTEGER NOT NULL CHECK(generation>0), active INTEGER NOT NULL CHECK(active IN(0,1)),
    PRIMARY KEY(team,actor,role,generation)
);
CREATE UNIQUE INDEX IF NOT EXISTS active_epoch ON grant_epoch(team,actor,role) WHERE active=1;
CREATE TABLE IF NOT EXISTS workflow_definition (
    team TEXT NOT NULL, work TEXT NOT NULL, label TEXT NOT NULL, digest TEXT NOT NULL,
    creator TEXT NOT NULL, creator_generation INTEGER NOT NULL,
    creator_role TEXT NOT NULL DEFAULT 'define' CHECK(creator_role='define'),
    PRIMARY KEY(team,work),
    FOREIGN KEY(team,creator,creator_role,creator_generation)
        REFERENCES grant_epoch(team,actor,role,generation)
);
CREATE TABLE IF NOT EXISTS workflow_grant (
    team TEXT NOT NULL, work TEXT NOT NULL, actor TEXT NOT NULL,
    generation INTEGER NOT NULL, role TEXT NOT NULL CHECK(role IN ('execute','review')),
    PRIMARY KEY(team,work,actor,generation,role),
    FOREIGN KEY(team,work) REFERENCES workflow_definition(team,work),
    FOREIGN KEY(team,actor,role,generation) REFERENCES grant_epoch(team,actor,role,generation)
);
CREATE TABLE IF NOT EXISTS schedule (
    team TEXT NOT NULL REFERENCES team(id), schedule TEXT NOT NULL, label TEXT NOT NULL,
    current_revision INTEGER NOT NULL, PRIMARY KEY(team,schedule)
);
CREATE TABLE IF NOT EXISTS schedule_revision (
    team TEXT NOT NULL, schedule TEXT NOT NULL, revision INTEGER NOT NULL CHECK(revision>0),
    work TEXT NOT NULL, decision TEXT NOT NULL,
    PRIMARY KEY(team,schedule,revision), UNIQUE(team,decision),
    FOREIGN KEY(team,schedule) REFERENCES schedule(team,schedule),
    FOREIGN KEY(team,work) REFERENCES workflow_definition(team,work)
);
CREATE TABLE IF NOT EXISTS schedule_grant (
    team TEXT NOT NULL, schedule TEXT NOT NULL, revision INTEGER NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('execute','review','receive')),
    actor TEXT NOT NULL, generation INTEGER NOT NULL,
    PRIMARY KEY(team,schedule,revision,role),
    FOREIGN KEY(team,schedule,revision) REFERENCES schedule_revision(team,schedule,revision),
    FOREIGN KEY(team,actor,role,generation) REFERENCES grant_epoch(team,actor,role,generation)
);
CREATE TABLE IF NOT EXISTS occurrence (
    team TEXT NOT NULL, occurrence TEXT NOT NULL, schedule TEXT NOT NULL,
    revision INTEGER NOT NULL, due_key TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('queued','denied','attempting','unknown','confirmed','not_applied')),
    attempt TEXT,
    PRIMARY KEY(team,occurrence), UNIQUE(team,schedule,due_key), UNIQUE(team,attempt),
    UNIQUE(team,occurrence,attempt),
    FOREIGN KEY(team,schedule,revision) REFERENCES schedule_revision(team,schedule,revision),
    CHECK((state IN ('queued','denied') AND attempt IS NULL) OR
          (state IN ('attempting','unknown','confirmed','not_applied') AND attempt IS NOT NULL))
);
CREATE TABLE IF NOT EXISTS review (
    team TEXT NOT NULL, occurrence TEXT NOT NULL, reviewer TEXT NOT NULL,
    generation INTEGER NOT NULL, role TEXT NOT NULL DEFAULT 'review' CHECK(role='review'),
    decision TEXT NOT NULL,
    PRIMARY KEY(team,occurrence), UNIQUE(team,decision),
    FOREIGN KEY(team,occurrence) REFERENCES occurrence(team,occurrence),
    FOREIGN KEY(team,reviewer,role,generation) REFERENCES grant_epoch(team,actor,role,generation)
);
CREATE TABLE IF NOT EXISTS effect_receipt (
    team TEXT NOT NULL, occurrence TEXT NOT NULL, attempt TEXT NOT NULL, receipt TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK(outcome IN ('confirmed','not_applied')),
    PRIMARY KEY(team,occurrence), UNIQUE(team,receipt),
    FOREIGN KEY(team,occurrence,attempt) REFERENCES occurrence(team,occurrence,attempt)
);
CREATE TABLE IF NOT EXISTS occurrence_event (
    seq INTEGER PRIMARY KEY, team TEXT NOT NULL, occurrence TEXT NOT NULL,
    state TEXT NOT NULL, FOREIGN KEY(team,occurrence) REFERENCES occurrence(team,occurrence)
);
"""


@dataclass(frozen=True)
class FixtureAuthority:
    """Trusted synthetic team administrator, never accepted from HTTP."""
    team: str


@dataclass(frozen=True)
class Scope:
    team: str
    actor: str
    role: str
    generation: int


class Refused(Exception):
    pass


class Outcome(Enum):
    CONFIRMED = "confirmed"
    UNKNOWN = "unknown"
    NOT_APPLIED = "not_applied"


@dataclass(frozen=True)
class VerifiedObservation:
    """Synthetic verified readback; no actual provider receipt is obtained."""
    team: str
    occurrence: str
    attempt: str
    outcome: Outcome
    receipt: str | None = None


class Lifecycle:
    """Shared in-process fixture guard, not process-level DBOS ownership."""
    def __init__(self):
        self.lock = threading.RLock()
        self.active = True

    @contextmanager
    def running(self):
        with self.lock:
            if not self.active:
                raise Refused("fixture owner stopped")
            yield

    @contextmanager
    def stopped(self):
        with self.lock:
            if self.active:
                raise Refused("prior fixture owner must be stopped")
            yield

    def stop(self):
        with self.lock:
            self.active = False

    def start(self):
        with self.lock:
            self.active = True


class Ledger:
    def __init__(self, path, lifecycle):
        self.db = sqlite3.connect(path, isolation_level=None)
        self.db.execute("PRAGMA foreign_keys=ON")
        self.db.execute("PRAGMA synchronous=FULL")
        self.db.executescript(SCHEMA)
        self.lifecycle = lifecycle

    def close(self):
        self.db.close()

    @contextmanager
    def tx(self):
        self.db.execute("BEGIN IMMEDIATE")
        try:
            yield
        except BaseException:
            self.db.rollback()
            raise
        else:
            self.db.commit()

    def one(self, sql, params=()):
        return self.db.execute(sql, params).fetchone()

    def admin_team(self, authority):
        if not isinstance(authority, FixtureAuthority):
            raise Refused("wrong team authority")
        return authority.team

    def admin(self, authority, team):
        if self.admin_team(authority) != team:
            raise Refused("wrong team authority")

    def create_team(self, authority, label):
        team = self.admin_team(authority)
        with self.tx():
            self.db.execute("INSERT INTO team VALUES (?,?)", (team, label))

    def grant(self, authority, actor, role, label):
        team = self.admin_team(authority)
        with self.tx():
            old = self.one(
                """SELECT generation,active FROM grant_epoch WHERE team=? AND actor=? AND role=?
                   ORDER BY generation DESC LIMIT 1""", (team, actor, role))
            if old and old[1]:
                raise Refused("active grant already exists")
            generation = old[0] + 1 if old else 1
            self.db.execute("INSERT INTO grant_epoch VALUES (?,?,?,?,?,1)",
                            (team, actor, label, role, generation))
            return Scope(team, actor, role, generation)

    def live(self, scope):
        return self.one(
            """SELECT 1 FROM grant_epoch WHERE team=? AND actor=? AND role=?
               AND generation=? AND active=1""",
            (scope.team, scope.actor, scope.role, scope.generation)) is not None

    def require(self, scope, role):
        if scope.role != role or not self.live(scope):
            raise Refused("inactive or wrong grant")

    def revoke(self, authority, scope):
        self.admin(authority, scope.team)
        with self.tx():
            self._revoke(scope)

    def revoke_actor(self, authority, actor):
        """Explicit fixture owner removes all currently live roles atomically."""
        team = self.admin_team(authority)
        with self.tx():
            scopes = [Scope(team, actor, role, generation) for role, generation in
                      self.db.execute(
                          "SELECT role,generation FROM grant_epoch WHERE team=? AND actor=? AND active=1",
                          (team, actor))]
            if not scopes:
                raise Refused("actor has no live authority")
            for scope in scopes:
                self._revoke(scope)

    def _revoke(self, scope):
        self.require(scope, scope.role)
        self.db.execute(
            """UPDATE grant_epoch SET active=0 WHERE team=? AND actor=?
               AND role=? AND generation=?""",
            (scope.team, scope.actor, scope.role, scope.generation))
        rows = self.db.execute(
            """SELECT o.occurrence,o.state FROM occurrence o
               JOIN schedule_grant g USING(team,schedule,revision)
               WHERE o.team=? AND g.actor=? AND g.role=? AND g.generation=?
               AND o.state IN ('queued','attempting')""",
            (scope.team, scope.actor, scope.role, scope.generation)).fetchall()
        for occurrence, state in rows:
            self.transition(scope.team, occurrence, "denied" if state == "queued" else "unknown")

    def register(self, owner, work, label, digest):
        with self.tx():
            self.require(owner, "define")
            if len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
                raise Refused("invalid fixture definition digest")
            previous = self.one(
                """SELECT label,digest,creator,creator_generation FROM workflow_definition
                   WHERE team=? AND work=?""", (owner.team, work))
            wanted = (label, digest, owner.actor, owner.generation)
            if previous and previous != wanted:
                raise Refused("definition already registered and immutable")
            if not previous:
                self.db.execute(
                    """INSERT INTO workflow_definition(team,work,label,digest,creator,creator_generation)
                       VALUES (?,?,?,?,?,?)""", (owner.team, work, *wanted))

    def workflow_permission(self, authority, work, principal):
        self.admin(authority, principal.team)
        with self.tx():
            if principal.role not in ("execute", "review"):
                raise Refused("not a workflow grant")
            self.require(principal, principal.role)
            if not self.one("SELECT 1 FROM workflow_definition WHERE team=? AND work=?",
                            (authority.team, work)):
                raise Refused("missing scoped definition")
            self.db.execute("INSERT INTO workflow_grant VALUES (?,?,?,?,?)",
                            (authority.team, work, principal.actor,
                             principal.generation, principal.role))

    def require_work(self, scope, work, role):
        self.require(scope, role)
        if not self.one(
            """SELECT 1 FROM workflow_grant WHERE team=? AND work=? AND actor=?
               AND generation=? AND role=?""",
            (scope.team, work, scope.actor, scope.generation, role)):
            raise Refused("no explicit scoped workflow grant")

    def revise(self, authority, schedule, label, work, expected_revision,
               executor, reviewer, recipient, decision):
        """Create or explicitly replace future schedule authority, not a runtime edit."""
        team = self.admin_team(authority)
        with self.tx():
            if any(p.team != team for p in (executor, reviewer, recipient)):
                raise Refused("cross-team schedule binding")
            if executor.actor == reviewer.actor:
                raise Refused("reviewer must be independent")
            self.require_work(executor, work, "execute")
            self.require_work(reviewer, work, "review")
            self.require(recipient, "receive")
            old = self.one("SELECT label,current_revision FROM schedule WHERE team=? AND schedule=?",
                           (team, schedule))
            if old and (old != (label, expected_revision) or self.one(
                """SELECT work FROM schedule_revision WHERE team=? AND schedule=? AND revision=?""",
                (team, schedule, expected_revision)) != (work,)):
                raise Refused("stale or different schedule definition")
            if not old and expected_revision != 0:
                raise Refused("schedule not created")
            revision = expected_revision + 1
            if self.one("SELECT 1 FROM schedule_revision WHERE team=? AND decision=?", (team, decision)):
                raise Refused("decision already used")
            if not old:
                self.db.execute("INSERT INTO schedule VALUES (?,?,?,?)", (team, schedule, label, revision))
            else:
                # This is exceptional authority replacement, not a timing edit.
                # Old unstarted admissions are fenced, not transplanted. Any
                # started effect is preserved as uncertain, never replayed.
                rows = self.db.execute(
                    """SELECT occurrence,state FROM occurrence WHERE team=? AND schedule=?
                       AND revision=? AND state IN ('queued','attempting')""",
                    (team, schedule, expected_revision)).fetchall()
                for occurrence, state in rows:
                    self.transition(team, occurrence, "denied" if state == "queued" else "unknown")
                self.db.execute(
                    "UPDATE schedule SET current_revision=? WHERE team=? AND schedule=?",
                    (revision, team, schedule))
            self.db.execute("INSERT INTO schedule_revision VALUES (?,?,?,?,?)",
                            (team, schedule, revision, work, decision))
            for p in (executor, reviewer, recipient):
                self.db.execute("INSERT INTO schedule_grant VALUES (?,?,?,?,?,?)",
                                (team, schedule, revision, p.role, p.actor, p.generation))
            return revision

    def scopes(self, team, schedule, revision):
        return {role: Scope(team, actor, role, generation) for role, actor, generation in
                self.db.execute(
                    """SELECT role,actor,generation FROM schedule_grant WHERE team=?
                       AND schedule=? AND revision=?""", (team, schedule, revision))}

    def active_schedule(self, team, schedule):
        row = self.one("""SELECT s.current_revision,r.work FROM schedule s
                       JOIN schedule_revision r ON r.team=s.team AND r.schedule=s.schedule
                       AND r.revision=s.current_revision WHERE s.team=? AND s.schedule=?""",
                       (team, schedule))
        if row is None:
            raise Refused("missing scoped schedule")
        revision, work = row
        grants = self.scopes(team, schedule, revision)
        if set(grants) != {"execute", "review", "receive"}:
            raise Refused("incomplete scope")
        self.require_work(grants["execute"], work, "execute")
        self.require_work(grants["review"], work, "review")
        self.require(grants["receive"], "receive")
        return revision, grants

    def transition(self, team, occurrence, target):
        self.db.execute("UPDATE occurrence SET state=? WHERE team=? AND occurrence=?",
                        (target, team, occurrence))
        self.db.execute("INSERT INTO occurrence_event(team,occurrence,state) VALUES (?,?,?)",
                        (team, occurrence, target))

    def admit(self, executor, schedule, due, occurrence):
        """Metadata admission for an explicitly supplied due identifier; not a scheduler."""
        with self.lifecycle.running(), self.tx():
            revision, grants = self.active_schedule(executor.team, schedule)
            if grants["execute"] != executor:
                raise Refused("not the current scheduled executor")
            prior = self.one(
                """SELECT occurrence,revision FROM occurrence WHERE team=? AND schedule=? AND due_key=?""",
                (executor.team, schedule, due))
            if prior:
                if prior != (occurrence, revision):
                    raise Refused("due key already bound to older or different occurrence")
                return occurrence
            if self.one("SELECT 1 FROM occurrence WHERE team=? AND occurrence=?",
                        (executor.team, occurrence)):
                raise Refused("occurrence identity already bound")
            self.db.execute("INSERT INTO occurrence VALUES (?,?,?,?,?,'queued',NULL)",
                            (executor.team, occurrence, schedule, revision, due))
            self.transition(executor.team, occurrence, "queued")
            return occurrence

    def occurrence(self, scope, occurrence, role, require_current=False):
        self.require(scope, role)
        row = self.one(
            """SELECT schedule,revision,state,attempt FROM occurrence WHERE team=? AND occurrence=?""",
            (scope.team, occurrence))
        if row is None:
            raise Refused("missing scoped occurrence")
        schedule, revision, state, attempt = row
        if self.scopes(scope.team, schedule, revision).get(role) != scope:
            raise Refused("wrong historical occurrence grant")
        if require_current:
            current, _ = self.active_schedule(scope.team, schedule)
            if current != revision:
                raise Refused("old schedule revision")
        return state, attempt

    def approve(self, reviewer, occurrence, decision):
        with self.tx():
            state, _ = self.occurrence(reviewer, occurrence, "review", require_current=True)
            if state != "queued":
                raise Refused("review only queued occurrence")
            prior = self.one("SELECT reviewer,generation,decision FROM review WHERE team=? AND occurrence=?",
                             (reviewer.team, occurrence))
            binding = (reviewer.actor, reviewer.generation, decision)
            if prior and prior != binding:
                raise Refused("review decision immutable")
            if not prior:
                self.db.execute(
                    """INSERT INTO review(team,occurrence,reviewer,generation,decision)
                       VALUES (?,?,?,?,?)""", (reviewer.team, occurrence, *binding))

    def begin(self, executor, occurrence, attempt):
        with self.lifecycle.running(), self.tx():
            state, _ = self.occurrence(executor, occurrence, "execute", require_current=True)
            if state != "queued":
                return False
            if not self.one("SELECT 1 FROM review WHERE team=? AND occurrence=?",
                            (executor.team, occurrence)):
                raise Refused("independent review required")
            if not attempt or self.one("SELECT 1 FROM occurrence WHERE team=? AND attempt=?",
                                       (executor.team, attempt)):
                raise Refused("attempt already bound")
            # Update attempt and state together to satisfy durable invariant.
            self.db.execute(
                "UPDATE occurrence SET attempt=?,state='attempting' WHERE team=? AND occurrence=?",
                (attempt, executor.team, occurrence))
            self.transition(executor.team, occurrence, "attempting")
            return True  # caller may increment PURE synthetic counter only

    def settle(self, scope, occurrence, attempt, observation):
        if not isinstance(observation, VerifiedObservation) or (
            observation.team, observation.occurrence, observation.attempt
        ) != (scope.team, occurrence, attempt):
            raise Refused("wrong exact synthetic observation")
        if observation.outcome is Outcome.UNKNOWN:
            if observation.receipt is not None:
                raise Refused("unknown cannot carry known receipt")
            self.transition(scope.team, occurrence, "unknown")
            return
        if observation.outcome not in (Outcome.CONFIRMED, Outcome.NOT_APPLIED) or not observation.receipt:
            raise Refused("typed known evidence required")
        if self.one("SELECT 1 FROM effect_receipt WHERE team=? AND receipt=?",
                    (scope.team, observation.receipt)):
            raise Refused("receipt already bound")
        self.db.execute("INSERT INTO effect_receipt VALUES (?,?,?,?,?)",
                        (scope.team, occurrence, attempt, observation.receipt, observation.outcome.value))
        self.transition(scope.team, occurrence, observation.outcome.value)

    def observe(self, executor, occurrence, observation):
        with self.lifecycle.running(), self.tx():
            state, attempt = self.occurrence(executor, occurrence, "execute", require_current=True)
            if state != "attempting":
                raise Refused("not active exact attempt")
            self.settle(executor, occurrence, attempt, observation)

    def reconcile(self, reviewer, occurrence, observation):
        """Independent explicit scoped known readback; never dispatches."""
        with self.lifecycle.stopped(), self.tx():
            state, attempt = self.occurrence(reviewer, occurrence, "review")
            if state != "unknown" or not isinstance(observation, VerifiedObservation) or (
                    observation.outcome is Outcome.UNKNOWN):
                raise Refused("exact unknown effect and known evidence required")
            if not self.one(
                """SELECT 1 FROM review WHERE team=? AND occurrence=? AND reviewer=? AND generation=?""",
                (reviewer.team, occurrence, reviewer.actor, reviewer.generation)):
                raise Refused("wrong historical review grant")
            self.settle(reviewer, occurrence, attempt, observation)

    def recover_stopped(self):
        # No attempt is reset while the synthetic owner is live.
        with self.lifecycle.stopped(), self.tx():
            rows = self.db.execute("SELECT team,occurrence FROM occurrence WHERE state='attempting'").fetchall()
            for team, occurrence in rows:
                self.transition(team, occurrence, "unknown")

    def receipt(self, recipient, occurrence):
        # Scope check and row read in the same transaction.
        with self.tx():
            state, attempt = self.occurrence(recipient, occurrence, "receive")
            return state, attempt, self.one(
                """SELECT receipt,outcome FROM effect_receipt WHERE team=? AND occurrence=?""",
                (recipient.team, occurrence))

    def events(self, team, occurrence):
        """Fixture-only trusted history inspector, not a production read path."""
        return [r[0] for r in self.db.execute(
            """SELECT state FROM occurrence_event WHERE team=? AND occurrence=? ORDER BY seq""",
            (team, occurrence))]


class ScheduleContract(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = Path(self.tmp.name) / "metadata.sqlite3"
        self.lifecycle = Lifecycle()
        self.l = Ledger(self.path, self.lifecycle)
        self.addCleanup(lambda: self.l.close())
        self.alpha = FixtureAuthority("alpha")
        self.beta = FixtureAuthority("beta")
        self.a = self.setup_team(self.alpha)
        self.b = self.setup_team(self.beta)
        self.effects = 0

    def setup_team(self, admin):
        self.l.create_team(admin, "Same team label")
        owner = self.l.grant(admin, "creator", "define", "Operator")
        execute = self.l.grant(admin, "creator", "execute", "Operator")
        reviewer = self.l.grant(admin, "reviewer", "review", "Operator")
        recipient = self.l.grant(admin, "recipient", "receive", "Operator")
        self.l.register(owner, "work", "Same workflow label", "a" * 64)
        self.l.workflow_permission(admin, "work", execute)
        self.l.workflow_permission(admin, "work", reviewer)
        self.l.revise(admin, "daily", "Same schedule label", "work", 0,
                      execute, reviewer, recipient, "schedule-v1")
        return execute, reviewer, recipient

    def restart(self):
        self.lifecycle.stop()
        self.l.close()
        self.l = Ledger(self.path, self.lifecycle)
        self.l.recover_stopped()
        self.lifecycle.start()

    def prepare(self, scopes=None, due="due-1", occurrence="occ-1"):
        execute, reviewer, _ = scopes or self.a
        self.l.admit(execute, "daily", due, occurrence)
        self.l.approve(reviewer, occurrence, "review-" + occurrence)

    def reconcile_stopped(self, reviewer, occurrence, observation):
        self.lifecycle.stop()
        try:
            self.l.reconcile(reviewer, occurrence, observation)
        finally:
            self.lifecycle.start()

    def observation(self, scopes=None, occurrence="occ-1", attempt="try-1",
                    outcome=Outcome.CONFIRMED, receipt="receipt-1"):
        execute, _, _ = scopes or self.a
        return VerifiedObservation(execute.team, occurrence, attempt, outcome, receipt)

    def test_ordinary_scope_cannot_administrate_fixture(self):
        ordinary = self.a[0]
        self.prepare()
        operations = (
            ("create team", lambda: self.l.create_team(ordinary, "ordinary")),
            ("grant", lambda: self.l.grant(ordinary, "extra", "receive", "Operator")),
            ("revise", lambda: self.l.revise(
                ordinary, "daily", "Same schedule label", "work", 1,
                *self.a, "ordinary-revision")),
            ("revoke actor", lambda: self.l.revoke_actor(ordinary, self.a[2].actor)),
            ("workflow permission", lambda: self.l.workflow_permission(
                ordinary, "work", self.a[1])),
            ("revoke", lambda: self.l.revoke(ordinary, self.a[1])),
        )
        for name, operation in operations:
            with self.subTest(operation=name):
                before = tuple(self.l.db.iterdump())
                with self.assertRaises(Refused):
                    operation()
                self.assertEqual(tuple(self.l.db.iterdump()), before)

    def test_fixture_authority_can_still_administrate(self):
        separate = FixtureAuthority("gamma")
        self.l.create_team(separate, "New team")
        granted = self.l.grant(separate, "extra", "receive", "Operator")
        self.assertTrue(self.l.live(granted))
        self.l.revoke_actor(separate, granted.actor)
        self.assertFalse(self.l.live(granted))
        self.prepare()
        self.l.revise(self.alpha, "daily", "Same schedule label", "work", 1,
                      *self.a, "owner-revision")
        self.assertEqual(self.l.receipt(self.a[2], "occ-1"), ("denied", None, None))

    def test_two_teams_same_labels_and_ids_have_separate_positive_controls(self):
        self.prepare(self.a)
        with self.assertRaises(Refused):
            self.l.receipt(self.b[2], "occ-1")
        with self.assertRaises(Refused):
            self.l.approve(self.b[1], "occ-1", "foreign")
        with self.assertRaises(Refused):
            self.l.revise(self.alpha, "daily", "Same schedule label", "work", 1,
                          self.a[0], self.a[1], self.b[2], "foreign")
        same_label = self.l.grant(self.alpha, "another-recipient", "receive", "Operator")
        with self.assertRaises(Refused):
            self.l.receipt(same_label, "occ-1")
        self.prepare(self.b)
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        self.effects += 1
        self.l.observe(self.a[0], "occ-1", self.observation(self.a))
        self.assertEqual(self.l.receipt(self.a[2], "occ-1"),
                         ("confirmed", "try-1", ("receipt-1", "confirmed")))
        self.assertEqual(self.l.receipt(self.b[2], "occ-1"), ("queued", None, None))
        self.assertTrue(self.l.begin(self.b[0], "occ-1", "try-1"))
        self.effects += 1
        self.l.observe(self.b[0], "occ-1", self.observation(self.b))
        self.assertEqual(self.effects, 2)

    def test_independent_review_and_exact_effect_evidence_required(self):
        self.l.admit(self.a[0], "daily", "due-1", "occ-1")
        with self.assertRaises(Refused):
            self.l.begin(self.a[0], "occ-1", "try-1")
        wrong = self.l.grant(self.alpha, "other-reviewer", "review", "Operator")
        self.l.workflow_permission(self.alpha, "work", wrong)
        with self.assertRaises(Refused):
            self.l.approve(wrong, "occ-1", "wrong")
        self.l.approve(self.a[1], "occ-1", "review-1")
        with self.assertRaises(Refused):
            self.l.approve(self.a[1], "occ-1", "another")
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        for evidence in (self.observation(self.b), self.observation(attempt="wrong"),
                         self.observation(occurrence="wrong"), "truthy"):
            with self.assertRaises(Refused):
                self.l.observe(self.a[0], "occ-1", evidence)
        self.l.observe(self.a[0], "occ-1", self.observation())
        self.assertFalse(self.l.begin(self.a[0], "occ-1", "try-2"))

    def test_admission_and_confirmed_effect_idempotent_after_restart(self):
        self.prepare()
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        self.effects += 1
        self.l.observe(self.a[0], "occ-1", self.observation())
        self.restart()
        self.assertEqual(self.l.admit(self.a[0], "daily", "due-1", "occ-1"), "occ-1")
        with self.assertRaises(Refused):
            self.l.admit(self.a[0], "daily", "due-1", "different")
        self.assertFalse(self.l.begin(self.a[0], "occ-1", "try-2"))
        self.assertEqual(self.l.events("alpha", "occ-1"), ["queued", "attempting", "confirmed"])
        self.assertEqual(self.effects, 1)

    def test_lost_ack_requires_stopped_owner_and_exact_review_reconciliation(self):
        self.prepare()
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        self.effects += 1
        with self.assertRaises(Refused):
            self.l.recover_stopped()
        self.assertEqual(self.l.receipt(self.a[2], "occ-1")[0], "attempting")
        self.restart()
        self.restart()
        self.assertEqual(self.l.receipt(self.a[2], "occ-1"), ("unknown", "try-1", None))
        self.assertFalse(self.l.begin(self.a[0], "occ-1", "try-2"))
        with self.assertRaises(Refused):
            self.l.reconcile(self.a[1], "occ-1", self.observation())
        with self.assertRaises(Refused):
            self.reconcile_stopped(self.a[1], "occ-1", self.observation(outcome=Outcome.UNKNOWN, receipt=None))
        with self.assertRaises(Refused):
            self.reconcile_stopped(self.b[1], "occ-1", self.observation())
        self.reconcile_stopped(self.a[1], "occ-1", self.observation())
        self.restart()
        self.assertEqual(self.l.events("alpha", "occ-1"),
                         ["queued", "attempting", "unknown", "confirmed"])
        self.assertEqual(self.effects, 1)

    def test_explicit_unknown_and_known_not_applied_never_resend(self):
        self.prepare()
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        self.l.observe(self.a[0], "occ-1", self.observation(outcome=Outcome.UNKNOWN, receipt=None))
        self.restart()
        self.reconcile_stopped(self.a[1], "occ-1", self.observation(outcome=Outcome.NOT_APPLIED))
        self.assertFalse(self.l.begin(self.a[0], "occ-1", "try-2"))
        self.assertEqual(self.l.receipt(self.a[2], "occ-1"),
                         ("not_applied", "try-1", ("receipt-1", "not_applied")))
        self.assertEqual(self.effects, 0)

    def test_creator_removal_requires_explicit_replacement_executor_and_recipient(self):
        self.prepare()
        self.l.revoke_actor(self.alpha, self.a[0].actor)
        self.assertFalse(self.l.live(Scope("alpha", "creator", "define", 1)))
        replacement = self.l.grant(self.alpha, "replacement", "execute", "Operator")
        self.restart()
        with self.assertRaises(Refused):
            self.l.admit(self.a[0], "daily", "due-2", "occ-2")
        with self.assertRaises(Refused):
            self.l.admit(replacement, "daily", "due-2", "occ-2")
        with self.assertRaises(Refused):
            self.l.revise(self.alpha, "daily", "Same schedule label", "work", 1,
                          replacement, self.a[1], self.a[2], "replace")
        self.l.workflow_permission(self.alpha, "work", replacement)
        self.l.revoke(self.alpha, self.a[2])
        with self.assertRaises(Refused):
            self.l.revise(self.alpha, "daily", "Same schedule label", "work", 1,
                          replacement, self.a[1], self.a[2], "replace")
        receiver = self.l.grant(self.alpha, "new-recipient", "receive", "Operator")
        self.assertEqual(self.l.revise(self.alpha, "daily", "Same schedule label", "work", 1,
                                      replacement, self.a[1], receiver, "replace"), 2)
        self.restart()
        with self.assertRaises(Refused):
            self.l.admit(replacement, "daily", "due-1", "occ-2")
        with self.assertRaises(Refused):
            self.l.receipt(receiver, "occ-1")
        with self.assertRaises(Refused):
            self.l.receipt(self.a[2], "occ-1")
        self.assertEqual(self.l.events("alpha", "occ-1"), ["queued", "denied"])
        self.assertEqual(self.l.scopes("alpha", "daily", 1)["execute"], self.a[0])
        self.assertEqual(self.l.scopes("alpha", "daily", 2)["receive"], receiver)
        fresh = (replacement, self.a[1], receiver)
        self.prepare(fresh, "due-2", "occ-2")
        self.assertTrue(self.l.begin(replacement, "occ-2", "try-2"))
        self.effects += 1
        self.l.observe(replacement, "occ-2", self.observation(fresh, "occ-2", "try-2"))
        self.assertEqual(self.l.receipt(receiver, "occ-2")[0], "confirmed")
        self.assertEqual(self.effects, 1)

    def test_reenrolled_reviewer_cannot_approve_old_occurrence(self):
        self.prepare()
        self.l.revoke(self.alpha, self.a[1])
        fresh = self.l.grant(self.alpha, self.a[1].actor, "review", "Operator")
        self.restart()
        self.assertEqual(fresh.generation, self.a[1].generation + 1)
        self.l.workflow_permission(self.alpha, "work", fresh)
        with self.assertRaises(Refused):
            self.l.approve(fresh, "occ-1", "new")
        with self.assertRaises(Refused):
            self.l.begin(self.a[0], "occ-1", "try-1")
        self.assertEqual(self.l.events("alpha", "occ-1"), ["queued", "denied"])
        self.l.revise(self.alpha, "daily", "Same schedule label", "work", 1,
                      self.a[0], fresh, self.a[2], "new-review-authority")
        self.prepare((self.a[0], fresh, self.a[2]), "due-2", "occ-2")
        self.assertTrue(self.l.begin(self.a[0], "occ-2", "try-2"))

    def test_revocation_during_attempt_preserves_unknown_and_only_exact_scoped_readback(self):
        self.prepare()
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        self.effects += 1
        self.l.revoke(self.alpha, self.a[0])
        self.restart()
        self.assertEqual(self.l.receipt(self.a[2], "occ-1"), ("unknown", "try-1", None))
        with self.assertRaises(Refused):
            self.l.observe(self.a[0], "occ-1", self.observation())
        # Still-current independent reviewer records exact synthetic known
        # readback without granting old executor or causing another action.
        self.reconcile_stopped(self.a[1], "occ-1", self.observation())
        self.restart()
        self.assertEqual(self.l.receipt(self.a[2], "occ-1")[0], "confirmed")
        self.assertEqual(self.effects, 1)

    def test_revoked_reviewer_generation_cannot_reconcile_historical_unknown(self):
        self.prepare()
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        self.effects += 1
        self.l.revoke(self.alpha, self.a[1])
        fresh = self.l.grant(self.alpha, self.a[1].actor, "review", "Operator")
        self.l.workflow_permission(self.alpha, "work", fresh)
        self.restart()
        for reviewer in (self.a[1], fresh):
            with self.assertRaises(Refused):
                self.reconcile_stopped(reviewer, "occ-1", self.observation())
        self.assertEqual(self.l.receipt(self.a[2], "occ-1"), ("unknown", "try-1", None))
        with self.assertRaises(Refused):
            self.l.begin(self.a[0], "occ-1", "try-2")
        self.assertEqual(self.effects, 1)

    def test_recipient_revocation_preserves_confirmed_receipt_without_inheritance(self):
        self.prepare()
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        self.l.observe(self.a[0], "occ-1", self.observation())
        self.l.revoke(self.alpha, self.a[2])
        fresh = self.l.grant(self.alpha, self.a[2].actor, "receive", "Operator")
        self.restart()
        for receiver in (self.a[2], fresh):
            with self.assertRaises(Refused):
                self.l.receipt(receiver, "occ-1")
        self.assertEqual(self.l.events("alpha", "occ-1")[-1], "confirmed")
        self.assertEqual(self.l.one("SELECT receipt FROM effect_receipt WHERE team='alpha'"), ("receipt-1",))

    def test_historical_schedule_bindings_and_receipt_ids_cannot_be_overwritten(self):
        self.prepare()
        self.assertTrue(self.l.begin(self.a[0], "occ-1", "try-1"))
        self.l.observe(self.a[0], "occ-1", self.observation())
        self.prepare(due="due-2", occurrence="occ-2")
        with self.assertRaises(Refused):
            self.l.begin(self.a[0], "occ-2", "try-1")
        self.assertTrue(self.l.begin(self.a[0], "occ-2", "try-2"))
        with self.assertRaises(Refused):
            self.l.observe(self.a[0], "occ-2", self.observation(occurrence="occ-2", attempt="try-2"))
        self.l.observe(self.a[0], "occ-2",
                       self.observation(occurrence="occ-2", attempt="try-2", receipt="receipt-2"))
        self.assertEqual(self.l.receipt(self.a[2], "occ-1")[2], ("receipt-1", "confirmed"))
        self.assertEqual(self.l.receipt(self.a[2], "occ-2")[2], ("receipt-2", "confirmed"))


if __name__ == "__main__":
    unittest.main()
