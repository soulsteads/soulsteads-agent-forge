let token='',selected=null;const $=id=>document.getElementById(id);function text(tag,value){const el=document.createElement(tag);el.textContent=value;return el}function button(label,fn){const b=text('button',label);b.type='button';b.onclick=()=>act(fn);return b}
const desktop = location.protocol === 'http:' && location.hostname === '127.0.0.1'
  && navigator.userAgent.endsWith(' SoulsteadsDesktop/forge');
const desktopHeaders = desktop ? {'X-Soulsteads-Desktop':'1'} : {};
const isDesktopSession = credential => desktop && credential.startsWith('desktop.');
const sessionHeaders = credential => isDesktopSession(credential)
  ? {...desktopHeaders, Authorization:'DesktopSession ' + credential}
  : {Authorization:'ForgeSession ' + credential};
function expectSession(response, credential) {
  if (response.status === 401 && token && credential === token && isDesktopSession(credential)) {
    token = '';
    showSignedOut();
  }
  return response;
}
async function call(method, params = {}, credential = token) {
  const response = await fetch("/api", {
    method: "POST",
    headers: { "Content-Type": "application/json", ...sessionHeaders(credential) },
    body: JSON.stringify({ method, params }),
  });
  expectSession(response, credential);
  if (response.status === 401 && isDesktopSession(credential)) throw Error("Desktop session ended. Sign in again.");
  const body = await response.json();
  if (!response.ok || !body.ok) {
    throw Object.assign(Error(body.error || "Service unavailable"), { status: response.status });
  }
  return body.result;
}
function parseAuthoringJson(source) {
  const value = JSON.parse(source);
  // Skip whole JSON strings. Compare numeric tokens before the request is serialized.
  const numbers = /"(?:[^"\\]|\\.)*"|(-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?)/g;
  function decimalKey(text) {
    const [mantissa, exponent = "0"] = text.toLowerCase().split("e");
    const negative = mantissa.startsWith("-");
    const [whole, fraction = ""] = (negative ? mantissa.slice(1) : mantissa).split(".");
    const digits = (whole + fraction).replace(/^0+/, "");
    if (!digits) return "0";
    const significant = digits.replace(/0+$/, "");
    const power = Number(exponent) - fraction.length + digits.length - significant.length;
    return (negative ? "-" : "") + significant + "e" + power;
  }
  for (const [, literal] of source.matchAll(numbers)) {
    if (literal === undefined) continue;
    const number = Number(literal);
    if (!Number.isFinite(number) || Object.is(number, -0) || decimalKey(literal) !== decimalKey(String(number))) {
      throw Error("The browser would change a JSON number. Use the Forge CLI or MCP to submit the original JSON.");
    }
  }
  return value;
}
async function act(fn){try{$('status').textContent='Working…';await fn();await refresh()}catch(e){$('status').textContent='Failed / state may be stale: '+e.message}}async function inspect(id,selectors={}){selected={run_id:id,...selectors};document.querySelector('#inspect-detail input[name=run_id]').value=id;$('detail').textContent=JSON.stringify(await call('inspect',selected),null,2)}async function refresh(s){s??=await call('snapshot');const typeSelect=document.querySelector('#register select[name=type]');const oldType=typeSelect.value;typeSelect.replaceChildren();for(const name of Object.keys(s.types)){const option=text('option',name);option.value=name;typeSelect.append(option)}if(Object.hasOwn(s.types,oldType))typeSelect.value=oldType;$('type-schemas').textContent=JSON.stringify(s.types,null,2);$('runners').replaceChildren();for(const r of s.runners.profiles){const row=document.createElement('tr');for(const value of [r.name,r.adapter,r.version||'unknown',(r.provider?r.provider+'/':'')+(r.model||'native default'),r.permission_mode,r.available?'yes':'no: '+(r.reason||''),r.capabilities.join(', ')])row.append(text('td',value));$('runners').append(row)}$('runner-matrix').textContent=JSON.stringify(s.runners.matrix,null,2);$('works').replaceChildren();for(const w of s.work){const row=document.createElement('tr');for(const value of [w.id,w.definition.type,String(!!w.enabled)])row.append(text('td',value));const actions=document.createElement('td');actions.append(button('Definition',async()=>{selected=null;$('detail').textContent=JSON.stringify(await call('work',{work_id:w.id}),null,2)}),button('Run now',async()=>{const result=await call('run',{work_id:w.id,key:crypto.randomUUID(),params:parseAuthoringJson($('run-params').value)});await inspect(result.run_id)}),button(w.enabled?'Disable':'Enable',()=>call('enable',{work_id:w.id,enabled:!w.enabled})));row.append(actions);$('works').append(row)}$('schedule-list').replaceChildren();if(!s.schedules.length)$('schedule-list').append(text('p','No schedules.'));for(const sc of s.schedules){const item=text('p',sc.schedule_name+' · '+sc.status+' · next '+(sc.next_run||'paused')+' ');for(const action of ['pause','resume','delete'])item.append(button(action,()=>call('schedule_action',{name:sc.schedule_name,action})));item.append(button('occurrences',async()=>{selected=null;$('detail').textContent=JSON.stringify(await call('schedule_occurrences',{name:sc.schedule_name}),null,2);$('runs').scrollIntoView()}));$('schedule-list').append(item)}$('run-list').replaceChildren();if(!s.runs.length)$('run-list').append(text('p','No runs yet.'));for(const r of s.runs){const item=text('p',r.work_id+' · '+r.status+' · '+r.run_id+' ');item.append(button('Inspect',()=>inspect(r.run_id)),button('Cancel',()=>call('cancel',{run_id:r.run_id})),button('Retry',()=>call('retry',{run_id:r.run_id,key:crypto.randomUUID()})));$('run-list').append(item)}if(selected)$('detail').textContent=JSON.stringify(await call('inspect',selected),null,2);showConnectionTime(s.health.time);for(const f of window.forge.onConnect)await f(s)}
function showConnectionTime(value) {
  const stamp = new Date(value);
  if (!Number.isFinite(stamp.valueOf())) {
    $('status').textContent = 'Current as of ' + value;
    return;
  }
  const label = new Intl.DateTimeFormat('en-GB', {
    timeZone: 'UTC', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit',
  }).format(stamp);
  const time = text('time', label + ' UTC');
  time.setAttribute('datetime', value);
  time.setAttribute('title', value);
  $('status').replaceChildren('Current as of ', time);
}
async function pluginFetch(id, sub, init = {}) {
  if (typeof sub !== 'string' || sub.startsWith('/') || sub.split('/').includes('..')) throw Error('Invalid plugin route');
  const credential = token;
  const headers = new Headers(init.headers);
  for (const [name, value] of Object.entries(sessionHeaders(credential))) headers.set(name, value);
  return expectSession(await fetch('/api/plugins/' + encodeURIComponent(id) + '/' + sub,
    {...init, headers, credentials:isDesktopSession(credential) ? 'same-origin' : 'omit'}), credential);
}
async function streamFetch(runId, signal) {
  const credential = token;
  return expectSession(await fetch('/api/stream', {
    method:'POST', headers:{'Content-Type':'application/json', ...sessionHeaders(credential)},
    body:JSON.stringify({run_id:runId}), signal, credentials:isDesktopSession(credential) ? 'same-origin' : 'omit'
  }), credential);
}
async function storageRequest(action, payload) {
  const credential = token;
  const isStatus = action === "status";
  const path = "/api/settings/storage" + (isStatus ? "" : "/" + action);
  const response = await fetch(path, {
    method: isStatus ? "GET" : "POST",
    headers: { "Content-Type": "application/json", ...sessionHeaders(credential) },
    body: isStatus ? undefined : JSON.stringify(payload),
    credentials: isDesktopSession(credential) ? "same-origin" : "omit",
  });
  expectSession(response, credential);
  if (response.status === 204) return;
  const result = await response.json();
  if (!response.ok) {
    const message = result.error || "Forge settings storage is unavailable.";
    throw Object.assign(Error(message), { publicMessage: message });
  }
  return result;
}
window.forge={call,storageRequest,pluginFetch,stream:streamFetch,parseJson:parseAuthoringJson,connected:()=>!!token,status:t=>{$('status').textContent=t},onConnect:[]};
$('inspect-detail').onsubmit=e=>{e.preventDefault();const f=new FormData(e.target);act(()=>{const kind=f.get('kind'),value=f.get('selector');let selectors={};if(kind==='effect'){if(!value)throw Error('An effect ID is required');selectors.effect_id=value}if(kind==='step'){const id=Number(value);if(!value||!Number.isSafeInteger(id)||id<0)throw Error('A nonnegative step number is required');selectors.step_id=id}return inspect(f.get('run_id'),selectors)})};
$('connect').onsubmit = async (event) => {
  event.preventDefault();
  const submit = $('connect-submit');
  if (token || submit.disabled) return;
  const input = $('token'), credential = input.value.trim();
  input.value = '';
  if (!credential) {
    $('status').textContent = 'Enter a bearer token to sign in.';
    input.focus();
    return;
  }
  submit.disabled = true;
  $('status').textContent = 'Signing in…';
  let initial, browserSession;
  try {
    const response = await fetch('/api/browser/session', {
      method: 'POST', headers: {...desktopHeaders, Authorization: 'Bearer ' + credential},
      signal: AbortSignal.timeout(10000)
    });
    const body = await response.json();
    if (!response.ok || !(body.session || desktop && body.desktop_session)) throw Error(body.error || 'Browser sign-in unavailable');
    browserSession = (desktop && body.desktop_session) || body.session;
    initial = await call('snapshot', {}, browserSession);
  } catch (error) {
    if (browserSession) await endBrowserSession(browserSession).catch(() => {});
    $('status').textContent = 'Could not sign in. ' + error.message;
    input.focus();
    return;
  } finally {
    submit.disabled = false;
  }
  await connectedBrowser(browserSession,initial);
};
async function connectedBrowser(browserSession,initial) {
  token = browserSession;
  document.body.classList.remove('auth-pending');
  $('connection-title').textContent = 'Forge connection';
  $('connection-credentials').hidden = true;
  $('connection-actions').hidden = false;
  $('refresh').focus();
  try {
    await refresh(initial);
  } catch (error) {
    $('status').textContent = 'Failed / state may be stale: ' + error.message;
  }
}
let ownerMode='legacy', ownerBusy=false;
const registrationMeta = document.querySelector('meta[name="soulsteads-local-registration"]');
let registrationGrant = registrationMeta?.content || '';
if (registrationMeta) {
  registrationMeta.remove();
  history.replaceState(null, '', '/');
}
function applyOwnerMode(mode, useOwner=true) {
  ownerMode=mode;
  const local=mode==='local_enrollment';
  const setup=local||mode==='enrollment';
  const available=mode==='account'||setup;
  const show=available&&useOwner;
  const awaitingLauncher=local&&!registrationGrant;
  $('owner-connect').hidden=!show||awaitingLauncher;
  $('connect').hidden=show||local;
  $('token-help').hidden=show||local;
  $('token-details').hidden=show||local;
  $('enrollment-help').hidden=!(show&&mode==='enrollment');
  $('connection-title').textContent=show&&setup?'Create the first owner account':'Sign in';
  $('status').textContent=local
    ? (awaitingLauncher?'Open the private Forge setup launcher to create your username and password.':'Choose a username and password for this Forge home.')
    : show?(mode==='enrollment'?'Enter the one-time enrollment code from your Forge terminal.':'Sign in with your username and password.'):'Use an actor token to access this Forge home.';
  $('owner-toggle').hidden=!available||local;
  $('owner-toggle').textContent=show?'Use actor token instead':mode==='enrollment'?'Use setup code instead':'Use browser account';
  $('owner-code-label').hidden=mode!=='enrollment';
  $('owner-code').required=mode==='enrollment';
  $('owner-password').autocomplete=setup?'new-password':'current-password';
  $('owner-submit').textContent=setup?'Create account':'Sign in';
  $('owner-help').textContent=setup?'Choose a password with at least 15 characters.':'Use your enrolled browser account.';
  if (local && !awaitingLauncher) $('owner-username').focus();
}
async function checkOwnerMode() {
  try {
    const response=await fetch('/api/browser/account',{signal:AbortSignal.timeout(10000)});
    if (!response.ok) return;
    const body=await response.json();
    if (body.mode==='manager') {
      $('connection-credentials').hidden=true;
      try { await connectedBrowser(body.binding,await call('snapshot',{},body.binding)); }
      catch { $('status').textContent='Manager sign-in could not be confirmed. Reload to try again.'; }
      return;
    }
    if (!token && !ownerBusy && !$('connect-submit').disabled) applyOwnerMode(body.mode);
  } catch (_) { /* Actor-token login remains available for the existing path. */ }
}
$('owner-toggle').onclick=()=>{
  if (ownerBusy||$('connect-submit').disabled) return;
  $('owner-code').value='';$('owner-password').value='';$('token').value='';
  applyOwnerMode(ownerMode,$('owner-connect').hidden);
};
$('owner-connect').onsubmit=async event=>{
  event.preventDefault();
  if(token||ownerBusy||$('connect-submit').disabled)return;
  ownerBusy=true;
  const mode=ownerMode;
  const local=mode==='local_enrollment';
  $('owner-submit').disabled=true;$('connect-submit').disabled=true;$('owner-toggle').disabled=true;
  const user=$('owner-username').value.trim(),password=$('owner-password').value;
  const body={username:user,password};
  const headers={'Content-Type':'application/json', ...desktopHeaders};
  if(local)headers['X-Forge-Local-Registration']=registrationGrant;
  if(mode==='enrollment')body.code=$('owner-code').value;
  $('owner-password').value='';$('owner-code').value='';
  let browserSession;
  try {
    const endpoint=local?'/api/browser/account/local':mode==='enrollment'?'/api/browser/account':'/api/browser/account/login';
    const response=await fetch(endpoint,{
      method:'POST',headers,body:JSON.stringify(body),signal:AbortSignal.timeout(15000)
    });
    if(!response.ok){const data=await response.json();throw Error(data.error||'Browser credentials not accepted');}
    if(local||mode==='enrollment'){
      registrationGrant='';
      applyOwnerMode('account');
      $('status').textContent='Account created. Sign in with your new username and password.';
      $('owner-password').focus();
      return;
    }
    const {session, desktop_session: binding} = await response.json();
    browserSession = (desktop && binding) || session;
    if(!browserSession)throw Error('Browser session unavailable');
    const initial=await call('snapshot',{},browserSession);
    await connectedBrowser(browserSession,initial);
  }catch(e){
    if(browserSession)await endBrowserSession(browserSession).catch(()=>{});
    $('status').textContent='Could not complete browser sign-in. '+e.message;
  }finally{
    ownerBusy=false;$('owner-submit').disabled=false;$('connect-submit').disabled=false;$('owner-toggle').disabled=false;
  }
};
const signedOut = desktop && new URL(location.href).searchParams.has('desktop-signed-out');
if (signedOut) {
  const url = new URL(location.href);
  url.searchParams.delete('desktop-signed-out');
  history.replaceState(null, '', url);
}
function showSignedOut() {
  if (!desktop) { location.reload(); return; }
  const url = new URL(location.href);
  // A stale window must not restore a newer account's session on this reload.
  url.searchParams.set('desktop-signed-out', '1');
  location.replace(url);
}
async function restoreDesktopSession() {
  if (!desktop || signedOut || registrationGrant) return false;
  try {
    const response = await fetch('/api/browser/session', {headers:desktopHeaders, cache:'no-store', signal:AbortSignal.timeout(5000)});
    if (!response.ok) return false;
    const {desktop_session: binding} = await response.json();
    if (!binding || ownerBusy || token || $('connect-submit').disabled) return false;
    const initial = await call('snapshot', {}, binding);
    if (ownerBusy || token || $('connect-submit').disabled) return false;
    await connectedBrowser(binding, initial);
    return true;
  } catch (_) { return false; }
}
void restoreDesktopSession().then(restored => { if (!restored) void checkOwnerMode(); });
async function endBrowserSession(credential) {
  const response = await fetch('/api/browser/session', {
    method: 'DELETE', headers: sessionHeaders(credential),
    signal: AbortSignal.timeout(10000)
  });
  if (response.status !== 204 && !(isDesktopSession(credential) && response.status === 401)) {
    throw Error('Browser session revocation unavailable');
  }
}
$('sign-out').onclick = async () => {
  const control = $('sign-out');
  if (!token || control.disabled) return;
  const credential = token;
  const nativeSession = isDesktopSession(credential);
  control.disabled = true;
  $('status').textContent = 'Signing out…';
  if (nativeSession) {
    try {
      await endBrowserSession(credential);
      if (token !== credential) return;
      token = '';
      showSignedOut();
    } catch (_) {
      if (token !== credential) return;
      $('status').textContent = 'Forge could not confirm sign-out. Try again when the service is available.';
      control.disabled = false;
      control.focus();
    }
    return;
  }
  token = '';
  try {
    await endBrowserSession(credential);
  } catch (_) {
    window.alert('Forge could not confirm server-side sign-out. This tab will lock locally; the browser session also has a fixed expiry.');
  } finally {
    showSignedOut();
  }
};
if (desktop) window.addEventListener('focus', async () => {
  const credential = token;
  if (!isDesktopSession(credential) || $('sign-out').disabled) return;
  try {
    const response = await fetch('/api/browser/session', {
      headers:sessionHeaders(credential), cache:'no-store', signal:AbortSignal.timeout(5000)
    });
    expectSession(response, credential);
  } catch (_) { /* A network failure leaves the session status unconfirmed. */ }
});
$('refresh').onclick=()=>act(async()=>{});$('register').onsubmit=e=>{e.preventDefault();const f=new FormData(e.target);act(()=>call('register',{work_id:f.get('work_id'),definition:{type:f.get('type'),input:parseAuthoringJson(f.get('input'))}}))};$('schedule').onsubmit=e=>{e.preventDefault();act(()=>{const f=Object.fromEntries(new FormData(e.target));f.params=parseAuthoringJson(f.params);return call('schedule',f)})};$('reconcile').onsubmit=e=>{e.preventDefault();const f=new FormData(e.target);act(()=>call('reconcile',{run_id:f.get('run_id'),decision:f.get('decision'),note:f.get('note'),output:JSON.parse(f.get('output')),settled:f.has('settled'),...(f.get('effect_id')?{effect_id:f.get('effect_id')}:{})}))};
