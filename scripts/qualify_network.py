#!/usr/bin/env python3
"""Durable multi-actor Streamable HTTP MCP qualification.

Requires FORGE_BINARY, FORGE_DATABASE_URL (an empty dedicated PostgreSQL database),
and FORGE_TEST_STATE (a nonexistent directory outside the checkout). It owns the
fresh Forge home and loopback service, creates only synthetic echo work, uses two
separate scoped actor credentials, and writes redacted retained evidence beneath
FORGE_TEST_STATE. No model, Codex, or external agent host is exercised.
"""
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import secrets
import signal
import subprocess
import time
import urllib.error
import urllib.request


EXPECTED_ACTORS = frozenset(("alpha", "beta"))
ACTIVE = frozenset(("ADMITTED", "PENDING", "ENQUEUED", "DELAYED"))


def required_environment():
    return ("FORGE_BINARY", "FORGE_DATABASE_URL", "FORGE_TEST_STATE")


def main():
    os.umask(0o077)
    missing = [name for name in required_environment() if not os.environ.get(name)]
    assert not missing, f"missing required environment: {', '.join(missing)}"
    state = Path(os.environ["FORGE_TEST_STATE"]).resolve()
    assert not state.exists(), f"FORGE_TEST_STATE must not exist: {state}"
    state.mkdir(parents=True, mode=0o700)
    binary = Path(os.environ["FORGE_BINARY"]).resolve(strict=True)
    assert binary.read_bytes()[:4] == b"\x7fELF", "candidate must be a native ELF"
    home = state / "home"
    port = os.environ.get("FORGE_NETWORK_TEST_PORT", "18220")
    url = f"http://127.0.0.1:{port}"
    base = [str(binary), "--home", str(home)]
    subprocess.run(base + ["init"], check=True, capture_output=True, timeout=20)
    config_path = home / "config.json"
    config = json.loads(config_path.read_text())
    tokens = {}
    for actor in sorted(EXPECTED_ACTORS):
        tokens[actor] = secrets.token_hex(32)
        config["actors"][actor] = {
            "token": tokens[actor],
            "capabilities": ["read", "register", "execute"],
            "types": ["echo"],
        }
    config.setdefault("server", {})["mcp_http"] = True
    config_path.write_text(json.dumps(config) + "\n")
    config_path.chmod(0o600)
    events = []
    proc = None
    log = (state / "server.log").open("w")

    def record(case, **values):
        events.append({"case": case, **values})

    def start():
        nonlocal proc
        proc = subprocess.Popen(
            base + ["serve", "--port", port],
            env=os.environ.copy(),
            stdout=log,
            stderr=log,
        )
        for _ in range(120):
            assert proc.poll() is None, "service exited; inspect retained server.log"
            try:
                with urllib.request.urlopen(url, timeout=1) as response:
                    if response.status == 200:
                        return
            except (urllib.error.URLError, TimeoutError):
                pass
            time.sleep(0.25)
        raise AssertionError("service startup deadline")

    def stop():
        if proc is not None and proc.poll() is None:
            proc.send_signal(signal.SIGTERM)
            try:
                proc.wait(timeout=30)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=5)
                raise

    def rpc(actor, method, params, request_id):
        request = urllib.request.Request(
            url + "/mcp",
            data=json.dumps(
                {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}
            ).encode(),
            headers={
                "Authorization": "Bearer " + tokens[actor],
                "Accept": "application/json, text/event-stream",
                "Content-Type": "application/json",
                "MCP-Protocol-Version": "2025-06-18",
            },
        )
        with urllib.request.urlopen(request, timeout=30) as response:
            assert response.status == 200, (method, response.status)
            body = json.load(response)
        assert body.get("id") == request_id and "error" not in body, body
        return body["result"]

    def initialize(actor):
        result = rpc(
            actor,
            "initialize",
            {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "forge-network-qualification", "version": "1"},
            },
            1,
        )
        assert isinstance(result["capabilities"]["tools"], dict)
        listed = rpc(actor, "tools/list", {}, 2)
        names = {tool["name"] for tool in listed["tools"]}
        assert {"forge_register", "forge_run", "forge_inspect", "forge_runs"} <= names
        return len(names)

    def tool(actor, name, arguments, request_id=3, expect_error=False):
        result = rpc(actor, "tools/call", {"name": name, "arguments": arguments}, request_id)
        is_error = result.get("isError", False)
        assert is_error == expect_error, result
        text = result["content"][0]["text"]
        return text if expect_error else json.loads(text)

    def inspect(actor, run_id, request_id=4):
        return tool(actor, "forge_inspect", {"run_id": run_id}, request_id)

    def wait_terminal(actor, run_id):
        for sequence in range(160):
            result = inspect(actor, run_id, 1000 + sequence)
            if result["status"] not in ACTIVE:
                assert result["status"] == "SUCCESS", result
                return result
            time.sleep(0.25)
        raise AssertionError(f"run deadline: {run_id}")

    try:
        start()
        tool_counts = {actor: initialize(actor) for actor in sorted(EXPECTED_ACTORS)}
        record("streamable-http-initialize-and-discovery", actors=sorted(tool_counts), tool_counts=tool_counts)

        definitions = {
            actor: {
                "type": "echo",
                "input": {"text": f"NETWORK_{actor.upper()}", "delay": 3},
            }
            for actor in EXPECTED_ACTORS
        }
        work_ids = {actor: f"network-{actor}" for actor in EXPECTED_ACTORS}
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            registered = dict(
                zip(
                    sorted(EXPECTED_ACTORS),
                    pool.map(
                        lambda actor: tool(
                            actor,
                            "forge_register",
                            {"work_id": work_ids[actor], "definition": definitions[actor]},
                            10,
                        ),
                        sorted(EXPECTED_ACTORS),
                    ),
                )
            )
        assert {registered[actor]["id"] for actor in EXPECTED_ACTORS} == set(work_ids.values())

        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            submissions = dict(
                zip(
                    sorted(EXPECTED_ACTORS),
                    pool.map(
                        lambda actor: tool(
                            actor,
                            "forge_run",
                            {"work_id": work_ids[actor], "key": "parallel-once"},
                            11,
                        ),
                        sorted(EXPECTED_ACTORS),
                    ),
                )
            )
        run_ids = {actor: submissions[actor]["run_id"] for actor in EXPECTED_ACTORS}
        assert len(set(run_ids.values())) == 2

        active_sample = None
        for sequence in range(24):
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                views = dict(
                    zip(
                        sorted(EXPECTED_ACTORS),
                        pool.map(
                            lambda actor: inspect(actor, run_ids[actor], 100 + sequence),
                            sorted(EXPECTED_ACTORS),
                        ),
                    )
                )
            if all(view["status"] in ACTIVE for view in views.values()):
                active_sample = {actor: view["status"] for actor, view in views.items()}
                break
            time.sleep(0.15)
        assert active_sample is not None, "two scoped runs were never concurrently active"
        denied = tool("beta", "forge_inspect", {"run_id": run_ids["alpha"]}, 300, expect_error=True)
        assert denied == "run missing or outside your scope", denied

        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            terminal = dict(
                zip(
                    sorted(EXPECTED_ACTORS),
                    pool.map(
                        lambda actor: wait_terminal(actor, run_ids[actor]),
                        sorted(EXPECTED_ACTORS),
                    ),
                )
            )
        assert {
            actor: terminal[actor]["output"]["text"] for actor in EXPECTED_ACTORS
        } == {"alpha": "NETWORK_ALPHA", "beta": "NETWORK_BETA"}
        record(
            "concurrent-scoped-work-and-reads",
            work_ids=work_ids,
            run_ids=run_ids,
            active_sample=active_sample,
            cross_actor_read_refused=True,
            outputs={actor: terminal[actor]["output"]["text"] for actor in EXPECTED_ACTORS},
        )

        stop()
        start()
        reconnect_tools = {actor: initialize(actor) for actor in sorted(EXPECTED_ACTORS)}
        retained = {actor: inspect(actor, run_ids[actor], 400) for actor in EXPECTED_ACTORS}
        assert all(row["status"] == "SUCCESS" for row in retained.values())
        assert all(row["output"]["text"] == f"NETWORK_{actor.upper()}" for actor, row in retained.items())
        record(
            "restart-reconnect-and-retained-outcomes",
            reconnect_actors=sorted(reconnect_tools),
            run_ids=run_ids,
            statuses={actor: row["status"] for actor, row in retained.items()},
        )

        evidence = {
            "passed": True,
            "candidate_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            "mcp_endpoint": "/mcp",
            "actors": sorted(EXPECTED_ACTORS),
            "events": events,
            "limitations": "Synthetic echo work only; no model, Codex, external agent host, remote ingress, or clustered execution is exercised.",
        }
        (state / "evidence.json").write_text(json.dumps(evidence, indent=2) + "\n")
        print(json.dumps({"passed": True, "evidence": str(state / "evidence.json")}))
    finally:
        stop()
        log.close()
        partial = {"events": events, "actors": sorted(EXPECTED_ACTORS)}
        raw = json.dumps(partial, indent=2) + "\n"
        assert not any(token in raw for token in tokens.values())
        (state / "partial-evidence.json").write_text(raw)


if __name__ == "__main__":
    main()
