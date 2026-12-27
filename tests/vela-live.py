#!/usr/bin/env python3
"""Opt-in real local Vela + disposable PostgreSQL + Forge + Chromium qualification.
Set FORGE_BIN, NODE_PATH and CHROMIUM. Uses only synthetic task data.
"""
import json, os, pathlib, shutil, socket, subprocess, tempfile, time, urllib.request, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

binary = pathlib.Path(os.environ['FORGE_BIN']).resolve(strict=True)
pg = pathlib.Path('/usr/lib/postgresql/16/bin')
root = pathlib.Path(tempfile.mkdtemp(prefix='forge-vela-', dir=os.environ.get('TMPDIR'))).resolve()
os.chmod(root, 0o700)
home = root / 'home'; data = root / 'pg'; log = root / 'forge.log'
env = {'HOME':str(root), 'PATH':'/usr/bin:/bin', 'FORGE_HOME':str(home)}
children = []
def run(*args, check=True, extra=None):
    return subprocess.run([str(x) for x in args], env=dict(env, **(extra or {})), text=True, capture_output=True, timeout=40, check=check)
def port():
    with socket.socket() as s:
        s.bind(('127.0.0.1',0)); return s.getsockname()[1]
try:
    run(pg/'initdb','-D',data,'-A','trust','-U','forge','--no-locale','-E','UTF8')
    dbport=port()
    run(pg/'pg_ctl','-D',data,'-l',root/'pg.log','-o',f'-h 127.0.0.1 -p {dbport} -k {root} -F','-w','start')
    env['FORGE_DATABASE_URL']=f'postgresql://forge@127.0.0.1:{dbport}/postgres?sslmode=disable'
    run(binary,'init')
    config_path=home/'config.json'; config=json.loads(config_path.read_text())
    config['actors']['operator']['types'].append('vela_choice')
    config['vela']={'enabled':True,'port':8080}
    config_path.write_text(json.dumps(config)); os.chmod(config_path,0o600)
    env['FORGE_TOKEN']=config['actors']['operator']['token']
    service_port=port(); origin=f'http://127.0.0.1:{service_port}'
    log_file=log.open('w')
    service=subprocess.Popen([str(binary),'serve','--port',str(service_port)], env=env, stdout=log_file, stderr=subprocess.STDOUT)
    children.append(service)
    for _ in range(200):
        if service.poll() is not None: raise RuntimeError('Forge exited before ready: '+log.read_text()[-3000:])
        try:
            with urllib.request.urlopen(origin, timeout=.2) as response:
                if response.status==200: break
        except Exception: time.sleep(.1)
    else: raise RuntimeError('Forge did not start')
    env['FORGE_URL']=origin
    definition={'type':'workflow','input':{'steps':[
      {'id':'choice','action':{'type':'vela_choice','input':{'state':'A domestic cat is a small feline pet.','choices':[{'id':'cat','description':'A domestic feline animal'},{'id':'car','description':'A road vehicle'}]}}},
      {'id':'review','needs':['choice'],'action':{'type':'approval','input':{'title':'Review synthetic lane','description':'Vela suggested ${/steps/choice/output/choice}. Approve only after review.'}}},
      {'id':'report','needs':['choice','review'],'action':{'type':'echo','input':{'text':'Reviewed choice: ${/steps/choice/output/choice}'}}}],
      'output':{'summary':{'$ref':'/steps/report/output/text'}}}}
    source=root/'workflow.json'; source.write_text(json.dumps(definition)); os.chmod(source,0o600)
    run(binary,'workflows','validate','--file',source,'--json')
    run(binary,'workflows','create','vela-live','--file',source,'--json')
    admitted=json.loads(run(binary,'workflows','run','vela-live','--key','synthetic-vela','--json').stdout)
    run_id=admitted['run_id']
    for _ in range(100):
        approvals=json.loads(run(binary,'approvals','list','--state','pending').stdout)
        if any(a['title']=='Review synthetic lane' for a in approvals['approvals']): break
        time.sleep(.1)
    else: raise RuntimeError('Vela choice did not reach human approval')
    node=shutil.which('node') or '/home/linuxbrew/.linuxbrew/bin/node'
    browser_tmp=tempfile.mkdtemp(prefix='fv-',dir='/tmp')
    try:
        browser_env=dict(env, TMPDIR=browser_tmp, NODE_PATH=os.environ['NODE_PATH'], CHROMIUM=os.environ['CHROMIUM'], CHROMIUM_NO_SANDBOX=os.environ.get('CHROMIUM_NO_SANDBOX','0'), FORGE_TEST_ORIGIN=origin)
        result=subprocess.run([node,str(pathlib.Path(__file__).with_name('vela-live-browser.cjs'))],env=browser_env,text=True,capture_output=True,timeout=90)
    finally: shutil.rmtree(browser_tmp)
    if result.returncode: raise RuntimeError(result.stderr)
    print(result.stdout.strip())
    for _ in range(100):
        report=json.loads(run(binary,'runs','show',run_id,'--json').stdout)
        if report.get('status')=='SUCCESS': break
        time.sleep(.1)
    else: raise RuntimeError('approved workflow did not finish successfully')
    encoded=json.dumps(report)
    assert 'Reviewed choice: cat' in encoded and 'vela_choice' in encoded
    print('Real local Vela → human approval → authorized workflow step passed.')
    # Reconfigure only this disposable Forge to a controlled loopback fixture for
    # abstention and service errors; the user's real Vela is never modified.
    service.terminate(); service.wait(timeout=8)
    class Fixture(BaseHTTPRequestHandler):
        mode = 'abstain'
        def log_message(self, *_args): pass
        def send_json(self, status, value):
            body=json.dumps(value).encode(); self.send_response(status); self.send_header('Content-Type','application/json'); self.send_header('Content-Length',str(len(body))); self.end_headers(); self.wfile.write(body)
        def do_GET(self):
            self.send_json(200, {'deployments':[{'id':'primary','model':'primary','family':'vela2','ready':True,'artifact':'/models/vela-0.3b','question_types':['choice']}]})
        def do_POST(self):
            self.rfile.read(int(self.headers['Content-Length']))
            if self.mode == 'error': self.send_json(503, {}); return
            self.send_json(200, {'model':'primary','answers':{'task':{'type':'choice','choice':'cat','confidence':0.3,'abstain_probability':0.7,'probabilities':{'cat':0.9,'car':0.1}}}})
    fake=ThreadingHTTPServer(('127.0.0.1',0), Fixture)
    thread=threading.Thread(target=fake.serve_forever,daemon=True); thread.start()
    try:
        config['vela']['port']=fake.server_port
        config_path.write_text(json.dumps(config)); os.chmod(config_path,0o600)
        service=subprocess.Popen([str(binary),'serve','--port',str(service_port)], env=env, stdout=log_file, stderr=subprocess.STDOUT)
        children.append(service)
        for _ in range(200):
            if service.poll() is not None: raise RuntimeError('Forge restart failed: '+log.read_text()[-3000:])
            try:
                with urllib.request.urlopen(origin,timeout=.2) as response:
                    if response.status==200: break
            except Exception: time.sleep(.1)
        else: raise RuntimeError('Forge did not restart')
        for mode in ['abstain','error']:
            Fixture.mode=mode
            admitted=json.loads(run(binary,'workflows','run','vela-live','--key','synthetic-'+mode,'--json').stdout)
            other=admitted['run_id']
            for _ in range(100):
                report=json.loads(run(binary,'runs','show',other,'--json').stdout)
                if report.get('status') in ('ERROR','CANCELLED','RECOVERY_REQUIRED'): break
                time.sleep(.1)
            else: raise RuntimeError(mode+' workflow did not stop')
            expected = 'ERROR' if mode == 'abstain' else 'RECOVERY_REQUIRED'
            assert report['status']==expected, mode + ': ' + report['status']
            approvals=json.loads(run(binary,'approvals','list','--state','pending').stdout)
            assert not any(a['run_id']==other for a in approvals['approvals'])
        print('Controlled abstention and service-error cases stopped before approval.')
    finally:
        fake.shutdown(); fake.server_close(); thread.join(timeout=3)
finally:
    for child in reversed(children):
        if child.poll() is None:
            child.terminate()
            try: child.wait(timeout=8)
            except subprocess.TimeoutExpired: child.kill(); child.wait(timeout=5)
    if data.exists(): run(pg/'pg_ctl','-D',data,'-m','fast','-w','stop',check=False)
    shutil.rmtree(root)
