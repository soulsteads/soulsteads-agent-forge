"""Native Rust Forge backup/restore qualification on dedicated fresh paths.

The usual invocation checks a stopped existing fixture. The CI lane creates
its own synthetic source and two isolated empty target databases.
"""
from pathlib import Path
import contextlib
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request


def qualify_ci():
    os.umask(0o077)
    state = Path(os.environ['FORGE_TEST_STATE']).resolve()
    state.mkdir(parents=True, exist_ok=False)
    binary = Path(os.environ['FORGE_BINARY']).resolve(strict=True)
    assert binary.read_bytes()[:4] == b'\x7fELF'
    source_url = os.environ['FORGE_DATABASE_URL']
    online_url = os.environ['FORGE_ONLINE_RESTORE_DATABASE_URL']
    offline_url = os.environ['FORGE_RESTORE_DATABASE_URL']
    # Never point this fixture at an operator's existing database.
    for url, name in zip((source_url, online_url, offline_url),
                         ('forge_backup_source_ci', 'forge_backup_online_ci',
                          'forge_backup_offline_ci')):
        parsed = urllib.parse.urlsplit(url)
        assert (parsed.scheme, parsed.hostname, parsed.port, parsed.username,
                parsed.path, parsed.query, parsed.fragment) == (
                    'postgresql', '127.0.0.1', 5433, 'forge', '/' + name, '', '')
    home = state / 'home'
    port = '18119'
    server = 'http://127.0.0.1:' + port
    subprocess.run([str(binary), '--home', str(home), 'init'], check=True,
                   capture_output=True, timeout=20)
    policy = (home / 'config.json').read_bytes()
    config = json.loads(policy)
    assert not config['models'] and not config['plugins'] and not config.get('runners')
    token = config['actors']['operator']['token']

    def env(db):
        return {**os.environ, 'FORGE_DATABASE_URL': db, 'FORGE_TOKEN': token}

    def cli(*args, db=source_url, data=None):
        p = subprocess.run([str(binary), '--url', server, *args], env=env(db),
                           input=json.dumps(data) if data is not None else None,
                           capture_output=True, text=True, timeout=30)
        assert p.returncode == 0, ('native CLI operation failed', args[0:2])
        return json.loads(p.stdout)

    @contextlib.contextmanager
    def serve(location, db, label):
        with (state / (label + '.log')).open('w') as log:
            child = subprocess.Popen([str(binary), '--home', str(location),
                                      'serve', '--port', port],
                                     env=env(db), stdout=log, stderr=log)
            try:
                for _ in range(120):
                    assert child.poll() is None, ('service exited', label)
                    try:
                        with urllib.request.urlopen(server, timeout=1) as response:
                            if response.status == 200:
                                break
                    except (urllib.error.URLError, TimeoutError):
                        pass
                    time.sleep(.25)
                else:
                    raise AssertionError(('startup deadline', label))
                yield child
            finally:
                if child.poll() is None:
                    child.terminate()
                    try:
                        child.wait(timeout=20)
                    except subprocess.TimeoutExpired:
                        child.kill()
                        child.wait(timeout=5)
                        raise AssertionError(('service did not stop cleanly', label))

    def checkpoint_snapshot(run_id, row, db):
        # Native checkpoints are persisted DBOS evidence, not just a nonempty
        # timeline. Read each exact selector independently of the parent detail.
        fields = ('function_id', 'function_name', 'started_at', 'completed_at', 'output', 'error')
        steps = {step['function_id']: {field: step[field] for field in fields}
                 for step in row['steps']}
        assert steps and len(steps) == len(row['steps'])
        assert all(step['error'] is None for step in steps.values())
        names = {step['function_name'] for step in steps.values()}
        assert {'forge.flow.root/step:produce', 'forge.flow.root/step:consume'} <= names
        selectors = {}
        for step_id, step in steps.items():
            selected = cli('runs', 'inspect', run_id, '--step-id', str(step_id), db=db)
            assert selected == {'run_id': run_id, 'work_id': row['work_id'],
                                'status': row['status'], 'step': step}
            selectors[step_id] = selected
        return {'run': {key: row[key] for key in ('run_id', 'work_id', 'status', 'output')},
                'steps': steps, 'selectors': selectors}

    def completed_run(key):
        run_id = cli('work', 'run', 'backup-report', '--key', key)['run_id']
        for _ in range(120):
            row = cli('runs', 'inspect', run_id)
            if row['status'] not in ('ADMITTED', 'PENDING', 'ENQUEUED'):
                assert row['status'] == 'SUCCESS'
                assert row['output']['output'] == {'report': 'Observed: backup fixture'}
                assert row['steps'] and not row.get('effects')
                return run_id, checkpoint_snapshot(run_id, row, source_url)
            time.sleep(.25)
        raise AssertionError('run completion deadline')

    def verify_archive(archive):
        assert not (archive / 'INCOMPLETE').exists()
        assert not (archive / '.restore-incomplete').exists()
        assert (archive / 'home/config.json').read_bytes() == policy
        manifest = json.loads((archive / 'manifest.json').read_text())
        assert manifest['format_version'] == 1
        assert manifest['postgres_major'] == 16
        assert manifest['home_id'] == config['home_id']
        assert not {'INCOMPLETE', '.restore-incomplete'} & manifest['files'].keys()
        assert manifest['files']['home/config.json'] == hashlib.sha256(policy).hexdigest()
        assert (archive / 'database.dump').stat().st_size > 0
        for relative, digest in manifest['files'].items():
            file = archive / relative
            assert file.is_file() and not file.is_symlink()
            assert hashlib.sha256(file.read_bytes()).hexdigest() == digest
        return hashlib.sha256((archive / 'manifest.json').read_bytes()).hexdigest()

    online = home.with_name(home.name + '-backups') / 'online-qualification'
    offline = state / 'offline-qualification'
    with serve(home, source_url, 'source') as source:
        cli('work', 'register', 'backup-report', '--definition', '-',
            data={'type': 'workflow', 'input': {'params': {'task': 'backup fixture'},
                  'steps': [
                      {'id': 'produce', 'action': {'type': 'echo', 'input': {'text': {'$ref': '/params/task'}}}},
                      {'id': 'consume', 'needs': ['produce'], 'action': {'type': 'echo', 'input': {
                          'text': 'Observed: ${/steps/produce/output/text}'}}}],
                  'output': {'report': {'$ref': '/steps/consume/output/text'}}}})
        first_id, first = completed_run('before-online')
        assert cli('backups', 'start', '--name', online.name)['state'] == 'running'
        for _ in range(240):
            listing = cli('backups', 'list')
            job = listing['latest_job']
            if job['state'] != 'running':
                assert job['state'] == 'complete', 'online backup failed'
                assert job['name'] == online.name
                assert any(row['name'] == online.name and row['path'] == str(online)
                           and row['state'] == 'complete' for row in listing['archives'])
                break
            time.sleep(.25)
        else:
            raise AssertionError('online backup deadline')
        online_manifest = verify_archive(online)
        assert source.poll() is None
        second_id, second = completed_run('after-online')
        assert first_id != second_id
        assert {row['run_id'] for row in cli('runs', 'list')} == {first_id, second_id}
        # Re-read the first run at the stopped-backup cut as well; the later
        # source work must not change its persisted checkpoint evidence.
        assert checkpoint_snapshot(first_id, cli('runs', 'inspect', first_id), source_url) == first
    # The source stays stopped throughout restore/readback. No duplicate active
    # executor with the same home/workflow identity, and no external effects.
    subprocess.run([str(binary), '--home', str(home), 'backup', str(offline)],
                   env=env(source_url), check=True, capture_output=True, timeout=60)
    offline_manifest = verify_archive(offline)

    def refuse(archive, dest, db, message):
        p = subprocess.run([str(binary), '--home', str(dest), 'restore', str(archive)],
                           env=env(db), capture_output=True, text=True, timeout=30)
        assert p.returncode == 1 and not p.stdout and p.stderr.strip() == message
        assert not dest.exists()

    incomplete = state / 'incomplete'
    shutil.copytree(online, incomplete)
    (incomplete / 'manifest.json').unlink()
    (incomplete / 'INCOMPLETE').write_text('Backup has not completed\n')
    refuse(incomplete, state / 'refused-incomplete', online_url,
           'Cannot restore an incomplete backup; select a completed backup.')
    tampered = state / 'tampered'
    shutil.copytree(online, tampered)
    tampered_policy = tampered / 'home/config.json'
    tampered_policy.write_bytes(tampered_policy.read_bytes() + b'\n')
    refuse(tampered, state / 'refused-tampered', online_url,
           'Backup digest inventory mismatch; select an intact backup.')

    for label, archive, db, expected in (
            ('online', online, online_url, {first_id: first}),
            ('offline', offline, offline_url, {first_id: first, second_id: second})):
        restored = state / ('restored-' + label)
        subprocess.run([str(binary), '--home', str(restored), 'restore', str(archive)],
                       env=env(db), check=True, capture_output=True, timeout=60)
        assert not (restored / '.restore-incomplete').exists()
        assert (restored / 'config.json').read_bytes() == policy
        with serve(restored, db, label):
            rows = cli('runs', 'list', db=db)
            assert len(rows) == len(expected)
            assert {row['run_id'] for row in rows} == set(expected)
            assert all(row['effect_count'] == 0 for row in rows)
            for run_id, want in expected.items():
                observed = cli('runs', 'inspect', run_id, db=db)
                assert not observed.get('effects')
                assert checkpoint_snapshot(run_id, observed, db) == want
            # Read-only verification of the exact cut; don't submit work to a restored copy.
            assert {row['run_id'] for row in cli('runs', 'list', db=db)} == set(expected)
        refuse(archive, state / ('refused-nonempty-' + label), db,
               'Restore requires an empty target PostgreSQL database; select a fresh database.')
    assert verify_archive(online) == online_manifest
    assert verify_archive(offline) == offline_manifest
    assert (home / 'config.json').read_bytes() == policy
    print(json.dumps({'passed': True, 'postgres_major': 16,
                      'online_completed_while_source_running': True,
                      'online_restored_runs': 1, 'offline_restored_runs': 2,
                      'exact_policy_and_manifest_readback': True,
                      'exact_checkpoint_selectors_and_readback': True,
                      'tampered_and_incomplete_refused': True,
                      'nonempty_targets_refused': True, 'external_effects': 0,
                      'all_executors_stopped': True}))


def qualify_stopped():
    state=Path(os.environ['FORGE_TEST_STATE']).resolve();state.mkdir(parents=True,exist_ok=False)
    binary=Path(os.environ['FORGE_BINARY']).resolve(strict=True);home=Path(os.environ['FORGE_TEST_HOME']).resolve();backup=state/'backup';restored=state/'restored'
    assert binary.read_bytes()[:4]==b'\x7fELF'
    subprocess.run([str(binary),'--home',str(home),'backup',str(backup)],check=True,timeout=60)
    env={**os.environ,'FORGE_DATABASE_URL':os.environ['FORGE_RESTORE_DATABASE_URL']}
    tampered=state/'tampered';shutil.copytree(backup,tampered)
    config=tampered/'home/config.json';config.write_bytes(config.read_bytes()+b'\n')
    unfinished=state/'unfinished';shutil.copytree(backup,unfinished)
    marker=unfinished/'INCOMPLETE';marker.write_text('Interrupted backup fixture\n');marker.chmod(0o600)

    def expect_refusal(archive, name, message):
        destination=state/name
        rejected=subprocess.run([str(binary),'--home',str(destination),'restore',str(archive)],
                                env=env,capture_output=True,text=True,timeout=30)
        assert rejected.returncode==1 and not rejected.stdout, 'expected a clean restore refusal'
        assert rejected.stderr.strip()==message, 'unexpected sanitized restore diagnostic'
        assert not destination.exists(), 'refused restore created a runtime home'

    expect_refusal(tampered,'tampered-restore','Backup digest inventory mismatch; select an intact backup.')
    expect_refusal(unfinished,'unfinished-restore','Cannot restore an incomplete backup; select a completed backup.')
    subprocess.run([str(binary),'--home',str(restored),'restore',str(backup)],env=env,check=True,timeout=60)
    # Only the dedicated destination has been used for restore. It is now
    # nonempty, so probing another restore must leave it and the source unchanged.
    expect_refusal(backup,'nonempty-restore',
                   'Restore requires an empty target PostgreSQL database; select a fresh database.')
    wrong=subprocess.run([str(binary),'--home',str(restored),'serve','--port','19102'],env=os.environ.copy(),capture_output=True,text=True,timeout=15)
    assert wrong.returncode!=0,'restored home rebound to original database'
    (state/'wrong-target.stderr').write_text(wrong.stderr)
    assert any(word in (wrong.stdout+wrong.stderr).lower() for word in ['identity','seal','binding','bound','database']), 'wrong-target denial lacked diagnostic'
    (state/'receipt.json').write_text(json.dumps({'backup_complete':True,'restore_complete':True,'source_home':str(home),'restored_home':str(restored),'binary_sha256':hashlib.sha256(binary.read_bytes()).hexdigest(),'runtime':'Rust ELF only','tampered_archive_denied':True,'incomplete_archive_denied':True,'nonempty_restore_database_denied':True,'restored_wrong_database_refused':True,'readback':'Pending service start and API/Codex proof against restored nativeDBOS state'},indent=2)+'\n')
    print('Native stopped backup and restore completed; restored readback still required')


if __name__ == '__main__':
    if sys.argv[1:] == ['--ci']:
        qualify_ci()
    elif not sys.argv[1:]:
        qualify_stopped()
    else:
        raise SystemExit('usage: qualify_backup.py [--ci]')
