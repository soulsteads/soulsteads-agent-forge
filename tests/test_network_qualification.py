"""Contract checks for the isolated Streamable HTTP network qualifier."""
import importlib.util
from pathlib import Path
import re
import subprocess
import unittest


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "qualify_network.py"


class NetworkQualificationContractTests(unittest.TestCase):
    def load(self):
        spec = importlib.util.spec_from_file_location("qualify_network", SCRIPT)
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def test_requires_an_explicit_database_and_owns_the_service_state(self):
        qualifier = self.load()
        self.assertEqual(
            qualifier.required_environment(),
            ("FORGE_BINARY", "FORGE_DATABASE_URL", "FORGE_TEST_STATE"),
        )
        self.assertNotIn("FORGE_URL", qualifier.required_environment())
        self.assertTrue(qualifier.EXPECTED_ACTORS.issuperset({"alpha", "beta"}))

    def test_ci_runs_the_installed_network_qualification_against_its_own_database(self):
        workflow = (ROOT / ".github" / "workflows" / "ci.yml").read_text()
        self.assertIn("Installed Streamable HTTP multi-actor qualification", workflow)
        self.assertIn("createdb -U forge forge_network_ci", workflow)
        self.assertIn("python3 scripts/qualify_network.py", workflow)

    def test_ci_fixture_database_urls_use_the_declared_password_and_database(self):
        workflow = (ROOT / ".github" / "workflows" / "ci.yml").read_text()
        assignments = re.findall(r'^\s*(FORGE_DATABASE_URL=.*)$', workflow, re.MULTILINE)
        databases = ("forge_ci", "forge_browser_ci", "forge_network_ci", "forge_recovery_ci")
        self.assertIn("createdb -U forge forge_browser_ci", workflow)
        self.assertEqual(len(assignments), len(databases))
        password = "synthetic-probe"
        authority = f"forge:{password}@127.0.0.1:5432"
        for assignment, database in zip(assignments, databases):
            with self.subTest(database=database):
                result = subprocess.run(
                    ["bash", "-ec", assignment + '\n[[ "$FORGE_DATABASE_URL" == "$EXPECTED" ]]'],
                    env={
                        "SMOKE_DB_FIXTURE_PASSWORD": password,
                        "EXPECTED": f"postgresql://{authority}/{database}",
                    },
                    capture_output=True,
                    timeout=5,
                )
                self.assertEqual(result.returncode, 0, "fixture URL construction failed")


if __name__ == "__main__":
    unittest.main()
