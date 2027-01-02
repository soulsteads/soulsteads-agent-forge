"""Run against a built Forge binary with a loopback inspect stub and a private home."""
import hashlib
import json
import os
from pathlib import Path
import secrets
import struct
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
import zlib


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def image():
    header = struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"tEXt", b"label\0private")
            + chunk(b"IDAT", zlib.compress(b"\x00\xff\x00\x00\xff")) + chunk(b"IEND", b""))


def main(binary):
    actors = [secrets.token_hex(32) for _ in range(3)]

    class Inspect(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            allowed = (self.path == "/api" and self.headers.get("Authorization") in
                       ["Bearer " + t for t in actors[:2]] and
                       body == {"method": "inspect", "params": {"run_id": "approved"}})
            self.send_response(200 if allowed else 403)
            self.end_headers()
            reply = {"ok": allowed}
            if allowed:
                reply["result"] = {"params": references, "output": {"evidence_images": references}}
            self.wfile.write(json.dumps(reply).encode())

    with tempfile.TemporaryDirectory() as tmp, HTTPServer(("127.0.0.1", 0), Inspect) as server:
        home = Path(tmp) / "forge"

        def run(*args, actor=0, ok=True):
            env = dict(HOME=tmp, PATH=os.defpath, FORGE_TOKEN=actors[actor],
                       FORGE_URL=f"http://127.0.0.1:{server.server_port}")
            p = subprocess.run([binary, "--home", home, *args], capture_output=True, env=env, timeout=15)
            assert (p.returncode == 0) == ok, (args[0], p.returncode)
            if ok and args[0] == "images":
                return json.loads(p.stdout)

        run("init")
        source = Path(tmp) / "test.png"
        source.write_bytes(image())
        reference = run("images", "import", "not-installed", source)
        references = [reference]
        assert reference["plugin"] == "not-installed"
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            for actor in range(2):
                assert run("images", "list", "approved", actor=actor) == [reference]
            target = Path(tmp) / "evidence.png"
            export = ("images", "export", "approved", reference["sha256"], target)
            run("images", "list", "approved", actor=2, ok=False)
            run(*export, actor=2, ok=False)
            run("images", "export", "other", reference["sha256"], target, ok=False)
            assert not target.exists()
            assert run(*export, actor=1) == reference
            data = target.read_bytes()
            assert hashlib.sha256(data).hexdigest() == reference["sha256"]
            assert b"private" not in data and target.stat().st_mode & 0o077 == 0
            run(*export, ok=False)
            assert target.read_bytes() == data
            second = run("images", "import", "second-plugin", source)
            assert reference["sha256"] == second["sha256"]
            references.append(second)
            assert run("images", "list", "approved") == [reference, second]
            other = Path(tmp) / "second.png"
            duplicate = ("images", "export", "approved", second["sha256"], other)
            run(*duplicate, ok=False)
            run(*duplicate, "--plugin", "different", ok=False)
            assert not other.exists()
            assert run(*duplicate, "--plugin", "second-plugin") == second
            assert other.read_bytes() == data
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    main(sys.argv[1])
