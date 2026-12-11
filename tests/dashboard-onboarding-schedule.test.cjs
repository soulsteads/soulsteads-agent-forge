"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const test = require("node:test");
const vm = require("node:vm");

function section(source, start, end) {
  const from = source.indexOf(start), to = source.indexOf(end, from + start.length);
  assert(from >= 0 && to > from, `missing source section ${start}`);
  return source.slice(from, to);
}
const root = require("node:path").resolve(__dirname, "..");
const ui = fs.readFileSync(process.env.FORGE_SCHEDULES_UI || root + "/assets/forge-ui.js", "utf8");
const core = fs.readFileSync(root + "/assets/forge-core.js", "utf8");
const source = [
  section(ui, "function h(", "const when = "),
  section(ui, "const chip = ", "function newKey("),
  section(ui, "function scrollTable(", "function newKey("),
  section(ui, "function alertBox(", "// ------------------------------------------------------------------ routing"),
  section(ui, "const ALERT_IDS = ", 'registerView("workflows"'),
  section(ui, "const OUTCOME_CLASS", "// ------------------------------------------------------------------ queues"),
  ui.match(/^registerView\("schedules",.*$/m)[0],
  ui.match(/^F\.onConnect\.push.*$/m)[0],
  section(core, "function text(", "async function call("),
  section(core, "async function act(", "async function inspect("),
  section(core, "async function refresh(", "async function pluginFetch("),
  core.match(/\$\('refresh'\)\.onclick=\(\)=>act\(async\(\)=>\{\}\);/)[0],
].join("\n");

class Element {
  constructor(tag, textContent = "") {
    this.localName = tag;
    this.textContent = textContent;
    this.attributes = {};
    this.children = [];
    this.listeners = {};
  }
  setAttribute(key, value) { this.attributes[key] = String(value); }
  get dataset() { return { name: this.attributes["data-name"] }; }
  addEventListener(event, listener) { this.listeners[event] = listener; }
  focus() { this.focusCount = (this.focusCount || 0) + 1; }
  append(...children) { this.children.push(...children); }
  replaceChildren(...children) { this.children = children; }
  findAll(predicate) {
    return [
      ...(predicate(this) ? [this] : []),
      ...this.children.flatMap(child => child instanceof Element ? child.findAll(predicate) : []),
    ];
  }
  set value(value) { this.inputValue = value; }
  get value() {
    if (this.inputValue !== undefined) return this.inputValue;
    if (this.localName === "select") {
      const option = this.children.find(node => Object.hasOwn(node.attributes, "selected")) ?? this.children[0];
      return option?.value ?? "";
    }
    return this.attributes.value ?? "";
  }
}
function offlinePage() {
  const roots = new Map(["sc-body", "sc-alert", "refresh", "status", "type-schemas", "runners",
    "runner-matrix", "works", "schedule-list", "run-list"].map(id => [id, new Element("div")]));
  const body = roots.get("sc-body"), status = roots.get("status");
  const views = new Map(), typeSelect = new Element("select");
  const location = { hash: "#/schedules" };
  const $ = id => roots.get(id) ?? body.findAll(node => node.attributes.id === id)[0];
  const data = {
    snapshot: { types: {}, runners: { profiles: [], matrix: [] }, health: {}, runs: [], schedules: [], work: [] },
    schedule_stats: { schedules: [] },
  };
  const read = async method => {
    assert(Object.hasOwn(data, method), 'only fixture read calls are permitted');
    return data[method];
  };
  const F = { call: read, connected: () => true, onConnect: [],
    status(message) { status.textContent = message; } };
  const context = vm.createContext({
    document: {
      createElement: tag => new Element(tag),
      createTextNode: value => new Element("#text", value),
      querySelector(selector) { assert.equal(selector, "#register select[name=type]"); return typeSelect; },
    },
    Node: Element, URLSearchParams, location, views, $, F, window: { forge: F },
    call: read, selected: null, snapshot: null, pollTimer: null, show() {}, cleanupPlugin() {}, renderPluginNav() {},
    clearTimeout() {},
    setTimeout() { assert.fail("no polling expected"); },
    fetch() { assert.fail("network access is unavailable"); },
    registerView: (view, loader) => views.set(view, loader),
  });
  vm.runInContext(source, context);
  return {
    node: $,
    navigate(hash) { location.hash = hash; return context.route(); },
    refresh: () => $("refresh").onclick(),
  };
}

test("create-schedule navigation focuses Name only on entry, including after returning", async () => {
  const f = offlinePage();
  await f.navigate("#/schedules");
  assert.equal(f.node("sc-name").focusCount, undefined);

  await f.navigate("#/schedules?create=1");
  assert.equal(f.node("sc-name").focusCount, 1);

  await f.refresh();
  assert.equal(f.node("sc-name").focusCount, undefined);

  await f.navigate("#/overview");
  await f.navigate("#/schedules?create=1");
  assert.equal(f.node("sc-name").focusCount, 1);
});
