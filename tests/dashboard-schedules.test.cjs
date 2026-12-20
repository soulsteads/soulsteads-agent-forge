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
const parseJson = vm.runInNewContext(
  section(core, "function parseAuthoringJson(", "async function act(") + "\nparseAuthoringJson"
);
const compareIntent = vm.runInNewContext(
  section(ui, "function hasInexactReadbackNumber(", "function scheduleForm(") + "\ncompareScheduleIntent"
);
const presetCron = vm.runInNewContext(section(ui, "function presetCron(", "function schedulePresetFields(") + "\npresetCron");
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
  reportValidity() { return !Object.hasOwn(this.attributes, "required") || this.value !== ""; }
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
const text = (node) => node.textContent + node.children.map(text).join("");

function offlinePage({ schedulePolling = false } = {}) {
  const roots = new Map(["sc-body", "sc-alert", "refresh", "status", "type-schemas", "runners",
    "runner-matrix", "works", "schedule-list", "run-list"].map(id => [id, new Element("div")]));
  const body = roots.get("sc-body"), diag = roots.get("sc-alert"), status = roots.get("status");
  const globals = [], calls = [], views = new Map(), typeSelect = new Element("select");
  const location = { hash: "#/schedules" };
  const timers = new Map();
  let nextTimer = 0;
  const $ = id => roots.get(id) ?? body.findAll(node => node.attributes.id === id)[0];
  const read = (method, params) => {
    assert(["snapshot", "schedules", "schedule_stats", "schedule_show", "schedule_preview", "schedule_action", "schedule_update"].includes(method),
      "only fixture schedule calls are permitted");
    return new ContextPromise((resolve, reject) => calls.push({
      method, params: params === undefined ? undefined : JSON.parse(JSON.stringify(params)), resolve, reject,
    }));
  };
  const F = { call: read, parseJson, connected: () => true, onConnect: [],
    status(message) { globals.push(message); status.textContent = message; } };
  const context = vm.createContext({
    document: {
      createElement: tag => new Element(tag),
      createTextNode: value => new Element("#text", value),
      querySelector(selector) { assert.equal(selector, "#register select[name=type]"); return typeSelect; },
    },
    Node: Element, URLSearchParams, location, views, $, F, window: { forge: F },
    call: read, selected: null, snapshot: null, pollTimer: null, show() {}, cleanupPlugin() {}, renderPluginNav() {},
    clearTimeout(id) { timers.delete(id); },
    setTimeout(fn) { assert(schedulePolling, "the inert detail is paused; no timer is expected"); timers.set(++nextTimer, fn); return nextTimer; },
    fetch() { assert.fail("network access is unavailable"); },
    registerView: (view, loader) => views.set(view, loader),
  });
  const ContextPromise = vm.runInContext("Promise", context);
  vm.runInContext(source, context);
  const links = node => node.findAll(n => n.localName === "a").map(n => n.attributes.href);
  return {
    calls, globals, node: $,
    tick() {
      for (const [id, fn] of [...timers]) {
        if (timers.delete(id)) fn();
      }
    },
    navigate(hash) { location.hash = hash; return context.route(); },
    refresh: () => $("refresh").onclick(),
    diagnostic: () => diag.children[0]?.textContent || "",
    diagnosticRole: () => diag.children[0]?.attributes.role,
    shared: () => context.snapshot?.health.time,
    list() {
      const row = $("sc-table").findAll(n => Object.hasOwn(n.attributes, "data-schedule"))[0];
      return { filter: $("sc-tag-filter").value, identity: row.attributes["data-schedule"],
        cells: row.children.map(text), links: links(row), actions: row.findAll(n => n.localName === "button").map(node => ({ text: text(node), node })), search: $("sc-search"), statusFilter: $("sc-status-filter"), empty: $("sc-empty"), rows: $("sc-table") ? $("sc-table").findAll(n => Object.hasOwn(n.attributes, "data-schedule")) : [], form: $("sc-name") ? {
          name: $("sc-name").value, work: $("sc-work").value,
          choices: $("sc-work").children.map(n => n.value),
          cron: $("sc-cron").value, timezone: $("sc-tz").value, params: $("sc-params").textContent,
        } : null };
    },
    detail: () => ({ head: text($("sc-head")), history: text($("sc-occurrences")), links: links($("sc-occurrences")) }),
    detailMounted: () => Boolean($("sc-head")),
  };
}
const afterReads = () => new Promise(resolve => setImmediate(resolve));

test("schedule recovery compares canonical timing, complete parameters and normalized tags", () => {
  const requested = { work_id: "report", cron: "30 9 * * MON-FRI", tz: "America/New_York",
    params: { report: { b: [1, 2], a: false }, date: "today" }, tags: [" Review ", "review", "Daily"] };
  const timing = { schedule: "0 30 9 * * MON-FRI", cron_timezone: "America/New_York" };
  const saved = { context: { work_id: "report", params: { summary: true, preview: "bounded" } },
    schedule: timing.schedule, cron_timezone: timing.cron_timezone, status: "ACTIVE", pending_edit: null,
    params: { date: "today", report: { a: false, b: [1, 2] } }, tags: ["daily", "review"] };
  assert.deepEqual(Array.from(compareIntent(saved, requested, timing).differences), []);
  assert.deepEqual(Array.from(compareIntent({ ...saved, params: { date: "today", report: { a: false, b: [2, 1] } } },
    requested, timing).differences), ["parameters"]);
});

test("a same-name schedule with changed intent or state cannot qualify as a matching readback", () => {
  const requested = { work_id: "report", cron: "30 9 * * *", tz: "UTC", params: {}, tags: ["report"] };
  const timing = { schedule: "0 30 9 * * *", cron_timezone: "UTC" };
  const saved = { context: { work_id: "other" }, schedule: "0 0 9 * * *", cron_timezone: "America/Chicago",
    params: null, tags: ["other"], status: "ACTIVE", pending_edit: { revision: 1 } };
  assert.deepEqual(Array.from(compareIntent(saved, requested, timing).differences),
    ["work", "cron", "time zone", "parameters", "tags", "state"]);
});

test("authoring preserves equivalent decimals, exponents, large exact numbers and number-like strings", () => {
  assert.equal(JSON.stringify(parseJson('{"n":[0.100,12e-3,9007199254740992,1e100],"text":"9007199254740993\\\"1e999"}')),
    '{"n":[0.1,0.012,9007199254740992,1e+100],"text":"9007199254740993\\\"1e999"}');
});

test("authoring refuses JSON whose numeric meaning would change in the browser", () => {
  for (const input of ["9007199254740993", "-9007199254740993", "0.10000000000000001", "1e400", "1e-400", "-0.0"]) {
    assert.throws(() => parseJson('[{"amount":' + input + '}]'), /browser would change a JSON number/, input);
  }
});

test("rounded readback of an adjacent i64 stays indeterminate after JSON decoding", () => {
  const requested = { work_id: "report", params: { counter: 9007199254740992 }, tags: [] };
  const saved = { context: { work_id: "report" }, schedule: "0 30 9 * * *", cron_timezone: "UTC",
    params: JSON.parse('{"counter":9007199254740993}'), tags: [], status: "ACTIVE", pending_edit: null };
  const timing = { schedule: saved.schedule, cron_timezone: saved.cron_timezone };
  const comparison = compareIntent(saved, requested, timing);
  assert.deepEqual(Array.from(comparison.differences), []);
  assert.equal(comparison.exactParams, false);
});

test("schedule presets generate minute-first cron for each supported frequency", () => {
  assert.equal(presetCron("hourly", "0"), "0 * * * *");
  assert.equal(presetCron("hourly", "25"), "25 * * * *");
  assert.equal(presetCron("daily", "", "00:05"), "5 0 * * *");
  assert.equal(presetCron("weekdays", "", "17:30"), "30 17 * * MON-FRI");
  assert.equal(presetCron("weekly", "", "09:15", "0"), "15 9 * * 0");
  assert.equal(presetCron("weekly", "", "", "6"), "");
});

function sample(label, count) {
  const work = label + ".echo", name = "operator.team." + label;
  const schedule = { schedule_name: name, status: "PAUSED", schedule: "0 30 12 * * *",
    cron_timezone: "America/Chicago", tags: [label], actions: { resume: true },
    context: { actor: "operator.team", work_id: work } };
  return {
    snapshot: { types: {}, runners: { profiles: [], matrix: [] }, health: { time: label },
      runs: [], schedules: [schedule], work: [{ id: work, enabled: true, definition: { type: "echo" } }] },
    list: [schedule],
    stats: { schedules: [{ schedule_name: name, succeeded: count, failed: 2, cancelled: 3, running: 4,
      last_run_id: label + "/final", last_outcome: "succeeded" }] },
    detail: { ...schedule, actions: {}, upcoming: [], occurrences: [{
      kind: "due", outcome: "succeeded", occurrence_id: label + "-occurrence",
      handoff: "admitted", scheduled_time: "2026-11-19T12:30:00Z",
      run_id: label + "/final", run: { output: { output: "retained result" } },
    }] },
  };
}
const initial = sample("initial", 1), old = sample("old", 5), latest = sample("latest", 11);

function answer(f, index, method, data, params) {
  assert.equal(f.calls[index].method, method);
  assert.deepEqual(f.calls[index].params, params);
  f.calls[index].resolve(data);
}
async function completeList(f, start, data, tag) {
  answer(f, start, "snapshot", data.snapshot);
  await afterReads();
  if (tag) {
    answer(f, ++start, "schedules", data.list, { tag });
    await afterReads();
  }
  answer(f, ++start, "schedule_stats", data.stats);
}
async function mounted() {
  const f = offlinePage(), action = f.navigate("#/schedules");
  await completeList(f, 0, initial);
  await action;
  return f;
}
function expectLatest(f, tag = "", form = { name: "", work: "latest.echo" }) {
  const values = f.list();
  assert.equal(values.filter, tag);
  assert.equal(values.identity, "operator.team.latest");
  assert.deepEqual(values.cells.slice(7, 11), ["11", "2", "7", "succeeded"]);
  assert.deepEqual(values.links, ["#/schedules/operator.team.latest", "#/workflows/latest.echo",
    "#/schedules?tag=latest", "#/runs/latest%2Ffinal"]);
  assert.deepEqual(values.form, { ...form, choices: ["latest.echo"], cron: "0 * * * *",
    timezone: "America/Chicago", params: "{}" });
  assert.equal(f.shared(), "latest");
}
const latestQuery = "#/schedules?tag=latest&name=latest-copy&work=latest.echo&tz=America%2FChicago";

test("ordinary global Refresh invokes the registered list and publishes exact latest history and form", async () => {
  const f = await mounted(), route = f.navigate(latestQuery);
  await completeList(f, 2, initial, "latest");
  await route;
  const refresh = f.refresh();
  await afterReads();
  answer(f, 5, "snapshot", latest.snapshot);
  await afterReads();
  await completeList(f, 6, latest, "latest");
  await refresh;
  expectLatest(f, "latest", { name: "latest-copy", work: "latest.echo" });
  assert.equal(f.diagnostic(), "");
});

test("old tag read cannot replace the latest filter, form, shared data or history", async () => {
  const f = await mounted(), older = f.navigate("#/schedules?tag=old&name=old-copy");
  answer(f, 2, "snapshot", old.snapshot);
  await afterReads();
  answer(f, 3, "schedules", old.list, { tag: "old" });
  await afterReads();
  const newer = f.navigate(latestQuery);
  await completeList(f, 5, latest, "latest");
  await newer;
  answer(f, 4, "schedule_stats", old.stats);
  await older;
  expectLatest(f, "latest", { name: "latest-copy", work: "latest.echo" });
});

test("a late same-route snapshot cannot replace the published shared snapshot", async () => {
  const f = await mounted(), older = f.navigate(latestQuery), newer = f.navigate(latestQuery);
  await completeList(f, 3, latest, "latest");
  await newer;
  answer(f, 2, "snapshot", old.snapshot);
  await afterReads();
  const sharedBeforeTail = f.shared();
  if (f.calls.length > 6) {
    answer(f, 6, "schedules", old.list, { tag: "latest" });
    await afterReads();
    answer(f, 7, "schedule_stats", old.stats);
  }
  await older;
  assert.equal(sharedBeforeTail, "latest");
  expectLatest(f, "latest", { name: "latest-copy", work: "latest.echo" });
});

test("current list refusal retains its diagnostic after an older list rejects", async () => {
  const f = await mounted(), before = f.list(), older = f.navigate("#/schedules?tag=old");
  answer(f, 2, "snapshot", old.snapshot);
  await afterReads();
  const newer = f.navigate(latestQuery);
  answer(f, 4, "snapshot", latest.snapshot);
  await afterReads();
  f.calls[5].reject(new Error("current tagged list refused"));
  await newer;
  assert.equal(f.diagnostic(), "current tagged list refused");
  assert.equal(f.diagnosticRole(), "alert");
  f.calls[3].reject(new Error("obsolete tagged list refused"));
  await older;
  assert.equal(f.diagnostic(), "current tagged list refused");
  assert.deepEqual(f.globals, ["Failed / state may be stale: current tagged list refused"]);
  assert.deepEqual(f.list(), { ...before, form: null });
});

test("current Refresh statistics refusal remains visible with the last rendered list", async () => {
  const f = await mounted(), before = f.list(), refresh = f.refresh();
  await afterReads();
  answer(f, 2, "snapshot", latest.snapshot);
  await afterReads();
  answer(f, 3, "snapshot", latest.snapshot);
  await afterReads();
  assert.equal(f.calls[4].method, "schedule_stats");
  f.calls[4].reject(new Error("current history unavailable"));
  await refresh;
  assert.equal(f.diagnostic(), "current history unavailable");
  assert.equal(f.diagnosticRole(), "alert");
  assert.deepEqual(f.globals, ["Failed / state may be stale: current history unavailable"]);
  assert.deepEqual(f.list(), before);
});

test("a retired list result cannot replace the actual detail and its occurrence history", async () => {
  const f = await mounted(), older = f.navigate("#/schedules");
  answer(f, 2, "snapshot", old.snapshot);
  await afterReads();
  const detail = f.navigate("#/schedules/operator.team.latest");
  answer(f, 4, "schedule_show", latest.detail, { name: "operator.team.latest", limit: 20 });
  await detail;
  const before = f.detail();
  assert.match(before.head, /operator\.team\.latest/);
  assert.match(before.history, /retained result/);
  assert.deepEqual(before.links, ["#/runs/latest%2Ffinal"]);
  answer(f, 3, "schedule_stats", old.stats);
  await older;
  assert.equal(f.detailMounted(), true);
  assert.deepEqual(f.detail(), before);
});

test("occurrence history has a labelled keyboard scroll region with native column headers", async () => {
  const f = await mounted();
  const detail = f.navigate("#/schedules/operator.team.latest");
  answer(f, 2, "schedule_show", latest.detail, { name: "operator.team.latest", limit: 20 });
  await detail;
  const table = f.node("sc-occurrences");
  const [region] = f.node("sc-body").findAll(n => n.attributes["aria-label"] === "Occurrence history");
  assert.ok(region, "the occurrence table needs a named scroll region");
  assert.equal(region.attributes.role, "region");
  assert.equal(region.attributes.tabindex, "0");
  assert.match(region.className, /\bscroll\b/);
  assert.deepEqual(region.children, [table]);
  assert.deepEqual(table.findAll(n => n.localName === "th").map(n => [n.textContent, n.attributes.scope]),
    ["Time", "Kind", "Handoff", "Outcome", "Run", "Result"].map(name => [name, "col"]));
  assert.deepEqual(f.detail().links, ["#/runs/latest%2Ffinal"]);
});

test("opening schedule detail retires the create form but keeps the list on refusal", async () => {
  const f = await mounted(), before = f.list();
  assert.ok(before.form);
  const detail = f.navigate("#/schedules/operator.team.latest");
  const whileLoading = f.list();
  assert.equal(f.calls[2].method, "schedule_show");
  f.calls[2].reject(new Error("current detail refused"));
  await detail;
  assert.deepEqual(whileLoading, { ...before, form: null });
  assert.deepEqual(f.list(), { ...before, form: null });
  assert.equal(f.diagnostic(), "current detail refused");
});

test("a retired detail response cannot replace a newly mounted schedule form", async () => {
  const f = await mounted(), detail = f.navigate("#/schedules/operator.team.latest");
  const list = f.navigate(latestQuery);
  await completeList(f, 3, latest, "latest");
  await list;
  answer(f, 2, "schedule_show", latest.detail, { name: "operator.team.latest", limit: 20 });
  await detail;
  assert.equal(f.detailMounted(), false);
  expectLatest(f, "latest", { name: "latest-copy", work: "latest.echo" });
});

test("a retired list rejection cannot replace the latest detail refusal", async () => {
  const f = await mounted(), older = f.navigate("#/schedules?tag=old");
  answer(f, 2, "snapshot", old.snapshot);
  await afterReads();
  const detail = f.navigate("#/schedules/operator.team.latest");
  f.calls[4].reject(new Error("current detail refused"));
  await detail;
  f.calls[3].reject(new Error("retired list refused"));
  await older;
  assert.equal(f.diagnostic(), "current detail refused");
  assert.deepEqual(f.globals, ["Failed / state may be stale: current detail refused"]);
});

test("schedule list has labelled local filters and state-safe direct actions", async () => {
  const f = await mounted(), view = f.list();
  assert.ok(view.search, "provide a search input for schedule names and work");
  assert.equal(view.search.attributes.type, "search");
  assert.equal(view.search.attributes["aria-label"], "Search schedules");
  assert.equal(view.statusFilter.attributes["aria-label"], "Filter schedules by status");
  assert.deepEqual(view.actions.map(action => action.text), ["Resume"]);
  assert.equal(view.actions[0].node.attributes["aria-label"], `Resume schedule ${view.identity}`);
  view.search.value = "not-a-match";
  view.search.listeners.input();
  assert.equal(view.rows[0].hidden, true);
  assert.equal(view.empty.hidden, false);
  view.search.value = "INITIAL.ECHO";
  view.search.listeners.input();
  assert.equal(view.rows[0].hidden, false);
  view.statusFilter.value = "ACTIVE";
  view.statusFilter.listeners.change();
  assert.equal(view.rows[0].hidden, true);
});

test("schedule row action is single-flight and verified against refreshed state", async () => {
  const f = await mounted(), action = f.list().actions[0];
  assert.ok(action, "use the server's resume offer");
  const start = f.calls.length, pending = action.node.listeners.click();
  assert.equal(action.node.disabled, true);
  assert.equal(f.calls[start].method, "schedule_action");
  assert.deepEqual(f.calls[start].params, { name: "operator.team.initial", action: "resume" });
  action.node.listeners.click();
  assert.equal(f.calls.filter(call => call.method === "schedule_action").length, 1);
  assert.equal(f.list().cells[1], "PAUSED");

  const updated = sample("initial", 1);
  updated.snapshot.schedules[0].status = "ACTIVE";
  updated.snapshot.schedules[0].actions = { pause: true };
  answer(f, start, "schedule_action", { status: "unknown" }, { name: "operator.team.initial", action: "resume" });
  await afterReads();
  answer(f, start + 1, "snapshot", updated.snapshot);
  await afterReads();
  answer(f, start + 2, "schedule_stats", updated.stats);
  await pending;
  assert.equal(f.list().cells[1], "ACTIVE");
  assert.deepEqual(f.list().actions.map(x => x.text), ["Pause"]);
});

test("each concurrent row write is confirmed by a read started after it settles", async () => {
  const f = offlinePage(), start = f.navigate("#/schedules");
  const two = sample("initial", 1);
  const first = two.snapshot.schedules[0];
  const second = { ...first, schedule_name: "operator.team.second" };
  two.snapshot.schedules.push(second);
  await completeList(f, 0, two);
  await start;
  const rowButtons = () => f.list().rows.map(row => row.findAll(n => n.localName === "button")[0]);
  const [a, b] = rowButtons();
  const firstWrite = a.listeners.click(), secondWrite = b.listeners.click();
  const active = s => ({ ...s, status: "ACTIVE", actions: { pause: true } });
  const snapshot = (...schedules) => ({ ...two.snapshot, schedules });
  answer(f, 2, "schedule_action", {}, { name: first.schedule_name, action: "resume" });
  await afterReads();
  answer(f, 4, "snapshot", snapshot(active(first), second));
  await afterReads();
  assert.equal(f.calls[5].method, "schedule_stats");
  answer(f, 3, "schedule_action", {}, { name: second.schedule_name, action: "resume" });
  await afterReads();
  assert.equal(f.calls[6]?.method, "snapshot", "the second acknowledgment must trigger a new read");
  answer(f, 6, "snapshot", snapshot(active(first), active(second)));
  await afterReads();
  answer(f, 7, "schedule_stats", two.stats);
  await secondWrite;
  answer(f, 5, "schedule_stats", two.stats);
  await firstWrite;
  assert.deepEqual(rowButtons().map(button => [text(button), Boolean(button.disabled)]), [["Pause", false], ["Pause", false]]);
  for (const s of [first, second]) assert.ok(f.diagnostic().includes(`Resume verified for ${s.schedule_name}.`));
});

test("schedule row without a server action offer stays read-only", async () => {
  const data = sample("reader", 1);
  data.snapshot.schedules[0].actions = { pause: false, resume: false };
  const f = offlinePage(), navigation = f.navigate("#/schedules");
  await completeList(f, 0, data);
  await navigation;
  assert.deepEqual(f.list().actions, []);
});

test("an interrupted action reads the current state without resending the write", async () => {
  const f = await mounted(), action = f.list().actions[0];
  assert.ok(action, "use the server's resume offer");
  const start = f.calls.length;
  const pending = action.node.listeners.click();
  f.calls[start].reject(new Error("request interrupted"));
  await afterReads();
  assert.equal(f.calls[start + 1]?.method, "snapshot", "an interrupted write needs a fresh read too");
  assert.match(f.diagnostic(), /not confirmed/i);
  const updated = sample("initial", 1);
  updated.snapshot.schedules[0] = { ...updated.snapshot.schedules[0], status: "ACTIVE", actions: { pause: true } };
  await completeList(f, start + 1, updated);
  await pending;
  assert.equal(f.list().cells[1], "ACTIVE");
  assert.match(f.diagnostic(), /current state.*ACTIVE.*no retry was sent/i);
  await action.node.listeners.click();
  assert.equal(f.calls.filter(call => call.method === "schedule_action").length, 1);
});

test("an interrupted row write is reconciled on the new query, not by an older list read", async () => {
  const f = await mounted(), action = f.list().actions[0];
  const pending = action.node.listeners.click();
  const browse = f.navigate("#/schedules?tag=initial");
  answer(f, 3, "snapshot", initial.snapshot);
  await afterReads();
  answer(f, 4, "schedules", initial.list, { tag: "initial" });
  await afterReads();
  assert.equal(f.calls[5].method, "schedule_stats");
  f.calls[2].reject(new Error("request interrupted"));
  await afterReads();
  assert.match(f.diagnostic(), /not confirmed.*reading current state/i);
  answer(f, 5, "schedule_stats", initial.stats);
  await browse;
  assert.match(f.diagnostic(), /not confirmed/i);
  await completeList(f, 6, initial, "initial");
  await pending;
  assert.equal(f.list().filter, "initial");
  assert.match(f.diagnostic(), /not confirmed.*current state: PAUSED.*no retry was sent/i);
  assert.equal(Boolean(f.list().actions[0].node.disabled), false);
  assert.equal(f.calls.filter(call => call.method === "schedule_action").length, 1);
});

test("unknown schedule states do not expose pause or resume controls", async () => {
  const data = sample("unknown", 1);
  data.snapshot.schedules[0].status = "UNKNOWN";
  const f = offlinePage(), navigation = f.navigate("#/schedules");
  await completeList(f, 0, data);
  await navigation;
  assert.deepEqual(f.list().actions, []);
});

test("an acknowledged edit keeps priority over the scheduled poll until readback", async () => {
  const f = offlinePage({ schedulePolling: true });
  const name = "operator.team.initial", read = { name, limit: 20 };
  const detail = { ...initial.detail, status: "ACTIVE", actions: { edit: true }, edit_snapshot: "initial" };
  const opened = f.navigate("#/schedules/" + name);
  answer(f, 0, "schedule_show", detail, read);
  await opened;
  f.node("sc-edit-tags").value = "changed";
  f.node("sc-edit").listeners.input();
  const saved = f.node("sc-edit-save").listeners.click();
  answer(f, 1, "schedule_update", { changed: ["tags"] }, { name, expected_snapshot: "initial", tags: ["changed"] });
  await afterReads();
  assert.equal(f.calls[2].method, "schedule_show", "save started its readback");
  f.tick();
  assert.equal(f.calls.length, 3, "a poll must not supersede the pending save readback");
  answer(f, 2, "schedule_show", { ...detail, tags: ["changed"], edit_snapshot: "current" }, read);
  await saved;
  assert.match(text(f.node("sc-diag")), /Saved \(tags\)/);
  assert.equal(f.node("sc-edit-tags").value, "changed");
  f.tick();
  answer(f, 3, "schedule_show", { ...detail, tags: ["changed"], edit_snapshot: "current" }, read);
  await afterReads();
});

test("a failed readback after an acknowledged edit reports the save without allowing a resend", async () => {
  const f = offlinePage();
  const name = "operator.team.initial", read = { name, limit: 20 };
  const detail = { ...initial.detail, actions: { edit: true }, edit_snapshot: "initial" };
  const opened = f.navigate("#/schedules/" + name);
  answer(f, 0, "schedule_show", detail, read);
  await opened;
  f.node("sc-edit-tags").value = "changed";
  f.node("sc-edit").listeners.input();
  const save = f.node("sc-edit-save");
  const saved = save.listeners.click();
  answer(f, 1, "schedule_update", { changed: ["tags"] }, { name, expected_snapshot: "initial", tags: ["changed"] });
  await afterReads();
  f.calls[2].reject(new Error("read interrupted"));
  await saved;
  assert.match(text(f.node("sc-diag")), /Saved \(tags\).*could not refresh/i);
  assert.equal(save.disabled, true);
  await save.listeners.click();
  assert.equal(f.calls.length, 3);
});

test("an interrupted edit retains the draft and requires a read before another save", async () => {
  const f = offlinePage();
  const name = "operator.team.initial", read = { name, limit: 20 };
  const detail = { ...initial.detail, actions: { edit: true }, edit_snapshot: "initial" };
  const opened = f.navigate("#/schedules/" + name);
  answer(f, 0, "schedule_show", detail, read);
  await opened;
  f.node("sc-edit-tags").value = "changed";
  f.node("sc-edit").listeners.input();
  const save = f.node("sc-edit-save");
  const saved = save.listeners.click();
  f.calls[1].reject(new Error("request interrupted"));
  await saved;
  assert.match(text(f.node("sc-diag")), /not confirmed.*refresh/i);
  assert.equal(f.node("sc-edit-tags").value, "changed");
  assert.equal(save.disabled, true);
  await save.listeners.click();
  assert.equal(f.calls.filter(call => call.method === "schedule_update").length, 1);
});

const timingResult = {
  schedule: "0 0 * * * *", cron_timezone: "UTC", upcoming: [{ local: "next", utc: "next UTC" }],
};
test("changing create timing clears the previous success, including on a failed check", async () => {
  const f = await mounted();
  const box = f.node("sc-preview"), cron = f.node("sc-cron"), tz = f.node("sc-tz");
  const check = f.node("sc-check").listeners.click;
  const valid = check();
  answer(f, 2, "schedule_preview", timingResult, { cron: cron.value, tz: tz.value });
  await valid;
  assert.match(text(box), /Valid expression .*UTC/);

  cron.value = "not a cron expression";
  cron.listeners.input();
  assert.equal(text(box), "");
  const invalid = check();
  f.calls[3].reject(new Error("Invalid cron"));
  await invalid;
  assert.match(text(box), /Invalid cron/);
  assert.doesNotMatch(text(box), /Valid:/);
  assert.equal(box.children[0].attributes.role, "alert");
});

test("edit timing ignores late preview responses after input changes or a newer check", async () => {
  const f = offlinePage(), name = initial.detail.schedule_name;
  const open = f.navigate("#/schedules/" + name);
  answer(f, 0, "schedule_show", { ...initial.detail, actions: { edit: true }, edit_snapshot: "test" }, { name, limit: 20 });
  await open;
  const box = f.node("sc-edit-preview"), tz = f.node("sc-edit-tz");
  const check = f.node("sc-edit-check").listeners.click;

  const older = check();
  tz.value = "UTC";
  tz.listeners.input();
  const newer = check();
  answer(f, 2, "schedule_preview", timingResult, { cron: initial.detail.schedule, tz: "UTC", count: 6 });
  await newer;
  f.calls[1].reject(new Error("Superseded error"));
  await older;
  assert.match(text(box), /Valid expression .*UTC/);
  assert.doesNotMatch(text(box), /Superseded/);

  const beforeEdit = check();
  tz.value = "America/Chicago";
  tz.listeners.input();
  answer(f, 3, "schedule_preview", timingResult, { cron: initial.detail.schedule, tz: "UTC", count: 6 });
  await beforeEdit;
  assert.equal(text(box), "");
});
