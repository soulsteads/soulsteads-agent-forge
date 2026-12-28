#!/usr/bin/env python3
"""Export a classified tracked snapshot: export_source.py REV NEW_EXTERNAL_DIR."""
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import runpy
import subprocess
import sys
import tarfile


# Trusted checked-in tooling uses the reviewed, verified source snapshot.
# Product schema, immutable-tree admission and error disclosure stay local.
unique_object_pairs = runpy.run_path(str(
    Path(__file__).resolve().parents[1] / 'vendor/soulsteads-platform/platform_json_pairs.py'
))['unique_object_pairs']


def git(*args):
    return subprocess.check_output(['git', *args])


def validate_path(path, *, public=False):
    p = PurePosixPath(path)
    if (not p.parts or p.is_absolute() or p.as_posix() != path
            or any(part in ('.', '..') for part in p.parts)
            or any(part.casefold() == '.git' for part in p.parts)
            or any(ord(c) < 32 or ord(c) == 127 for c in path)
            or '\\' in path or ':' in path):
        raise SystemExit(f'unsafe path: {path!r}')
    if public and p.parts[0].casefold() == 'internal':
        raise SystemExit(f'internal boundary cannot be allowlisted: {path}')
    if public and p.parts[0].casefold() == '.serena':
        raise SystemExit(f'local editor metadata cannot be allowlisted: {path}')


def load_exclusions(raw):
    def unique(pairs):
        return unique_object_pairs(
            pairs, duplicate_error=lambda _: SystemExit('duplicate exclusion paths'))

    excluded = json.loads(raw, object_pairs_hook=unique)
    if not isinstance(excluded, dict) or any(
            not isinstance(reason, str) or not reason.strip() for reason in excluded.values()):
        raise SystemExit('exclusions must map exact paths to nonempty reasons')
    return excluded



PLATFORM_URL = 'https://github.com/soulsteads/soulsteads-platform'
PLATFORM_MODULES = (
    '[submodule "platform"]\n'
    '\tpath = platform\n'
    '\turl = ' + PLATFORM_URL + '\n'
).encode('ascii')
PLATFORM_COMPONENT = 'vendor/soulsteads-platform/platform_release.py'
PLATFORM_JSON_PAIRS = 'vendor/soulsteads-platform/platform_json_pairs.py'
PLATFORM_OWNER_INPUT = 'vendor/soulsteads-platform/owner_input.rs'
PLATFORM_CHOICE_SOURCES = {
    'rust-strict-json': ('vendor/soulsteads-platform/strict_json.rs',
                         'crates/platform-config/src/strict_json.rs'),
    'rust-local-decision': ('vendor/soulsteads-platform/local_decision.rs',
                            'crates/platform-local-decision/src/local_decision.rs'),
}
PLATFORM_STORAGE_SOURCES = {
    'rust-config-cli': ('vendor/soulsteads-platform/config_cli.rs',
                        'crates/platform-config-store/src/config_cli.rs'),
    'rust-config-postgres': ('vendor/soulsteads-platform/config_postgres.rs',
                             'crates/platform-config-store/src/config_postgres.rs'),
    'rust-config-reviews': ('vendor/soulsteads-platform/config_reviews.rs',
                            'crates/platform-config-store/src/config_reviews.rs'),
    'rust-config-sqlite': ('vendor/soulsteads-platform/config_sqlite.rs',
                           'crates/platform-config-store/src/config_sqlite.rs'),
    'rust-config-store': ('vendor/soulsteads-platform/config_store.rs',
                          'crates/platform-config-store/src/config_store.rs'),
    'rust-product-json-fields': ('vendor/soulsteads-platform/product_json_fields.rs',
                                 'crates/platform-product-adapters/src/product_json_fields.rs'),
    'rust-product-settings': ('vendor/soulsteads-platform/product_settings.rs',
                              'crates/platform-config/src/product_settings.rs'),
    'ui-config-storage': ('vendor/soulsteads-platform/config-storage.js',
                          'ui/config-storage.js'),
    'ui-config-storage-css': ('vendor/soulsteads-platform/config-storage.css',
                              'ui/config-storage.css'),
}
PLATFORM_DATABASE = ('vendor/soulsteads-platform/database.rs',
                     'crates/platform-config-store/src/database.rs')
PLATFORM_SETUP_SOURCES = {
    'rust-desktop-session': ('vendor/soulsteads-platform/desktop_session.rs',
                             'crates/platform-web-security/src/desktop_session.rs'),
    'rust-local-registration': ('vendor/soulsteads-platform/local_registration.rs',
                                'crates/platform-auth/src/local_registration.rs'),
    'rust-product-app': ('vendor/soulsteads-platform/product_app.rs',
                         'crates/platform-core/src/product_app.rs'),
    'rust-user-layout': ('vendor/soulsteads-platform/user_layout.rs',
                         'crates/platform-core/src/user_layout.rs'),
}
PLATFORM_SERVICE_SOURCES = {
    name: (f'vendor/soulsteads-platform/{filename}', f'crates/platform-service/src/{filename}')
    for name, filename in (
        ('rust-user-service', 'user_service.rs'),
        ('rust-service-control', 'control.rs'),
        ('rust-service-launchd', 'service_launchd.rs'),
        ('rust-service-systemd', 'service_systemd.rs'),
        ('rust-systemd-literal', 'systemd_literal.rs'),
    )
}
PLATFORM_MANIFEST = 'vendor/soulsteads-platform/components.json'
PLATFORM_PIN = 'vendor/soulsteads-platform.sha256'
PLATFORM_LICENSE = 'vendor/soulsteads-platform.LICENSE'
PLATFORM_NOTICE = 'vendor/soulsteads-platform.NOTICE'


def platform_gitlink(entries, allowed, read_blob=None):
    """Admit only the fixed public, source-pinned Platform reference.

    This checks immutable product-tree metadata and generated fallback bytes,
    not the submodule's checked-out content. CI separately verifies actual
    committed upstream source using the canonical Platform verifier.
    """
    links = {path for path, entry in entries.items()
             if entry[0] == '160000' or entry[1] == 'commit'}
    if not links and '.gitmodules' not in entries:
        return None
    if links != {'platform'} or 'platform' not in allowed or read_blob is None:
        raise SystemExit('only the classified canonical Platform gitlink is permitted')
    entry = entries['platform']
    if len(entry) != 3 or tuple(entry[:2]) != ('160000', 'commit'):
        raise SystemExit('Platform must be an immutable gitlink')
    commit = entry[2]
    if len(commit) != 40 or any(c not in '0123456789abcdef' for c in commit):
        raise SystemExit('invalid Platform commit pin')
    # Preserve older one- and two-component snapshots. Only reviewed
    # component paths may enter the standalone source archive.
    selected = {'python-release': (PLATFORM_COMPONENT, 'tooling/platform_release.py')}
    if PLATFORM_JSON_PAIRS in entries:
        selected['python-json-pairs'] = (PLATFORM_JSON_PAIRS, 'tooling/platform_json_pairs.py')
    if PLATFORM_OWNER_INPUT in entries:
        if PLATFORM_JSON_PAIRS not in entries:
            raise SystemExit('incomplete Platform source selection')
        selected['rust-owner-input'] = (PLATFORM_OWNER_INPUT, 'crates/platform-auth/src/owner_input.rs')
    if any(path in entries for path, _ in PLATFORM_CHOICE_SOURCES.values()):
        if PLATFORM_OWNER_INPUT not in entries:
            raise SystemExit('incomplete Platform source selection')
        selected.update(PLATFORM_CHOICE_SOURCES)
    if any(path in entries for path, _ in PLATFORM_STORAGE_SOURCES.values()):
        if not PLATFORM_CHOICE_SOURCES.keys() <= selected.keys():
            raise SystemExit('incomplete Platform source selection')
        selected.update(PLATFORM_STORAGE_SOURCES)
    if PLATFORM_DATABASE[0] in entries:
        if not PLATFORM_STORAGE_SOURCES.keys() <= selected.keys():
            raise SystemExit('incomplete Platform source selection')
        selected['rust-database'] = PLATFORM_DATABASE
    for name, source in PLATFORM_SETUP_SOURCES.items():
        if source[0] in entries:
            selected[name] = source
    if any(path in entries for path, _ in PLATFORM_SERVICE_SOURCES.values()):
        selected.update(PLATFORM_SERVICE_SOURCES)
    component_paths = tuple(path for path, _ in selected.values())
    # Old immutable one-component revisions used the retained vendor legal
    # copies; the reviewed combined revision consolidates them at root.
    if PLATFORM_JSON_PAIRS in entries:
        if PLATFORM_LICENSE in entries or PLATFORM_NOTICE in entries:
            raise SystemExit('duplicate Platform legal copies')
        legal_paths = ('LICENSE', 'NOTICE')
        legal_pins = ('../LICENSE', '../NOTICE')
    else:
        legal_paths = (PLATFORM_LICENSE, PLATFORM_NOTICE)
        legal_pins = tuple(path.removeprefix('vendor/') for path in legal_paths)
    required = ('.gitmodules', PLATFORM_MANIFEST, *component_paths,
                PLATFORM_PIN, *legal_paths)
    for path in required:
        if path not in allowed or path not in entries or tuple(entries[path][:2]) != ('100644', 'blob'):
            raise SystemExit(f'Platform metadata must be a classified regular blob: {path}')
    if read_blob('.gitmodules') != PLATFORM_MODULES:
        raise SystemExit('noncanonical Platform submodule declaration')

    def pairs(items):
        return unique_object_pairs(
            items, duplicate_error=lambda _: ValueError('duplicate manifest field'))

    try:
        raw = read_blob(PLATFORM_MANIFEST)
        manifest = json.loads(raw, object_pairs_hook=pairs)
        canonical = (json.dumps(manifest, sort_keys=True, indent=2, ensure_ascii=True) + '\n').encode('ascii')
        components = {}
        for name, (path, source) in selected.items():
            component = read_blob(path)
            if not component:
                raise ValueError('Platform snapshot does not match canonical gitlink manifest')
            components[name] = {
                'bytes': len(component), 'file': Path(path).name,
                'sha256': hashlib.sha256(component).hexdigest(),
                'source': source,
            }
        expected = {
            'components': components,
            'repository': PLATFORM_URL,
            'schema_version': 1,
            'source_commit': commit,
        }
        if (raw != canonical or manifest != expected
                or type(manifest['schema_version']) is not int):
            raise ValueError('Platform snapshot does not match canonical gitlink manifest')
        files = (PLATFORM_MANIFEST, *component_paths)
        expected_pins = {
            f"{hashlib.sha256(read_blob(path)).hexdigest()}  {pin}"
            for path, pin in (*((path, path.removeprefix('vendor/')) for path in files),
                              *zip(legal_paths, legal_pins))
        }
        pins = read_blob(PLATFORM_PIN).decode('ascii').splitlines()
        if len(pins) != len(expected_pins) or set(pins) != expected_pins:
            raise ValueError('Platform snapshot companion pins differ')
    except (KeyError, TypeError, UnicodeError, ValueError) as exc:
        raise SystemExit(f'invalid Platform snapshot: {exc}') from exc
    return {'path': 'platform', 'url': PLATFORM_URL, 'commit': commit}


def main():
    revision, destination = sys.argv[1:]
    root = Path(git('rev-parse', '--show-toplevel').decode().strip()).resolve()
    requested = Path(destination).absolute()
    # Do not resolve away an existing dangling symlink or redirect through a
    # symlinked parent. mkdir(exist_ok=False) below also guards the final leaf.
    if any(p.is_symlink() for p in (requested, *requested.parents)):
        raise SystemExit('output path and parents must not be symlinks')
    out = requested.resolve()
    if out == root or root in out.parents:
        raise SystemExit('output must be outside checkout')
    if out.exists():
        raise SystemExit('output must not already exist')
    commit = git('rev-parse', '--verify', revision + '^{commit}').decode().strip()
    tree = git('rev-parse', commit + '^{tree}').decode().strip()
    entries = {}
    for record in git('ls-tree', '-rz', commit).split(b'\0'):
        if not record:
            continue
        meta, path = record.split(b'\t', 1)
        mode, kind, oid = meta.decode().split()
        entries[path.decode()] = (mode, kind, oid)
    allow = git('show', commit + ':public-source.allowlist').decode().splitlines()
    excludes = load_exclusions(git('show', commit + ':public-source.exclusions.json'))
    if len(allow) != len(set(allow)) or set(allow) & set(excludes):
        raise SystemExit('duplicate or conflicting classifications')
    if set(entries) != set(allow) | set(excludes):
        missing = sorted(set(entries) - set(allow) - set(excludes))
        stale = sorted((set(allow) | set(excludes)) - set(entries))
        raise SystemExit(f'tracked paths differ from exact classifications; '
                         f'unclassified ({len(missing)}): {missing}; stale: {stale}')
    allowed = set(allow)
    for path in entries:
        validate_path(path, public=path in allowed)
    linked = platform_gitlink(entries, allowed, lambda path: git('cat-file', 'blob', entries[path][2]))
    for path in allow:
        if linked and path == linked['path']:
            continue
        mode, kind, _ = entries[path]
        if kind != 'blob' or mode not in ('100644', '100755'):
            raise SystemExit('only regular tracked source files accepted')
    out.mkdir(mode=0o700, parents=True, exist_ok=False)
    manifest = []
    archive = out / 'forge-source.tar'
    with tarfile.open(archive, 'w', format=tarfile.USTAR_FORMAT) as tar:
        for path in sorted(allow):
            if linked and path == linked['path']:
                continue  # Flat archives retain only selected fallback source bytes.
            mode, _, oid = entries[path]
            raw = git('cat-file', 'blob', oid)
            info = tarfile.TarInfo('forge-source/' + path)
            info.size = len(raw)
            info.mode = int(mode, 8) & 0o777
            info.mtime = 0
            info.uid = info.gid = 0
            info.uname = info.gname = ''
            tar.addfile(info, io.BytesIO(raw))
            manifest.append({'path': path, 'size': len(raw), 'mode': mode,
                             'sha256': hashlib.sha256(raw).hexdigest(), 'git_blob': oid})
    data = {'revision': commit, 'tree': tree, 'archive': archive.name,
            'archive_sha256': hashlib.sha256(archive.read_bytes()).hexdigest(),
            'files': manifest, 'excluded': excludes,
            'ignored_files': 'never read; only classified tracked objects exported',
            'history_included': False}
    if linked:
        data['platform_gitlink'] = linked  # Not a regular archive file or recursive extraction.
    (out / 'manifest.json').write_text(json.dumps(data, indent=2) + '\n')
    (out / 'ALLOWLIST').write_text('\n'.join(sorted(allow)) + '\n')
    print(json.dumps({k: data[k] for k in ('revision', 'tree', 'archive_sha256')}))


if __name__ == '__main__':
    main()
