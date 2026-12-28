"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const script = fs.readFileSync(path.join(__dirname, "../assets/forge-core.js"), "utf8");

async function dashboard({ desktop = true } = {}) {
  const location = new URL("http://127.0.0.1:12345/");
  const navigation = [], alerts = [];
  location.replace = url => navigation.push(String(url));
  location.reload = () => navigation.push("reload");
  const controls = new Map();
  const handlers = new Map();
  const element = id => {
    if (!controls.has(id)) controls.set(id, { disabled: false, focus() {} });
    return controls.get(id);
  };
  const context = vm.createContext({
    AbortSignal, URL, location,
    document: { getElementById: element, querySelector: () => null },
    navigator: { userAgent: desktop ? "Mozilla/5.0 SoulsteadsDesktop/forge" : "Mozilla/5.0" },
    window: {
      addEventListener: (event, callback) => handlers.set(event, callback),
      alert: message => alerts.push(message),
    },
    fetch: async () => ({ ok: false, status: 401 }),
  });
  vm.runInContext(script, context);
  await new Promise(resolve => setImmediate(resolve));
  return {
    context, navigation, alerts,
    control: element("sign-out"),
    status: () => element("status").textContent,
    credential: () => vm.runInContext("token", context),
    signIn: token => vm.runInContext("token = " + JSON.stringify(token), context),
    focus: () => handlers.get("focus")(),
  };
}

test("native sign-out waits for revocation and can retry after an outage", async () => {
  const page = await dashboard();
  page.signIn("desktop.fixture");
  let fail;
  page.context.fetch = (url, request) => {
    assert.equal(url, "/api/browser/session");
    assert.equal(request.method, "DELETE");
    assert.equal(request.headers.Authorization, "DesktopSession desktop.fixture");
    return new Promise((_, reject) => { fail = reject; });
  };
  const pending = page.control.onclick();
  assert.equal(page.control.disabled, true);
  assert.equal(page.status(), "Signing out…");
  assert.deepEqual(page.navigation, []);
  fail(Error("Network unavailable"));
  await pending;
  assert.match(page.status(), /could not confirm sign-out/);
  assert.equal(page.control.disabled, false);
  assert.equal(page.credential(), "desktop.fixture");
  assert.deepEqual(page.navigation, []);

  page.context.fetch = async () => ({ status: 204 });
  await page.control.onclick();
  assert.equal(page.credential(), "");
  assert.equal(new URL(page.navigation[0]).searchParams.get("desktop-signed-out"), "1");
});

test("focus revalidates the current native window binding and ignores an older response", async () => {
  const page = await dashboard();
  page.signIn("desktop.old");
  let respond;
  page.context.fetch = (url, request) => {
    assert.equal(url, "/api/browser/session");
    assert.equal(request.headers.Authorization, "DesktopSession desktop.old");
    return new Promise(resolve => { respond = resolve; });
  };
  const pending = page.focus();
  page.signIn("desktop.new");
  respond({ status: 401 });
  await pending;
  assert.equal(page.credential(), "desktop.new");
  assert.deepEqual(page.navigation, []);

  page.context.fetch = async (_, request) => {
    assert.equal(request.headers.Authorization, "DesktopSession desktop.new");
    return { status: 401 };
  };
  await page.focus();
  assert.equal(page.credential(), "");
  assert.equal(new URL(page.navigation[0]).searchParams.get("desktop-signed-out"), "1");
});

test("browser sign-out locks locally if the service is unavailable", async () => {
  const page = await dashboard({ desktop: false });
  page.signIn("browser-session");
  page.context.fetch = async () => { throw Error("Network unavailable"); };
  await page.control.onclick();
  assert.equal(page.credential(), "");
  assert.deepEqual(page.navigation, ["reload"]);
  assert.match(page.alerts[0], /could not confirm server-side sign-out/);
});
