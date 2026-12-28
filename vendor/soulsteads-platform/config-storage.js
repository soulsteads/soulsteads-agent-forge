// Product-owned callbacks perform authentication, inspection and writes.
// This component never stores a password, chooses a host path or fetches a URL.
(() => {
  'use strict';
  const instances = new WeakMap();
  let sequence = 0;
  const actions = {
    local: 'Keep settings on this installation',
    reset: 'Replace the local settings copy',
    join: 'Use the existing shared settings',
    create: 'Create shared settings',
    sync: 'Synchronize settings',
    pull: 'Use the stored copy',
    publish: 'Replace the stored copy',
  };
  const element = (tag, props = {}, ...children) => {
    const el = document.createElement(tag);
    for (const [key, value] of Object.entries(props)) {
      if (key.startsWith('aria-')) el.setAttribute(key, value);
      else el[key] = value;
    }
    el.append(...children);
    return el;
  };
  const note = text => element('p', {className:'ss-st-note'}, text);
  const text = (tag, value) => element(tag, {}, String(value));
  const address = ({host,port,database}) =>
    (host.includes(':') ? '[' + host + ']' : host) + ':' + port + ' · ' + database;
  function button(label, click, primary = false) {
    const btn = element('button', {type:'button',className:primary ? 'ss-st-primary' : ''}, label);
    btn.addEventListener('click', click);
    return btn;
  }
  function mount(container, hooks) {
    if (!container || !/^[a-z][a-z0-9-]{0,31}$/.test(hooks.product)) throw new TypeError('Choose a product.');
    instances.get(container)?.destroy();
    const key = 'ss-config-' + (++sequence);
    const schema = 'soulsteads_' + hooks.product.replaceAll('-', '_') + '_settings';
    const role = schema + '_owner';
    const title = element('h3',{id:key},'Settings storage');
    const badge = element('span',{className:'ss-st-badge'}, 'Checking…');
    const body = element('div',{className:'ss-st-body'});
    const notice = element('p',{role:'status',className:'ss-st-message',hidden:true});
    const region = element('section',{className:'ss-storage','aria-labelledby':key},
      element('div',{className:'ss-st-head'},title,badge),body,notice);
    container.replaceChildren(region);
    let status, ticket, pending = false, destroyed = false;
    const current = () => !destroyed && container.contains(region);
    const clearSecrets = () => {
      for (const input of region.querySelectorAll('input[type=password],input[type=file],textarea')) input.value = '';
    };
    function message(value = '', error = false) {
      notice.hidden = !value;
      notice.textContent = value;
      notice.classList.toggle('ss-st-error',error);
      notice.setAttribute('role', error ? 'alert' : 'status');
    }
    function focus(el) {
      if (!current() || !el) return;
      if (!el.matches('button,input,select,textarea')) el.tabIndex = -1;
      el.focus({preventScroll:true});
      el.scrollIntoView({block:'nearest'});
    }
    function release() {
      const previous = ticket;
      ticket = null;
      if (previous && hooks.cancel) Promise.resolve().then(() => hooks.cancel(previous)).catch(() => {});
    }
    async function run(label, operation, applying = false) {
      if (pending || !current()) return;
      pending = true;
      region.setAttribute('aria-busy','true');
      body.inert = true;
      message(label);
      try {
        const done = await operation();
        if (!current()) return;
        message();
        body.inert = false;
        done?.();
      } catch (err) {
        if (!current()) return;
        body.inert = false;
        if (applying || err?.reloadStorage) {
          clearSecrets();
          body.replaceChildren(button('Reload settings',refresh));
        } else if (!status) {
          body.replaceChildren(button('Retry',refresh));
        }
        const fallback = applying
          ? 'The result is unconfirmed. Check the installation and the stored copy before you retry.'
          : 'Could not read settings. Check the connection and product permissions, then try again.';
        // Only product-controlled, redacted diagnostics may reach the page.
        message(typeof err?.publicMessage === 'string' ? err.publicMessage : fallback,true);
        focus(notice);
      } finally {
        pending = false;
        body.inert = false;
        region.removeAttribute('aria-busy');
      }
    }
    function refresh() {
      if (pending || !current()) return;
      release();
      clearSecrets();
      return run('Checking local settings…',async () => {
        const next = await hooks.status();
        return () => render(next);
      });
    }
    function render(next) {
      if (next?.product !== hooks.product || !['sqlite','postgresql'].includes(next.backend)) {
        throw new Error('Wrong product settings.');
      }
      status = next;
      const shared = next.backend === 'postgresql';
      const saved = next.revision > 0;
      badge.textContent = shared ? 'Shared PostgreSQL' : saved ? 'Local SQLite' : 'Local settings';
      const details = shared
        ? `${address(next)} · ${next.scope}`
        : saved ? 'SQLite on this installation' : 'Keep your settings here or share them across machines.';
      const meta = element('div',{className:'ss-st-summary'},text('strong',details),
        note(`${next.fields} portable ${next.fields === 1 ? 'setting' : 'settings'}` + (shared ? ` · Last synced version ${next.shared_revision}` : '')));
      if (next.reset_required) {
        body.replaceChildren(meta, text('h4','The available settings have changed'),
          note('Restore the previous fields and refresh, or review a new SQLite copy made from the current settings. Other machines and shared settings stay unchanged.'),
          element('div',{className:'ss-st-actions'},
            button('Review new local copy',() => preview({action:'local'}),true),
            button('Refresh status',refresh)));
        return;
      }
      if (next.local_changed) meta.append(text('strong','Local changes are ready to review.'));
      const controls = element('div',{className:'ss-st-actions'});
      if (saved) controls.append(button('Review sync',() => preview({action:'sync'}),shared || next.local_changed));
      if (!shared) controls.append(button('Connect PostgreSQL',() => connection(),!next.local_changed));
      if (!saved) controls.append(button('Save in SQLite',() => preview({action:'local'})));
      if (shared) controls.append(button('Switch to SQLite',() => preview({action:'local'})));
      body.replaceChildren(meta,controls);
      if (saved) {
        const extra = element('details',{}, text('summary','More storage options'),
          note('Choose a direction to resolve conflicting edits. You can review the changes before saving.'));
        const buttons = element('div',{className:'ss-st-actions'},
          button('Use stored copy',() => preview({action:'pull'})),
          button('Publish local copy',() => preview({action:'publish'})));
        if (shared) buttons.append(button('Change connection',() => connection()));
        buttons.append(button('Refresh status',refresh));
        extra.append(buttons);
        body.append(extra);
      }
      body.append(note('Only approved settings are copied. Passwords, access rules, chat history and machine paths stay local.'));
    }
    function cancelReview() {
      if (pending) return;
      release();
      clearSecrets();
      message();
      render(status);
      focus(body.querySelector('button'));
    }
    function connection() {
      const host = element('input',{type:'text',required:true,maxLength:253,placeholder:'db.example.org',autocomplete:'off'});
      const port = element('input',{type:'number',required:true,value:String(status.port ?? 5432),min:'1',max:'65535'});
      const database = element('input',{type:'text',required:true,maxLength:63,pattern:'[a-z][a-z0-9_]{0,62}',placeholder:'soulsteads',autocomplete:'off'});
      const scope = element('input',{type:'text',required:true,maxLength:64,pattern:'[a-zA-Z0-9][a-zA-Z0-9._\\-]{0,63}',autocomplete:'off'});
      const password = element('input',{type:'password',required:true,maxLength:4096,autocomplete:'off'});
      const ca = element('input',{type:'file',accept:'.pem,.crt'});
      const more = element('details',{},text('summary','Private certificate authority'),
        note('For a private server, choose its trusted PEM CA certificate. Otherwise public certificate authorities are used.'));
      const fields = element('div',{className:'ss-st-fields'});
      const field = (label, input, wide = false) => element('label',{className:wide ? 'ss-st-wide' : ''},text('span',label),input);
      host.value = status.host ?? '';
      database.value = status.database ?? 'soulsteads';
      scope.value = status.scope ?? 'default';
      fields.append(field('Database host',host),field('Port',port),field('Database name',database),field('Shared scope',scope),
        field('Database password',password,true));
      more.append(field('CA certificate',ca,true));
      const help = element('details',{},text('summary','Prepare PostgreSQL'),
        note('Ask your administrator for a dedicated database with TLS and SCRAM authentication. Use the same scope on each installation of this product.'),
        note('The product login owns only this schema. Public access to the dedicated database and public schema must be revoked.'),
        text('code',schema));
      const submit = () => {
        if (pending) return;
        for (const input of [host,port,database,scope,password]) if (!input.reportValidity()) return;
        const file = ca.files?.[0];
        if (file && (file.size > 65536 || !file.size)) {
          message('Select a PEM certificate file between 1 byte and 64 KiB.', true);
          focus(ca);
          return;
        }
        const profile = {host:host.value.trim(),port:Number(port.value),database:database.value,password:password.value};
        password.value = '';
        return preview({action:'connect',scope:scope.value,profile},file);
      };
      fields.addEventListener('keydown',event => {
        if (event.key === 'Enter' && !event.isComposing) {
          event.preventDefault();
          if (!event.repeat) submit();
        }
      });
      body.replaceChildren(text('h4','Connect to PostgreSQL'),
        note('Use the same database and scope on each machine. We check TLS and show what will change before you confirm.'),
        element('div',{className:'ss-st-role'},text('span','Database role'),text('code',role)),
        fields,more,help,element('div',{className:'ss-st-actions'},
          button('Review connection',submit,true),button('Cancel',cancelReview)));
      message();
      focus(host);
    }
    function preview(intent,file) {
      return run('Checking settings and preparing your review…',async () => {
        const {host, port, database} = intent.profile ?? status;
        let result;
        try {
          if (file) intent.profile.ca_pem = await file.text();
          if (!current()) return;
          result = await hooks.preview(intent);
        }
        finally { if (intent.profile) intent.profile.password = ''; }
        if (!current()) {
          if (result?.ticket && hooks.cancel) await hooks.cancel(result.ticket);
          return;
        }
        const plan = result?.plan;
        const destination = plan?.destination;
        // The binding may have changed in another tab. Never describe the
        // pending operation using a server, scope or revision from that tab.
        const shared = plan?.backend === 'postgresql';
        const local = intent.action === 'local';
        const matching = plan && Number.isSafeInteger(plan.revision)
          && plan.revision === status.revision
          && plan.backend === (local ? 'sqlite' : intent.profile ? 'postgresql' : status.backend)
          && plan.scope === (local ? 'default' : intent.scope ?? status.scope)
          && (!shared || (destination?.host === host && destination.port === port
            && destination.database === database && destination.role === role));
        if (!matching) {
          if (result?.ticket && hooks.cancel) {
            try { await hooks.cancel(result.ticket); } catch {}
          }
          throw Object.assign(new Error('Stale storage review'), {
            reloadStorage:true,
            publicMessage:'Settings storage changed. Reload settings and check the destination before continuing.',
          });
        }
        return () => review(result);
      });
    }
    function review({plan,ticket:handle}) {
      if (!handle || !Object.hasOwn(actions, plan?.action) || !Array.isArray(plan.changes)
          || !Array.isArray(plan.stored_changes)) throw new Error('Invalid review.');
      clearSecrets();
      ticket = handle;
      const heading = text('h4', actions[plan.action]);
      const summary = plan.backend === 'postgresql'
        ? `PostgreSQL · ${address(plan.destination)} · ${plan.scope} · ${plan.shared_revision ? 'Version ' + plan.shared_revision : 'New scope'}`
        : 'SQLite · This installation only';
      body.replaceChildren(heading,note(summary));
      if (plan.action === 'reset') {
        body.append(note('The previous local copy will be replaced. Only the current settings shown below will be saved.'));
      }
      if (['local','reset'].includes(plan.action) && status.backend === 'postgresql') {
        body.append(note('This keeps the settings on this machine and removes its saved connection. Other machines and the shared copy stay unchanged.'));
      }
      const list = (name, changes) => {
        if (!changes.length) return;
        const count = changes.length + (changes.length === 1 ? ' setting' : ' settings');
        const rows = element('dl',{className:'ss-st-changes', 'aria-label':name + ', ' + count});
        const labels = hooks.labels ?? {};
        for (const item of changes) {
          const label = Object.hasOwn(labels,item.field) ? labels[item.field] : item.field;
          const value = item.value.value;
          rows.append(text('dt',label), text('dd',typeof value === 'boolean' ? value ? 'On' : 'Off'
            : Array.isArray(value) ? value.join(', ') || 'Empty' : String(value)));
        }
        const header = element('div',{className:'ss-st-count'},text('strong',name),text('span',count));
        body.append(header, rows);
        if (rows.scrollHeight > rows.clientHeight) {
          rows.tabIndex = 0;
          const hint = note('Scroll to review all changes.');
          hint.id = key + '-scroll-' + body.childElementCount;
          rows.setAttribute('aria-describedby',hint.id);
          body.append(hint);
        }
      };
      list('Changes on this installation',plan.changes);
      list('Changes to the stored copy',plan.stored_changes);
      if (!plan.changes.length && !plan.stored_changes.length) body.append(note('Both copies have the same values.'));
      const controls = element('div',{className:'ss-st-actions'},
        button('Confirm changes',apply,true),button('Cancel',cancelReview));
      body.append(controls);
      focus(heading);
    }
    function apply() {
      if (!ticket || pending) return;
      const confirmed = ticket;
      ticket = null;
      return run('Saving reviewed settings…',async () => {
        const next = await hooks.apply(confirmed);
        return () => {
          render(next);
          message('Settings saved. ' + (next.backend === 'postgresql' ? 'Use Review sync to check for changes from another machine.' : 'This installation is using SQLite.'));
          focus(notice);
          hooks.onSaved?.(next);
        };
      },true);
    }
    const instance = {refresh, destroy(){
      destroyed = true;
      release();
      clearSecrets();
      region.remove();
      if (instances.get(container) === instance) instances.delete(container);
    }};
    instances.set(container,instance);
    void refresh();
    return instance;
  }
  window.SoulsteadsConfigStorage = Object.freeze({mount});
})();
