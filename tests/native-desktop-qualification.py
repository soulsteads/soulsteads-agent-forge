"""Verify installed Forge native WebKit and a real disposable PostgreSQL owner console."""
import contextlib
import http.server
import json
import os
from pathlib import Path
import pwd
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from urllib.parse import parse_qs, urlsplit

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

FIXTURE_DATABASE = "postgresql://forge:fixture-only@127.0.0.1:5432/forge_native_desktop_ci"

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

def wait(check, label, timeout=30):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        try:
            if result := check():
                return result
        except (RuntimeError, GLib.Error, OSError):
            pass
        time.sleep(0.15)
    raise AssertionError(label)


def nodes(node):
    yield node
    for index in range(node.get_child_count()):
        child = node.get_child_at_index(index)
        if child is not None:
            yield from nodes(child)


def process_tree(pid):
    owned = {pid}
    pending = [pid]
    while pending:
        current = pending.pop()
        for listing in Path("/proc", str(current), "task").glob("*/children"):
            try:
                children = [int(item) for item in listing.read_text().split()]
            except FileNotFoundError:
                continue
            for descendant in children:
                if descendant not in owned:
                    owned.add(descendant)
                    pending.append(descendant)
    return owned


def find(pid, text, roles=None, prefix=False):
    owned = process_tree(pid)
    desktop = Atspi.get_desktop(0)
    for index in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(index)
        if app is None or app.get_process_id() not in owned:
            continue
        for node in nodes(app):
            if (((node.get_name() or "").startswith(text) if prefix else node.get_name() == text)
                    and (roles is None or node.get_role() in roles)
                    and node.get_state_set().contains(Atspi.StateType.SHOWING)):
                return node
    return None


def fill(pid, name, value):
    node = wait(lambda: find(pid, name, (Atspi.Role.ENTRY, Atspi.Role.TEXT, Atspi.Role.PASSWORD_TEXT)), name)
    assert Atspi.EditableText.set_text_contents(node, value)


def click(pid, name, roles):
    node = wait(lambda: find(pid, name, roles), name)
    assert Atspi.Action.do_action(node, 0)



def close_window(proc, env, title):
    def window_id():
        result = subprocess.run(["xdotool", "search", "--onlyvisible", "--pid", str(proc.pid)], env=env, capture_output=True, text=True)
        ids = []
        for item in result.stdout.splitlines():
            name = subprocess.run(["xdotool", "getwindowname", item], env=env, capture_output=True, text=True)
            if name.returncode == 0 and name.stdout.strip() == title:
                ids.append(item)
        return ids[0] if len(ids) == 1 else None
    window = wait(window_id, "owned native window")
    subprocess.run(["xdotool", "windowactivate", "--sync", window], env=env, check=True, timeout=6)
    subprocess.run(["xdotool", "key", "alt+F4"], env=env, check=True, timeout=6)
    assert proc.wait(timeout=15) == 0, "native close did not exit normally"


def window_manager_ready(env):
    result = subprocess.run(["xprop", "-root", "_NET_SUPPORTING_WM_CHECK"], env=env, capture_output=True, text=True)
    return result.returncode == 0 and "window id #" in result.stdout


@contextlib.contextmanager
def child(binary, argv, env, log, cwd):
    with log.open("wb") as output:
        proc = subprocess.Popen([str(binary), *argv], env=env, cwd=cwd, stdout=output, stderr=output)
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=10)

def verify_owner(gui, env, root, home):
    # Only the explicitly approved disposable hosted database is admitted. The
    # real setup itself also refuses a reused home or nonempty PostgreSQL DB.
    assert os.environ.get("FORGE_DESKTOP_TEST_DATABASE_URL") == FIXTURE_DATABASE, "dedicated Forge fixture database required"
    state = root / "forge-private"
    no_display = {key: value for key, value in env.items() if key not in ("DISPLAY", "WAYLAND_DISPLAY")}
    service_env = dict(no_display, FORGE_DATABASE_URL=FIXTURE_DATABASE)
    with socket.socket() as available:
        available.bind(("127.0.0.1", 0))
        port = available.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    def responding():
        with opener.open(url + "/", timeout=2) as response:
            return response.status == 200 and response.headers.get("X-Soulsteads-Product") == "forge"
    def account_mode():
        with opener.open(url + "/api/browser/account", timeout=2) as response:
            return json.load(response).get("mode")
    def unauthenticated():
        try:
            opener.open(url + "/api/browser/session", timeout=2).close()
        except urllib.error.HTTPError as error:
            return error.code == 401
        return False
    base = ["--home", str(state)]
    # The actual setup command owns normal PostgreSQL initialization. No
    # xdg-open in a second browser: the real private one-use invitation must
    # be consumed only by the native GUI we launch explicitly below.
    with child(gui, [*base, "setup", "--port", str(port)], service_env, root / "forge-service.log", home) as service:
        launcher = state / "open-setup.html"
        wait(lambda: launcher.is_file() and responding() and account_mode() == "local_enrollment", "actual Forge private owner setup", 75)
        assert launcher.stat().st_mode & 0o077 == 0 and unauthenticated()
        config = state / "config.json"
        assert config.stat().st_mode & 0o077 == 0
        policy = json.loads(config.read_text())
        assert not policy["models"] and not policy["plugins"] and not policy["runners"]
        del policy
        wrong = port + 1 if port < 65535 else port - 1
        refused = subprocess.run([gui, *base, "app", "--port", str(wrong), "--open-setup", launcher],
                                 env=env, cwd=home, capture_output=True, timeout=12)
        assert refused.returncode != 0 and launcher.is_file()
        password = "Disposable fixture " + secrets.token_hex(12)
        with child(gui, [*base, "app", "--port", str(port)], env, root / "forge-owner.log", home) as window:
            wait(lambda: find(window.pid, "Create account", (Atspi.Role.PUSH_BUTTON,)), "native actual Forge first-owner form")
            assert Path(f"/proc/{window.pid}/exe").resolve() == gui.resolve()
            assert Path(f"/proc/{service.pid}/exe").resolve() == gui.resolve()
            fill(window.pid, "Username", "fixture-owner")
            fill(window.pid, "Password", password)
            click(window.pid, "Create account", (Atspi.Role.PUSH_BUTTON,))
            wait(lambda: find(window.pid, "Sign in", (Atspi.Role.PUSH_BUTTON,)) and account_mode() == "account", "native disposable owner created")
            fill(window.pid, "Username", "fixture-owner")
            fill(window.pid, "Password", password)
            click(window.pid, "Sign in", (Atspi.Role.PUSH_BUTTON,))
            wait(lambda: find(window.pid, "Sign out", (Atspi.Role.PUSH_BUTTON,)), "native signed-in Forge owner")
            wait(lambda: find(window.pid, "Current as of ", prefix=True), "actual authenticated dashboard snapshot")
            close_window(window, env, "Soulsteads Forge")
        assert service.poll() is None and responding() and account_mode() == "account"
        with child(gui, [*base, "app"], env, root / "forge-reopen.log", home) as window:
            # The same native product/port profile restores the browser session;
            # no API key, injected token or test-only route is used.
            wait(lambda: find(window.pid, "Sign out", (Atspi.Role.PUSH_BUTTON,)), "returning actual Forge owner console")
            wait(lambda: find(window.pid, "Current as of ", prefix=True), "returning dashboard snapshot")
            click(window.pid, "Sign out", (Atspi.Role.PUSH_BUTTON,))
            wait(lambda: find(window.pid, "Sign in", (Atspi.Role.PUSH_BUTTON,)), "native owner logout")
            close_window(window, env, "Soulsteads Forge")
        with child(gui, [*base, "app"], env, root / "forge-signed-out.log", home) as window:
            wait(lambda: find(window.pid, "Sign in", (Atspi.Role.PUSH_BUTTON,)), "same native profile remains signed out")
            assert not find(window.pid, "Sign out", (Atspi.Role.PUSH_BUTTON,))
            close_window(window, env, "Soulsteads Forge")
        assert service.poll() is None and responding() and account_mode() == "account" and unauthenticated()
        print("Actual Forge native owner enrolled, signed in, loaded the dashboard, closed normally, recovered the same local profile and signed out; original PostgreSQL-backed foreground service stayed running.", flush=True)


def qualify(headless, gui):
    Atspi.init()
    with tempfile.TemporaryDirectory(prefix="forge-native-desktop-") as tmp:
        root = Path(tmp)
        session_keys = ("PATH", "LANG", "LC_ALL", "DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR")
        env = {key: os.environ[key] for key in session_keys if key in os.environ}
        env["GDK_BACKEND"] = "x11"
        env["USER"] = env["LOGNAME"] = pwd.getpwuid(os.getuid()).pw_name
        for name in ("HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"):
            path = root / name.lower()
            path.mkdir(mode=0o700)
            env[name] = str(path)
        home = Path(env["HOME"])
        for binary in (headless, gui):
            assert binary.name == "soulsteads-forge"
        assert sorted(p.name for p in gui.parent.iterdir()) == [gui.name]
        no_display = {key: value for key, value in env.items() if key not in ("DISPLAY", "WAYLAND_DISPLAY")}
        assert subprocess.check_output([str(headless), "--version"], env=no_display) == subprocess.check_output([str(gui), "--version"], env=no_display)
        assert "Desktop mode: headless" in subprocess.check_output([headless, "--help"], env=no_display, text=True).splitlines()
        assert "Desktop mode: integrated" in subprocess.check_output([gui, "--help"], env=no_display, text=True).splitlines()
        marker = root / "unexpected-helper"
        helper = headless.parent / "soulsteads-forge-desktop"
        assert not helper.exists() and not helper.is_symlink()
        helper.write_text(f"#!/bin/sh\ntouch '{marker}'\n")
        helper.chmod(0o700)
        try:
            result = subprocess.run([str(headless), "app", "--port", "9876"], env=no_display,
                                    check=True, text=True, capture_output=True, timeout=10)
            assert "http://127.0.0.1:9876/" in result.stdout
            assert "when Forge dashboard is running" in result.stdout
            assert not marker.exists()
        finally:
            helper.unlink()
        # Preserve the exact previous safe native-error diagnostic regression.
        refused = subprocess.run([str(gui), "app", "--port", "9876"],
                                 env=no_display, text=True, capture_output=True, timeout=10)
        assert refused.returncode != 0
        assert "Could not open the native Forge dashboard." in refused.stderr
        assert "database connectivity and recovery markers" not in refused.stderr
        log = root / "app.log"
        with child(Path("/usr/bin/openbox"), ["--sm-disable"], env, root / "window-manager.log", home):
            wait(lambda: window_manager_ready(env), "isolated graphical window manager")
            # Preserve the bounded synthetic identity/bridge fixture independently
            # of the real product owner's authority and database.
            with server("forge") as fixture, app(gui, env, fixture.server_port, log) as window:
                assert Path("/proc", str(window.pid), "exe").resolve() == gui.resolve()
                _, query = await_record(fixture, lambda row: row[0] == "/record", window, log)
                assert query == {"desktop": ["forge"], "bridge": ["false"]}, query
                close_window(window, env, "Soulsteads Forge")
            with server("messaging") as fixture, app(gui, env, fixture.server_port, log) as window:
                await_record(fixture, lambda row: row[0] == "/", window, log)
                time.sleep(2)
                assert window.poll() is None and not any(row[0] == "/record" for row in fixture.records)
                close_window(window, env, "Soulsteads Forge")
            print("Same-name variants: headless guidance, safe no-display failure, native WebKit document/bridge and wrong-product refusal.", flush=True)
            verify_owner(gui, env, root, home)


if __name__ == "__main__":
    qualify(*(Path(p).resolve(strict=True) for p in sys.argv[1:]))
