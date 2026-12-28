import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from urllib.parse import quote


SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "run-demo.sh"
PSQL = """#!/usr/bin/env python3
import json
import os
from pathlib import Path
import stat
import sys

root = Path(os.environ["FORGE_TEST_FIXTURE"])
secret = (root / "secret").read_text()
query = sys.stdin.read()
mode = (root / "probe-mode").read_text()
password_file = Path(os.environ["PGPASSFILE"])
assert stat.S_IMODE(password_file.stat().st_mode) == 0o600
assert secret not in " ".join(sys.argv)
assert "FORGE_DATABASE_URL" not in os.environ and "PGPASSWORD" not in os.environ
assert "BEGIN READ ONLY" in query
for name in ("pg_namespace", "pg_largeobject_metadata", "pg_publication",
             "pg_foreign_data_wrapper", "pg_subscription", "pg_replication_slots"):
    assert f"pg_catalog.{name}" in query
assert os.environ["PGSERVICEFILE"] == "/dev/null" and "PGSERVICE" not in os.environ
assert "PGOPTIONS" not in os.environ
(root / "psql-event").write_text(json.dumps({
    "host": os.environ["PGHOST"],
    "port": os.environ["PGPORT"],
    "user": os.environ["PGUSER"],
    "database": os.environ["PGDATABASE"],
    "sslmode": os.environ["PGSSLMODE"],
    "sslrootcert": os.environ.get("PGSSLROOTCERT"),
    "passfile": str(password_file),
}))
if mode == "fail":
    print(secret, file=sys.stderr)
    sys.exit(1)
print(mode)
"""
FORGE = """#!/usr/bin/env python3
import os
from pathlib import Path

root = Path(os.environ["FORGE_TEST_FIXTURE"])
(root / "forge-event").write_text("started")
raise SystemExit(1)
"""


class QuickstartDatabaseGuardTests(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory(prefix="forge-quickstart-guard-test-")
        self.addCleanup(made.cleanup)
        self.root = Path(made.name).resolve()
        self.tools = self.root / "bin"
        self.tools.mkdir()
        self.secret = "fixture-secret@:%+?"
        (self.root / "secret").write_text(self.secret)
        self.binary = self.write_tool("fixture-forge", FORGE)
        self.write_tool("psql", PSQL)

    def write_tool(self, name, text):
        path = self.tools / name
        path.write_text(text)
        path.chmod(0o700)
        return path

    def run_script(self, url, result, supplied=True):
        (self.root / "probe-mode").write_text(result)
        env = {
            "PATH": os.pathsep.join((str(self.tools), os.defpath, str(Path(shutil.which("jq")).parent))),
            "HOME": str(self.root),
            "TMPDIR": str(self.root),
            "FORGE_DATABASE_URL": url,
            "FORGE_TEST_FIXTURE": str(self.root),
            "PGHOST": "inherited-invalid-host",
            "PGPORT": "1",
            "PGDATABASE": "inherited-invalid-db",
            "PGUSER": "inherited-invalid-role",
            "PGSERVICE": "inherited-invalid-service",
            "PGOPTIONS": "-c default_transaction_read_only=off",
            "PGPASSWORD": "inherited-invalid-password",
        }
        if supplied:
            env["FORGE_BINARY"] = str(self.binary)
        run = subprocess.run(["bash", str(SCRIPT), "--empty-database", "--smoke"],
                             env=env, capture_output=True, text=True, timeout=20)
        self.assertNotIn(self.secret, run.stdout + run.stderr)
        self.assertNotIn(quote(self.secret, safe=""), run.stdout + run.stderr)
        self.assertNotIn(url, run.stdout + run.stderr)
        return run

    def uri(self, host="127.0.0.1", query=""):
        return f"postgresql://fixture%2Brole:{quote(self.secret, safe='')}@{host}:6543/fixture%2Bdb{query}"

    def assert_event(self):
        event = json.loads((self.root / "psql-event").read_text())
        self.assertFalse(Path(event.pop("passfile")).exists())
        self.assertEqual(event["port"], "6543")
        self.assertEqual(event["user"], "fixture+role")
        self.assertEqual(event["database"], "fixture+db")
        return event

    def test_nonempty_stops_the_pinned_download(self):
        self.write_tool("curl", FORGE)
        result = self.run_script(self.uri(), "occupied", supplied=False)
        self.assertEqual(result.returncode, 1)
        self.assertIn("not empty", result.stderr)
        self.assertEqual(self.assert_event()["host"], "127.0.0.1")
        self.assertFalse((self.root / "forge-event").exists())

    def test_verifier_error_stops_the_supplied_binary_and_redacts(self):
        result = self.run_script(self.uri(), "fail")
        self.assertEqual(result.returncode, 1)
        self.assertIn("could not verify", result.stderr)
        self.assertEqual(self.assert_event()["sslmode"], "prefer")
        self.assertFalse((self.root / "forge-event").exists())

    def test_unambiguous_empty_target_reaches_supplied_binary(self):
        result = self.run_script(self.uri("127.0.0.2", "?sslmode=disable"), "empty")
        self.assertEqual(result.returncode, 1)  # The controlled executable stops at init.
        self.assertIn("initialization failed", result.stderr)
        self.assertEqual(self.assert_event()["host"], "127.0.0.2")
        self.assertTrue((self.root / "forge-event").is_file())

    def test_off_host_requires_verified_tls_and_passes_ca_to_client(self):
        ca = self.root / "fixture cert.pem"
        ca.touch()
        options = f"?sslmode=verify-full&sslrootcert={quote(str(ca), safe='')}"
        result = self.run_script(self.uri("192.0.2.10", options), "occupied")
        self.assertEqual(result.returncode, 1)
        event = self.assert_event()
        self.assertEqual(event["sslmode"], "verify-full")
        self.assertEqual(event["sslrootcert"], str(ca))
        self.assertFalse((self.root / "forge-event").exists())

    def test_ambiguous_or_insecure_target_never_starts_client(self):
        for uri in (self.uri("localhost"), self.uri("[::1]"), self.uri("127.0.0.01"),
                    self.uri(query="?host=127.0.0.2"),
                    self.uri(query="?sslmode=disable&sslmode=disable"),
                    self.uri("192.0.2.10", "?sslmode=disable"),
                    self.uri("192.0.2.10", "?sslmode=verify-full")):
            with self.subTest(shape=uri.split("@", 1)[1]):
                result = self.run_script(uri, "empty")
                self.assertEqual(result.returncode, 1)
                self.assertFalse((self.root / "psql-event").exists())
                self.assertFalse((self.root / "forge-event").exists())


if __name__ == "__main__":
    unittest.main()
