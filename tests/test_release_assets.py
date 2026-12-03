"""Exercise the release workflow's actual validation blocks, without network writes."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest


ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / '.github/workflows/release.yml'
BUILD_SCRIPT = ROOT / 'scripts/build-linux-bundle.sh'
ARCHIVE = 'soulsteads-agent-forge-linux-x86_64.tar.gz'
DEB = 'soulsteads-agent-forge_0.3.0-1_amd64.deb'
ARM_ARCHIVE = 'soulsteads-agent-forge-linux-aarch64.tar.gz'
ARM_DEB = 'soulsteads-agent-forge_0.3.0-1_arm64.deb'


@unittest.skipUnless(WORKFLOW.is_file(), 'requires the source checkout release workflow')
class ReleaseAssetsTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        inputs = self.root / 'release-inputs'
        self.dist = inputs / 'release-assets-amd64'
        self.dist.mkdir(parents=True)
        self.arm = inputs / 'release-assets-arm64'
        self.arm.mkdir()
        for name in (ARM_ARCHIVE, ARM_DEB):
            (self.arm / name).write_bytes(f'fixture {name}'.encode())
        self.arm_record = self.records(self.arm, ARM_ARCHIVE, ARM_DEB)
        (self.arm / 'SHA256SUMS').write_text(self.arm_record)
        self.archive = self.dist / ARCHIVE
        self.archive.write_bytes(b'fixture archive')
        self.deb = self.dist / DEB
        self.deb.write_bytes(b'fixture deb')
        self.manifest = self.dist / 'SHA256SUMS'
        self.record = self.records(self.dist, ARCHIVE, DEB)
        self.manifest.write_text(self.record)
        self.calls = self.root / 'calls'
        self.calls.touch()
        stubs = self.root / 'bin'
        stubs.mkdir()
        self.env = {'PATH': f'{stubs}{os.pathsep}{os.defpath}', 'HOME': str(self.root),
                    'RELEASE_ID': '1', 'RELEASE_TAG': 'v0.3.0', 'CALLS': str(self.calls),
                    'GITHUB_REPOSITORY': 'example/forge', 'GITHUB_SHA': 'a' * 40}
        for name, script in {
            'gh': '''
                printf 'api\\n' >> "$CALLS"
                case "$*" in
                  'api repos/example/forge/releases/1') jq -n --arg tag "$RELEASE_TAG" '{tag_name:$tag,draft:false}' ;;
                  'api --paginate --slurp repos/example/forge/releases/1/assets?per_page=100') printf '%s\\n' '[[]]' ;;
                  *) exit 2 ;;
                esac
            ''',
            'git': '''
                [[ "$1" == ls-remote ]]
                printf '%s\\trefs/tags/%s\\n' "$GITHUB_SHA" "$RELEASE_TAG"
            ''',
            'curl': '''
                url=${!#}
                while [[ "$1" != --data-binary ]]; do shift; done
                name=${2#@}
                [[ "${url##*?name=}" == "$(jq -rn --arg name "$name" '$name | @uri')" ]]
                printf '%s\\n' "$name" >> "$CALLS"
                digest=$(sha256sum -- "$name" | cut -d ' ' -f 1)
                jq -n --arg name "$name" --arg digest "sha256:$digest" \\
                  '{name:$name,digest:$digest,state:"uploaded"}'
            ''',
        }.items():
            command = stubs / name
            command.write_text('#!/bin/bash\nset -euo pipefail\n' + textwrap.dedent(script))
            command.chmod(0o700)

    @staticmethod
    def records(directory, *names):
        return ''.join(f'{hashlib.sha256((directory / name).read_bytes()).hexdigest()}  {name}\n'
                       for name in names)

    def publish(self):
        step = WORKFLOW.read_text().split('      - name: Verify and upload assets without replacing existing files\n', 1)[1]
        script = textwrap.dedent(step.split('        run: |\n', 1)[1])
        return subprocess.run(['bash', '--noprofile', '--norc', '-eo', 'pipefail', '-c', script],
                              cwd=self.root, env=self.env, capture_output=True, text=True, timeout=10)

    def assert_rejected(self):
        result = self.publish()
        self.assertEqual(self.calls.read_text(), '', result.stderr)
        self.assertNotEqual(result.returncode, 0)

    def test_valid_handoff_uploads_both_architectures_and_one_manifest(self):
        result = self.publish()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls.read_text().splitlines(),
                         ['api', 'api', ARCHIVE, DEB, ARM_ARCHIVE, ARM_DEB, 'SHA256SUMS'])
        self.assertEqual((self.root / 'dist/SHA256SUMS').read_text(), self.record + self.arm_record)

    def test_missing_arm_handoff_rejected(self):
        self.arm.rename(self.root / 'missing-arm')
        self.assert_rejected()

    def test_changed_arm_archive_rejected(self):
        (self.arm / ARM_ARCHIVE).write_bytes(b'wrong archive')
        self.assert_rejected()

    def test_unexpected_architecture_handoff_rejected(self):
        (self.arm.parent / 'release-assets-riscv64').mkdir()
        self.assert_rejected()

    def test_missing_deb_rejected(self):
        self.deb.unlink()
        self.assert_rejected()

    def test_second_deb_rejected(self):
        (self.dist / DEB.replace('0.3.0', '0.3.1')).write_bytes(b'extra deb')
        self.assert_rejected()

    def test_changed_deb_rejected(self):
        self.deb.write_bytes(b'different deb')
        self.assert_rejected()

    def test_deb_from_a_different_tag_rejected(self):
        self.env['RELEASE_TAG'] = 'v0.3.1'
        self.assert_rejected()

    def test_prerelease_with_build_metadata_uploads_the_debian_name(self):
        self.env['RELEASE_TAG'] = 'v0.3.0-rc.1+build-2'
        name = 'soulsteads-agent-forge_0.3.0~rc.1+build-2-1_amd64.deb'
        self.deb.rename(self.dist / name)
        self.manifest.write_text(self.record.replace(DEB, name))
        arm_name = name.replace('_amd64.deb', '_arm64.deb')
        (self.arm / ARM_DEB).rename(self.arm / arm_name)
        (self.arm / 'SHA256SUMS').write_text(self.arm_record.replace(ARM_DEB, arm_name))
        result = self.publish()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls.read_text().splitlines(),
                         ['api', 'api', ARCHIVE, name, ARM_ARCHIVE, arm_name, 'SHA256SUMS'])

    def test_unlisted_file_rejected(self):
        (self.dist / 'unlisted').touch()
        self.assert_rejected()

    def test_hidden_file_rejected(self):
        (self.dist / '.unlisted').touch()
        self.assert_rejected()

    def test_missing_entry_rejected(self):
        self.manifest.write_text('')
        self.assert_rejected()

    def test_duplicate_entry_rejected(self):
        self.manifest.write_text(self.record * 2)
        self.assert_rejected()

    def test_entry_for_manifest_alternate_archive_path_rejected(self):
        self.manifest.write_text(self.record.replace(ARCHIVE, './' + ARCHIVE))
        self.assert_rejected()

    def test_symlinked_asset_rejected(self):
        original = self.archive.rename(self.root / ARCHIVE)
        self.archive.symlink_to(original)
        self.assert_rejected()


@unittest.skipUnless(WORKFLOW.is_file(), 'requires the source checkout release workflow')
class ReleasePackagingTests(unittest.TestCase):
    def test_debian_build_is_not_skipped_on_release(self):
        workflow = WORKFLOW.read_text()
        step = workflow.split('      - name: Build and verify Debian package\n', 1)[1]
        step = step.split('      - name:', 1)[0]
        self.assertNotIn('if:', step)
        self.assertIn('scripts/package-deb.py', step)
        self.assertIn('runner: ubuntu-24.04-arm', workflow)
        self.assertIn('target: aarch64-unknown-linux-gnu', workflow)
        self.assertIn('name: release-assets-${{ matrix.arch }}', workflow)

    def test_build_and_smoke_use_the_renamed_executable(self):
        self.assertIn('scripts/build-linux-bundle.sh', WORKFLOW.read_text())
        workflow = BUILD_SCRIPT.read_text()
        self.assertIn('--bin soulsteads-forge >&2\n', workflow)
        self.assertIn('/release/soulsteads-forge" "$RUNNER_TEMP/$bundle/soulsteads-forge"', workflow)
        self.assertIn('"$RUNNER_TEMP/$bundle/soulsteads-forge" --help', workflow)

    def test_pr_package_job_is_not_path_filtered(self):
        trigger = WORKFLOW.read_text().split('\non:\n', 1)[1].split('\npermissions:\n', 1)[0]
        self.assertRegex(trigger, r'(?m)^  pull_request:$(?!\n(?:[ \t]*\n)* {4}\S)')

    def test_notice_selection_uses_build_tree_not_extra_metadata_packages(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            bundle = root / 'bundle'
            bundle.mkdir()
            fallbacks = root / 'scripts/release-notices'
            fallbacks.mkdir(parents=True)
            (fallbacks / 'upstream.json').write_text('{}')
            packages = []
            for name in ('fixture', 'selected', 'metadata-only'):
                crate = root / name
                crate.mkdir()
                packages.append({'id': name, 'name': name, 'version': '1.0.0', 'license': 'MIT',
                                 'license_file': None, 'manifest_path': str(crate / 'Cargo.toml')})
            (root / 'selected/LICENSE').write_bytes(b'Synthetic notice\r\n')
            metadata = root / 'metadata.json'
            metadata.write_text(json.dumps({'packages': packages, 'resolve': {'root': 'fixture', 'nodes': [
                {'id': 'fixture', 'deps': [{'pkg': name, 'dep_kinds': [{'kind': None}]}
                                           for name in ('selected', 'metadata-only')]},
                {'id': 'selected', 'deps': []}, {'id': 'metadata-only', 'deps': []},
            ]}}))
            tree = root / 'tree.txt'
            tree.write_text('fixture v1.0.0 (fixture)\nselected v1.0.0 (proc-macro)\nselected v1.0.0 (*)\n')
            script = BUILD_SCRIPT.read_text().split("<<'PY'\n", 1)[1].split('\nPY\n', 1)[0]
            result = subprocess.run([sys.executable, '-B', '-c', script, metadata, bundle, tree],
                                    cwd=root, capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            notices = bundle / 'dependency-notices'
            self.assertEqual((notices / 'selected-1.0.0/LICENSE').read_bytes(), b'Synthetic notice\r\n')
            self.assertEqual((notices / 'INDEX.tsv').read_text().splitlines()[1:],
                             ['selected-1.0.0\tMIT\tLICENSE'])
