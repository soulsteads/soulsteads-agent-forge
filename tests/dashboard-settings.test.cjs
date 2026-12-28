"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const root = path.resolve(__dirname, "..");
const asset = fs.readFileSync(process.env.FORGE_SETTINGS_VIEWS || root + "/assets/forge-views.js", "utf8");
const start = asset.indexOf("const parseSetting = ");
const end = asset.indexOf("async function serviceCard(", start);
assert(start >= 0 && end > start);
const ui = fs.readFileSync(root + "/assets/forge-ui.js", "utf8");
const scrollStart = ui.indexOf("function scrollTable(");
const scrollEnd = ui.indexOf("function newKey(", scrollStart);
assert(scrollStart >= 0 && scrollEnd > scrollStart);
const source = [
  ui.slice(scrollStart, scrollEnd),
  "U.scrollTable = scrollTable;",
  asset.slice(start, end),
].join("\n");

function fixture() {
  function node(tag, attrs = {}, ...children) {
    const listeners = new Map();
    return {
      tag, attrs, children, value: "", isConnected: true,
      replaceChildren(...nodes) { this.children = nodes; },
      setAttribute(key, value) { attrs[key] = value; },
      removeAttribute(key) { delete attrs[key]; },
      addEventListener(event, listener) { listeners.set(event, listener); },
      fill(value) { this.value = value; listeners.get("input")?.(); },
    };
  }
  const body = node("div"), diag = node("div"), writes = [];
  function all(current) {
    return !current || typeof current !== "object" ? [] :
      Array.isArray(current) ? current.flatMap(all) : [current, ...current.children.flatMap(all)];
  }
  let generation = 1;
  const context = vm.createContext({
    h: node, U: { parseHash: () => ({ view: "settings" }), routeGeneration: () => generation },
    td: (...children) => node("td", {}, ...children),
    chip: text => node("span", { text }),
    table: (_head, rows, attrs) => node("table", attrs, rows),
    refreshButton: () => node("button"), serviceCard: async () => node("section"),
    $: id => ({ "settings-body": body, "settings-alert": diag }[id]),
    alertBox: (_target, message, kind) => { diag.message = message; diag.kind = kind; },
    async guarded(_target, action) {
      diag.message = "";
      try { return await action(); } catch (e) { diag.message = e.message; diag.kind = "error"; }
    },
    F: {
      async call(method, params) {
        if (method === "settings") return { settings: ["database.max_connections", "database.url_env"].map(key => ({
          key, editable: true, source: "default", value: 8, saved: null,
        })) };
        assert.equal(method, "settings_set");
        return new Promise((resolve, reject) => writes.push({ ...params, resolve, reject }));
      },
    },
  });
  vm.runInContext(source, context);
  function row(key) {
    const tr = all(body).find(candidate => candidate.attrs["data-key"] === key);
    return {
      tr, saved: tr.children[3], input: all(tr).find(el => el.tag === "input"),
      save: all(tr).find(el => el.attrs.class === "save"),
      unset: all(tr).find(el => el.attrs.class === "unset"),
    };
  }
  return { init: () => context.settings(), changeRoute: () => ++generation, row, diag, writes };
}
const key = "database.max_connections";
const neighborKey = "database.url_env";

test("a pending settings reload cannot overwrite a draft after leaving and returning", async () => {
  const f = fixture();
  await f.init();
  const editor = f.row(key);
  const pending = f.init();
  f.changeRoute();
  editor.input.fill("23");
  await pending;
  assert.equal(f.row(key).input, editor.input);
  assert.equal(editor.input.value, "23");
});

test("a confirmed setting save updates only the saved cell and preserves other editors", async () => {
  const f = fixture();
  await f.init();
  const before = f.row(key), neighbor = f.row(neighborKey);
  before.input.fill("16");
  neighbor.input.fill("QA_UNSAVED");
  const writing = before.save.attrs.onclick();
  assert.equal(f.writes[0].value, 16);
  f.writes[0].resolve({ key, saved: true });
  await writing;
  const after = f.row(key);
  assert.equal(after.save, before.save, "removing the focused button would lose keyboard focus");
  assert.equal(after.input, before.input);
  assert.equal(after.input.value, "");
  assert.equal(after.saved.children[0].attrs.text, "16");
  assert.equal(f.row(neighborKey).input, neighbor.input);
  assert.equal(neighbor.input.value, "QA_UNSAVED");
});

test("pending write blocks repeats, and confirmation keeps text typed after starting the save", async () => {
  const f = fixture();
  await f.init();
  const editor = f.row(key);
  editor.input.fill("17");
  const writing = editor.save.attrs.onclick();
  assert.equal(editor.save.attrs["aria-disabled"], "true");
  assert.equal(editor.unset.attrs["aria-disabled"], "true");
  await editor.save.attrs.onclick();
  await editor.unset.attrs.onclick();
  assert.equal(f.writes.length, 1);
  editor.input.fill("18");
  f.writes[0].resolve({ key, saved: true });
  await writing;
  assert.equal(editor.save.attrs["aria-disabled"], undefined);
  assert.equal(editor.input.value, "18");
  assert.equal(editor.saved.children[0].attrs.text, "17");

  const unsetting = editor.unset.attrs.onclick();
  assert.equal(f.writes[1].value, null);
  f.writes[1].resolve({ key, saved: true });
  await unsetting;
  assert.equal(editor.saved.children[0], "-");
  assert.equal(editor.input.value, "18");

  const failed = editor.save.attrs.onclick();
  f.writes[2].reject(new Error("invalid setting"));
  await failed;
  assert.equal(f.diag.message, "invalid setting");
  assert.equal(editor.input.value, "18");
  assert.equal(editor.saved.children[0], "-");
  assert.equal(editor.save.attrs["aria-disabled"], undefined);
});
