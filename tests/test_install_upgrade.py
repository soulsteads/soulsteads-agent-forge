"""Actual streamed Forge installer, with an inert release and local service double."""
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import unittest

ROOT = Path(__file__).resolve().parents[1]
UNIT = "agent-forge.service"
TAG = "v0.5.0"
REPO = "soulsteads-agent-forge"
BASE = f"https://github.com/soulsteads/{REPO}"
ASSET = f"{REPO}-linux-x86_64.tar.gz"
NAME = "soulsteads-forge"


def fixture_parent(candidates):
    """Match install.sh ownership and mode checks on every ancestor."""
    for candidate in candidates:
        try:
            parent = candidate.resolve()
            if not parent.is_dir() or not os.access(parent, os.W_OK | os.X_OK):
                continue
            chain = (p.stat() for p in (parent, *parent.parents))
            if all(s.st_uid in (0, os.geteuid()) and not s.st_mode & 0o022 for s in chain):
                return parent
        except OSError:
            continue
    raise unittest.SkipTest("Set TMPDIR to a writable directory with trusted ancestors")


@unittest.skipUnless(sys.platform.startswith("linux") and os.getuid() != 0 and shutil.which("cc"),
                     "Requires an ordinary Linux user, compiler and procfs")
class InstallerUpgrade(unittest.TestCase):
    def test_shared_temporary_checkout_is_not_a_fallback(self):
        parent = fixture_parent([Path(tempfile.gettempdir()), Path.home(), ROOT])
        with tempfile.TemporaryDirectory(dir=parent) as folder:
            shared = Path(folder) / "shared"
            checkout = shared / "checkout"
            checkout.mkdir(parents=True)
            shared.chmod(0o777)
            self.assertEqual(fixture_parent([shared, checkout, parent]), parent)
            with self.assertRaises(unittest.SkipTest):
                fixture_parent([shared, checkout])

    def test_installer_replaces_once_and_preserves_unrelated_workspace(self):
        parent = fixture_parent([Path(tempfile.gettempdir()), Path.home(), ROOT])
        for mode in ("running", "inactive", "other-path", "same-byte-old"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory(
                prefix="forge-install-", dir=parent
            ) as tmp:
                root = Path(tmp).resolve()
                home, tools, scratch = (root / name for name in ("home", "tools", "scratch"))
                for directory in (home, tools, scratch):
                    directory.mkdir(mode=0o700)
                bin_dir = home / ".soulsteads/bin"
                bin_dir.mkdir(parents=True, mode=0o700)
                binary = bin_dir / NAME
                config = home / "saved-config"
                config.write_bytes(b"private fixture state")
                new = root / "new"
                for target, version in ((binary, "0.4.0"), (new, TAG[1:])):
                    subprocess.run(["cc", "-x", "c", "-", "-o", target], input=f"""
#include <stdio.h>
#include <string.h>
#include <unistd.h>
int main(int n, char **v) {{
    if (n==2 && !strcmp(v[1],"--version")) {{ puts("soulsteads-forge {version}"); return 0; }}
    if (n==2 && !strcmp(v[1],"--help")) {{ puts("Desktop mode: headless"); return 0; }}
    if (n==2 && !strcmp(v[1],"fixture-run")) for (;;) pause();
    return 98;
}}
""", text=True, check=True)
                package = root / ASSET
                with tarfile.open(package, "w:gz") as bundle:
                    member = tarfile.TarInfo(f"{REPO}-linux-x86_64/{NAME}")
                    member.mode = 0o755
                    member.size = new.stat().st_size
                    bundle.addfile(member, io.BytesIO(new.read_bytes()))
                sums = root / "SHA256SUMS"
                names = [f"{REPO}-{p}.tar.gz" for p in
                         ("linux-x86_64", "linux-aarch64", "macos-arm64", "macos-x86_64")]
                names.extend(f"{REPO}_{TAG[1:]}-1_{a}.deb" for a in ("amd64", "arm64"))
                digest = hashlib.sha256(package.read_bytes()).hexdigest()
                sums.write_text("".join(f"{digest if name == ASSET else '0'*64}  {name}\n" for name in names))

                def shim(name, body):
                    path = tools / name
                    path.write_text(f"#!{sys.executable}\n" + body)
                    path.chmod(0o700)
                shim("curl", f"""import shutil,sys
a=sys.argv[1:];u=a[-1];base={BASE!r};tag={TAG!r}
assert a[0]=='-q'
if u in (base+'/releases/latest',base+'/releases/tag/'+tag):
 print('200\\t'+base+'/releases/tag/'+tag,end='')
elif u in (base+'/releases/download/'+tag+'/SHA256SUMS',base+'/releases/download/'+tag+'/'+{ASSET!r}):
 shutil.copyfile({str(root)!r}+'/'+u.split('/')[-1],a[a.index('--output')+1])
 print('200\\thttps://release-assets.githubusercontent.com/fixture',end='')
else: raise SystemExit(98)
""")
                state = root / "state"
                restart, completed = root / "restart", root / "completed"
                shim("systemctl", f"""import json,sys,time
from pathlib import Path
a=sys.argv[1:]
assert a[0]=='--user' and a[-1]=={UNIT!r}
if a[1]=='show':
 for k,v in json.loads(Path({str(state)!r}).read_text()).items(): print(k+'='+str(v))
elif a[1]=='try-restart':
 with Path({str(restart)!r}).open('a') as f: f.write('try-restart\\n')
 end=time.monotonic()+4
 while not Path({str(completed)!r}).exists() and time.monotonic()<end: time.sleep(.02)
 sys.exit(0 if Path({str(completed)!r}).exists() else 1)
else: raise SystemExit(99)
""")
                first = subprocess.Popen([binary, "fixture-run"])
                children = [first]
                def publish_state(pid, generation):
                    executable = root / "other" if mode == "other-path" else binary
                    state.write_text(json.dumps({"Id": UNIT, "LoadState": "loaded",
                        "ActiveState": "inactive" if mode == "inactive" else "active",
                        "SubState": "dead" if mode == "inactive" else "running",
                        "MainPID": pid, "InvocationID": f"{generation:032x}", "NeedDaemonReload": "no",
                        "ExecStart": f"{{ path={executable} ; argv[]={executable} --home fixture }}" }))
                publish_state(first.pid, 1)
                if mode == "same-byte-old":
                    # The old trusted process was deliberately left running after local maintenance.
                    copy = bin_dir / "staged"
                    shutil.copy2(new, copy)
                    os.replace(copy, binary)
                done = threading.Event()
                errors = []
                def transition():
                    try:
                        while not done.wait(.02):
                            if restart.exists():
                                assert binary.read_bytes() == new.read_bytes()
                                first.terminate()
                                first.wait(timeout=3)
                                child = subprocess.Popen([binary, "fixture-run"])
                                children.append(child)
                                publish_state(child.pid, 2)
                                completed.touch()
                                return
                    except BaseException as exc:
                        errors.append(exc)
                worker = threading.Thread(target=transition)
                worker.start()
                env = {"HOME": str(home), "TMPDIR": str(scratch), "PATH": str(tools) + ":/usr/bin:/bin",
                       "LC_ALL": "C"}
                def run(*args):
                    return subprocess.run(["bash", "-s", "--", *args], input=(ROOT/"install.sh").read_bytes(),
                                          env=env, capture_output=True, timeout=25)
                try:
                    result = run("--version", TAG) if mode != "inactive" else run()
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(restart.exists(), mode == "running")
                    self.assertEqual(binary.read_bytes(), new.read_bytes())
                    self.assertEqual(list(bin_dir.iterdir()), [binary])
                    self.assertEqual(config.read_bytes(), b"private fixture state")
                    self.assertIn(b"http://127.0.0.1:8110/", result.stdout)
                    if mode == "same-byte-old":
                        self.assertIn(b"older Forge executable is still running", result.stdout)
                    if mode == "running":
                        self.assertIn(b"Restarted agent-forge.service", result.stdout)
                        self.assertEqual(len(children), 2)
                        self.assertTrue(Path(f"/proc/{children[1].pid}/exe").samefile(binary))
                    inode = binary.stat().st_ino
                    retry = run("--version", TAG)
                    self.assertEqual(retry.returncode, 0, retry.stderr)
                    self.assertEqual(binary.stat().st_ino, inode)
                    self.assertEqual(len(children), 2 if mode == "running" else 1)
                    self.assertEqual(restart.read_text().splitlines() if restart.exists() else [],
                                     ["try-restart"] if mode == "running" else [])
                    self.assertFalse(errors)
                finally:
                    done.set()
                    worker.join(timeout=5)
                    for child in children:
                        if child.poll() is None:
                            child.terminate()
                        child.wait(timeout=5)
