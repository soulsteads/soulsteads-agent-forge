"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const asset = fs.readFileSync(process.env.FORGE_WORKFLOWS_UI || path.join(__dirname, "../assets/forge-ui.js"), "utf8");
function section(start, end) {
  const from = asset.indexOf(start), to = asset.indexOf(end, from + start.length);
  assert(from >= 0 && to > from);
  return asset.slice(from, to);
}
class Element {
  constructor(tag) { this.tag = tag; this.children = []; this.textContent = ""; this.listeners = {}; this.attrs = {}; this.value = ""; this.classList = { add() {}, remove() {} }; }
  setAttribute(name, value) { this.attrs[name] = value; if (name === "value") this.value = String(value); if (name === "disabled") this.disabled = true; }
  getAttribute(name) { return this.attrs[name] ?? null; }
  removeAttribute(name) { delete this.attrs[name]; }
  addEventListener(event, listener) { this.listeners[event] = listener; }
  append(...children) {
    for (const child of children) if (child instanceof Element) child.parentElement = this;
    this.children.push(...children);
  }
  replaceChildren(...children) {
    this.children = [];
    this.append(...children);
  }
  matches(selector) {
    const attr = /^\[([^=]+)="([^"]+)"\]$/.exec(selector);
    if (attr) return this.attrs[attr[1]] === attr[2];
    const present = /^\[([^=]+)\]$/.exec(selector);
    if (present) return Object.hasOwn(this.attrs, present[1]);
    return selector.startsWith("#") ? this.attrs.id === selector.slice(1) : this.tag === selector;
  }
  querySelector(selector) { return walk(this).slice(1).find((el) => el.matches(selector)) || null; }
  querySelectorAll(selector) { return walk(this).slice(1).filter((el) => el.matches(selector)); }
  closest(selector) { return this.matches(selector) ? this : this.parentElement?.closest(selector) || null; }
  contains(node) { return walk(this).includes(node); }
  get lastElementChild() { return this.children.findLast((child) => child instanceof Element); }
  get tagName() { return this.tag.toUpperCase(); }
  getBoundingClientRect() { return { top: this.top ?? 0 }; }
  reportValidity() { return Boolean(this.value); }
  get dataset() {
    return { runId: this.attrs["data-run-id"], runVisit: this.attrs["data-run-visit"],
      runDisclosure: this.attrs["data-run-disclosure"], stepId: this.attrs["data-step-id"] };
  }
  get open() { return Object.hasOwn(this.attrs, "open"); }
}
const walk = (el) => [el, ...el.children.filter((c) => c instanceof Element).flatMap(walk)];

function page(query = "", read, openingSnapshot = { version: "opening" }) {
  const body = new Element("div"), diag = new Element("div");
  const calls = [], statuses = [], polls = [], scrolls = [];
  const views = new Map();
  const route = { view: "workflows", query: new URLSearchParams(query) };
  const document = {
    activeElement: null,
    createElement(tag) {
      const node = new Element(tag);
      node.focus = () => { document.activeElement = node; };
      return node;
    },
    createTextNode: (text) => Object.assign(new Element("text"), { textContent: text }),
  };
  const context = vm.createContext({
    Node: Element, URLSearchParams, views, pollTimer: null, clearTimeout() {}, show() {}, cleanupPlugin() {},
    setTimeout(fn) { polls.push(fn); return polls.length; },
    window: { addEventListener() {}, removeEventListener() {}, scrollBy: (x, y) => scrolls.push([x, y]) },
    document,
    $: (id) => id.endsWith("-body") ? body : ["sc-create", "run-head"].includes(id) ? body.querySelector("#" + id) : diag,
    parseHash: () => route,
    when: String, newKey: () => "test-key", runTable: runs => Object.assign(new Element("run-table"), { value: runs.map(row => row.run_id).join(",") }), iso: String,
    builder: () => Object.assign(new Element("builder"), { value: "new draft", attrs: { id: "wf-create" } }),
    go() {}, guarded: (_diag, fn) => fn(),
    F: { parseJson: JSON.parse, connected: () => true, status: (message) => statuses.push(message), call: read || ((method) => {
      assert.equal(method, "snapshot");
      return new Promise((resolve, reject) => calls.push({ resolve, reject }));
    }) },
    snapshot: openingSnapshot, STATUSES: [], ACTIVE: ["ADMITTED", "PENDING", "ENQUEUED", "DELAYED"],
  });
  const start = asset.includes("let workflowListRead =") ? "let workflowListRead =" : "async function workflowList()";
  vm.runInContext(section("function h(", "const when =") + section("const chip =", "function newKey()") + section("function alertBox(", "function go(") + section(start, "const EXAMPLE =") + section("async function workflowDetail(", "// ------------------------------------------------------------------ runs") + section("async function runList(", "// ------------------------------------------------------------------ schedules") + section("let scheduleListRead =", "function scheduleEditCard(") + section("const ALERT_IDS =", 'registerView("workflows"'), context);
  return { body, diag, calls, statuses, polls, route, scrolls, activeElement: () => document.activeElement,
    dispatch: () => context.route(), load: () => context.workflowList(), snapshot: () => context.snapshot,
    detail: (id) => { route.id = id; return context.workflowDetail(id); },
    run: (id) => { route.view = "runs"; route.id = id; return context.runDetail(id); },
    history: () => { route.view = "runs"; return context.runList(route.query); },
    schedules: () => { route.view = "schedules"; return context.scheduleList(route.query); },
    byId: (id) => walk(body).find((el) => el.attrs.id === id),
    markDraft: (draft, dirty) => context.setDraftDirty(draft, dirty),
    error: () => diag.children[0]?.textContent || "", renderSteps: (run, previous) => context.runStepsTable(run, previous) };
}
function builderFixture() {
  const calls = [];
  const route = { view: "workflows", query: new URLSearchParams("mode=new") };
  const context = vm.createContext({
    Node: Element,
    document: {
      createElement: (tag) => new Element(tag),
      createTextNode: (text) => Object.assign(new Element("text"), { textContent: text }),
    },
    window: { addEventListener() {}, removeEventListener() {} },
    parseHash: () => route,
    snapshot: { types: { echo: {} }, work: [] },
    pluginDraft: null,
    F: {
      parseJson: JSON.parse,
      call(method, { definition }) {
        assert.equal(method, "validate");
        return new Promise((resolve, reject) => calls.push({ definition, resolve, reject }));
      },
    },
  });
  vm.runInContext(
    section("function h(", "const when =") + section("function alertBox(", "function go(") +
    "let workflowDraft = null;" +
    section("const EXAMPLE =", "async function workflowDetail(") +
    "\nworkflowDraft = builder();",
    context,
  );
  const body = vm.runInContext("workflowDraft", context);
  return {
    calls,
    edit(text) {
      const input = walk(body).find((element) => element.className === "step-input");
      input.value = text;
      input.listeners.input();
    },
    validate: () => body.querySelector("#wf-validate").listeners.click(),
    result: () => body.querySelector("#wf-diag").children[0]?.textContent || "",
  };
}

test("the untouched starter workflow supplies the topic its echo step needs", async () => {
  const f = builderFixture();
  const check = f.validate();
  const { input } = f.calls[0].definition;
  assert.equal(input.steps[0].action.input.text, "${/params/topic}");
  assert.equal(input.params?.topic, "release notes");
  f.calls[0].resolve({ steps: [{}] });
  await check;
});

test("editing the workflow clears validation, even while a request is in flight", async () => {
  const f = builderFixture();
  const check = f.validate();
  f.calls[0].resolve({ steps: [{}] }); await check;
  assert.match(f.result(), /^Valid:/);
  f.edit('{"text":');
  assert.equal(f.result(), "");
  f.edit('{"text":"second draft"}');
  const stale = f.validate();
  f.edit('{"text":"third draft"}');
  const latest = f.validate();
  assert.equal(f.calls[2].definition.input.steps[0].action.input.text, "third draft");
  f.calls[2].resolve({ steps: [{}, {}] }); await latest;
  f.calls[1].resolve({ steps: [{}] }); await stale;
  assert.match(f.result(), /^Valid: 2 /);
  assert.equal(f.calls.length, 3);
});

test("a stale validation failure cannot replace the current draft diagnostic", async () => {
  const f = builderFixture();
  const stale = f.validate();
  f.edit('{"text":');
  await f.validate();
  const invalid = f.result();
  assert.match(invalid, /^Check input for step step1\./);
  assert.equal(f.calls.length, 1, "invalid draft must stay local");
  f.calls[0].reject(new Error("Old server validation failed")); await stale;
  assert.equal(f.result(), invalid);
});

const reply = (call, version) => call.resolve({ version, work: [{ id: version, definition: { type: "workflow" } }], types: {} });

const runReceipt = (id, status) => ({ run_id: id, work_id: "fixture", type: "echo",
  actions: {}, status, steps: [], output: status === "SUCCESS" ? { text: "verified output" } : null });

test("the timeline reports checkpoint milliseconds and keeps missing evidence and failures visible", () => {
  const f = page();
  const table = f.renderSteps({ steps: [], workflow: { steps: [
    { index: 1, id: "gate", state: "completed", action: "approval", started_at: 1000, completed_at: 1003,
      output: { decision: "approved", note: "independent check" } },
    { index: 2, id: "review", state: "unknown", output: null, note: "Evidence unavailable" },
    { index: 3, id: "submit", state: "failed", reason: "Refused before execution" },
    { index: 4, id: "publish", state: "not_reached" },
  ] } });
  const nodes = walk(table);
  assert.ok(nodes.some((node) => node.tag === "th" && node.textContent === "Checkpoint time"));
  assert.ok(nodes.some((node) => node.className === "run-step-duration" && node.textContent === "3 ms"));
  assert.equal(nodes.filter((node) => node.className === "run-step-duration" && node.textContent === "—").length, 3);
  assert.ok(nodes.some((node) => node.tag === "p" && node.textContent === "Evidence unavailable"));
  assert.ok(nodes.some((node) => node.tag === "p" && node.textContent === "Refused before execution"));
  assert.ok(nodes.some((node) => node.tag === "p" && node.textContent === "No recorded output"));
  const disclosure = nodes.find((node) => node.tag === "details");
  assert.equal(disclosure.getAttribute("open"), null);
  assert.equal(disclosure.children[0].textContent, "Output · approved");
  assert.deepEqual(JSON.parse(disclosure.children[1].textContent), { decision: "approved", note: "independent check" });
});

test("bounded output opens on demand and never substitutes a nested leaf for the published output", async () => {
  const calls = [];
  const nativeOutput = { text: "<exact checkpoint>" };
  const f = page("", async (method, params) => {
    calls.push([method, { ...params }]);
    return { step: { output: nativeOutput } };
  });
  const preview = { summary: true, preview: "bounded", bytes: 3060 };
  const published = { text: "<exact published aggregate>".repeat(100) };
  const table = f.renderSteps({
    run_id: "fixture-run", output: { steps: { group: { output: published } } },
    steps: [
      { function_id: 1, function_name: "forge.flow.root/step:group/step:leaf" },
      { function_id: 2, function_name: "forge.flow.root/step:read" },
    ],
    workflow: { steps: [
      { index: 1, id: "group", state: "completed", output: preview, native_steps: [1] },
      { index: 2, id: "read", state: "completed", output: preview, native_steps: [2] },
      { index: 3, id: "missing", state: "completed", output: preview, native_steps: [1] },
    ] },
  });
  const nodes = walk(table);
  const buttons = nodes.filter((node) => node.textContent === "Load complete");
  assert.equal(buttons.length, 2);
  assert.equal(calls.length, 0);
  await buttons[0].listeners.click();
  assert.equal(calls.length, 0);
  assert.ok(walk(table).some((node) => node.tag === "pre" && node.textContent === JSON.stringify(published, null, 2)));
  await buttons[1].listeners.click();
  assert.deepEqual(calls, [["inspect", { run_id: "fixture-run", step_id: 2 }]]);
  assert.ok(walk(table).some((node) => node.tag === "pre" && node.textContent === JSON.stringify(nativeOutput, null, 2)));
  assert.equal(walk(table).filter((node) => node.tag === "summary" && node.textContent === "Complete output").length, 2);
  assert.equal(walk(table).filter((node) => node.tag === "pre" && node.attrs["aria-label"] === "Output preview").length, 1);
  assert.equal(walk(table).filter((node) => node.textContent === "Load complete").length, 0);
  assert.ok(nodes.some((node) => node.textContent === "Complete step output is unavailable."));
});

test("a checkpoint with no complete payload retains its preview and offers a retry", async () => {
  let reads = 0;
  const f = page("", async () => ({ step: { output: ++reads === 1 ? null : { text: "recorded output" } } }));
  const table = f.renderSteps({
    run_id: "fixture-run",
    steps: [{ function_id: 1, output: { summary: true, preview: "bounded", bytes: 3060 } }],
  });
  const load = table.querySelector("button");
  await load.listeners.click();
  assert.equal(table.querySelector("summary").textContent, "Output preview");
  assert.equal(table.querySelector('[role="alert"]').textContent, "Complete step output is unavailable.");
  assert.equal(load.getAttribute("aria-disabled"), null);
  await load.listeners.click();
  assert.equal(table.querySelector("summary").textContent, "Complete output");
  assert.deepEqual(JSON.parse(table.querySelector("pre").textContent), { text: "recorded output" });
});

test("publishing a step retains the loaded pane only when its full output agrees", async () => {
  const prefix = "evidence\n".repeat(300);
  const preview = { summary: true, preview: prefix.slice(0, 512), bytes: 3000 };
  const active = { run_id: "fixture-run", status: "PENDING", steps: [
    { function_id: 1, function_name: "forge.flow.root/step:capture" },
  ], workflow: { steps: [{ id: "capture", state: "completed", output: preview, native_steps: [1] }] } };
  const terminal = (output) => ({ ...active, status: "SUCCESS", output: { steps: { capture: { output } } } });
  for (const [selected, published, retain] of [
    [{ text: prefix + "A" }, { text: prefix + "A" }, true],
    [{ text: prefix + "A" }, { text: prefix + "B" }, false],
    [{ text: prefix, number: 9007199254740992 }, { text: prefix, number: 9007199254740992 }, false],
    [{ text: prefix, number: -0 }, { text: prefix, number: 0 }, false],
  ]) {
    const f = page("", async () => ({ step: { output: selected } }));
    const before = f.renderSteps(active);
    const disclosure = before.querySelector("details");
    disclosure.setAttribute("open", "");
    await before.querySelector("button").listeners.click();
    const pane = before.querySelector('[data-step-control="output-value"]');
    if (retain) disclosure.removeAttribute("open");

    const after = f.renderSteps(terminal(published), before);
    assert.equal(after.querySelector("details").open, !retain);
    assert.equal(after.querySelector("summary").textContent, retain ? "Complete output" : "Output preview");
    assert.equal(after.querySelector("[data-output-source]").getAttribute("data-output-source"), "published");
    if (retain) {
      assert.equal(after.querySelector('[data-step-control="output-value"]'), pane);
      assert.equal(after.querySelector("button"), null);
    } else {
      assert.equal(after.querySelector('[data-step-control="output-value"]'), null);
      await after.querySelector("button").listeners.click();
      assert.deepEqual(JSON.parse(after.querySelector("pre").textContent), published);
    }
  }
});

test("publication with an outstanding selected read keeps the authoritative load available", async () => {
  let finishRead;
  const f = page("", () => new Promise((resolve) => { finishRead = resolve; }));
  const preview = { summary: true, preview: "bounded", bytes: 3000 };
  const active = { run_id: "fixture-run", status: "PENDING", steps: [
    { function_id: 1, function_name: "forge.flow.root/step:capture" },
  ], workflow: { steps: [{ id: "capture", state: "completed", output: preview, native_steps: [1] }] } };
  const before = f.renderSteps(active);
  const pending = before.querySelector("button").listeners.click();
  const published = { text: "authoritative value" };
  const after = f.renderSteps({ ...active, status: "SUCCESS", output: { steps: { capture: { output: published } } } }, before);
  finishRead({ step: { output: { text: "old checkpoint" } } });
  await pending;
  assert.equal(after.querySelector("summary").textContent, "Output preview");
  await after.querySelector("button").listeners.click();
  assert.deepEqual(JSON.parse(after.querySelector("pre").textContent), published);
});

test("run refresh retains the four disclosures, active focus and evidence scroll", async () => {
  let status = "PENDING";
  let log = "queued";
  let hold;
  const f = page("", async (_method, { run_id }) => {
    if (hold) await hold;
    return { ...runReceipt(run_id, status), params: { revision: log },
      effects: [{ state: log }], logs: [{ created: 0, actor: "fixture", action: log }] };
  });
  const panel = (key) => f.body.querySelector(`[data-run-disclosure="${key}"]`);
  const summary = (key) => panel(key).querySelector("summary");
  const keys = ["parameters", "effects", "audit", "checkpoints"];
  const states = () => keys.map((key) => Boolean(panel(key)?.open));
  await f.run("same-run");
  assert.deepEqual(states(), [false, true, false, false]);
  panel("effects").removeAttribute("open");
  for (const key of ["parameters", "audit", "checkpoints"]) panel(key).setAttribute("open", "");
  panel("parameters").lastElementChild.scrollTop = 75;
  panel("checkpoints").lastElementChild.scrollTop = 125;
  summary("audit").focus();
  let finish;
  hold = new Promise((resolve) => { finish = resolve; });
  const refresh = f.run("same-run");
  const checkpoint = panel("checkpoints").lastElementChild;
  checkpoint.top = 44;
  checkpoint.focus();
  log = "completed";
  status = "SUCCESS";
  finish();
  await refresh;
  assert.deepEqual(states(), [true, false, true, true]);
  assert.equal(f.activeElement(), panel("checkpoints").lastElementChild);
  assert.equal(panel("parameters").lastElementChild.scrollTop, 75);
  assert.equal(panel("checkpoints").lastElementChild.scrollTop, 125);
  assert.deepEqual(f.scrolls, [[0, -44]]);
  assert.ok(panel("audit").querySelector("li").textContent.includes("completed"));
  assert.deepEqual(JSON.parse(panel("parameters").lastElementChild.textContent), { revision: "completed" });

  panel("effects").setAttribute("open", "");
  panel("effects").lastElementChild.scrollTop = 61;
  summary("effects").focus();
  await f.run("same-run");
  assert.equal(f.activeElement(), summary("effects"));
  assert.equal(panel("effects").lastElementChild.scrollTop, 61);

  await f.run("another-run");
  assert.deepEqual(states(), [false, true, false, false]);
  assert.notEqual(f.activeElement(), summary("effects"));
  panel("audit").setAttribute("open", "");
  f.route.view = "workflows";
  await f.dispatch();
  await f.run("another-run");
  assert.deepEqual(states(), [false, true, false, false]);
});

test("a standalone plugin with a scalar steps input still shows its native checkpoints", async () => {
  const receipt = { ...runReceipt("plugin-run", "SUCCESS"), type: "plugin.fixture",
    definition: { type: "plugin.fixture", input: { steps: "plugin setting" } },
    steps: [{ function_id: 1, function_name: "forge.execute", started_at: 1000, completed_at: 1003,
      output: { text: "plugin checkpoint output" } }] };
  const f = page("", async () => receipt);
  await f.run(receipt.run_id);
  const nodes = walk(f.byId("run-steps"));
  assert.ok(nodes.some((node) => node.textContent === "Native step"));
  assert.ok(nodes.some((node) => node.textContent === "forge.execute"));
  assert.ok(nodes.some((node) => node.textContent === "3 ms"));
  assert.ok(nodes.some((node) => node.tag === "pre" && node.textContent.includes("plugin checkpoint output")));
  assert.equal(f.byId("run-steps").querySelector('[data-step-control="input"]'), null);
  assert.ok(!walk(f.body).some((node) => node.textContent.includes("Historical authored inputs are unavailable")));
});

test("authored inputs on a workflow timeline require a verified definition match", async () => {
  const original = { text: "admitted input" };
  const replacement = { text: "replacement input" };
  const makeReceipt = (input) => ({ ...runReceipt("workflow-run", "SUCCESS"), type: "workflow",
    definition: { type: "workflow", input: { steps: [
      { id: "same-step", action: { type: "echo", input } },
    ] } }, workflow: { steps: [
      { index: 1, id: "same-step", state: "completed", output: original },
    ] } });
  const matched = { ...makeReceipt(original), definition_matches_run: true };
  const positive = page("", async () => matched);
  await positive.run(matched.run_id);
  assert.deepEqual(JSON.parse(positive.byId("run-steps").querySelector('[data-step-control="input-value"]').textContent), original);
  assert.ok(!walk(positive.body).some((node) => node.textContent.includes("Historical authored inputs are unavailable")));

  for (const receipt of [{ ...makeReceipt(replacement), definition_matches_run: false }, makeReceipt(original)]) {
    const f = page("", async () => receipt);
    await f.run(receipt.run_id);
    const table = f.byId("run-steps");
    assert.equal(table.querySelector('[data-step-control="input"]'), null);
    assert.deepEqual(JSON.parse(table.querySelector('[data-step-control="output-value"]').textContent), original);
    assert.ok(walk(f.body).some((node) => node.textContent.includes("Historical authored inputs are unavailable")));
    assert.ok(!walk(f.body).some((node) => node.textContent.includes(replacement.text)));
  }
});

test("summarized workflow inputs never link to the mutable workflow definition", async () => {
  for (const status of ["SUCCESS", "ERROR"]) {
    const receipt = { ...runReceipt("fixture-run", status), type: "workflow", workflow: { steps: [] },
      definition: { summary: true }, definition_matches_run: false };
    const f = page("", async () => receipt);
    await f.run("fixture-run");
    assert.ok(!f.body.children.includes(null));
    assert.ok(!walk(f.body).some((node) => node.textContent === "workflow definition"));
    assert.ok(walk(f.body).some((node) => node.textContent.includes("Historical authored inputs are unavailable")));
    receipt.definition_matches_run = true;
    const linked = page("", async () => receipt);
    await linked.run("fixture-run");
    assert.ok(!walk(linked.body).some((node) => node.textContent === "workflow definition"));
    assert.ok(walk(linked.body).some((node) => node.textContent === "The authored inputs exceed this view’s preview limit."));
  }
});

test("a workflow with no verified definition still exposes its native checkpoints", async () => {
  const receipt = { ...runReceipt("historical-run", "SUCCESS"), type: "workflow", definition_matches_run: false,
    steps: [{ function_id: 1, function_name: "forge.flow.root/step:recorded", output: { text: "recorded output" } }] };
  const f = page("", async () => receipt);
  await f.run(receipt.run_id);
  const nodes = walk(f.byId("run-steps"));
  assert.ok(nodes.some((node) => node.textContent === "Native step"));
  assert.ok(nodes.some((node) => node.textContent === "forge.flow.root/step:recorded"));
  assert.ok(nodes.some((node) => node.tag === "pre" && node.textContent.includes("recorded output")));
  assert.ok(walk(f.body).some((node) => node.textContent.includes("Historical authored inputs are unavailable")));
});

test("an earlier active observation cannot replace the terminal run after navigating away and back", async () => {
  const reads = [];
  const f = page("", (method, params) => {
    assert.equal(method, "inspect");
    return new Promise((resolve) => reads.push({ id: params.run_id, resolve }));
  });
  const first = f.run("same-run");
  f.route.view = "workflows";
  await f.dispatch();
  const second = f.run("same-run");
  reads[1].resolve(runReceipt("same-run", "SUCCESS"));
  await second;
  reads[0].resolve(runReceipt("same-run", "PENDING"));
  await first;
  assert.ok(walk(f.byId("run-head")).some((node) => node.textContent === "SUCCESS"));
  assert.equal(f.polls.length, 0);
});

test("a latest refused timeline read is kept when an earlier same-route read succeeds", async () => {
  const reads = [];
  const f = page("", () => new Promise((resolve, reject) => reads.push({ resolve, reject })));
  const first = f.run("same-run"), second = f.run("same-run");
  reads[1].reject(new Error("current read unavailable"));
  await second;
  reads[0].resolve(runReceipt("same-run", "PENDING"));
  await first;
  assert.equal(f.byId("run-head"), undefined);
  assert.equal(f.error(), "Could not open this run. current read unavailable");
  assert.equal(f.polls.length, 0);
});

test("current workflow list renders and retains its snapshot", async () => {
  const f = page(), pending = f.load();
  reply(f.calls[0], "current"); await pending;
  assert.equal(f.snapshot().version, "current");
  assert.equal(f.byId("wf-table").tag, "table");
});

test("library shows explicit open, review-run and history actions with local-time label", async () => {
  const f = page(), pending = f.load();
  f.calls[0].resolve({ types: {}, work: [
    { id: "daily-report", enabled: true, definition: { type: "workflow" } },
    { id: "weekly-report", enabled: false, definition: { type: "workflow" } },
  ] });
  await pending;
  const table = f.byId("wf-table");
  assert.ok(walk(table).some((el) => el.tag === "th" && el.textContent === "Created (local time)"));
  assert.ok(walk(table).some((el) => el.tag === "th" && el.textContent === "Actions"));
  const row = (id) => walk(table).find((el) => el.attrs["data-workflow"] === id);
  const href = (r, label) => walk(r).find((el) => el.tag === "a" && el.attrs["aria-label"] === label)?.attrs.href;
  const active = row("daily-report"), disabled = row("weekly-report");
  assert.equal(href(active, "Open daily-report"), "#/workflows/daily-report");
  assert.equal(href(active, "Run daily-report"), "#/workflows/daily-report?mode=run");
  assert.equal(href(active, "View runs for daily-report"), "#/runs?work=daily-report");
  assert.equal(href(disabled, "Run weekly-report"), undefined);
  assert.ok(walk(disabled).some((el) => el.textContent === "Run (disabled)" && el.tag !== "a"));
  assert.equal(href(disabled, "Open weekly-report"), "#/workflows/weekly-report");
  assert.equal(f.calls.length, 1, "listing must only read snapshot");
});

test("run review opens the existing form and does not dispatch until explicitly submitted", async () => {
  const calls = [];
  const f = page("mode=run", async (method, params) => {
    calls.push([method, params]);
    if (method === "work") return { id: "daily-report", enabled: true, definition: { type: "workflow", input: { steps: [], params: { topic: "fixture" } } } };
    if (method === "runs") return { runs: [] };
    if (method === "schedules") return [];
    if (method === "run") return { run_id: "synthetic-run" };
    assert.fail(`unexpected request ${method}`);
  });
  await f.detail("daily-report");
  assert.equal(f.activeElement(), f.byId("wf-run-title"));
  assert.equal(f.byId("wf-run-title").attrs.tabindex, "-1");
  const params = f.byId("run-params-json");
  assert.deepEqual(JSON.parse(params.textContent), { topic: "fixture" });
  assert.deepEqual(calls.map(([method]) => method), ["work", "runs", "schedules"]);
  params.value = '{"topic":"reviewed"}';
  await f.byId("wf-run").listeners.click();
  assert.equal(calls.filter(([method]) => method === "run").length, 1);
  assert.equal(JSON.stringify(calls.at(-1)[1]), JSON.stringify({ work_id: "daily-report", key: "test-key", params: { topic: "reviewed" } }));
});

test("a disabled or departed run review never moves focus to an actionable form", async () => {
  for (const departed of [false, true]) {
    let resolveWork;
    const calls = [];
    const f = page("mode=run", async (method) => {
      calls.push(method);
      if (method === "work") return new Promise((resolve) => { resolveWork = resolve; });
      if (method === "runs") return { runs: [] };
      if (method === "schedules") return [];
      assert.fail(`unexpected request ${method}`);
    });
    const pending = f.detail("daily-report");
    if (departed) f.route.view = "runs";
    resolveWork({ id: "daily-report", enabled: departed, definition: { type: "workflow", input: { steps: [] } } });
    await pending;
    assert.equal(f.activeElement(), null);
    assert.equal(calls.includes("run"), false);
    if (!departed) assert.equal(f.byId("wf-run").disabled, true);
  }
});

test("late older workflow list cannot replace the new draft or snapshot", async () => {
  const f = page("mode=new"), older = f.load(), newer = f.load();
  reply(f.calls[1], "newer"); await newer;
  const draft = f.body.children.at(-1); draft.value = "operator draft";
  reply(f.calls[0], "older"); await older;
  assert.equal(f.snapshot().version, "newer");
  assert.equal(f.body.children.at(-1), draft);
  assert.equal(draft.value, "operator draft");
});

test("library filters workflow IDs and enabled state without opening the builder", async () => {
  const f = page(), pending = f.load();
  f.calls[0].resolve({ types: {}, work: [
    { id: "daily-report", enabled: true, definition: { type: "workflow" } },
    { id: "weekly-report", enabled: false, definition: { type: "workflow" } },
    { id: "report-helper", enabled: true, definition: { type: "echo" } },
  ] });
  await pending;
  const ids = () => walk(f.byId("wf-table")).filter((el) => el.tag === "tr" && el.attrs["data-workflow"]).map((el) => el.attrs["data-workflow"]);
  assert.deepEqual(ids(), ["daily-report", "weekly-report"]);
  assert.equal(walk(f.body).some((el) => el.tag === "builder"), false);
  const search = f.byId("wf-search"), state = f.byId("wf-state");
  search.value = "REPORT"; search.listeners.input();
  state.value = "disabled"; state.listeners.change();
  assert.deepEqual(ids(), ["weekly-report"]);
  search.value = "NO MATCH"; search.listeners.input();
  assert.equal(f.byId("wf-empty").textContent, "No workflows match these filters.");
  assert.equal(f.calls.length, 1);
});

test("a pending library response cannot overwrite a separately opened builder", async () => {
  const f = page(), older = f.load();
  f.route.query.set("mode", "new");
  const author = f.load();
  reply(f.calls[1], "author"); await author;
  reply(f.calls[0], "library"); await older;
  assert.equal(f.body.children.at(-1).tag, "builder");
  assert.equal(f.snapshot().version, "author");
});

test("leaving the builder removes Create even when the library request fails", async () => {
  const f = page("mode=new"), opening = f.load();
  reply(f.calls[0], "author"); await opening;
  assert.ok(f.byId("wf-create"));
  f.route.query.delete("mode");
  const pending = f.load();
  const retainedWhileLoading = Boolean(f.byId("wf-create"));
  f.calls[1].reject(new Error("library unavailable")); await pending;
  assert.equal(retainedWhileLoading, false);
  assert.equal(f.byId("wf-create"), undefined);
  assert.equal(f.error(), "library unavailable");
});

test("workflow detail exposes full step inputs and only schedules for the exact workflow", async () => {
  const longInput = "a".repeat(200);
  const reads = {
    work: { id: "daily", enabled: true, definition: { type: "workflow", input: { steps: [
      { id: "prepare", action: { type: "echo", input: { text: longInput } } },
      { id: "finish", needs: ["prepare"], action: { work_id: "saved" } },
    ] } } },
    runs: { runs: [] },
    schedules: [
      { schedule_name: "daily-timer", context: { work_id: "daily" }, schedule: "0 5 * * *", status: "ACTIVE" },
      { schedule_name: "other-timer", context: { work_id: "daily-v2" } },
    ],
  };
  const f = page("", async (method) => reads[method]);
  await f.detail("daily");
  assert.ok(!f.body.children.includes(null), "replaceChildren would render literal null text");
  const nodes = walk(f.body);
  const steps = walk(f.byId("wf-structure")).filter((el) => el.className === "wf-step");
  assert.equal(steps.length, 2);
  assert.ok(walk(steps[0]).some((el) => el.tag === "pre" && el.textContent.includes(longInput)));
  assert.ok(walk(steps[1]).some((el) => el.textContent === "Reads from prepare"));
  assert.ok(nodes.some((el) => el.attrs.href === "#/schedules/daily-timer"));
  assert.ok(!nodes.some((el) => el.attrs.href === "#/schedules/other-timer"));
});

test("run history keeps an exact workflow filter outside the snapshot", async () => {
  const requests = [];
  const f = page("work=newly-registered", async (method, params) => {
    requests.push({ method, params: { ...params } });
    return { runs: [], scanned: 0 };
  }, { work: [] });
  await f.history();
  assert.ok(walk(f.body).some(el => el.tag === "option" && el.attrs.value === "newly-registered"));
  assert.deepEqual(requests, [{ method: "runs", params: { work_id: "newly-registered", limit: 25 } }]);
});

test("rapid pagination appends one page per logical cursor", async () => {
  const pending = [];
  const f = page("limit=1", (method, params) => {
    assert.equal(method, "runs");
    if (!params.before) return Promise.resolve({ runs: [{ run_id: "newest" }], next_before: "older", scanned: 1 });
    return new Promise(resolve => pending.push({ params, resolve }));
  }, { work: [] });
  await f.history();
  const button = f.byId("runs-more");
  const first = button.listeners.click(), second = button.listeners.click();
  const pageData = { runs: [{ run_id: "newest" }, { run_id: "second" }], next_before: "later", scanned: 2 };
  for (const request of pending) request.resolve(pageData);
  await Promise.all([first, second]);
  assert.equal(pending.length, 1, "One request even if the control is activated twice");
  assert.equal(pending[0].params.before, "older");
  assert.deepEqual(walk(f.byId("runs-results")).filter(el => el.tag === "run-table").map(el => el.value),
    ["newest,second"]);
  assert.equal(f.byId("runs-more"), button, "Retain the control that holds keyboard focus");
});

test("a failed older-page read can retry the same cursor", async () => {
  const cursors = [];
  const f = page("limit=1", async (method, params) => {
    assert.equal(method, "runs");
    if (!params.before) return { runs: [{ run_id: "newest" }], next_before: "older", scanned: 1 };
    cursors.push(params.before);
    if (cursors.length === 1) throw new Error("temporary queue delay");
    return { runs: [{ run_id: "second" }], next_before: "older", scanned: 1 };
  }, { work: [] });
  await f.history();
  const button = f.byId("runs-more");
  await button.listeners.click();
  assert.equal(f.error(), "temporary queue delay");
  assert.equal(button.attrs["aria-disabled"], "false");
  await button.listeners.click();
  assert.deepEqual(cursors, ["older", "older"]);
  assert.equal(button.hidden, true, "A repeated successful cursor cannot keep requesting the same page");
});

test("schedule creation resolves and submits the exact enabled workflow outside the snapshot", async () => {
  const requests = [], exact = { id: "older-workflow", enabled: true, definition: { type: "workflow" } };
  const f = page("work=older-workflow&name=weekday", async (method, params) => {
    requests.push({ method, params: { ...params } });
    if (method === "snapshot") return { schedules: [], work: [{ id: "other", enabled: true, definition: { type: "echo" } }] };
    if (method === "work") return exact;
    if (method === "schedule_stats") return { schedules: [] };
    if (method === "schedule") return [];
    assert.fail(`unexpected request ${method}`);
  });
  await f.schedules();
  const work = f.byId("sc-work");
  assert.ok(walk(work).some((el) => el.tag === "option" && el.attrs.value === exact.id));
  assert.equal(work.value, exact.id);
  await f.byId("sc-submit").listeners.click();
  assert.deepEqual(requests.filter((r) => r.method === "work"), [{ method: "work", params: { work_id: exact.id } }]);
  assert.equal(requests.find((r) => r.method === "schedule").params.work_id, exact.id);
});

test("a changed schedule route removes the old create form before a failed reload", async () => {
  const snapshots = [], writes = [];
  const f = page("work=previous&name=first", (method, params) => {
    if (method === "snapshot") return new Promise((resolve, reject) => snapshots.push({ resolve, reject }));
    if (method === "schedule_stats") return Promise.resolve({ schedules: [] });
    if (method === "schedule") { writes.push(params.work_id); return Promise.resolve([]); }
    assert.fail(`unexpected request ${method}`);
  });
  const opening = f.schedules();
  snapshots[0].resolve({ schedules: [], work: [{ id: "previous", enabled: true, definition: { type: "workflow" } }] });
  await opening;
  const oldButton = f.byId("sc-submit");
  assert.ok(oldButton);
  f.route.query.set("work", "current");
  const pending = f.schedules();
  const retainedWhileLoading = Boolean(f.byId("sc-submit"));
  await oldButton.listeners.click();
  snapshots[1].reject(new Error("schedule list unavailable")); await pending;
  assert.equal(retainedWhileLoading, false);
  assert.equal(f.byId("sc-submit"), undefined);
  assert.equal(f.error(), "schedule list unavailable");
  assert.deepEqual(writes, []);
});

test("a missing or disabled requested workflow requires an explicit schedule selection", async () => {
  for (const enabledWork of [null, { id: "unavailable", enabled: false, definition: { type: "workflow" } }]) {
    const writes = [];
    const f = page("work=unavailable&name=weekday", async (method, params) => {
      if (method === "snapshot") return { schedules: [], work: [{ id: "other", enabled: true, definition: { type: "echo" } }] };
      if (method === "work") {
        if (!enabledWork) throw new Error("Not found");
        return enabledWork;
      }
      if (method === "schedule_stats") return { schedules: [] };
      if (method === "schedule") { writes.push(params.work_id); return []; }
      assert.fail(`unexpected request ${method}`);
    });
    await f.schedules();
    const work = f.byId("sc-work");
    assert.equal(work.value, "");
    await f.byId("sc-submit").listeners.click();
    assert.deepEqual(writes, []);
    work.value = "other";
    await f.byId("sc-submit").listeners.click();
    assert.deepEqual(writes, ["other"]);
  }
});

test("leaving a list for detail preserves detail and canonical state", async () => {
  const f = page(), pending = f.load();
  f.route.id = "detail";
  const detail = new Element("detail"); f.body.replaceChildren(detail);
  reply(f.calls[0], "obsolete"); await pending;
  assert.equal(f.body.children[0], detail);
  assert.equal(f.snapshot().version, "opening");
});

test("leave and re-entry retire older list responses", async () => {
  const f = page(), older = f.load();
  f.route.view = "skills";
  f.route.view = "workflows";
  const current = f.load();
  reply(f.calls[1], "reentered"); await current;
  reply(f.calls[0], "obsolete"); await older;
  assert.equal(f.snapshot().version, "reentered");
});

test("older errors cannot overwrite a current actionable refusal", async () => {
  const f = page(), older = f.load(), current = f.load();
  f.calls[1].reject(new Error("current refusal")); await current;
  f.calls[0].reject(new Error("obsolete refusal")); await older;
  assert.equal(f.error(), "current refusal");
  assert.deepEqual(f.statuses, ["Failed / state may be stale: current refusal"]);
});

test("an error after leaving the list cannot pollute detail", async () => {
  const f = page(), pending = f.load();
  f.route.id = "detail";
  f.calls[0].reject(new Error("obsolete refusal")); await pending;
  assert.equal(f.error(), "");
  assert.equal(f.statuses.length, 0);
});

test("a departed list cannot publish before the return hash dispatches its loader", async () => {
  const f = page(), pending = f.load();
  f.route.view = "skills"; await f.dispatch();
  f.route.view = "workflows";
  reply(f.calls[0], "obsolete"); await pending;
  assert.equal(f.snapshot().version, "opening");
  assert.equal(f.body.children.length, 0);
});

for (const [destination, query] of [["library", ""], ["builder", "mode=new"]]) {
  test(`detail to ${destination}: retire controls while loading and clear the loading status on failure`, async () => {
    let rejectSnapshot;
    const f = page("", (method) => {
      if (method === "work") return { id: "daily", enabled: true, definition: { type: "workflow", input: { steps: [] } } };
      if (method === "runs") return { runs: [] };
      if (method === "schedules") return [];
      if (method === "snapshot") return new Promise((_, reject) => { rejectSnapshot = reject; });
      assert.fail(`unexpected request ${method}`);
    });
    const loading = () => walk(f.body).some((el) => el.attrs.role === "status" && el.textContent.startsWith("Loading"));
    await f.detail("daily");
    assert.ok(f.byId("wf-run") && f.byId("wf-toggle"));
    delete f.route.id;
    f.route.query = new URLSearchParams(query);
    const pending = f.load();
    assert.equal(f.byId("wf-run"), undefined);
    assert.equal(f.byId("wf-toggle"), undefined);
    assert.equal(loading(), true);
    rejectSnapshot(new Error("snapshot unavailable"));
    await pending;
    assert.equal(f.error(), "snapshot unavailable");
    assert.equal(loading(), false, "a failed request must not still say it is loading");
    assert.equal(f.byId("wf-run"), undefined);
    assert.equal(f.byId("wf-toggle"), undefined);
  });
}

test("a failed reload after a saved toggle reports in the mounted workflow alert", async () => {
  let workReads = 0;
  const f = page("", async (method) => {
    if (method === "work") {
      workReads += 1;
      if (workReads > 1) throw new Error("reload unavailable");
      return { id: "daily", enabled: true, definition: { type: "workflow", input: { steps: [] } } };
    }
    if (method === "enable") return {};
    if (method === "runs") return { runs: [] };
    if (method === "schedules") return [];
    assert.fail(`unexpected request ${method}`);
  });
  await f.detail("daily");
  await f.byId("wf-toggle").listeners.click();
  assert.match(f.error(), /reload unavailable/);
  assert.match(f.error(), /saved/);
  assert.deepEqual(f.statuses, ["Failed / state may be stale: reload unavailable"]);
});

test("a pending workflow toggle admits only one change, even if the same detail remounts", async () => {
  const writes = [], reloads = [];
  let saved = false;
  const record = (enabled) => ({ id: "daily", enabled, definition: { type: "workflow", input: { steps: [] } } });
  const f = page("", (method, params) => {
    if (method === "work") return saved ? new Promise((resolve) => reloads.push(resolve)) : record(true);
    if (method === "enable") return new Promise((resolve) => writes.push({ params, resolve }));
    if (method === "runs") return { runs: [] };
    if (method === "schedules") return [];
    assert.fail(`unexpected request ${method}`);
  });
  await f.detail("daily");
  const toggle = f.byId("wf-toggle");
  const action = toggle.listeners.click();
  assert.equal(writes.length, 1);
  assert.equal(toggle.disabled, true, "disable the button before awaiting the write");
  await toggle.listeners.click();
  await f.detail("daily");
  const remounted = f.byId("wf-toggle");
  assert.notEqual(remounted, toggle);
  assert.equal(remounted.disabled, true);
  await remounted.listeners.click();
  assert.equal(writes.length, 1);
  assert.equal(writes[0].params.enabled, false);
  saved = true;
  writes[0].resolve({});
  await new Promise(setImmediate);
  assert.equal(reloads.length, 1, "reconcile the mounted workflow after the save");
  reloads[0](record(false));
  await action;
  assert.equal(f.byId("wf-toggle").textContent, "Enable");
  assert.ok(!f.byId("wf-toggle").disabled);
});

test("an older work read cannot clear a newer detail for the same workflow", async () => {
  const reads = [];
  const f = page("", (method) => {
    if (method === "work") return new Promise((resolve, reject) => reads.push({ resolve, reject }));
    if (method === "runs") return { runs: [] };
    if (method === "schedules") return [];
    assert.fail(`unexpected request ${method}`);
  });
  const older = f.detail("daily"), newer = f.detail("daily");
  reads[1].resolve({ id: "daily", enabled: false, definition: { type: "workflow", input: { steps: [] } } });
  await newer;
  const toggle = f.byId("wf-toggle");
  assert.equal(toggle.textContent, "Enable");
  reads[0].reject(new Error("older read unavailable"));
  await older;
  assert.equal(f.byId("wf-toggle"), toggle);
  assert.equal(f.error(), "");
  assert.deepEqual(f.statuses, []);
});

test("non-workflow saved work still exposes its complete definition JSON", async () => {
  const f = page("", async (method) => {
    if (method === "work") return { id: "helper", enabled: true, definition: { type: "echo", input: { text: "hello" } } };
    if (method === "runs") return { runs: [] };
    if (method === "schedules") return [];
    assert.fail(`unexpected request ${method}`);
  });
  await f.detail("helper");
  const summaries = walk(f.body).filter((el) => el.tag === "summary").map((el) => el.textContent);
  assert.ok(summaries.includes("Complete definition JSON"));
  assert.ok(walk(f.body).some((el) => el.tag === "pre" && el.textContent.includes("hello")));
});

test("the Workflow library offers to resume only a dirty draft and reuses its builder", async () => {
  const f = page("mode=new");
  const opening = f.load();
  reply(f.calls[0], "before");
  await opening;
  const draft = f.body.children.at(-1);
  draft.value = "unsaved operator draft";
  f.markDraft(draft, true);

  f.route.query.delete("mode");
  const library = f.load();
  reply(f.calls[1], "library");
  await library;
  assert.equal(f.byId("wf-create"), undefined);
  const action = () => walk(f.body).find((node) => node.attrs.href === "#/workflows?mode=new");
  assert.equal(action().textContent, "Resume workflow draft");

  f.route.query.set("mode", "new");
  const resumed = f.load();
  reply(f.calls[2], "resumed");
  await resumed;
  assert.equal(f.body.children.at(-1), draft);
  assert.equal(draft.value, "unsaved operator draft");

  f.markDraft(draft, false);
  f.route.query.delete("mode");
  const cleanLibrary = f.load();
  reply(f.calls[3], "clean");
  await cleanLibrary;
  assert.equal(action().textContent, "+ New workflow");
});

function queuePage() {
  const body = new Element("div");
  const requests = [], timers = new Set();
  const location = { hash: "" };
  const query = new URLSearchParams();
  const byId = id => body.querySelector("#" + id);
  const context = vm.createContext({
    Node: Element,
    document: { createElement: tag => new Element(tag), createTextNode: text => Object.assign(new Element("text"), { textContent: text }) },
    $: id => (id === "q-body" ? body : byId(id)),
    routeGeneration: 0,
    pollTimer: null,
    location,
    stamp: String,
    pre: () => new Element("pre"),
    setTimeout(fn) { timers.add(fn); return fn; },
    clearTimeout(fn) { timers.delete(fn); },
    queueCard: q => Object.assign(new Element("article"), { textContent: q.key }),
    F: { call(method, params) {
      assert.equal(method, "queues");
      return new Promise((resolve, reject) => requests.push({ params, resolve, reject }));
    } },
  });
  vm.runInContext(section("function h(", "const when =") + section("function alertBox(", "function go(") +
    section("let displayedQueue;", "\nroute();"), context);
  return { requests, timers,
    visit(id) {
      ++context.routeGeneration;
      location.hash = id ? "#/queues/" + id : "#/queues";
      return context.queueView(id, query);
    },
    refresh: () => byId("q-refresh").onclick(),
    diagnostics: () => byId("q-diag"),
    cards: () => walk(body).filter(el => el.tag === "article").map(el => el.textContent),
  };
}
const queues = (...keys) => ({
  queues: keys.map(key => ({ key, capacity: { running: 1 }, counts: {} })),
  admitted_not_on_queue: { yours: [] }, observed_at: 1, observation: {},
});
test("a late All queues read cannot repaint a returned Work-only route", async () => {
  const f = queuePage(), older = f.visit(undefined), current = f.visit("work");
  assert.equal(f.requests[1].params.queue, "work");
  f.requests[1].resolve(queues("work")); await current;
  assert.equal(f.timers.size, 1);
  const [latestPoll] = f.timers;
  f.requests[0].resolve(queues("work", "models", "internal")); await older;
  assert.deepEqual(f.cards(), ["work"]);
  assert.deepEqual([...f.timers], [latestPoll]);
});
test("a stale queue refresh cannot replace a newer read on the same route", async () => {
  const f = queuePage(), work = f.visit("work");
  f.requests[0].resolve(queues("work")); await work;
  const older = f.refresh(), current = f.refresh();
  f.requests[2].resolve(queues("newer")); await current;
  f.requests[1].resolve(queues("older")); await older;
  assert.deepEqual(f.cards(), ["newer"]);
});
test("a read error from a departed queue route does not escape", async () => {
  const f = queuePage(), older = f.visit(undefined);
  const departedDiagnostics = f.diagnostics();
  const current = f.visit("work");
  f.requests[1].resolve(queues("work")); await current;
  f.requests[0].reject(new Error("Old queue read failed"));
  await older;
  assert.deepEqual(f.cards(), ["work"]);
  assert.equal(departedDiagnostics.children.length, 0);
  assert.equal(f.diagnostics().children.length, 0);
});
