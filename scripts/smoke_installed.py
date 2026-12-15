#!/usr/bin/env python3
"""Bounded no-model installed smoke; Python standard library only.

Required: FORGE_BINARY, FORGE_TEST_STATE (nonexistent), FORGE_DATABASE_URL
(empty dedicated PostgreSQL). Optional FORGE_TEST_PORT (default 18110).
FORGE_BROWSER=1 adds Playwright/Chromium readback; requires TMPDIR and
CHROMIUM_EXECUTABLE. FORGE_NESTED_WORKFLOW_UI=1 selects just the nested workflow
builder journey and requires the same browser prerequisites.
FORGE_EFFECT_RECOVERY=1 selects the post-effect interruption drill (requires Node).
Use freshly isolated state and database for each mode.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import select
import shutil
import signal
import subprocess
import time
from typing import Any
import urllib.error
import urllib.request


def main():
    os.umask(0o077)
    state = Path(os.environ['FORGE_TEST_STATE']).resolve()
    state.mkdir(parents=True, exist_ok=False)
    binary = Path(os.environ['FORGE_BINARY']).resolve(strict=True)
    home = state / 'home'
    port = os.environ.get('FORGE_TEST_PORT', '18110')
    url = 'http://127.0.0.1:' + port
    assert os.environ['FORGE_DATABASE_URL'], 'dedicated database required'
    base = [str(binary), '--home', str(home)]
    subprocess.run(base + ['init'], check=True, capture_output=True, timeout=20)
    config = json.loads((home / 'config.json').read_text())
    assert not config['models'] and not config['plugins'] and not config.get('runners')
    recovery_mode = os.environ.get('FORGE_EFFECT_RECOVERY') == '1'
    studio_mode = os.environ.get('FORGE_NESTED_WORKFLOW_UI') == '1'
    marker, pid_file = state / 'external.jsonl', state / 'forge.pid'
    observer_token = None
    if recovery_mode:
        fixture = Path(__file__).resolve().parents[1] / 'tests/fixtures/effect-plugin.cjs'
        node = shutil.which('node')
        assert node and fixture.is_file()
        config['plugins']['plugin.fixture'] = {
            'command': [node, str(fixture), str(marker), str(pid_file)], 'timeout_seconds': 20}
        config['actors']['operator']['types'].append('plugin.fixture')
    plugin_source = state / 'demo-plugin'
    if studio_mode:
        fixture = Path(__file__).resolve().parents[1] / 'tests/fixtures/demo-plugin'
        shutil.copytree(fixture, plugin_source)
        config['actors']['operator']['types'].append('plugin.demo-fixture')
    if recovery_mode or studio_mode:
        observer_token = secrets.token_hex(32)
        config['actors']['observer'] = {'token': observer_token, 'capabilities': ['read'], 'types': []}
        (home / 'config.json').write_text(json.dumps(config))
    token = config['actors']['operator']['token']
    env = {**os.environ, 'FORGE_TOKEN': token}
    commands = []
    result = {'passed': False, 'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
              'models': 0, 'plugins': int(recovery_mode), 'candidate': os.environ.get('FORGE_CANDIDATE_SHA')}
    proc = None
    schedule = None
    log = (state / 'server.log').open('w')

    def save(name, value):
        raw = json.dumps(value, indent=2) + '\n'
        assert token not in raw and (observer_token is None or observer_token not in raw), 'refuse token in evidence'
        (state / name).write_text(raw)

    def cli(*args, data=None, refused=False, as_observer=False, expect_disconnect=False) -> Any:
        assert not as_observer or observer_token is not None
        command_env = {**env, 'FORGE_TOKEN': observer_token} if as_observer else env
        p = subprocess.run([str(binary), '--url', url] + list(args), env=command_env,
                           input=json.dumps(data) if data is not None else None,
                           text=True, capture_output=True, timeout=30)
        assert token not in p.stdout + p.stderr
        commands.append({'args': args, 'exit': p.returncode, 'stdout': p.stdout, 'stderr': p.stderr})
        if refused:
            assert p.returncode != 0 and p.stderr, ('expected command refusal', args)
            return p.stderr
        if expect_disconnect and p.returncode != 0:
            # The work may have reached DBOS before the server died. Only the
            # crash drill may accept this, and only with its independent receipt.
            return None
        assert p.returncode == 0, (args, p.returncode, p.stderr)
        return json.loads(p.stdout)

    def stop():
        if proc is not None and proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=20)

    def start():
        nonlocal proc
        proc = subprocess.Popen(base + ['serve', '--port', port], env=env, stdout=log, stderr=log)
        if recovery_mode:
            pid_file.write_text(str(proc.pid))
        for _ in range(120):
            assert proc.poll() is None, 'service exited; inspect retained server.log'
            try:
                with urllib.request.urlopen(url, timeout=1) as response:
                    if response.status == 200:
                        return
            except (urllib.error.URLError, TimeoutError):
                pass
            time.sleep(.25)
        raise AssertionError('startup deadline')

    def wait(run_id, status='SUCCESS'):
        for _ in range(120):
            row = cli('runs', 'inspect', run_id)
            if row['status'] not in ('ADMITTED', 'PENDING', 'ENQUEUED'):
                assert row['status'] == status, (row['status'], status)
                return row
            time.sleep(.25)
        raise AssertionError('run deadline')

    def mcp_calls(*calls):
        with (state / 'mcp.stderr').open('a') as err:
            bridge = subprocess.Popen([str(binary), 'mcp', '--url', url], env=env,
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err)
            pending = bytearray()

            def send(value):
                bridge.stdin.write((json.dumps(value) + '\n').encode())
                bridge.stdin.flush()

            def receive(request_id):
                deadline = time.monotonic() + 20
                while time.monotonic() < deadline:
                    if b'\n' in pending:
                        line, _, rest = pending.partition(b'\n')
                        pending[:] = rest
                        value = json.loads(line)
                        if value.get('id') == request_id:
                            assert 'error' not in value, value
                            return value['result']
                    elif select.select([bridge.stdout], [], [], .25)[0]:
                        chunk = os.read(bridge.stdout.fileno(), 65536)
                        assert chunk, 'MCP closed before response'
                        pending.extend(chunk)
                raise AssertionError('MCP response deadline')
            try:
                send({'jsonrpc': '2.0', 'id': 1, 'method': 'initialize', 'params': {
                    'protocolVersion': '2024-11-05', 'capabilities': {},
                    'clientInfo': {'name': 'forge-installed-smoke', 'version': '1'}}})
                receive(1)
                send({'jsonrpc': '2.0', 'method': 'notifications/initialized'})
                results = []
                for request_id, (name, args) in enumerate(calls, start=2):
                    send({'jsonrpc': '2.0', 'id': request_id, 'method': 'tools/call', 'params': {
                        'name': name, 'arguments': args}})
                    value = receive(request_id)
                    assert not value.get('isError'), value
                    results.append(json.loads(value['content'][0]['text']))
                return results
            finally:
                bridge.stdin.close()
                try:
                    bridge.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    bridge.terminate()
                    bridge.wait(timeout=5)

    def mcp_read(run_id):
        return mcp_calls(('forge_inspect', {'run_id': run_id}))[0]

    def effect_recovery():
        cli('work', 'register', 'interrupted', '--definition', '-', data={
            'type': 'plugin.fixture', 'input': {'mode': 'crash', 'tag': 'post-effect'}})
        submitted = cli('work', 'run', 'interrupted', '--key', 'interrupt-once', expect_disconnect=True)
        assert proc is not None and proc.wait(timeout=25) == -signal.SIGKILL, 'expected the fixture to kill only this Forge process'
        effect = marker.read_bytes()
        rows = [json.loads(row) for row in effect.splitlines()]
        assert len(rows) == 1 and rows[0]['tag'] == 'post-effect'
        admitted = rows[0]['run_id']
        if submitted is not None:
            assert submitted['run_id'] == admitted
        start()
        before = wait(admitted, 'RECOVERY_REQUIRED')
        assert before['work_id'] == 'interrupted' and before['effect']['state'] == 'uncertain'

        cli('work', 'register', 'ordinary-error', '--definition', '-', data={'type': 'fail', 'input': {}})
        for i in range(10):
            failed = cli('work', 'run', 'ordinary-error', '--key', f'ordinary-{i}')['run_id']
            wait(failed, 'ERROR')

        params = {'status': 'RECOVERY_REQUIRED', 'limit': 10}
        find = ('runs', 'search', '--status', params['status'], '--limit', str(params['limit']), '--json')
        recovery = cli(*find)
        assert recovery['coverage'] == 'complete' and recovery['scanned'] == 1
        assert [row['run_id'] for row in recovery['runs']] == [admitted]
        overview, mcp_recovery = mcp_calls(('forge_overview', {}), ('forge_runs', params))
        assert overview['recovery'] == mcp_recovery == recovery
        assert len(overview['failures']) == 10 and all(row['status'] == 'ERROR' for row in overview['failures'])
        assert mcp_read(admitted) == before
        doctor = next(check for check in cli('doctor', '--json')['checks'] if check['id'] == 'recovery_required')
        assert doctor['status'] == 'warn' and doctor['recovery'] == recovery
        observer = cli(*find, as_observer=True)
        assert observer['coverage'] == 'complete' and observer['runs'] == [] and observer['scanned'] == 0
        browser_version = None
        if os.environ.get('FORGE_BROWSER') == '1':
            from playwright.sync_api import expect, sync_playwright

            with sync_playwright() as pw:
                browser = pw.chromium.launch(headless=True, executable_path=os.environ['CHROMIUM_EXECUTABLE'])
                try:
                    browser_version = browser.version
                    page = browser.new_page()
                    page.goto(url)
                    page.locator('#token').fill(token)
                    page.get_by_role('button', name='Connect', exact=True).click()
                    expect(page.locator('#status')).to_contain_text('Current as of')
                    expect(page.locator('#token')).to_have_value('')
                    attention = page.get_by_role('region', name='Needs attention')
                    expect(attention).to_contain_text('interrupted')
                    attention.get_by_role('link', name='Check runs that need reconciliation').click()
                    page.locator('#runs-results').get_by_role('link', name=admitted, exact=True).click()
                    expect(page.locator('.run-head')).to_contain_text('RECOVERY_REQUIRED')
                finally:
                    browser.close()

        assert 'only definite terminal failures permit explicit retry' in cli(
            'runs', 'retry', admitted, '--key', 'unsafe', refused=True)
        assert marker.read_bytes() == effect, 'effect repeated across restart or rejected retry'
        cli('runs', 'reconcile', admitted, '--decision', 'completed', '--settled',
            '--note', 'Owned fixture stopped after the one durable append; inspected its exact receipt.',
            '--output', '-', data={'receipt': admitted, 'tag': 'post-effect'})
        after = cli('runs', 'inspect', admitted)
        assert after['effect']['state'] == 'completed' and after['status'] != 'RECOVERY_REQUIRED'
        assert after == mcp_read(admitted)
        empty = cli(*find)
        assert empty['coverage'] == 'complete' and not empty['runs']
        assert marker.read_bytes() == effect, 'effect repeated during reconciliation'
        stop()
        start()
        assert cli('runs', 'inspect', admitted) == after and marker.read_bytes() == effect
        save('recovery.json', {'before': before, 'after': after, 'recovery': recovery, 'doctor': doctor})
        return {'passed': True, 'recovery_run': admitted, 'newer_errors': 10,
                'external_effects': 1, 'mcp_readback': True, 'browser': browser_version}

    def nested_workflow_ui():
        from playwright.sync_api import expect, sync_playwright

        assert Path(os.environ['TMPDIR']).is_dir()
        work_id = 'nested-ui-report'
        def ref(path):
            return {'$ref': path}

        definition = {'type': 'workflow', 'input': {
            'params': {'topic': 'checklist ready', 'facts': [3, False, 'reviewed']},
            'steps': [
                {'id': 'seed', 'action': {'type': 'echo', 'input': {'text': ref('/params/topic')}}},
                {'id': 'nested', 'needs': ['seed'], 'action': {'type': 'workflow', 'input': {
                    'params': {'topic': ref('/steps/seed/output/text'), 'facts': ref('/params/facts')},
                    'steps': [
                        {'id': 'prepare', 'action': {'type': 'echo', 'input': {'text': ref('/params/topic')}}},
                        {'id': 'review', 'needs': ['prepare'], 'action': {'type': 'echo', 'input': {
                            'text': 'Reviewed: ${/steps/prepare/output/text}'}}}],
                    'output': {'text': ref('/steps/review/output/text'), 'facts': ref('/params/facts')}}}},
                {'id': 'report', 'needs': ['nested'], 'action': {'type': 'echo', 'input': {
                    'text': 'Delivered: ${/steps/nested/output/output/text}'}}}],
            'output': {'report': ref('/steps/report/output/text'),
                       'facts': ref('/steps/nested/output/output/facts')}}}
        expected = {'report': 'Delivered: Reviewed: checklist ready', 'facts': [3, False, 'reviewed']}

        with sync_playwright() as pw:
            browser = pw.chromium.launch(headless=True, executable_path=os.environ['CHROMIUM_EXECUTABLE'])
            try:
                page = browser.new_page()
                page.set_default_timeout(15000)

                def connect(tab=page, actor_token=token):
                    tab.locator('#token').fill(actor_token)
                    tab.get_by_role('button', name='Connect', exact=True).click()
                    expect(tab.locator('#status')).to_contain_text('Current as of')

                page.goto(url)
                connect()
                nav_links = page.locator('#forge-navigation a[data-view]:not([data-plugin-nav])')
                icons = nav_links.locator('.nav-icon[aria-hidden="true"]')
                assert nav_links.count() > 0
                assert all(link.locator('.nav-icon[aria-hidden="true"]').count() == 1
                           for link in nav_links.all()), 'each core link needs one decorative icon'
                glyphs = icons.all_text_contents()
                assert all(glyphs) and len(set(glyphs)) == len(glyphs), 'expected distinct nonempty icons'
                page.get_by_role('link', name='Workflows', exact=True).click()
                expect(page.locator('#wf-empty')).to_contain_text('Create a workflow')
                expect(page.locator('#wf-builder')).to_have_count(0)
                page.get_by_role('link', name='+ New workflow', exact=True).click()
                page.get_by_role('button', name='Edit as JSON', exact=True).click()
                raw = page.locator('#wf-raw')

                def apply(definition):
                    raw.fill(json.dumps(definition))
                    page.get_by_role('button', name='Apply JSON to builder', exact=True).click()
                    return json.loads(page.locator('#wf-preview').text_content())

                preview = apply(definition)
                save('nested-round-trip.json', {'expected': definition, 'preview': preview})
                assert preview == definition, 'browser builder altered the legal nested definition'
                page.get_by_role('button', name='Edit as JSON', exact=True).click()
                page.get_by_role('button', name='Edit as JSON', exact=True).click()
                exported = json.loads(raw.input_value())
                assert exported == definition and apply(exported) == definition
                save('nested-round-trip.json', {'expected': definition, 'preview': preview, 'exported': exported})
                literal_output = {**definition, 'input': {**definition['input'], 'output': False}}
                assert apply(literal_output)['input']['output'] is False

                invalid = json.loads(json.dumps(definition))
                invalid['input']['steps'][1]['action']['input']['steps'][1]['needs'] = ['missing']
                assert apply(invalid) == invalid
                page.get_by_role('button', name='Validate', exact=True).click()
                diag = page.locator('#wf-diag')
                expect(diag).to_contain_text('needs must contain unique earlier step IDs')
                save('nested-refusal.json', {'diagnostic': diag.inner_text()})

                assert apply(definition) == definition
                page.get_by_role('button', name='Validate', exact=True).click()
                expect(diag).to_contain_text('Valid: 3 step(s)')
                page.locator('#wf-id').fill(work_id)
                page.get_by_role('button', name='Create workflow', exact=True).click()
                expect(page.get_by_role('heading', name=work_id, exact=True)).to_be_visible()
                work = cli('workflows', 'show', work_id, '--json')
                assert work['id'] == work_id and work['definition'] == definition
                expect(page.locator('#wf-schedules')).to_contain_text('No schedules')
                page.get_by_role('link', name='+ Add schedule', exact=True).click()
                expect(page.locator('#sc-work')).to_have_value(work_id)
                page.locator('#sc-name').fill('studio-annual')
                # Target a date months away, so this UI test never executes the schedule.
                page.locator('#sc-cron').fill('0 0 1 1 *' if time.gmtime().tm_mon != 1 else '0 0 1 7 *')
                page.locator('#sc-tz').fill('UTC')
                page.locator('#sc-check').click()
                expect(page.locator('#sc-preview')).to_contain_text('Next due ticks')
                page.locator('#sc-submit').click()
                page.wait_for_url('**/#/schedules/operator.studio-annual')
                item = cli('schedules', 'show', 'operator.studio-annual', '--json')
                assert item['context']['work_id'] == work_id
                # The active schedule refreshes in the background. A draft belongs
                # to the operator, not to the next occurrence/history response.
                tags = page.locator('#sc-edit-tags')
                with page.expect_response(lambda response: response.url == url + '/api'
                                          and response.request.post_data_json.get('method') == 'schedule_show',
                                          timeout=12000):
                    tags.fill('unsaved-tag')
                    tags.press('Tab')
                expect(page.locator('#sc-alert')).to_contain_text('Unsaved schedule edits')
                expect(tags).to_have_value('unsaved-tag')
                page.locator('#sc-pause').click()
                expect(page.locator('#sc-alert')).to_contain_text('Save or discard your schedule edits first')
                assert cli('schedules', 'show', 'operator.studio-annual', '--json')['status'] == 'ACTIVE'
                # Another signed-in tab can change the schedule while this draft is open.
                peer = browser.new_page()
                peer.goto(url + '/#/schedules/operator.studio-annual')
                connect(peer)
                peer.locator('#sc-pause').click()
                expect(peer.locator('#sc-resume')).to_be_visible()
                page.locator('#sc-edit-save').click()
                expect(page.locator('#sc-diag')).to_contain_text('Schedule changed since you opened it')
                expect(tags).to_have_value('unsaved-tag')
                current = cli('schedules', 'show', 'operator.studio-annual', '--json')
                assert current['status'] == 'PAUSED' and 'unsaved-tag' not in current['tags']
                page.once('dialog', lambda dialog: dialog.accept())
                page.locator('#sc-body').get_by_role('button', name='Refresh', exact=True).click()
                expect(page.locator('#sc-resume')).to_be_visible()
                page.locator('#sc-resume').click()
                expect(page.locator('#sc-pause')).to_be_visible()
                peer.close()
                page.locator('#sc-edit-tags').fill('browser-fixture')
                page.locator('#sc-edit-save').click()
                expect(page.locator('#sc-facts')).to_contain_text('browser-fixture')
                assert cli('schedules', 'show', 'operator.studio-annual', '--json')['tags'] == ['browser-fixture']
                page.get_by_role('link', name='← All schedules', exact=True).click()
                page.set_viewport_size({'width': 375, 'height': 850})
                search = page.get_by_role('searchbox', name='Search schedules')
                search.fill('no-match')
                expect(page.locator('#sc-empty')).to_be_visible()
                search.fill('BROWSER-FIXTURE')
                row = page.get_by_role('row').filter(has_text='operator.studio-annual')
                expect(row).to_be_visible()
                assert page.evaluate('document.documentElement.scrollWidth === innerWidth'), 'schedule results overflow on mobile'
                page.locator('#sc-name').fill('unsaved-schedule')
                row.get_by_role('button', name='Pause schedule operator.studio-annual').press('Enter')
                expect(row.get_by_role('button', name='Resume schedule operator.studio-annual')).to_be_enabled()
                assert cli('schedules', 'show', 'operator.studio-annual', '--json')['status'] == 'PAUSED'
                expect(search).to_have_value('BROWSER-FIXTURE')
                expect(page.locator('#sc-name')).to_have_value('unsaved-schedule')
                row.get_by_role('button', name='Resume schedule operator.studio-annual').click()
                expect(row.get_by_role('button', name='Pause schedule operator.studio-annual')).to_be_enabled()
                assert cli('schedules', 'show', 'operator.studio-annual', '--json')['status'] == 'ACTIVE'
                page.set_viewport_size({'width': 1280, 'height': 720})
                page.get_by_role('link', name='Workflows', exact=True).click()
                page.locator('#wf-search').fill('no-match')
                expect(page.locator('#wf-empty')).to_have_text('No workflows match these filters.')
                page.locator('#wf-search').fill('NESTED')
                page.locator('#wf-state').select_option('disabled')
                expect(page.locator('#wf-empty')).to_be_visible()
                page.locator('#wf-state').select_option('enabled')
                expect(page.locator('#wf-table')).to_contain_text(work_id)
                page.locator('#wf-search').clear()
                page.locator('#wf-state').select_option('')
                page.screenshot(path=str(state / 'workflow-library.png'), full_page=True)
                page.get_by_role('link', name=work_id, exact=True).click()
                expect(page.locator('#wf-schedules')).to_contain_text('operator.studio-annual')
                page.locator('#wf-toggle').click()
                expect(page.locator('#wf-run')).to_be_disabled()
                assert cli('workflows', 'show', work_id, '--json')['enabled'] is False
                page.locator('#wf-toggle').click()
                expect(page.locator('#wf-run')).to_be_enabled()
                assert cli('workflows', 'show', work_id, '--json')['enabled'] is True
                nested_step = page.locator('.wf-step').filter(has_text='Reads from seed')
                nested_step.locator('summary').click()
                expect(nested_step.locator('pre')).to_be_visible()
                expect(nested_step.locator('pre')).to_contain_text('/steps/seed/output/text')
                page.screenshot(path=str(state / 'workflow-detail.png'), full_page=True)
                page.set_viewport_size({'width': 375, 'height': 850})
                assert page.evaluate('document.documentElement.scrollWidth === innerWidth'), 'workflow detail overflows on mobile'
                page.screenshot(path=str(state / 'workflow-mobile.png'), full_page=True)
                navigation = page.get_by_role('button', name='Navigation', exact=True)
                navigation.click()
                page.get_by_role('link', name='Workflows', exact=True).locator('.nav-icon').click()
                expect(navigation).to_have_attribute('aria-expanded', 'false')
                expect(page.locator('#wf-table')).to_contain_text(work_id)
                assert page.evaluate('document.documentElement.scrollWidth === innerWidth'), 'workflow library overflows on mobile'
                page.set_viewport_size({'width': 1280, 'height': 720})
                page.get_by_role('link', name=work_id, exact=True).click()
                page.get_by_role('button', name='Run workflow', exact=True).click()
                page.wait_for_url('**/#/runs/*')
                run_id = page.url.rsplit('/', 1)[-1]
                wait(run_id)
                run = cli('runs', 'show', run_id, '--json')
                assert run['work_id'] == work_id and run['status'] == 'SUCCESS'
                assert run['output']['output'] == expected and not run.get('effects')
                assert run['output']['output']['facts'][1] is False
                nested = run['output']['steps']['nested']['output']
                assert nested['steps']['review']['output']['text'] == 'Reviewed: checklist ready'
                assert any('nested/step:review' in step['function_name'] for step in run['steps'])
                expect(page.locator('#run-logs').get_by_label('Source')).to_be_visible()
                validated, mcp_work, mcp_run = mcp_calls(
                    ('forge_validate', {'definition': definition}),
                    ('forge_work', {'work_id': work_id}),
                    ('forge_inspect', {'run_id': run_id}))
                assert validated['valid'] and validated['steps'][1]['action'] == 'workflow'
                assert mcp_work == work and mcp_run == run
                page.get_by_role('link', name=work_id, exact=True).click()
                page.get_by_role('link', name='View run history →', exact=True).click()
                expect(page.locator('#runs-work')).to_have_value(work_id)
                expect(page.locator('#runs-results')).to_contain_text('SUCCESS')
                page.goto(f'{url}/#/runs/{run_id}')
                if not page.evaluate('window.forge.connected()'):
                    connect()
                before = cli('runs', 'list')
                assert [row['run_id'] for row in before] == [run_id]
                save('nested-before-restart.json', {
                    'work': work, 'run': run, 'mcp': {'validate': validated, 'work': mcp_work, 'run': mcp_run}})

                def read_browser():
                    expect(page.locator('.run-head')).to_contain_text(run_id)
                    expect(page.locator('#runs-body')).to_contain_text(expected['report'])

                page.reload()
                connect()
                read_browser()
                stop()
                start()
                page.reload()
                connect()
                read_browser()
                page.screenshot(path=str(state / 'nested-after-restart.png'), full_page=True)
                assert cli('runs', 'list') == before, 'run set changed after restart'
                assert cli('workflows', 'show', work_id, '--json') == work
                assert cli('runs', 'show', run_id, '--json') == mcp_read(run_id) == run
                save('nested-after-restart.json', {'run_ids': [run_id], 'run': run, 'browser': browser.version})

                slow_work = 'browser-slow-run'
                cli('work', 'register', slow_work, '--definition', '-', data={
                    'type': 'echo', 'input': {'text': 'Slow fixture', 'delay': 20}})
                slow_run = cli('work', 'run', slow_work, '--key', 'browser-cancel')['run_id']
                page.get_by_role('link', name='Queues', exact=True).click()
                queued = page.locator(f'#q-work tr[data-run="{slow_run}"]').get_by_role('link')
                expect(queued).to_be_visible(timeout=10000)
                queued.click()
                page.get_by_role('button', name='Cancel run', exact=True).click()
                expect(page.locator('.run-head')).to_contain_text('CANCELLED')
                assert wait(slow_run, 'CANCELLED')['work_id'] == slow_work
                expect(page.locator('#log-entries')).to_contain_text('cancel')
                page.get_by_role('button', name='Retry as new linked run', exact=True).click()
                expect(page.locator('.run-head')).to_contain_text('Retry of')
                child = page.url.rsplit('/', 1)[-1]
                assert child != slow_run and cli('runs', 'inspect', child)['parent'] == slow_run
                page.get_by_role('button', name='Cancel run', exact=True).click()
                assert wait(child, 'CANCELLED')['parent'] == slow_run
                page.get_by_role('link', name='Agents', exact=True).click()
                expect(page.locator('#agents-active-empty')).to_have_text('No agent runs are active.')

                page.get_by_role('link', name='Transfer', exact=True).click()
                page.locator('#tr-defs-export').click()
                box = page.locator('#tr-defs')
                expect(box).to_have_value(re.compile('nested-ui-report'))
                transfer = json.loads(box.input_value())
                exported, = [item for item in transfer['work'] if item['id'] == 'nested-ui-report']
                assert exported['definition'] == definition
                assert any(item['name'] == 'studio-annual' for item in transfer['schedules'])
                gate_id = 'browser-review-fixture'
                gate = {'type': 'workflow', 'input': {'steps': [
                    {'id': 'decision', 'action': {'type': 'approval', 'input': {
                        'title': 'Review the fixture output', 'timeout_seconds': 180}}},
                    {'id': 'finish', 'needs': ['decision'], 'action': {'type': 'echo', 'input': {'text': 'Reviewed'}}},
                ]}}
                transfer['work'] = [{'id': gate_id, 'definition': gate, 'enabled': True}]
                transfer['schedules'] = []
                box.fill(json.dumps(transfer))
                expect(page.locator('#tr-defs-import')).to_be_disabled()
                page.locator('#tr-defs-dry').click()
                expect(page.locator('#tr-defs-status')).to_have_text('Dry run: nothing was written.')
                cli('workflows', 'show', gate_id, '--json', refused=True)
                page.locator('#tr-defs-import').click()
                expect(page.locator('#tr-defs-status')).to_have_text('Imported.')
                assert cli('workflows', 'show', gate_id, '--json')['definition'] == gate

                gate_run = cli('work', 'run', gate_id, '--key', 'browser-decision')['run_id']
                for _ in range(60):
                    rows = cli('approvals', 'list', '--state', 'pending')['approvals']
                    if any(row['run_id'] == gate_run for row in rows):
                        break
                    time.sleep(.25)
                else:
                    raise AssertionError('approval did not reach the durable list')
                page.get_by_role('link', name='Approvals', exact=True).click()
                approval = page.get_by_role('row').filter(has_text='Review the fixture output')
                expect(approval).to_contain_text('PENDING')
                page.locator('#ap-state').select_option('pending')
                note = 'Verified in the browser fixture.'
                approval.get_by_role('button', name='Approve', exact=True).click()
                expect(page.locator('#approvals-alert')).to_contain_text('A decision note is required')
                approval.get_by_label('Decision note').fill(note)
                approval.get_by_role('button', name='Approve', exact=True).click()
                expect(page.locator('#ap-empty')).to_have_text('No approvals in this state.')
                decided, = cli('approvals', 'list', '--state', 'approved')['approvals']
                assert decided['note'] == note and decided['run_id'] == gate_run
                assert wait(gate_run)['status'] == 'SUCCESS'

                page.get_by_role('link', name='Settings', exact=True).click()
                setting = page.locator('tr[data-key="dbos.work_concurrency"]')
                before_setting, = [item for item in cli('settings', 'show')['settings']
                                   if item['key'] == 'dbos.work_concurrency']
                candidate_setting = before_setting['value'] + 1
                setting.get_by_role('textbox').fill(str(candidate_setting))
                setting.get_by_role('button', name='Save', exact=True).click()
                expect(page.locator('#settings-alert')).to_contain_text('Restart required')
                current, = [item for item in cli('settings', 'show')['settings']
                            if item['key'] == 'dbos.work_concurrency']
                assert current['saved'] == candidate_setting and current['value'] == before_setting['value']

                page.get_by_role('link', name='Providers', exact=True).click()
                page.locator('#pv-model-name').fill('browser-model')
                page.locator('#pv-model-url').fill('https://models.example.invalid/v1')
                page.locator('#pv-model-id').fill('synthetic-model')
                page.locator('#pv-model-save').click()
                expect(page.locator('tr[data-model="browser-model"]')).to_contain_text('Saved, pending addition')
                page.locator('#pv-runner-name').fill('browser-runner')
                page.locator('#pv-runner-json').fill(json.dumps({
                    'adapter': 'acp', 'executable': shutil.which('true'), 'args': ['acp']}))
                page.locator('#pv-runner-save').click()
                expect(page.locator('tr[data-runner="browser-runner"]')).to_contain_text('Not loaded')
                saved = json.loads((home / 'config.json').read_text())
                assert saved['models']['browser-model']['model'] == 'synthetic-model'
                assert saved['runners']['browser-runner']['adapter'] == 'acp'

                page.get_by_role('link', name='Plugins', exact=True).click()
                expect(page.locator('#pl-body')).not_to_contain_text('Package installation, lifecycle management')
                page.locator('#pl-source').fill(str(plugin_source))
                page.locator('#pl-check').click()
                expect(page.locator('#pl-install-result')).to_contain_text('Valid:')
                expect(page.locator('#pl-installed-empty')).to_be_visible()
                page.locator('#pl-install-go').click()
                plugin = page.locator('tr[data-plugin="demo-fixture"]')
                expect(plugin).to_contain_text('disabled')
                plugin.get_by_role('button', name='Enable', exact=True).click()
                expect(plugin.get_by_role('button', name='Disable', exact=True)).to_be_visible()
                plugins = cli('plugins', 'installed', '--json')
                assert any(p['id'] == 'demo-fixture' and p['enabled'] for p in plugins)
                plugin.get_by_role('button', name='Disable', exact=True).click()
                expect(plugin.get_by_role('button', name='Enable', exact=True)).to_be_visible()
                plugin.get_by_role('button', name='Uninstall', exact=True).click()
                expect(page.locator('#pl-installed-empty')).to_be_visible()
                assert not cli('plugins', 'installed', '--json')

                observer = browser.new_page(viewport={'width': 390, 'height': 850})
                observer.goto(url)
                connect(observer, observer_token)
                observer.evaluate("location.hash = '#/settings'")
                blocked = observer.locator('tr[data-key="dbos.work_concurrency"]')
                blocked.get_by_role('textbox').fill(str(candidate_setting + 1))
                blocked.get_by_role('button', name='Save', exact=True).click()
                expect(observer.locator('#settings-alert')).to_contain_text('lacks capability `configure`')
                assert json.loads((home / 'config.json').read_text())['dbos']['work_concurrency'] == candidate_setting
                observer.evaluate("location.hash = '#/schedules'")
                expect(observer.locator('#sc-body')).to_contain_text('No schedules yet')
                expect(observer.locator('#sc-table')).to_have_count(0)
                observer.evaluate("location.hash = '#/schedules/operator.studio-annual'")
                expect(observer.locator('#sc-alert')).to_contain_text('outside scope')
                observer.close()
                return {'passed': True, 'work_id': work_id, 'manual_run': run_id,
                        'output': expected, 'browser': browser.version,
                        'mcp_tools': ['forge_validate', 'forge_work', 'forge_inspect'],
                        'restart_no_redispatch': True, 'external_effects': 0,
                        'studio_schedule': 'operator.studio-annual', 'mobile_layout_checked': True,
                        'definition_transfer': True, 'approval_readback': True, 'settings_authority': True,
                        'run_cancel_retry': True, 'provider_runner_readback': True, 'plugin_lifecycle': True}
            finally:
                browser.close()

    try:
        start()
        request = urllib.request.Request(url + '/api', data=b'{"method":"snapshot"}',
                                         headers={'Content-Type': 'application/json'})
        try:
            urllib.request.urlopen(request, timeout=5)
            raise AssertionError('unauthenticated request accepted')
        except urllib.error.HTTPError as denied:
            assert denied.code == 403
        if studio_mode:
            result.update(nested_workflow_ui())
            return
        if recovery_mode:
            result.update(effect_recovery())
            return
        # A schedule rejected during import must not leave its new work behind.
        bad_import = {
            'format': 'forge-definitions/v1',
            'work': [{'id': 'reject-import', 'definition': {'type': 'echo', 'input': {'text': 'fixture'}}}],
            'schedules': [{'name': 'reject-import-timer', 'work_id': 'reject-import',
                           'cron': '0 12 * * *', 'tz': 'UTC', 'enabled': False,
                           'params': {'unsupported': True}}],
        }
        for flags in [('--dry-run',), ()]:
            cli('definitions', 'import', '-', *flags, data=bad_import, refused=True)
            rejected = json.loads(commands[-1]['stdout'])
            assert rejected['applied'] is False
            assert rejected['issues'] == [
                'schedule reject-import-timer: scheduled params require agent, workflow or harness work']
            exported = cli('definitions', 'export')
            assert exported['work'] == [] and exported['schedules'] == []

        paused_import = {
            'format': 'forge-definitions/v1',
            'work': [{'id': 'paused-import', 'enabled': False,
                      'definition': {'type': 'echo', 'input': {'text': 'paused fixture'}}}],
            'schedules': [{'name': 'paused-import-timer', 'work_id': 'paused-import',
                           'cron': '0 0 12 * * *', 'tz': 'UTC', 'enabled': False}],
        }
        active_import = {**paused_import, 'schedules': [{**paused_import['schedules'][0], 'enabled': True}]}
        for flags in [('--dry-run',), ()]:
            cli('definitions', 'import', '-', *flags, data=active_import, refused=True)
            refusal = json.loads(commands[-1]['stdout'])
            assert refusal['applied'] is False
            assert refusal['issues'] == [
                'schedule paused-import-timer: its work paused-import is disabled in this document']
            exported = cli('definitions', 'export')
            assert exported['work'] == [] and exported['schedules'] == []
        preview = cli('definitions', 'import', '-', '--dry-run', data=paused_import)
        assert preview['issues'] == [] and not preview['applied']
        applied = cli('definitions', 'import', '-', data=paused_import)
        assert applied['applied'] and applied['issues'] == []
        exported = cli('definitions', 'export')
        assert exported['work'] == paused_import['work']
        assert exported['schedules'] == [{**paused_import['schedules'][0], 'tags': []}]
        replay = cli('definitions', 'import', '-', data=paused_import)
        assert replay['work'][0]['action'] == replay['schedules'][0]['action'] == 'unchanged'
        assert cli('schedules', 'show', 'operator.paused-import-timer', '--json')['status'] == 'PAUSED'
        assert 'work disabled' in cli('schedules', 'run', 'operator.paused-import-timer', refused=True)
        assert cli('runs', 'list') == []

        definition = {'type': 'workflow', 'input': {'params': {'task': 'release checklist ready'},
            'steps': [
                {'id': 'produce', 'action': {'type': 'echo', 'input': {'text': {'$ref': '/params/task'}}}},
                {'id': 'consume', 'needs': ['produce'], 'action': {'type': 'echo', 'input': {
                    'text': 'Observed: ${/steps/produce/output/text}'}}}],
            'output': {'report': {'$ref': '/steps/consume/output/text'}}}}
        cli('work', 'register', 'report', '--definition', '-', data=definition)
        rid = cli('work', 'run', 'report', '--key', 'first-report')['run_id']
        manual = wait(rid)
        expected = {'report': 'Observed: release checklist ready'}
        assert manual['output']['output'] == expected
        assert not manual.get('effects'), 'deterministic work unexpectedly produced external effects'
        assert cli('work', 'run', 'report', '--key', 'first-report')['run_id'] == rid
        save('manual.json', manual)
        schedule = 'operator.smoke-due'
        cli('schedules', 'create', 'smoke-due', '--work-id', 'report', '--cron', '*/5 * * * * *', '--tz', 'UTC')
        due = None
        for _ in range(120):
            occurrences = cli('schedules', 'occurrences', schedule)
            # Public result shape is validated below; inspect each occurrence's own run.
            entries = occurrences if isinstance(occurrences, list) else occurrences['occurrences']
            due = next((entry for entry in entries if entry.get('run_id')), None)
            if due:
                break
            time.sleep(.25)
        assert due is not None, 'actual due occurrence deadline'
        cli('schedules', 'pause', schedule)
        paused = cli('schedules', 'show', schedule, '--json')
        assert paused['status'] == 'PAUSED', ('schedule not paused after pause', paused['status'])
        observed = wait(due['run_id'])
        assert observed['output']['output'] == expected
        save('due.json', {'occurrence': due, 'inspection': observed})
        # Real MCP call against the running service; compare with the CLI/API records
        # created earlier in this smoke (identity, work, status and output, not output alone).
        mcp_due = mcp_read(due['run_id'])
        mcp_manual = mcp_read(rid)
        mcp_compared = {}
        for label, got, want in (('due', mcp_due, observed), ('manual', mcp_manual, manual)):
            for key in ('run_id', 'work_id', 'status', 'output'):
                assert got.get(key) == want.get(key), ('MCP readback mismatch', label, key, got.get(key), want.get(key))
            mcp_compared[label] = {'run_id': got['run_id'], 'status': got['status'], 'work_id': got['work_id']}
        assert mcp_due['run_id'] != mcp_manual['run_id'], 'MCP returned one record for both runs'
        save('mcp.json', mcp_manual)
        # Exact checkpoint selectors, not just summarized UI values.
        steps = manual['steps']
        assert steps, 'no native checkpoints'
        save('checkpoints.json', [cli('runs', 'inspect', rid, '--step-id', str(s['function_id'])) for s in steps])
        if os.environ.get('FORGE_BROWSER') == '1':
            from playwright.sync_api import expect, sync_playwright
            assert Path(os.environ['TMPDIR']).is_dir()
            with sync_playwright() as pw:
                browser = pw.chromium.launch(headless=True, executable_path=os.environ['CHROMIUM_EXECUTABLE'])
                try:
                    page = browser.new_page()
                    page.goto(url)
                    page.locator('#token').fill(token)
                    page.get_by_role('button', name='Connect', exact=True).click()
                    page.wait_for_function("() => document.querySelector('#status').textContent.startsWith('Current as of')")
                    page.locator('#token').fill('')
                    # Follow the same Runs list and detail links as an operator.
                    page.get_by_role('link', name='Runs', exact=True).click()
                    page.locator('#runs-results').get_by_role('link', name=due['run_id'], exact=True).click()
                    detail = page.locator('#runs-body')
                    expect(detail.locator('.run-head')).to_contain_text(due['run_id'])
                    expect(detail.locator('.run-head')).to_contain_text('SUCCESS')
                    expect(detail).to_contain_text('Observed: release checklist ready')
                    text = detail.inner_text()
                    save('browser.json', {'run_id': due['run_id'], 'detail': text})
                    page.screenshot(path=str(state / 'browser.png'), full_page=True)
                finally:
                    browser.close()
        # Drain already-admitted due work before restart, preserving every run.
        for row in cli('runs', 'list'):
            wait(row['run_id'])
        before = cli('runs', 'list')
        before_ids = [row['run_id'] for row in before]
        assert len(before_ids) == len(set(before_ids)), ('duplicate run ids before restart', before_ids)
        stop()
        start()
        assert cli('work', 'run', 'report', '--key', 'first-report')['run_id'] == rid
        assert cli('runs', 'inspect', rid)['output'] == manual['output']
        after = cli('runs', 'list')
        after_ids = [row['run_id'] for row in after]
        assert len(after_ids) == len(set(after_ids)), ('duplicate run ids after restart', after_ids)
        assert sorted(after_ids) == sorted(before_ids), ('restart changed run set', before_ids, after_ids)
        assert after == before, 'restart changed runs'
        # Each due occurrence maps to exactly one run: no tick produced a second run.
        shown = cli('schedules', 'occurrences', schedule)
        entries = shown if isinstance(shown, list) else shown['occurrences']
        occurrence_ids = [entry['occurrence_id'] for entry in entries]
        occurrence_runs = [entry['run_id'] for entry in entries if entry.get('run_id')]
        assert len(occurrence_ids) == len(set(occurrence_ids)), ('duplicate occurrences', occurrence_ids)
        assert len(occurrence_runs) == len(set(occurrence_runs)), ('occurrences share a run', occurrence_runs)
        assert sorted(occurrence_runs + [rid]) == sorted(after_ids), (
            'runs not explained by manual run plus due occurrences', occurrence_runs, rid, after_ids)
        assert len(after_ids) == 1 + len(occurrence_runs)
        # Paused state survives the restart and no tick fired while it was down.
        paused_after = cli('schedules', 'show', schedule, '--json')
        assert paused_after['status'] == 'PAUSED', ('schedule resumed by restart', paused_after['status'])
        assert paused_after['next_run'] is None, paused_after['next_run']
        # External effects counted from Forge's own run records (summary count plus full inspection).
        effect_counts = {row['run_id']: row['effect_count'] for row in after}
        for row_id in after_ids:
            detail = cli('runs', 'inspect', row_id)
            assert not detail.get('effects'), ('external effects recorded', row_id, detail.get('effects'))
            assert effect_counts[row_id] == len(detail.get('effects') or []), ('effect count mismatch', row_id)
        effects_total = sum(effect_counts.values())
        assert effects_total == 0, ('external effects observed', effect_counts)
        save('final-snapshot.json', cli('snapshot'))
        result.update(passed=True, manual_run=rid, due_run=due['run_id'],
                      restart_no_duplicate={'run_ids': after_ids, 'unique': len(set(after_ids)),
                                            'before_count': len(before_ids), 'after_count': len(after_ids),
                                            'due_occurrences': len(occurrence_runs)},
                      schedule_paused={'after_pause': paused['status'], 'after_restart': paused_after['status']},
                      mcp_readback=mcp_compared,
                      browser_readback=os.environ.get('FORGE_BROWSER') == '1',
                      external_effects=effects_total, run_count=len(before))
    finally:
        # A failed gate is never retried; close only this service and pause our schedule.
        if schedule and proc is not None and proc.poll() is None:
            try:
                cli('schedules', 'pause', schedule)
            except Exception:
                result['schedule_pause_failed'] = True
        stop()
        log.close()
        save('commands.json', commands)
        result['service_stopped'] = proc is None or proc.poll() is not None
        save('result.json', result)
        if result['passed']:
            print(json.dumps(result))


if __name__ == '__main__':
    main()
