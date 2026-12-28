"""Run opt-in quickstart refusal checks against the installed CI PostgreSQL service."""

import os
from pathlib import Path
import secrets
from shutil import which
import subprocess
from tempfile import TemporaryDirectory
from urllib.parse import unquote, urlsplit


PROBES = {
    "large_object": (
        "SELECT pg_catalog.lo_from_bytea(0, pg_catalog.decode('666f726765', 'hex'))",
        "SELECT encode(pg_catalog.lo_get(oid), 'hex') FROM pg_catalog.pg_largeobject_metadata",
        "666f726765",
    ),
    "publication": (
        "CREATE PUBLICATION forge_guard_fixture",
        "SELECT pubname FROM pg_catalog.pg_publication",
        "forge_guard_fixture",
    ),
    "foreign_wrapper": (
        "CREATE FOREIGN DATA WRAPPER forge_guard_fixture",
        "SELECT fdwname FROM pg_catalog.pg_foreign_data_wrapper",
        "forge_guard_fixture",
    ),
}
RELATIONS = """
    SELECT n.nspname || '.' || c.relname
    FROM pg_catalog.pg_class c
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname NOT IN ('information_schema', 'pg_catalog') AND n.nspname !~ '^pg_'
    ORDER BY 1
"""


def psql(client, env, database, statement):
    result = subprocess.run(
        [client, "-X", "-w", "-qAt", "-v", "ON_ERROR_STOP=1"],
        input=statement, env={**env, "PGDATABASE": database},
        capture_output=True, text=True, timeout=15,
    )
    if result.returncode:
        raise RuntimeError("could not initialize or verify the disposable PostgreSQL fixture")
    return result.stdout.strip()


def clean_credentials(output, url, password):
    assert password not in output, "quickstart reported a clear password"
    assert url not in output, "quickstart reported its connection string"


def main():
    raw_url = os.environ["FORGE_QUICKSTART_TEST_POSTGRES_ADMIN_URL"]
    source = urlsplit(raw_url)
    assert source.scheme == "postgresql" and source.hostname == "127.0.0.1"
    assert source.port and source.username and source.password
    assert source.path == "/postgres" and not source.query and not source.fragment
    client = which("psql")
    assert client is not None, "the installed smoke requires the PostgreSQL client"
    binary = str(Path(os.environ["FORGE_BINARY"]).resolve(strict=True))
    script = Path(__file__).resolve().parents[1] / "scripts" / "run-demo.sh"
    owner = {
        key: value for key, value in os.environ.items()
        if not key.startswith(("PG", "FORGE_"))
    }
    password = unquote(source.password)
    client_env = dict(owner, PGHOST=source.hostname, PGPORT=str(source.port),
                      PGUSER=unquote(source.username), PGPASSWORD=password,
                      PGPASSFILE=os.devnull, PGSERVICEFILE=os.devnull, PGCONNECT_TIMEOUT="5")
    created = []
    try:
        with TemporaryDirectory(prefix="forge-quickstart-catalog-smoke-") as scratch:
            for name, (initialize, readback, expected) in PROBES.items():
                database = f"forge_quickstart_{secrets.token_hex(10)}"
                psql(client, client_env, "postgres", f"CREATE DATABASE {database}")
                created.append(database)
                psql(client, client_env, database, initialize)
                assert psql(client, client_env, database, readback) == expected
                assert psql(client, client_env, database, RELATIONS) == ""
                destination = source._replace(path=f"/{database}").geturl()
                result = subprocess.run(
                    ["bash", str(script), "--empty-database", "--smoke"],
                    env=dict(owner, FORGE_DATABASE_URL=destination, FORGE_BINARY=binary,
                             TMPDIR=scratch), text=True, capture_output=True, timeout=20,
                )
                clean_credentials(result.stdout + result.stderr, destination, password)
                assert result.returncode == 1 and "target PostgreSQL database is not empty" in result.stderr, name
                assert psql(client, client_env, database, readback) == expected
                assert psql(client, client_env, database, RELATIONS) == ""
                for state in Path(scratch).glob("forge-quickstart.*"):
                    assert not (state / "home").exists(), "Forge was activated before refusal"
                    assert not (state / "preflight.pgpass").exists(), "credential file was retained"
                print(f"PASS {name}: quickstart refused before startup and preserved the PostgreSQL fixture", flush=True)
    finally:
        for database in reversed(created):
            psql(client, client_env, "postgres", f"DROP DATABASE {database}")


if __name__ == "__main__":
    main()
