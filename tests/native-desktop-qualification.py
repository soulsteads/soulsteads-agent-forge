"""Exercise the same installed Forge executable against a disposable local page."""
import contextlib
import http.server
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import parse_qs, urlsplit

PAGE = b"""<!doctype html><title>Forge native qualification</title>
<h1>Forge native qualification</h1><script>
fetch('/record?' + new URLSearchParams({
  desktop: navigator.userAgent.match(/ SoulsteadsDesktop\\/([a-z]+)$/)?.[1] || 'none',
  bridge: !!window.__TAURI_INTERNALS__ || !!window.__TAURI__ ||
    !!(window.webkit && window.webkit.messageHandlers.ipc)
}));
</script>"""

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        p = urlsplit(self.path)
        self.server.records.append((p.path, parse_qs(p.query)))
        body = b"" if p.path == "/record" else PAGE
        self.send_response(200)
        self.send_header("X-Soulsteads-Product", self.server.product)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

@contextlib.contextmanager
def server(product):
    httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    httpd.product = product
    httpd.records = []
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    try:
        yield httpd
    finally:
        httpd.shutdown()
        httpd.server_close()
        thread.join()

@contextlib.contextmanager
def app(binary, env, port, log_path):
    # Direct actual product app command. Never name a second desktop executable.
    with log_path.open("w") as log:
        child = subprocess.Popen([str(binary), "app", "--port", str(port)],
                                 env=env, stdout=log, stderr=log)
        try:
            yield child
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()

def await_record(fixture, predicate, child, log, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if child.poll() is not None:
            raise AssertionError(f"Forge app exited: {log.read_text()[-2000:]}")
        for row in list(fixture.records):
            if predicate(row):
                return row
        time.sleep(.1)
    raise AssertionError(f"No expected synthetic native response: {log.read_text()[-2000:]}")

def memory_kib(pid):
    """Measure owned process and descendants only; PSS avoids shared-page double-counting."""
    pids = {pid}
    queue = [pid]
    while queue:
        parent = queue.pop()
        for task_children in Path("/proc", str(parent), "task").glob("*/children"):
            try:
                children = [int(p) for p in task_children.read_text().split()]
            except (FileNotFoundError, ProcessLookupError):
                continue
            for child in children:
                if child not in pids:
                    pids.add(child)
                    queue.append(child)
    result = {"Rss": 0, "Pss": 0}
    for process in pids:
        try:
            for line in Path("/proc", str(process), "smaps_rollup").read_text().splitlines():
                key, _, rest = line.partition(":")
                if key in result:
                    result[key] += int(rest.split()[0])
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            pass
    return result, len(pids)

def qualify(headless, gui):
    with tempfile.TemporaryDirectory(prefix="forge-native-desktop-") as tmp:
        root = Path(tmp)
        env = dict(os.environ, GDK_BACKEND="x11")
        for name in ("HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"):
            path = root / name.lower()
            path.mkdir(mode=0o700)
            env[name] = str(path)
        for binary in (headless, gui):
            assert binary.name == "soulsteads-forge"
        assert sorted(p.name for p in gui.parent.iterdir()) == [gui.name]
        assert subprocess.check_output([str(headless), "--version"], env=env) == subprocess.check_output([str(gui), "--version"], env=env)
        marker = root / "unexpected-helper"
        helper = headless.parent / "soulsteads-forge-desktop"
        helper.write_text(f"#!/bin/sh\ntouch '{marker}'\n")
        helper.chmod(0o700)
        try:
            result = subprocess.run([str(headless), "app", "--port", "9876"], env=env,
                                    check=True, text=True, capture_output=True, timeout=10)
            assert "http://127.0.0.1:9876/" in result.stdout
            assert "when Forge dashboard is running" in result.stdout
            assert not marker.exists()
        finally:
            helper.unlink()
        # The same actual native binary must report a safe actionable GUI error
        # when run outside a graphical session, not unrelated database recovery.
        no_display = {key: value for key, value in env.items()
                      if key not in ("DISPLAY", "WAYLAND_DISPLAY")}
        refused = subprocess.run([str(gui), "app", "--port", "9876"],
                                 env=no_display, text=True, capture_output=True, timeout=10)
        assert refused.returncode != 0
        assert "Could not open the native Forge dashboard." in refused.stderr, refused.stderr
        assert "database connectivity and recovery markers" not in refused.stderr
        log = root / "app.log"
        with server("forge") as fixture, app(gui, env, fixture.server_port, log) as child:
            assert Path("/proc", str(child.pid), "exe").resolve() == gui.resolve()
            _, query = await_record(fixture, lambda row: row[0] == "/record", child, log)
            assert query == {"desktop": ["forge"], "bridge": ["false"]}, query
            time.sleep(3)
            assert child.poll() is None
            memory, count = memory_kib(child.pid)
            print(f"Native idle app and {count - 1} descendant processes: RSS {memory['Rss']} KiB, PSS {memory['Pss']} KiB")
        # Wrong identified product must not execute the page's script.
        with server("messaging") as fixture, app(gui, env, fixture.server_port, log) as child:
            await_record(fixture, lambda row: row[0] == "/", child, log)
            time.sleep(2)
            assert child.poll() is None
            assert not any(row[0] == "/record" for row in fixture.records)
        print("Both same-name variants verified: headless browser guidance, native document in actual WebKit, wrong-product refusal.")

if __name__ == "__main__":
    qualify(*(Path(p).resolve(strict=True) for p in sys.argv[1:]))
