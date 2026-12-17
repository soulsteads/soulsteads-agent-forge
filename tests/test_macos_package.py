"""Offline tests for the native macOS qualification package."""
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
PACKAGER = ROOT / "scripts/package-macos-bundle.py"
WORKFLOW = ROOT / ".github/workflows/release.yml"


def mach_o_arm64():
    # Thin 64-bit Mach-O, little endian, CPU_TYPE_ARM64.
    return b"\xcf\xfa\xed\xfe" + struct.pack("<I", 0x0100000C) + bytes(48)


class MacOSPackageTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.crate = self.root / "crate"
        self.crate.mkdir()
        (self.crate / "LICENSE").write_bytes(b"Synthetic dependency license\n")
        self.binary = self.root / "soulsteads-forge"
        self.binary.write_bytes(mach_o_arm64())
        self.binary.chmod(0o755)
        root_manifest = self.root / "Cargo.toml"
        root_manifest.write_text("fixture root manifest\n")
        root_package = {
            "id": "root", "name": "soulsteads-agent-forge", "version": "0.3.0",
            "license": "Apache-2.0", "license_file": None,
            "manifest_path": str(root_manifest),
        }
        package = {
            "id": "fixture", "name": "fixture", "version": "1.0.0",
            "license": "MIT", "license_file": None,
            "manifest_path": str(self.crate / "Cargo.toml"),
        }
        self.metadata = self.root / "metadata.json"
        self.metadata.write_text(json.dumps({"packages": [root_package, package], "resolve": {"root": "root"}}))
        self.tree = self.root / "tree.txt"
        self.tree.write_text("soulsteads-agent-forge v0.3.0 (fixture)\nfixture v1.0.0 (fixture)\n")
        self.destination = self.root / "bundle"

    def run_packager(self, target="aarch64-apple-darwin"):
        return subprocess.run(
            [sys.executable, "-B", str(PACKAGER), "--target", target,
             str(self.binary), str(self.metadata), str(self.tree), str(self.destination)],
            cwd=ROOT, capture_output=True, text=True, timeout=10,
        )

    def test_arm64_bundle_contains_executable_and_complete_notices(self):
        result = self.run_packager()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.destination / "soulsteads-forge").read_bytes(), mach_o_arm64())
        self.assertTrue((self.destination / "soulsteads-forge").stat().st_mode & 0o111)
        self.assertEqual((self.destination / "LICENSE").read_bytes(), (ROOT / "LICENSE").read_bytes())
        self.assertEqual((self.destination / "NOTICE").read_bytes(), (ROOT / "NOTICE").read_bytes())
        self.assertEqual((self.destination / "THIRD_PARTY_NOTICES.md").read_bytes(),
                         (ROOT / "THIRD_PARTY_NOTICES.md").read_bytes())
        self.assertEqual((self.destination / "dependency-notices/fixture-1.0.0/LICENSE").read_bytes(),
                         b"Synthetic dependency license\n")
        self.assertIn("fixture-1.0.0\tMIT\tLICENSE", (self.destination / "dependency-notices/INDEX.tsv").read_text())

    def test_non_arm64_target_is_rejected_before_output(self):
        result = self.run_packager("x86_64-apple-darwin")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.destination.exists())

    def test_non_arm64_binary_is_rejected_before_output(self):
        self.binary.write_bytes(b"not a Mach-O executable")
        result = self.run_packager()
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.destination.exists())

    def test_package_job_runs_on_arm64_and_has_no_release_write_permissions(self):
        workflow = WORKFLOW.read_text()
        self.assertIn("macos-15", workflow)
        self.assertIn("scripts/package-macos-bundle.py", workflow)
        self.assertIn("pull_request:", workflow)
        permissions = workflow.split("permissions:", 1)[1].split("jobs:", 1)[0]
        self.assertIn("contents: read", permissions)
        self.assertNotIn("contents: write", permissions)
        package_job = workflow.split("macos-package:", 1)[1].split("  publish:", 1)[0]
        self.assertNotIn("upload-artifact", package_job)
        self.assertIn("contents: read", package_job)
        self.assertNotIn("Build and verify Debian package", package_job)
        self.assertIn('soulsteads-agent-forge-macos-arm64', package_job)
        self.assertIn('shasum -a 256 -c SHA256SUMS', package_job)
        self.assertIn('"$installed/soulsteads-forge" --version', package_job)
        self.assertIn('diff -qr "$bundle" "$installed"', package_job)


if __name__ == "__main__":
    unittest.main()
