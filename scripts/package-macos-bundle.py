#!/usr/bin/env python3
"""Assemble a native macOS ARM64 qualification bundle; never uploads it."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import tomllib

TARGET = "aarch64-apple-darwin"


def is_arm64_macho(path: Path) -> bool:
    data = path.read_bytes()[:8]
    if len(data) < 8 or data[:4] not in (b"\xcf\xfa\xed\xfe", b"\xfe\xed\xfa\xcf"):
        return False
    endian = "<" if data[:4] == b"\xcf\xfa\xed\xfe" else ">"
    return struct.unpack(endian + "I", data[4:8])[0] == 0x0100000C


def selected_packages(metadata: dict, tree_path: Path) -> dict[tuple[str, str], dict]:
    tree = []
    for line in tree_path.read_text().splitlines():
        match = re.fullmatch(r"([\w-]+) v(\S+)(?: .*)?", line)
        if match is None:
            raise ValueError("Unexpected cargo tree package format")
        tree.append(match.groups())
    root = next(pkg for pkg in metadata["packages"] if pkg["id"] == metadata["resolve"]["root"])
    if not tree or tree[0] != (root["name"], root["version"]):
        raise ValueError("Cargo tree and metadata roots differ")
    selected = set(tree[1:])
    packages = {}
    for pkg in metadata["packages"]:
        key = (pkg["name"], pkg["version"])
        if key in selected:
            if key in packages:
                raise ValueError(f"Ambiguous metadata package: {key[0]}-{key[1]}")
            packages[key] = pkg
    if selected != packages.keys():
        raise ValueError("Cargo tree package missing from metadata")
    return packages


def copy_dependency_notices(root: Path, dest: Path, metadata_path: Path, tree_path: Path) -> None:
    metadata = json.loads(metadata_path.read_text())
    packages = selected_packages(metadata, tree_path)
    fallbacks = json.loads((root / "scripts/release-notices/upstream.json").read_text())
    notices = dest / "dependency-notices"
    notices.mkdir()
    legal = re.compile(r"(license|licence|copying|copyright|notice|patents|unlicense)(?:$|[._-])", re.I)
    rows = []
    for key in sorted(packages):
        pkg = packages[key]
        source = Path(pkg["manifest_path"]).parent.resolve()
        target = notices / f"{pkg['name']}-{pkg['version']}"
        files = {p for p in source.rglob("*") if p.is_file() and legal.match(p.name) and p.suffix != ".rs"}
        if pkg["license_file"]:
            files.add(source / pkg["license_file"])
        if target.name == "crc-catalog-2.5.0":
            files.update(source / "LICENSES" / name for name in ("Apache-2.0.txt", "MIT.txt"))
        copied = []
        for path in sorted(files):
            relative = path.relative_to(source)
            if ".." in relative.parts or not path.resolve().is_relative_to(source):
                raise ValueError(f"License file outside crate: {target.name}")
            if not path.is_file() or not path.read_bytes().strip():
                raise ValueError(f"Missing or empty notice for {target.name}: {relative}")
            out = target / relative
            out.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, out)
            copied.append(relative.as_posix())
        if not copied:
            fallback = fallbacks.get(target.name)
            if fallback is None:
                raise ValueError(f"No notice files for {target.name}")
            vcs = json.loads((source / ".cargo_vcs_info.json").read_text())
            if (pkg["source"] != "registry+https://github.com/rust-lang/crates.io-index"
                    or pkg["repository"] != fallback["repository"]
                    or vcs["git"]["sha1"] != fallback["commit"]):
                raise ValueError(f"Upstream notice provenance mismatch for {target.name}")
            data = (root / "scripts/release-notices" / fallback["file"]).read_bytes()
            if not data.strip() or hashlib.sha256(data).hexdigest() != fallback["sha256"]:
                raise ValueError(f"Upstream notice checksum mismatch for {target.name}")
            target.mkdir()
            (target / fallback["member"]).write_bytes(data)
            copied.append(fallback["member"])
        rows.append(f"{target.name}\t{pkg['license'] or 'See packaged license file'}\t{', '.join(copied)}\n")
    (notices / "INDEX.tsv").write_text("Crate\tDeclared license\tBundled notice files\n" + "".join(rows))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True)
    parser.add_argument("binary", type=Path)
    parser.add_argument("metadata", type=Path)
    parser.add_argument("tree", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    if args.target != TARGET:
        raise SystemExit(f"Only native {TARGET} qualification is supported")
    binary = args.binary.resolve(strict=True)
    if not binary.is_file() or not is_arm64_macho(binary):
        raise SystemExit("Candidate executable is not a thin arm64 Mach-O binary")
    root = Path(__file__).resolve().parents[1]
    dest = args.destination.resolve()
    if dest.exists() or dest.is_symlink():
        raise SystemExit("Destination must not already exist")
    dest.mkdir(parents=True)
    try:
        out = dest / "soulsteads-forge"
        shutil.copyfile(binary, out)
        out.chmod(0o755)
        for name in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"):
            shutil.copyfile(root / name, dest / name)
        copy_dependency_notices(root, dest, args.metadata.resolve(strict=True), args.tree.resolve(strict=True))
    except Exception:
        shutil.rmtree(dest)
        raise
    print(dest)


if __name__ == "__main__":
    main()
