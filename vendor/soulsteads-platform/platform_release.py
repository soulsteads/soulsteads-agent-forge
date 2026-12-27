"""Pure build-time release primitives for Soulsteads.

Extracted from the repeated native-release helpers in Router, ACP and Chat
Connector. Callers own product-specific payload names, version/channel policy,
qualification receipts, native tests, license notices, and publication.

Inputs must be exclusive, trusted build-owned staging directories, not an
untrusted live workspace. No network, credential, service, or upload behavior.
"""

from collections.abc import Mapping
import gzip
from hashlib import file_digest
import os
from pathlib import Path
import re
import stat
import tarfile


MANIFEST = "SHA256SUMS"


def _name_pattern(*, allow_debian_tilde=False):
    return re.compile(r"[A-Za-z0-9_+~.-]+" if allow_debian_tilde else r"[A-Za-z0-9_+.-]+")


def canonical_names(names, *, allow_debian_tilde=False):
    """Return sorted, unique ASCII payload basenames, rejecting manifest/self paths."""
    return _canonical_entry_names(names, allow_debian_tilde=allow_debian_tilde,
                                  allow_manifest=False)


def _canonical_entry_names(names, *, allow_debian_tilde, allow_manifest):
    pattern = _name_pattern(allow_debian_tilde=allow_debian_tilde)
    names = list(names)
    if not names or any(
        not isinstance(name, str) or name in {".", ".."}
        or (name == MANIFEST and not allow_manifest)
        or pattern.fullmatch(name) is None
        for name in names
    ):
        raise ValueError("Invalid expected release asset name.")
    if len(names) != len(set(names)):
        raise ValueError("Duplicate expected release asset name.")
    return sorted(names)


def expected_names(tag, platforms, payloads, platform=None, *, allow_debian_tilde=False):
    """The caller supplies the product's platform set and naming policy."""
    platforms = tuple(platforms)
    if len(platforms) != len(set(platforms)) or not platforms:
        raise ValueError("Invalid release platform set.")
    if platform is not None and platform not in platforms:
        raise ValueError("Unknown release platform.")
    selected = (platform,) if platform is not None else platforms
    return canonical_names(
        (name for item in selected for name in payloads(tag, item)),
        allow_debian_tilde=allow_debian_tilde,
    )


def pack(bundle, output, epoch):
    """Create the same deterministic gzip/PAX archive of ordinary staged files.

    This deliberately refuses symlinks, special files, multiply-linked regular
    files, and output inside the input bundle. It never replaces an existing
    output. Caller retains release-package/member validation and staging custody.
    """
    bundle, output = Path(bundle), Path(output)
    if not bundle.is_dir() or bundle.is_symlink():
        raise ValueError("Expected a real release bundle directory.")
    if output.resolve().is_relative_to(bundle.resolve()):
        raise ValueError("Archive output must be outside its input bundle.")
    entries = [bundle, *sorted(bundle.rglob("*"))]
    for entry in entries:
        info = entry.stat(follow_symlinks=False)
        if not (stat.S_ISDIR(info.st_mode)
                or (stat.S_ISREG(info.st_mode) and info.st_nlink == 1)):
            raise ValueError("Unexpected non-regular or linked bundle entry.")
    created = False
    try:
        with output.open("xb") as raw:
            created = True
            with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=epoch) as compressed:
                with tarfile.open(fileobj=compressed, mode="w", format=tarfile.PAX_FORMAT) as tar:
                    for entry in entries:
                        info = tar.gettarinfo(str(entry), arcname=entry.relative_to(bundle.parent).as_posix())
                        info.uid = info.gid = 0
                        info.uname = info.gname = "root"
                        info.mode = 0o755 if entry.is_dir() or info.mode & 0o111 else 0o644
                        info.mtime = epoch
                        info.pax_headers = {}
                        if entry.is_file():
                            with entry.open("rb") as content:
                                tar.addfile(info, content)
                        else:
                            tar.addfile(info)
    except Exception:
        if created:
            output.unlink()
        raise


def require_exact_staged_entries(directory, names, *, allow_debian_tilde=False,
                                 allow_manifest=False):
    """Verify one exact, non-symlink, exclusive build-owned staging directory.

    A staged artifact directory may contain a checksum manifest only when
    explicitly requested (e.g. reading a lane receipt, not generating a
    manifest). Expected names may describe payloads or lane subdirectories;
    their individual type/contents remain the caller's responsibility.
    Returns canonical sorted names. No file creation, network, release
    authority, or recursively trusted path admission is implied.
    """
    directory = Path(directory)
    names = _canonical_entry_names(
        names, allow_debian_tilde=allow_debian_tilde, allow_manifest=allow_manifest
    )
    if not directory.is_dir() or directory.is_symlink():
        raise ValueError("Expected a real staged release directory.")
    if {path.name for path in directory.iterdir()} != set(names):
        raise ValueError("Unexpected or missing staged release asset.")
    return names


def _staged_file_identity(info):
    if not stat.S_ISREG(info.st_mode) or info.st_size <= 0 or info.st_nlink != 1:
        raise ValueError("Expected a nonempty, singly-linked regular staged file.")
    return (info.st_dev, info.st_ino, info.st_mode, info.st_nlink,
            info.st_size, info.st_mtime_ns, info.st_ctime_ns)


def digest_staged_file(path):
    """Stream SHA-256 for one nonempty, singly-linked, ordinary staged file.

    Linux/macOS final-entry no-follow and nonblocking open avoid accidental
    symlink/FIFO substitution. Compare observed inode, size, link, mode and
    timestamp identity before/after read, refusing detectable changes.
    Caller supplies an exclusive trusted build-owned staging path; this
    is not an authorization mechanism or general untrusted-path custody.
    Never writes, logs a path or file contents, or fetches anything.
    """
    path = Path(path)
    if not hasattr(os, "O_NOFOLLOW") or not hasattr(os, "O_NONBLOCK"):
        raise ValueError("Staged file digest is unsupported on this platform.")
    try:
        expected = _staged_file_identity(path.stat(follow_symlinks=False))
        descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        try:
            stream = os.fdopen(descriptor, "rb")
        except BaseException:
            os.close(descriptor)
            raise
        with stream:
            if _staged_file_identity(os.fstat(stream.fileno())) != expected:
                raise ValueError("Staged file changed before digest.")
            # The nonblocking open protects against an accidental FIFO
            # substitution; a proven regular file can now use blocking reads.
            os.set_blocking(stream.fileno(), True)
            result = file_digest(stream, "sha256").hexdigest()
            if (_staged_file_identity(os.fstat(stream.fileno())) != expected
                    or _staged_file_identity(path.stat(follow_symlinks=False)) != expected):
                raise ValueError("Staged file changed during digest.")
    except OSError:
        raise ValueError("Staged file digest unavailable.") from None
    return result


def render_manifest(values, *, allow_debian_tilde=False):
    """Return canonical ASCII/LF checksum bytes for an already verified mapping.

    No files or network are read. A valid digest's spelling is not evidence
    that an asset exists, matches its claimed digest or is authorized to ship.
    """
    if not isinstance(values, Mapping):
        raise ValueError("Expected a mapping of release checksum digests.")
    names = canonical_names(values, allow_debian_tilde=allow_debian_tilde)
    if any(not isinstance(values[name], str)
           or re.fullmatch(r"[0-9a-f]{64}", values[name]) is None for name in names):
        raise ValueError("Invalid release checksum digest.")
    return "".join(f"{values[name]}  {name}\n" for name in names).encode("ascii")


def generate_checksums(directory, names, *, allow_debian_tilde=False):
    """Write the canonical manifest only for the exact staged payload set."""
    directory = Path(directory)
    names = require_exact_staged_entries(directory, names,
                                         allow_debian_tilde=allow_debian_tilde)
    values = {name: digest_staged_file(directory / name) for name in names}
    output = directory / MANIFEST
    created = False
    try:
        with output.open("xb") as manifest:
            created = True
            manifest.write(render_manifest(values, allow_debian_tilde=allow_debian_tilde))
    except Exception:
        if created:
            output.unlink()
        raise
    return output


def read_manifest(data, names, *, allow_debian_tilde=False):
    """Parse canonical ASCII/LF rows covering exactly the expected names.

    This is format and coverage verification, not release authenticity or an
    authorization to publish. Caller verifies actual asset bytes/provenance.
    """
    names = canonical_names(names, allow_debian_tilde=allow_debian_tilde)
    pattern = _name_pattern(allow_debian_tilde=allow_debian_tilde)
    checksum = re.compile(r"([0-9a-f]{64})  (" + pattern.pattern + r")")
    if not data.endswith(b"\n"):
        raise ValueError("A manifest must end in a newline.")
    rows = [checksum.fullmatch(row) for row in data.decode("ascii")[:-1].split("\n")]
    if not all(rows) or [row[2] for row in rows] != names:
        raise ValueError("A manifest must cover each expected payload exactly once in name order.")
    return {row[2]: row[1] for row in rows}
