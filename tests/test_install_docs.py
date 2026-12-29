import os
import re
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def bash_blocks(doc):
    return re.findall(r"^```bash\n(.*?)^```$", (ROOT / doc).read_text(), re.M | re.S)


def fixture_command(path, script):
    path.write_text("#!/bin/bash\n" + script + "\n")
    path.chmod(0o700)


def service_blocks():
    blocks = bash_blocks("docs/install.md")
    (create,) = [b for b in blocks if "printf 'FORGE_DATABASE_URL=" in b]
    (register,) = [b for b in blocks if "service preview --env-file" in b]
    return create, register


class InstallDocsTests(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.bin = self.home / ".soulsteads/bin"
        self.bin.mkdir(parents=True)
        self.env = {
            "HOME": str(self.home),
            "PATH": f"{self.bin}:/usr/bin:/bin",
            "FORGE_HOME": str(self.home),
            "FORGE_DATABASE_URL": "postgresql://fixture@localhost/fixture",
        }

    def bash(self, block):
        return subprocess.run(
            ["bash", "--noprofile", "--norc", "-c", block],
            env=self.env,
            capture_output=True,
            text=True,
            timeout=10,
        )

    def test_install_is_one_plain_pipeline_and_verification_is_separate(self):
        version_call = self.home / "version-called"
        fixture_command(self.bin / "soulsteads-forge", 'test "$1" = --version || exit 64\n: > "$HOME/version-called"')
        for doc in ("README.md", "docs/install.md", *sorted(p.name for p in ROOT.glob("README.*.md"))):
            with self.subTest(doc=doc):
                blocks = bash_blocks(doc)
                (install,) = [b for b in blocks if "/main/install.sh" in b]
                self.assertEqual(install.strip(), "curl -fsSL https://raw.githubusercontent.com/soulsteads/soulsteads-agent-forge/main/install.sh | bash")
                (verify,) = [b for b in blocks if '"$HOME/.soulsteads/bin/soulsteads-forge" --version' in b]
                self.assertIn("Installed forge", (ROOT / doc).read_text())
                # A bare shell pipeline cannot propagate an empty curl failure.
                # Never chain verification or subsequent setup to that status.
                fixture_command(self.bin / "curl", "exit 22")
                self.bash(install)
                self.assertFalse(version_call.exists())
                fixture_command(self.bin / "curl", "printf '%s\\n' 'exit 0'")
                result = self.bash(install)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertFalse(version_call.exists())
                self.assertEqual(self.bash(verify).returncode, 0)
                self.assertTrue(version_call.exists())
                version_call.unlink()

    def test_desktop_capability_guidance_uses_exact_markers(self):
        source = (ROOT / "install.sh").read_text()
        renderer = source.split("# BEGIN FORGE DESKTOP GUIDANCE\n", 1)[1].split("# END FORGE DESKTOP GUIDANCE", 1)[0]
        for platform, help_text, expected in (
            ("Linux", "Desktop mode: integrated", "Native desktop command: /tmp/Forge\\ QA/soulsteads-forge app"),
            ("Linux", "Desktop mode: headless", "Native desktop is not included in this headless build; use the browser."),
            ("Darwin", "Desktop mode: unsupported", "Native desktop is not available on this installed platform; use the browser."),
            ("Linux", "  app  Open the optional desktop", "Desktop command (older separate Linux desktop app required): /tmp/Forge\\ QA/soulsteads-forge app"),
            ("Darwin", "  app  Open the optional desktop", "Native desktop is not available on this installed platform; use the browser."),
            ("Linux", "Usage: command", "Desktop command is not available in this installed build; use the browser."),
            ("Linux", "Example: Desktop mode: integrated", "Desktop command is not available in this installed build; use the browser."),
        ):
            with self.subTest(platform=platform, help=help_text):
                actual = subprocess.check_output(["/bin/bash", "-c", renderer + '\nforge_desktop_hint_from_help "$@"', "_", "/tmp/Forge QA/soulsteads-forge", platform, "", help_text], text=True)
                self.assertEqual(actual.strip(), expected)

    def test_service_retry_preserves_existing_private_file(self):
        fixture_command(
            self.bin / "soulsteads-forge",
            '[[ $# -ge 4 && $1 == service && $3 == --env-file && $4 == "$FORGE_HOME/service.env" ]] || exit 64\n'
            'printf "%s\\n" "$2" >> "$HOME/calls"\n'
            'case $2 in\n'
            '  preview) [[ $# == 4 ]];;\n'
            '  install) [[ $# == 5 && $5 == --start && -f $HOME/ready ]];;\n'
            '  *) exit 64;;\n'
            'esac',
        )
        create, register = service_blocks()
        result = self.bash(create)
        self.assertEqual(result.returncode, 0, result.stderr)
        env_file = self.home / "service.env"
        original = env_file.read_bytes()
        self.assertEqual(original, b"FORGE_DATABASE_URL=postgresql://fixture@localhost/fixture\n")
        self.assertEqual(env_file.stat().st_mode & 0o777, 0o600)
        self.env["FORGE_DATABASE_URL"] = "postgresql://other@localhost/other"
        self.assertNotEqual(self.bash(create).returncode, 0)
        calls = self.home / "calls"
        self.assertFalse(calls.exists())
        self.assertEqual(self.bash(register).returncode, 1)
        self.assertEqual(calls.read_text(), "preview\ninstall\n")
        (self.home / "ready").touch()
        result = self.bash(register)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(calls.read_text(), "preview\ninstall\npreview\ninstall\n")
        self.assertEqual(env_file.read_bytes(), original)
        self.assertEqual(env_file.stat().st_mode & 0o777, 0o600)

    def test_service_file_creation_refuses_existing_nonregular_entry(self):
        create, _ = service_blocks()
        env_file = self.home / "service.env"
        os.mkfifo(env_file, 0o600)
        result = self.bash(create)
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(stat.S_ISFIFO(env_file.lstat().st_mode))
        self.assertFalse(list(self.home.glob(".service-env.*")))
