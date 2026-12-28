"""Exercise the upgrade fixture under Forge's restricted plugin environment."""
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    'qualify_upgrade', Path(__file__).resolve().parents[1] / 'scripts/qualify_upgrade.py')
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class UpgradeFixtureTests(unittest.TestCase):
    def test_plugin_records_receipt_without_inheriting_service_environment(self):
        with tempfile.TemporaryDirectory(dir=os.environ['TMPDIR']) as directory:
            state = Path(directory).resolve()
            plugin = state / 'plugin.py'
            plugin.write_text(MODULE.PLUGIN)
            plugin.chmod(0o700)
            request = {'operation': 'execute', 'input': {'tag': 'flow'},
                       'context': {'run_id': 'fixture-run'}}
            result = subprocess.run(
                [plugin], input=json.dumps(request), text=True, capture_output=True, timeout=10,
                env={'PATH': os.defpath, 'LANG': 'C.UTF-8', 'FORGE_INVOCATION_ID': 'fixture'})
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(json.loads(result.stdout)['output'], {'tag': 'flow'})
            self.assertEqual(json.loads((state / 'receipts.jsonl').read_text()),
                             {'tag': 'flow', 'run': 'fixture-run'})
