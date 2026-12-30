"""Exercise the exact artifact manifest code with local files and read-only stubs."""
from hashlib import sha256
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/release-manifest.py"
exports = runpy.run_path(SCRIPT)
TAG, REPO, COMMIT = "v0.4.0", "soulsteads/soulsteads-agent-forge", "a" * 40
PRODUCT = "soulsteads-agent-forge"
MATRIX = {
    "linux-aarch64": [f"{PRODUCT}-linux-aarch64.tar.gz", f"{PRODUCT}_0.4.0-1_arm64.deb"],
    "linux-x86_64": [f"{PRODUCT}-linux-x86_64.tar.gz", f"{PRODUCT}_0.4.0-1_amd64.deb"],
    "macos-arm64": [f"{PRODUCT}-macos-arm64.tar.gz"],
    "macos-x86_64": [f"{PRODUCT}-macos-x86_64.tar.gz"],
}


class ReleaseAssets(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.payload = self.root / "dist"
        self.payload.mkdir()
        self.names = sorted(name for names in MATRIX.values() for name in names)
        for name in self.names:
            (self.payload / name).write_text("Synthetic asset " + name)

    def test_forge_archive_contains_executable(self):
        bundle = self.root / "forge"
        bundle.mkdir()
        binary = bundle / "soulsteads-forge"
        binary.write_bytes(b"fixture binary")
        binary.chmod(0o755)
        archive = self.root / "forge.tar.gz"
        exports["pack"](bundle, archive, 1_725_000_000)
        with tarfile.open(archive) as tar:
            member = tar.getmember("forge/soulsteads-forge")
            self.assertEqual(member.mode, 0o755)
            self.assertEqual(tar.extractfile(member).read(), b"fixture binary")

    def test_manifest_is_exact_and_ordered(self):
        exports["generate_checksums"](TAG, self.payload)
        expected = b"".join(f"{sha256((self.payload / name).read_bytes()).hexdigest()}  {name}\n".encode("ascii")
                            for name in self.names)
        self.assertEqual((self.payload / "SHA256SUMS").read_bytes(), expected)

    def release_fixtures(self):
        exports["generate_checksums"](TAG, self.payload)
        assets = [
            {"name": path.name, "state": "uploaded", "size": path.stat().st_size,
             "digest": "sha256:" + sha256(path.read_bytes()).hexdigest(),
             "browser_download_url": f"https://github.com/{REPO}/releases/download/{TAG}/{path.name}"}
            for path in self.payload.iterdir()
        ]
        return assets, (self.payload / "SHA256SUMS").read_bytes()

    def verify(self, assets, manifest, target=COMMIT):
        release = {"id": 42, "tag_name": TAG, "draft": False, "prerelease": False}
        ref = f"refs/tags/{TAG}"
        asset_url = f"https://github.com/{REPO}/releases/download/{TAG}/SHA256SUMS"
        with patch("subprocess.check_output", side_effect=[
            json.dumps(release), f"{'b' * 40}\t{ref}\n{target}\t{ref}^{{}}\n",
            json.dumps(assets), manifest,
        ]) as command:
            exports["verify_published"](TAG, REPO, "42", COMMIT)
        ops = [call.args[0] for call in command.call_args_list]
        self.assertEqual(ops[:3], [
            ["gh", "api", f"repos/{REPO}/releases/42"],
            ["git", "ls-remote", f"https://github.com/{REPO}.git", ref, ref + "^{}"],
            ["gh", "api", f"repos/{REPO}/releases/42/assets?per_page=100"],
        ])
        self.assertEqual(ops[3][0], "curl")
        self.assertEqual(ops[3][-1], asset_url)
        self.assertNotIn("--request", ops[3])
        self.assertNotIn("--data-binary", ops[3])

    def test_accepts_only_existing_exact_bytes_and_tag(self):
        assets, manifest = self.release_fixtures()
        self.verify(assets, manifest)
        with self.assertRaisesRegex(ValueError, "peel"):
            self.verify(assets, manifest, target="c"*40)
        with self.assertRaisesRegex(ValueError, "checksum manifest bytes"):
            self.verify(assets, manifest+b"\n")

    def test_no_missing_extra_or_inconsistent_payloads(self):
        assets, manifest = self.release_fixtures()
        with self.assertRaisesRegex(ValueError, "six release payloads"):
            self.verify(assets[:-1], manifest)
        payload = next(asset for asset in assets if asset["name"] != "SHA256SUMS")
        payload["digest"] = "sha256:" + "f"*64
        with self.assertRaisesRegex(ValueError, "must cover"):
            self.verify(assets, manifest)

    def matrix_fixtures(self, tag=TAG):
        staging = self.root / "matrix"
        staging.mkdir()
        for platform, payloads in MATRIX.items():
            folder = staging / f"forge-{platform}"
            folder.mkdir()
            for original in payloads:
                name = original.replace("0.4.0-1", "0.4.0~rc.1+build-2-1") if tag != TAG else original
                (folder / name).write_bytes((self.payload / original).read_bytes())
            exports["generate_checksums"](tag, folder, platform)
        return staging

    def test_collects_four_platforms_and_one_manifest(self):
        staging = self.matrix_fixtures()
        output = self.root / "assets"
        exports["collect"](TAG, staging, output)
        self.assertEqual(sorted(path.name for path in output.iterdir()), sorted([*self.names, "SHA256SUMS"]))
        rows = (output / "SHA256SUMS").read_text().splitlines()
        self.assertEqual(rows, [f"{sha256((self.payload / name).read_bytes()).hexdigest()}  {name}"
                                for name in self.names])

    def test_collects_semver_prerelease_debs(self):
        tag = "v0.4.0-rc.1+build-2"
        staging = self.matrix_fixtures(tag)
        output = self.root / "assets"
        exports["collect"](tag, staging, output)
        for arch in ("amd64", "arm64"):
            self.assertTrue((output / f"{PRODUCT}_0.4.0~rc.1+build-2-1_{arch}.deb").is_file())
        self.assertEqual(exports["payloads"]("v0.4.0+build-2", "linux-aarch64")[1],
                         f"{PRODUCT}_0.4.0+build-2-1_arm64.deb")

    def test_rejects_inconsistent_matrix_payloads(self):
        for defect in ("missing-platform", "extra-platform", "missing-deb", "extra-deb",
                       "hidden", "changed", "missing-entry", "duplicate", "alternate-path",
                       "symlink", "wrong-version"):
            with self.subTest(defect=defect):
                staging = self.matrix_fixtures()
                part = staging / "forge-linux-aarch64"
                archive, deb = (part / name for name in MATRIX["linux-aarch64"])
                manifest = part / "SHA256SUMS"
                tag = TAG
                if defect == "missing-platform":
                    (staging / "forge-macos-arm64").rename(staging / "forge-macos-arm64-held")
                elif defect == "extra-platform":
                    (staging / "forge-linux-riscv64").mkdir()
                elif defect == "missing-deb":
                    deb.unlink()
                elif defect == "extra-deb":
                    (part / deb.name.replace("0.4.0", "0.4.1")).touch()
                elif defect == "hidden":
                    (part / ".unlisted").touch()
                elif defect == "changed":
                    archive.write_bytes(b"changed after checksums")
                elif defect == "missing-entry":
                    manifest.write_text("")
                elif defect == "duplicate":
                    manifest.write_text(manifest.read_text() * 2)
                elif defect == "alternate-path":
                    manifest.write_text(manifest.read_text().replace(archive.name, "./" + archive.name))
                elif defect == "symlink":
                    archive.unlink()
                    archive.symlink_to(self.payload / archive.name)
                elif defect == "wrong-version":
                    tag = "v0.4.1"
                output = self.root / "assets"
                with self.assertRaises(ValueError):
                    exports["collect"](tag, staging, output)
                self.assertFalse(output.exists())
                staging.rename(self.root / defect)

    @unittest.skipUnless((ROOT / ".github/workflows/release.yml").is_file(), "requires the source checkout workflow")
    def test_actions_build_native_packages_and_verify_release_read_only(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text()
        for runner in ("ubuntu-24.04", "ubuntu-24.04-arm", "macos-15-intel", "macos-15"):
            self.assertIn(f"runner: {runner},", workflow)
        self.assertIn("scripts/build-linux-bundle.sh", workflow)
        self.assertIn("scripts/build-release-bundle.sh", workflow)
        self.assertIn("scripts/package-deb.py", workflow)
        self.assertIn("scripts/smoke-release-postgres.sh", workflow)
        self.assertIn("sudo apt-get install -y --no-install-recommends", workflow)
        self.assertIn("contents: read", workflow)
        self.assertNotIn("contents: write", workflow)
        self.assertNotIn("release upload", workflow)
        self.assertIn("verify-published", workflow)
        trigger = workflow.split("\non:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertNotIn("pull_request:", trigger)
        self.assertIn("workflow_dispatch:", trigger)
        self.assertIn("release:", trigger)
        builder = (ROOT / "scripts/build-release-bundle.sh").read_text()
        self.assertIn("--bin soulsteads-forge", builder)
        self.assertIn('soulsteads-forge" --help', builder)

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
            script = (ROOT / "scripts/build-release-bundle.sh").read_text().split("<<'PY'\n", 1)[1].split('\nPY\n', 1)[0]
            result = subprocess.run([sys.executable, '-B', '-c', script, metadata, bundle, tree],
                                    cwd=root, capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            notices = bundle / 'dependency-notices'
            self.assertEqual((notices / 'selected-1.0.0/LICENSE').read_bytes(), b'Synthetic notice\r\n')
            self.assertEqual((notices / 'INDEX.tsv').read_text().splitlines()[1:],
                             ['selected-1.0.0\tMIT\tLICENSE'])


class Objc2ReleaseNotices(unittest.TestCase):
    registry = 'registry+https://github.com/rust-lang/crates.io-index'
    revision = '7b1abfd750a2cacaea71d6a56ecfb83cb7de560b'
    notice_sha = '7f976f7e9cb2d87df7230606feb932c3f21ac0e664045a775b600046ff850c54'
    archives = {
        'objc2-core-foundation': '2a180dd8642fa45cdb7dd721cd4c11b1cadd4929ce112ebd8b9f5803cc79d536',
        'objc2-system-configuration': '7216bd11cbda54ccabcab84d523dc93b858ec75ecfb3a7d89513fa22464da396',
    }

    def fixture(self, crate):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        source = root / 'source'
        source.mkdir()
        bundle = root / 'bundle'
        bundle.mkdir()
        fallbacks = root / 'scripts/release-notices'
        shutil.copytree(ROOT / 'scripts/release-notices', fallbacks)
        notice = fallbacks / 'objc2-0.3.2.LICENSE'
        name = f'{crate}-0.3.2'
        vcs = source / '.cargo_vcs_info.json'
        vcs.write_text(json.dumps({'git': {'sha1': self.revision},
                                   'path_in_vcs': f'framework-crates/{crate}'}))
        lock = root / 'Cargo.lock'
        lock.write_text(f'[[package]]\nname = "{crate}"\nversion = "0.3.2"\n'
                        f'source = "{self.registry}"\nchecksum = "{self.archives[crate]}"\n')
        package = {'id': crate, 'name': crate, 'version': '0.3.2',
                   'source': self.registry, 'repository': 'https://github.com/madsmtm/objc2',
                   'license': 'Zlib OR Apache-2.0 OR MIT', 'license_file': None,
                   'manifest_path': str(source / 'Cargo.toml')}
        metadata = root / 'metadata.json'
        metadata.write_text(json.dumps({'resolve': {'root': 'app'}, 'packages': [
            {'id': 'app', 'name': 'app', 'version': '1.0.0'}, package]}))
        tree = root / 'tree.txt'
        tree.write_text(f'app v1.0.0\n{crate} v0.3.2\n')
        script = (ROOT / 'scripts/build-release-bundle.sh').read_text().split("<<'PY'\n", 1)[1].split('\nPY\n', 1)[0]
        def generate():
            return subprocess.run([sys.executable, '-B', '-c', script, metadata, bundle, tree],
                                  cwd=root, capture_output=True, text=True, timeout=10)
        return generate, bundle, notice, vcs, lock, metadata

    def test_both_exact_framework_crates_include_full_notice_and_origin(self):
        for crate, checksum in self.archives.items():
            with self.subTest(crate=crate):
                generate, bundle, notice, _, _, _ = self.fixture(crate)
                result = generate()
                self.assertEqual(result.returncode, 0, result.stderr)
                notices = bundle / 'dependency-notices'
                target = notices / f'{crate}-0.3.2'
                data = notice.read_bytes()
                self.assertEqual(sha256(data).hexdigest(), self.notice_sha)
                self.assertEqual((target / 'LICENSE.md').read_bytes(), data)
                self.assertIn(b'Apple SDKs', data)
                origin = (target / 'ORIGIN.txt').read_text()
                self.assertIn(checksum, origin)
                self.assertIn(self.revision, origin)
                self.assertIn(self.notice_sha, origin)
                self.assertIn(f'{crate}-0.3.2\tZlib OR Apache-2.0 OR MIT\tLICENSE.md, ORIGIN.txt',
                              (notices / 'INDEX.tsv').read_text())

    def test_pinned_framework_notices_fail_closed(self):
        for crate in self.archives:
            for defect, expected in (
                ('missing-notice', 'Missing or unsafe upstream notice'),
                ('altered-notice', 'Upstream notice checksum mismatch'),
                ('symlink-notice', 'Missing or unsafe upstream notice'),
                ('wrong-lock', 'Upstream notice lock mismatch'),
                ('wrong-vcs-revision', 'Upstream notice provenance mismatch'),
                ('wrong-vcs-path', 'Upstream notice metadata or VCS path mismatch'),
                ('wrong-source', 'Upstream notice provenance mismatch'),
                ('wrong-license', 'Upstream notice metadata or VCS path mismatch'),
            ):
                with self.subTest(crate=crate, defect=defect):
                    generate, bundle, notice, vcs, lock, metadata = self.fixture(crate)
                    if defect == 'missing-notice':
                        notice.unlink()
                    elif defect == 'altered-notice':
                        notice.write_bytes(notice.read_bytes() + b'altered')
                    elif defect == 'symlink-notice':
                        original = notice.with_suffix('.original')
                        notice.rename(original)
                        notice.symlink_to(original)
                    elif defect == 'wrong-lock':
                        lock.write_text(lock.read_text().replace(self.archives[crate], '0' * 64))
                    elif defect == 'wrong-vcs-revision':
                        vcs.write_text(vcs.read_text().replace(self.revision, '0' * 40))
                    elif defect == 'wrong-vcs-path':
                        vcs.write_text(vcs.read_text().replace(f'framework-crates/{crate}', 'other'))
                    else:
                        graph = json.loads(metadata.read_text())
                        key, value = ('source', 'git+https://example.invalid') if defect == 'wrong-source' else ('license', 'MIT')
                        graph['packages'][1][key] = value
                        metadata.write_text(json.dumps(graph))
                    result = generate()
                    self.assertNotEqual(result.returncode, 0, result.stdout)
                    self.assertIn(expected, result.stderr)
                    self.assertFalse((bundle / 'dependency-notices/INDEX.tsv').exists())


if __name__ == "__main__":
    unittest.main()
