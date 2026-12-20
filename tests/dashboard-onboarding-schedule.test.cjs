"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const asset = fs.readFileSync(path.join(__dirname, "../assets/forge-ui.js"), "utf8");
function section(start, end) {
  const from = asset.indexOf(start);
  const to = asset.indexOf(end, from + start.length);
  assert(from >= 0 && to > from, `missing source section ${start}`);
  return asset.slice(from, to);
}
const ui = [
  section("function h(", "const when ="),
  section("const chip =", "function newKey("),
  section("function alertBox(", "// ------------------------------------------------------------------ routing"),
  section("const ALERT_IDS =", 'registerView("workflows"'),
  section("let scheduleListRead =", "const dirtyScheduleForms"),
  asset.match(/^registerView\("schedules",.*$/m)[0],
].join("\n");

class Element {
  constructor(document, text = "") {
    this.document = document;
    this.textContent = text;
    this.attributes = {};
    this.children = [];
    this.listeners = {};
  }

  setAttribute(name, value) {
    this.attributes[name] = String(value);
    if (name === "value") this.value = String(value);
  }

  addEventListener(event, listener) { this.listeners[event] = listener; }
  append(...children) { this.children.push(...children); }
  replaceChildren(...children) { this.children = children; }
  focus() { this.document.activeElement = this; }
  find(predicate) { return this.all().find(predicate); }
  contains(node) { return this.all().includes(node); }
  all() { return [this, ...this.children.filter((child) => child instanceof Element).flatMap((child) => child.all())]; }
}

function page({ enabled = true, connected = true } = {}) {
  const document = {};
  document.createElement = () => new Element(document);
  document.createTextNode = (text) => new Element(document, text);
  document.body = document.createElement();
  document.activeElement = document.body;
  const body = document.createElement();
  const alert = document.createElement();
  const location = { hash: "#/overview" };
  const views = new Map();
  const byId = (id) => body.find((node) => node.attributes.id === id);
  const data = { schedules: [], work: enabled ? [{ enabled: true, id: "echo", definition: { type: "echo" } }] : [] };
  let held;
  const context = vm.createContext({
    document, Node: Element, URLSearchParams, location, views,
    $: id => ({ "sc-body": body, "sc-alert": alert }[id] || byId(id)),
    F: {
      connected: () => connected,
      status: () => {},
      async call(method) {
        if (method === "schedule_stats") return { schedules: [] };
        assert.equal(method, "snapshot");
        if (held) {
          const response = held;
          held = null;
          await response.promise;
        }
        return data;
      },
    },
    snapshot: null, pollTimer: null, show() {}, cleanupPlugin() {}, clearTimeout() {},
    registerView: (view, loader) => views.set(view, loader),
  });
  vm.runInContext(ui, context);
  return {
    node: byId,
    focus: () => document.activeElement,
    outside() { const node = document.createElement(); node.focus(); return node; },
    navigate(hash) { location.hash = hash; return context.route(); },
    refresh: () => context.route(),
    connect() { connected = true; return context.route(); },
    hold() {
      let release;
      const promise = new Promise((resolve) => { release = resolve; });
      held = { promise };
      return release;
    },
  };
}

test("create-schedule navigation focuses Name only on entry and return", async () => {
  const f = page();
  const before = f.outside();
  await f.navigate("#/schedules");
  assert.equal(f.focus(), before);
  await f.navigate("#/schedules?create=1");
  assert.equal(f.focus(), f.node("sc-name"));
  const after = f.outside();
  await f.refresh();
  assert.equal(f.focus(), after);
  await f.navigate("#/overview");
  await f.navigate("#/schedules?create=1");
  assert.equal(f.focus(), f.node("sc-name"));
});

test("create schedule without enabled work focuses the existing workflow guidance", async () => {
  const f = page({ enabled: false });
  await f.navigate("#/schedules?create=1");
  assert.equal(f.node("sc-name"), undefined);
  assert.equal(f.focus(), f.node("sc-create"));
  assert.ok(f.node("sc-create").find((node) => node.textContent === "Create a workflow"));
});

test("disconnected create deep link focuses Name after sign-in", async () => {
  const f = page({ connected: false });
  await f.navigate("#/schedules?create=1");
  assert.equal(f.node("sc-name"), undefined);
  f.outside();
  await f.connect();
  assert.equal(f.focus(), f.node("sc-name"));
});

test("delayed create response does not override newer focus or a departed route", async () => {
  const f = page();
  f.outside();
  const release = f.hold();
  const opened = f.navigate("#/schedules?create=1");
  const changed = f.outside();
  release();
  await opened;
  assert.equal(f.focus(), changed);
  await f.navigate("#/overview");
  const late = f.hold();
  const departed = f.navigate("#/schedules?create=1");
  await f.navigate("#/overview");
  late();
  await departed;
  assert.equal(f.focus(), changed);
  await f.navigate("#/schedules?create=1");
  assert.equal(f.focus(), f.node("sc-name"));
});
