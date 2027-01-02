// Workflows and Runs operator views. No framework: hash-routed views over the
// same canonical /api methods used by the CLI and MCP. All data is rendered with
// textContent; the bearer token lives only in the page's memory (see dashboard.html).
const F = window.forge;
const $ = (id) => document.getElementById(id);
const STATUSES = ["ADMITTED","PENDING","ENQUEUED","DELAYED","SUCCESS","ERROR","CANCELLED","MAX_RECOVERY_ATTEMPTS_EXCEEDED","RECOVERY_REQUIRED"];
const ACTIVE = ["ADMITTED","PENDING","ENQUEUED","DELAYED"];
let snapshot = null;
let pollTimer = null;
let pluginDraft = null;

function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "text") el.textContent = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "class") el.className = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat()) if (c !== null && c !== undefined && c !== false) el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  return el;
}
const when = (ms) => (typeof ms === "number" ? new Date(ms < 1e12 ? ms * 1000 : ms).toLocaleString() : "-");
const chip = (state) => h("span", { class: "chip st-" + String(state || "").toLowerCase(), text: state || "-" });
function brief(v, n = 90) {
  if (v === null || v === undefined) return "-";
  let t = typeof v === "string" ? v : v && typeof v === "object" && Object.keys(v).length === 1 && typeof v.text === "string" ? v.text : JSON.stringify(v);
  return t.length > n ? t.slice(0, n - 1) + "…" : t;
}
function pre(v, attrs = {}) { return h("pre", { ...attrs, text: typeof v === "string" ? v : JSON.stringify(v, null, 2) }); }
function scrollTable(label, table) {
  return h("div", { class: "scroll operator-table", role: "region", "aria-label": label, tabindex: "0" }, table);
}
function newKey() { return "ui-" + crypto.randomUUID(); }
function alertBox(target, message, kind = "error") {
  target.replaceChildren(message ? h("div", { class: "alert " + kind, role: kind === "error" ? "alert" : "status", text: message }) : "");
}
// Shows the service diagnostic in place; the failure is handled, not rethrown.
async function guarded(target, fn) {
  try { alertBox(target, ""); return await fn(); }
  catch (e) { alertBox(target, e.message || String(e)); return undefined; }
}
const dirtyDrafts = new Set();
function warnBeforeDiscard(event) {
  event.preventDefault();
  event.returnValue = true;
}
function setDraftDirty(draft, dirty) {
  const hadDrafts = dirtyDrafts.size > 0;
  if (dirty) dirtyDrafts.add(draft);
  else dirtyDrafts.delete(draft);
  if (!hadDrafts && dirtyDrafts.size) window.addEventListener("beforeunload", warnBeforeDiscard);
  if (hadDrafts && !dirtyDrafts.size) window.removeEventListener("beforeunload", warnBeforeDiscard);
}
function go(hash) { if (location.hash === hash) route(); else location.hash = hash; }
function parseHash() {
  const raw = location.hash.replace(/^#/, "");
  if (!raw.startsWith("/")) return { view: "overview" };
  const [path, query] = raw.slice(1).split("?");
  const parts = path.split("/").map(decodeURIComponent);
  return { view: parts[0] || "overview", id: parts[1], rest: parts[2], query: new URLSearchParams(query || "") };
}

// ------------------------------------------------------------------ routing
function setupNavigation() {
  const nav = $("forge-navigation"), toggle = $("forge-navigation-toggle");
  if (!nav || !toggle) return;
  const narrow = matchMedia("(max-width: 760px)");
  const setOpen = (open) => {
    nav.hidden = !open;
    toggle.setAttribute("aria-expanded", String(open));
  };
  const updateWidth = () => {
    const focus = document.activeElement;
    toggle.hidden = !narrow.matches;
    setOpen(!narrow.matches);
    if (narrow.matches && nav.contains(focus)) toggle.focus();
    if (!narrow.matches && focus === toggle) {
      (nav.querySelector('[aria-current="page"]') || nav.querySelector("a"))?.focus();
    }
  };
  narrow.addEventListener("change", updateWidth);
  updateWidth();
  toggle.addEventListener("click", () => setOpen(nav.hidden));
  nav.addEventListener("click", (event) => {
    if (narrow.matches && event.target.closest("a[data-view]") && !event.defaultPrevented &&
        event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey) {
      setOpen(false);
      $("forge-main").focus();
    }
  });
  toggle.parentElement.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && narrow.matches && !nav.hidden) {
      event.preventDefault();
      setOpen(false);
      toggle.focus();
    }
  });
}
setupNavigation();

function markCurrentView(view) {
  const link = location.hash.split("?")[0];
  for (const a of document.querySelectorAll("#forge-navigation a[data-view]")) {
    const active = view === "x" ? a.getAttribute("href") === link : a.dataset.view === view;
    a.setAttribute("aria-current", active ? "page" : "false");
  }
}

function show(view) {
  for (const s of document.querySelectorAll("main > section.ops")) s.hidden = view !== "operations" || !F.connected();
  for (const s of document.querySelectorAll('main > section[id^="view-"]')) s.hidden = s.id !== "view-" + view;
  markCurrentView(view);
}
// ------------------------------------------------------------------ view registry
// Each route is a view name -> async loader(route). Core views and plugin pages
// (`#/x/<plugin>/<page>`) both load through it.
const views = new Map();
function registerView(name, loader) { views.set(name, loader); }
// Enabled installed plugins and the dashboard routes their manifests declare.
const installedPlugins = () => (snapshot?.health?.installed_plugins || []).filter((p) => p.enabled);
function extensionIcon() {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("focusable", "false");
  svg.setAttribute("width", "18");
  svg.setAttribute("height", "18");
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", "M12 2 22 12 12 22 2 12ZM8 12H16M12 8V16");
  path.setAttribute("fill", "none");
  path.setAttribute("stroke", "currentColor");
  path.setAttribute("stroke-linejoin", "round");
  path.setAttribute("stroke-width", "1.8");
  svg.append(path);
  return h("span", { class: "nav-icon", "aria-hidden": "true" }, svg);
}
function renderPluginNav() {
  const links = $("forge-plugin-links");
  links.replaceChildren();
  for (const plugin of installedPlugins()) {
    for (const r of plugin.dashboard || []) {
      links.append(h("li", {}, h("a", {
        href: "#/x/" + encodeURIComponent(plugin.id) + "/" + encodeURIComponent(r.path),
        "data-view": "x", "data-plugin-nav": plugin.id,
      }, extensionIcon(), h("span", { text: r.label }))));
    }
  }
  $("forge-plugin-navigation").hidden = links.childElementCount === 0;
  markCurrentView(parseHash().view);
}
let activePlugin = null;
function disposePlugin(cleanup) {
  if (typeof cleanup !== "function") return;
  try { Promise.resolve(cleanup()).catch(() => {}); } catch { /* plugin cleanup is best effort */ }
}
function cleanupPlugin() {
  const previous = activePlugin;
  activePlugin = null;
  disposePlugin(previous?.cleanup);
}
async function pluginPage(pluginId, page) {
  const body = $("x-body"), diag = $("x-alert");
  const generation = routeGeneration;
  const isCurrent = () => {
    const route = parseHash();
    return generation === routeGeneration && route.view === "x" && route.id === pluginId && route.rest === page;
  };
  try {
    cleanupPlugin();
    body.replaceChildren();
    const nextSnapshot = await F.call("snapshot");
    if (!isCurrent()) return;
    snapshot = nextSnapshot;
    renderPluginNav();
    const plugin = installedPlugins().find((p) => p.id === pluginId);
    const route = plugin?.dashboard?.find((r) => r.path === page);
    if (!route) throw Error("This plugin page is not available: the plugin is disabled, not installed, or does not declare this route.");
    if (route.stylesheet && !document.querySelector('link[data-plugin-css="' + pluginId + "/" + page + '"]')) {
      document.head.append(h("link", { rel: "stylesheet", href: route.stylesheet, "data-plugin-css": pluginId + "/" + page }));
    }
    const mount = h("div", { id: "plugin-mount", "data-plugin": pluginId });
    body.append(h("h2", { text: route.label }), mount);
    // Trusted first-party model: the module runs with this page's authority. It gets only
    // this small host API; third-party sandboxing is a documented non-goal for now.
    const host = Object.freeze({
      pluginId, route: page, mount,
      fetch: async (subpath, init) => {
        if (!isCurrent()) throw Error("This plugin page is no longer active.");
        return F.pluginFetch(pluginId, subpath, init);
      },
      setStatus: (text) => { if (isCurrent()) F.status(String(text)); },
    });
    const module = await import(route.entry + "?v=" + encodeURIComponent(plugin.version));
    if (!isCurrent()) return;
    const mountFn = module.mount || module.default;
    if (typeof mountFn !== "function") throw Error("The plugin module exports no mount function.");
    const cleanup = await mountFn(mount, host);
    if (isCurrent()) activePlugin = { cleanup: typeof cleanup === "function" ? cleanup : null };
    else disposePlugin(cleanup);
  } catch (error) {
    if (isCurrent()) alertBox(diag, error.message || String(error));
  }
}
const ALERT_IDS = { runs: "runs-alert", schedules: "sc-alert", queues: "q-alert", plugins: "pl-alert", x: "x-alert", workflows: "wf-alert" };
let routeGeneration = 0;
let onScheduleCreateRoute = false;
let pendingScheduleEntryFocus = null;
let stepPayloadObserver;
const alertFor = (view) => $(ALERT_IDS[view] || view + "-alert");
async function route() {
  const generation = ++routeGeneration;
  cleanupPlugin();
  clearTimeout(pollTimer);
  const r = parseHash();
  show(r.view);
  const connected = F.connected();
  const scheduleCreate = connected && r.view === "schedules" && !r.id && r.query.get("create") === "1";
  if (scheduleCreate !== onScheduleCreateRoute) {
    onScheduleCreateRoute = scheduleCreate;
    pendingScheduleEntryFocus = scheduleCreate ? document.activeElement || document.body : null;
  }
  if (!connected || r.view !== "runs" || !r.id) stepPayloadObserver?.disconnect();
  if (!connected) {
    const target = alertFor(r.view);
    if (r.view !== "operations" && target) alertBox(target, "Sign in above to open this view.", "info");
    return;
  }
  const target = alertFor(r.view);
  if (target) alertBox(target, "");
  try {
    const loader = views.get(r.view);
    if (loader) await loader(r);
  } catch (e) {
    if (generation !== routeGeneration) return;
    if (target) alertBox(target, e.message || String(e));
    F.status("Failed / state may be stale: " + e.message);
  }
}
registerView("workflows", (r) => (r.id ? workflowDetail(r.id) : workflowList()));
registerView("runs", (r) => (r.id ? runDetail(r.id) : runList(r.query)));
registerView("schedules", (r) => (r.id ? scheduleDetail(r.id) : scheduleList(r.query)));
registerView("queues", (r) => queueView(r.id, r.query));
registerView("plugins", (r) => pluginView(r.id));
registerView("x", (r) => pluginPage(r.id, r.rest));
window.addEventListener("hashchange", route);
F.onConnect.push(async (s) => { snapshot = s; renderPluginNav(); await route(); });

// ------------------------------------------------------------------ plugins
// Minimal lifecycle management; the complete plugin UI belongs to a later milestone.
function installedTable(list) {
  if (!list.length) return h("p", { class: "empty", id: "pl-installed-empty", text: "No plugins installed. Install one with `soulsteads-forge plugins install DIR`; installs start disabled." });
  const act = (label, fn) => h("button", { type: "button", text: label, onclick: () => guarded($("pl-alert"), async () => { await fn(); await pluginView(); }) });
  return h("table", { id: "pl-installed" },
    h("thead", {}, h("tr", {}, h("th", { text: "Plugin" }), h("th", { text: "Version" }), h("th", { text: "State" }), h("th", { text: "Health" }), h("th", { text: "Actions" }))),
    h("tbody", {}, list.map((p) => h("tr", { "data-plugin": p.id },
      h("td", { text: p.id + " — " + p.description }),
      h("td", { text: p.version }),
      h("td", { text: p.state }),
      h("td", { text: p.problem || "ok" }),
      h("td", {},
        p.enabled ? act("Disable", () => F.call("plugin_disable", { id: p.id })) : act("Enable", () => F.call("plugin_enable", { id: p.id })),
        p.enabled ? "" : act("Uninstall", () => F.call("plugin_uninstall", { id: p.id })),
        h("button", { type: "button", text: "Verify", onclick: () => guarded($("pl-alert"), async () => {
          const r = await F.call("plugin_show", { id: p.id, check: true });
          alertBox($("pl-alert"), "Health of " + p.id + ": " + JSON.stringify(r.health), r.health && r.health.error ? "error" : "ok");
        }) }))))));
}
// Install from a directory on the service's host: a dry run validates the manifest,
// digests and collisions; an install stages, verifies and publishes it DISABLED.
function pluginInstallForm() {
  const source = h("input", { id: "pl-source", required: true, size: 50, placeholder: "/absolute/path/to/plugin-directory" });
  const result = h("div", { id: "pl-install-result" });
  const run = (dry) => guarded(result, async () => {
    if (!source.value.trim()) throw Error("Enter the plugin directory on the service host.");
    const r = await F.call("plugin_install", { source: source.value.trim(), dry_run: dry });
    alertBox(result, dry ? "Valid: " + JSON.stringify(r) : "Installed disabled: " + JSON.stringify(r.id ? { id: r.id, version: r.version, state: r.state } : r), "ok");
    if (!dry) await pluginView();
  });
  return h("div", { class: "card", id: "pl-install" },
    h("h3", { text: "Install a plugin" }),
    h("p", { class: "hint", text: "The directory must contain a manifest.json with matching sha256 digests. Installation copies it under the plugins directory, verifies it and leaves it disabled; enabling is a separate step. Disable is refused while the plugin has active runs; uninstall is refused while work references it." }),
    h("label", {}, "Plugin directory (on the service host)", source),
    h("div", { class: "row-actions" },
      h("button", { type: "button", id: "pl-check", text: "Validate (dry run)", onclick: () => run(true) }),
      h("button", { type: "button", id: "pl-install-go", class: "primary", text: "Install (disabled)", onclick: () => run(false) })),
    result);
}
async function pluginView(kind) {
  const body = $("pl-body"), diag = $("pl-alert");
  body.replaceChildren();
  await guarded(diag, async () => {
    snapshot = await F.call("snapshot");
    renderPluginNav();
    const types = Object.entries(snapshot.types).filter(([name]) => name.startsWith("plugin."));
    if (!kind) {
      body.replaceChildren(
        h("h2", { text: "Configured plugins" }),
        h("p", { text: "Executable capabilities configured by your operator. Descriptions and schemas come from the plugins and are cached when this service starts. Inspection does not run a plugin." }),
        h("h2", { text: "Installed plugins" }),
        installedTable(snapshot.health.installed_plugins || []),
        pluginInstallForm(),
        types.length ? h("table", { id: "pl-table" },
          h("thead", {}, h("tr", {}, h("th", { text: "Type" }), h("th", { text: "Description" }))),
          h("tbody", {}, types.map(([name, entry]) => h("tr", {},
            h("td", {}, h("a", { href: "#/plugins/" + encodeURIComponent(name), text: name })),
            h("td", { text: entry.description })))))
          : h("p", { class: "empty", text: "No executable plugins configured. Ask your operator to configure a trusted executable and grant its type before authoring plugin work." }),
        h("p", {}, h("a", { href: "#/workflows", text: "Workflows" }), " · ", h("a", { href: "#/runs", text: "Runs and outcomes" })),
        h("p", { class: "hint", text: "No plugins are bundled. Manage installed plugins under Installed plugins. Prepare trusted plugin packages on the service host; this page does not edit their files or grant actor permissions." }));
      return;
    }
    const metadata = types.find(([name]) => name === kind)?.[1];
    body.append(h("p", {}, h("a", { href: "#/plugins", text: "← Configured plugins" })));
    if (!metadata) throw Error("Plugin type is not configured in this service; open Configured plugins to choose a supported type.");
    const input = h("textarea", { id: "pl-input", rows: 8, text: "{}" });
    const validation = h("div", { id: "pl-diag" });
    const validate = (author) => guarded(validation, async () => {
      let value;
      try { value = JSON.parse(input.value); }
      catch { throw Error("Input is not valid JSON. Correct the JSON syntax and try again."); }
      await F.call("validate", { definition: { type: kind, input: value } });
      alertBox(validation, "Valid input under registration policy. Nothing stored or executed. Execution requires execute authority.", "ok");
      if (author) {
        if (workflowDraft?.dataset.submitting ||
            (dirtyDrafts.has(workflowDraft) && !confirm("Replace the unsaved workflow draft with this step?"))) return;
        setDraftDirty(workflowDraft, false);
        workflowDraft = null;
        pluginDraft = { type: kind, input: value };
        go("#/workflows?mode=new");
      }
    });
    body.append(h("h2", { text: kind }), h("p", { id: "pl-description", text: metadata.description }),
      h("h3", { text: "Input schema" }), h("pre", { id: "pl-schema", text: JSON.stringify(metadata.schema, null, 2) }),
      h("p", { text: "Validate input using the same policy and schema checks as work registration. This does not call the executable. A valid input can be carried into a new workflow step." }),
      h("label", { class: "wide" }, "Input JSON", input),
      h("div", { class: "row-actions" },
        h("button", { type: "button", id: "pl-validate", text: "Validate input", onclick: () => validate(false) }),
        h("button", { type: "button", id: "pl-author", text: "Use in new workflow", onclick: () => validate(true) })),
      validation,
      h("p", {}, h("a", { href: "#/workflows", text: "Workflows" }), " · ", h("a", { href: "#/runs", text: "Runs and outcomes" })));
  });
}

// ------------------------------------------------------------------ workflows
let workflowListRead = 0;
let workflowDetailRead = 0;
let workflowDraft = null;
const pendingWorkflowToggles = new Map();
const workflowRunDrafts = new Map();
function workflowHeading(label, title, description, ...actions) {
  return h("header", { class: "wf-heading" }, h("div", {},
    h("p", { class: "eyebrow", text: label }), h("h2", { text: title }), h("p", { text: description })),
    h("div", { class: "row-actions" }, actions));
}

async function workflowList() {
  const authoring = () => parseHash().query?.get("mode") === "new";
  const author = authoring();
  const onList = () => {
    const route = parseHash();
    return route.view === "workflows" && !route.id && authoring() === author;
  };
  if (!onList()) return;
  const read = ++workflowListRead, generation = routeGeneration;
  const isCurrent = () => generation === routeGeneration && read === workflowListRead && onList();
  const body = $("wf-body");
  if (body.querySelector("#wf-run") || body.querySelector("#wf-loading") || (!author && body.querySelector("#wf-create"))) {
    body.replaceChildren(h("p", { id: "wf-loading", role: "status", class: "hint", text: "Loading workflows…" }));
  }
  let nextSnapshot;
  try {
    nextSnapshot = await F.call("snapshot");
  } catch (error) {
    if (isCurrent()) {
      if (body.querySelector("#wf-loading")) body.replaceChildren();
      const message = error.message || String(error);
      alertBox($("wf-alert"), message);
      F.status("Failed / state may be stale: " + message);
    }
    return;
  }
  if (!isCurrent()) return;
  snapshot = nextSnapshot;
  if (author) {
    if (workflowDraft && body.querySelector("#wf-builder") === workflowDraft) return;
    workflowDraft ??= builder();
    body.replaceChildren(workflowHeading("Automations / Builder", "New workflow",
      "Compose a definition, validate it with Forge, then register it under a new ID.",
      h("a", { class: "action-link", href: "#/workflows", text: "← Workflow library" })), workflowDraft);
    return;
  }
  const flows = snapshot.work.filter((w) => w.definition.type === "workflow");
  const enabled = flows.filter((w) => w.enabled).length;
  const scheduleCounts = new Map();
  for (const schedule of snapshot.schedules || []) {
    const id = schedule.context.work_id;
    scheduleCounts.set(id, (scheduleCounts.get(id) || 0) + 1);
  }
  const rows = h("tbody");
  const count = h("p", { class: "hint wf-count", role: "status" });
  const empty = h("p", { id: "wf-empty", class: "empty" });
  const table = scrollTable("Workflow library", h("table", { id: "wf-table" }, h("thead", {},
    h("tr", {}, ["Workflow", "State", "Schedules", "Created (local time)", "Actions"].map((label) => h("th", { scope: "col", text: label })))), rows));
  const search = h("input", { id: "wf-search", type: "search", placeholder: "Search by workflow ID…", oninput: render });
  const state = h("select", { id: "wf-state", onchange: render },
    h("option", { value: "", text: "All states" }), h("option", { value: "enabled", text: "Enabled" }), h("option", { value: "disabled", text: "Disabled" }));
  function render() {
    const query = search.value.trim().toLowerCase();
    const filtered = flows.filter((w) => w.id.toLowerCase().includes(query) && (!state.value || (w.enabled ? "enabled" : "disabled") === state.value));
    table.hidden = filtered.length === 0;
    empty.hidden = filtered.length !== 0;
    empty.textContent = flows.length ? "No workflows match these filters." : "No workflows in this list. Create a workflow to get started.";
    count.textContent = `Showing ${filtered.length} of ${flows.length} workflows`;
    rows.replaceChildren(...filtered.map((w) => h("tr", { "data-workflow": w.id },
      h("th", { scope: "row" }, h("a", { href: "#/workflows/" + encodeURIComponent(w.id), text: w.id })),
      h("td", {}, chip(w.enabled ? "Enabled" : "Disabled")),
      h("td", { text: String(scheduleCounts.get(w.id) || 0) }),
      h("td", { text: when(w.created) }),
      h("td", {},
        h("a", { href: "#/workflows/" + encodeURIComponent(w.id), "aria-label": "Open " + w.id, text: "Open" }), " · ",
        w.enabled ? h("a", { href: "#/workflows/" + encodeURIComponent(w.id) + "?mode=run", "aria-label": "Run " + w.id, text: "Run…" })
          : h("span", { class: "hint", text: "Run (disabled)" }), " · ",
        h("a", { href: "#/runs?work=" + encodeURIComponent(w.id), "aria-label": "View runs for " + w.id, text: "View runs →" })))));
  }
  const metric = (label, value) => h("div", { class: "wf-metric" }, h("dt", { text: label }), h("dd", { text: String(value) }));
  render();
  body.replaceChildren(
    workflowHeading("Automations / Library", "Workflows", "Find, inspect, and operate your registered workflows.",
      h("a", { class: "action-link primary", href: "#/workflows?mode=new",
        text: dirtyDrafts.has(workflowDraft) ? "Resume workflow draft" : "+ New workflow" })),
    h("dl", { class: "wf-metrics", "aria-label": "Workflows in this list" },
      metric("Workflows listed", flows.length), metric("Enabled", enabled), metric("Disabled", flows.length - enabled)),
    h("section", { class: "card wf-library", "aria-labelledby": "wf-library-title" },
      h("h3", { id: "wf-library-title", text: "Workflow library" }),
      h("div", { class: "wf-toolbar" }, h("label", {}, "Find workflow", search), h("label", {}, "State", state)),
      count, empty, table,
      snapshot.limits?.work && snapshot.work.length >= snapshot.limits.work ? h("p", { class: "hint", text: `Forge returns up to ${snapshot.limits.work} work definitions. Filters and counts apply to this list only.` }) : null));
}

const EXAMPLE = {
  params: { topic: "release notes", audience: "operators" },
  steps: [
    { id: "draft", action: "echo", input: { text: "Draft for ${/params/audience}: ${/params/topic}" } },
    { id: "review", needs: ["draft"], action: "echo", input: { text: "Reviewed: ${/steps/draft/output/text}" } },
    { id: "publish", needs: ["review"], action: "echo", input: { text: "Published: ${/steps/review/output/text}" } },
  ],
  output: { summary: { $ref: "/steps/publish/output/text" } },
};

const VELA_EXAMPLE = {
  params: { task: "A documentation-only change with no production impact." },
  steps: [
    { id: "lane", action: "vela_choice", input: { state: "${/params/task}", choices: [
      { id: "standard", description: "Routine work that can follow the standard review path." },
      { id: "escalated", description: "Work needing a closer human review before proceeding." },
    ] } },
    { id: "review", needs: ["lane"], action: "approval", input: { title: "Review the suggested lane", description: "Vela suggested ${/steps/lane/output/choice}. Approve only after your own review." } },
    { id: "report", needs: ["lane", "review"], action: "echo", input: { text: "Owner-approved review lane: ${/steps/lane/output/choice}" } },
  ],
  output: { summary: { $ref: "/steps/report/output/text" } },
};

function builder() {
  const stepTypes = Object.keys(snapshot.types);
  const works = snapshot.work.map((w) => w.id);
  const state = { steps: [] };
  const stepsBox = h("div", { id: "wf-steps" });
  const preview = h("pre", { id: "wf-preview" });
  const diag = h("div", { id: "wf-diag" });
  const writeDiag = h("div", { id: "wf-write-diag" });
  const idInput = h("input", { id: "wf-id", required: true, pattern: "[a-zA-Z0-9][a-zA-Z0-9_.\\-]{0,79}", placeholder: "e.g. release-notes" });
  const params = h("textarea", { id: "wf-params", rows: 3, text: "{}" });
  const output = h("textarea", { id: "wf-output", rows: 2, placeholder: '{"summary":{"$ref":"/steps/LAST/output/text"}} — empty uses the last step output' });
  const raw = h("textarea", { id: "wf-raw", rows: 12, "aria-label": "Workflow definition JSON" });
  const rawPanel = h("div", { id: "wf-advanced", hidden: true });
  let form, revision = 0, validationRead = 0, rawDirty = false;

  function parseField(control, fallback, label) {
    try { return F.parseJson(control.value || fallback); }
    catch (error) { throw Error("Check " + label + ". " + error.message); }
  }
  function definition() {
    const input = { params: parseField(params, "{}", "parameter defaults"), steps: state.steps.map((s, i) => {
      const step = { id: s.id.value.trim() };
      const needs = [...s.dependencies].map((dependency) => dependency.id.value.trim());
      if (needs.length) step.needs = needs;
      const data = parseField(s.input, "{}", "input for step " + (step.id || i + 1));
      step.action = s.kind.value === "@work" ? { work_id: s.work.value, params: data } : { type: s.kind.value, input: data };
      return step;
    }) };
    if (!Object.keys(input.params).length) delete input.params;
    if (output.value.trim()) input.output = parseField(output, "", "output mapping");
    return { type: "workflow", input };
  }
  function refresh(relations = true) {
    if (relations) state.steps.forEach((s, i) => {
      s.label.textContent = "Step " + (i + 1);
      const earlier = state.steps.slice(0, i);
      s.needs.replaceChildren(h("span", { text: earlier.length ? "Reads from:" : "No earlier steps" }),
        ...earlier.map((dependency) => h("label", { class: "inline" },
          h("input", { type: "checkbox", value: dependency.id.value.trim(), checked: s.dependencies.has(dependency), onchange: (event) => {
            if (event.target.checked) s.dependencies.add(dependency);
            else s.dependencies.delete(dependency);
            edit(false);
          } }), dependency.id.value.trim() || "Unnamed step " + (state.steps.indexOf(dependency) + 1))));
      s.workLabel.hidden = s.kind.value !== "@work";
      s.up.disabled = i === 0;
      s.down.disabled = i === state.steps.length - 1;
    });
    try { preview.textContent = JSON.stringify(definition(), null, 2); preview.classList.remove("bad"); }
    catch (e) { preview.textContent = "Definition preview unavailable. " + e.message; preview.classList.add("bad"); }
  }
  function edit(relations = true) {
    revision++;
    validationRead++;
    alertBox(diag, "");
    setDraftDirty(form, true);
    refresh(relations);
  }
  function addStep(init = {}) {
    const kind = h("select", { class: "step-kind", onchange: () => { if (!input.value.trim() || input.dataset.auto) { input.value = kind.value === "echo" ? '{"text":""}' : "{}"; input.dataset.auto = "1"; } edit(); } },
      stepTypes.map((t) => h("option", { value: t, text: t === "workflow" ? "nested workflow" : t })), h("option", { value: "@work", text: "saved work (by ID)" }));
    if (init.action && !stepTypes.includes(init.action)) kind.append(h("option", { value: init.action, text: init.action }));
    const work = h("select", { class: "step-work", onchange: () => edit(false) }, works.map((w) => h("option", { value: w, text: w })));
    if (init.work_id && !works.includes(init.work_id)) work.append(h("option", { value: init.work_id, text: init.work_id }));
    const workLabel = h("label", {}, "Saved work", work);
    const input = h("textarea", { class: "step-input", rows: 2, oninput: () => { delete input.dataset.auto; edit(false); } });
    const s = { id: h("input", { class: "step-id", required: true, placeholder: "step id", oninput: () => edit() }), kind, work, workLabel,
      input, dependencies: new Set(), needs: h("div", { class: "needs" }), label: h("strong") };
    s.id.value = init.id || "step" + (state.steps.length + 1);
    kind.value = init.work_id ? "@work" : init.action || "echo";
    if (init.work_id) work.value = init.work_id;
    input.value = JSON.stringify(Object.hasOwn(init, "input") && init.input !== undefined ? init.input : Object.hasOwn(init, "params") && init.params !== undefined ? init.params : (kind.value === "echo" ? { text: "" } : {}));
    s.up = h("button", { type: "button", text: "Move up", onclick: () => move(s, -1) });
    s.down = h("button", { type: "button", text: "Move down", onclick: () => move(s, 1) });
    const row = h("fieldset", { class: "step" }, h("legend", {}, s.label),
      h("label", {}, "ID", s.id), h("label", {}, "Action", kind), workLabel,
      h("label", { class: "wide" }, "Input JSON", input), s.needs,
      h("div", { class: "row-actions" },
        s.up, s.down,
        h("button", { type: "button", class: "danger", text: "Remove step", onclick: () => {
          if (!confirm("Remove this step and its dependency links?")) return;
          const index = state.steps.indexOf(s);
          state.steps.splice(index, 1);
          for (const step of state.steps) step.dependencies.delete(s);
          row.remove();
          edit();
          (state.steps[index]?.id || state.steps.at(-1)?.id || $("wf-add-step")).focus();
        } })));
    s.row = row;
    state.steps.push(s); stepsBox.append(row);
    return s;
  }
  function move(s, d) {
    const i = state.steps.indexOf(s), j = i + d;
    if (j < 0 || j >= state.steps.length) return;
    const order = state.steps.slice();
    order.splice(i, 1);
    order.splice(j, 0, s);
    if (order.some((step, index) => [...step.dependencies].some((dependency) => order.indexOf(dependency) >= index))) {
      alertBox(diag, "This move would place a step before one it reads from. Change its dependencies first.");
      return;
    }
    state.steps = order;
    stepsBox.replaceChildren(...order.map((step) => step.row));
    edit();
    const button = d < 0 ? s.up : s.down;
    (button.disabled ? s.id : button).focus();
  }
  function load(example) {
    state.steps = []; stepsBox.replaceChildren();
    params.value = JSON.stringify(example.params || {});
    output.value = example.output === undefined ? "" : JSON.stringify(example.output);
    const earlier = new Map();
    for (const st of example.steps) {
      const step = addStep(st);
      for (const dependency of st.needs || []) step.dependencies.add(earlier.get(dependency));
      earlier.set(st.id, step);
    }
  }
  function fromRaw() {
    const d = parseField(raw, "", "advanced workflow JSON");
    const fields = (value, known, label) => {
      if (!value || typeof value !== "object" || Array.isArray(value) ||
          Object.keys(value).some((key) => !known.includes(key))) throw Error(label + " has unsupported fields or is not a JSON object.");
    };
    const wrapped = d && Object.hasOwn(d, "type");
    if (wrapped) {
      fields(d, ["type", "input"], "Definition");
      if (d.type !== "workflow") throw Error("Use a workflow definition in this editor.");
    }
    const inp = wrapped ? d.input : d;
    fields(inp, ["params", "steps", "output"], "Workflow");
    if (!Array.isArray(inp.steps)) throw Error("Workflow JSON needs a steps array.");
    const earlier = new Set();
    const steps = inp.steps.map((s, i) => {
      const label = "Step " + (i + 1);
      fields(s, ["id", "needs", "action"], label);
      if (typeof s.id !== "string" || !s.id.trim() || earlier.has(s.id)) throw Error(label + " needs a unique ID.");
      if (s.needs !== undefined && (!Array.isArray(s.needs) || new Set(s.needs).size !== s.needs.length ||
          s.needs.some((id) => !earlier.has(id)))) throw Error(label + " can only read from unique earlier step IDs.");
      earlier.add(s.id);
      if (s.action && Object.hasOwn(s.action, "work_id")) {
        fields(s.action, ["work_id", "params"], label + " action");
        if (typeof s.action.work_id !== "string" || !s.action.work_id) throw Error(label + " needs a saved work ID.");
        return { id: s.id, needs: s.needs, work_id: s.action.work_id, params: s.action.params };
      }
      fields(s.action, ["type", "input"], label + " action");
      if (typeof s.action.type !== "string" || !s.action.type || !Object.hasOwn(s.action, "input")) {
        throw Error(label + " needs an action type and input.");
      }
      return { id: s.id, needs: s.needs, action: s.action.type, input: s.action.input };
    });
    load({ params: inp.params, output: inp.output, steps });
    rawDirty = false;
    edit();
  }
  const onBuilder = () => {
    const route = parseHash();
    return workflowDraft === form && route.view === "workflows" && !route.id && route.query?.get("mode") === "new";
  };
  function readyDefinition() {
    if (rawDirty) throw Error("Apply the advanced JSON edits or reset them before continuing.");
    return definition();
  }
  for (const field of [idInput, params, output]) field.addEventListener("input", () => edit(false));
  raw.addEventListener("input", () => { rawDirty = true; edit(false); });
  const validate = async () => {
    const request = ++validationRead;
    alertBox(diag, "");
    try {
      const r = await F.call("validate", { definition: readyDefinition() });
      if (request === validationRead && onBuilder()) {
        alertBox(diag, `Valid: ${r.steps.length} step(s) would be registered as written.`, "ok");
      }
    } catch (error) {
      if (request === validationRead && onBuilder()) alertBox(diag, error.message);
    }
  };
  const create = h("button", { type: "button", id: "wf-create", class: "primary", text: "Create workflow", onclick: async () => {
    if (!onBuilder() || form.dataset.submitting || !idInput.reportValidity()) return;
    let d;
    try { d = readyDefinition(); } catch (error) { alertBox(writeDiag, error.message); return; }
    const current = revision, workId = idInput.value;
    form.dataset.submitting = "true";
    create.disabled = true;
    alertBox(writeDiag, "Creating " + workId + "…", "info");
    try {
      const w = await F.call("register", { work_id: workId, definition: d });
      if (revision === current) setDraftDirty(form, false);
      if (revision === current && onBuilder()) {
        workflowDraft = null;
        go("#/workflows/" + encodeURIComponent(w.id));
      } else {
        alertBox(writeDiag, "Forge registered " + w.id + ". Open it from the workflow library.", "ok");
      }
    } catch (error) {
      alertBox(writeDiag, error.status && error.status < 500
        ? error.message
        : "Creation was not confirmed. Check the workflow library for " + workId + " before trying again.");
    } finally {
      delete form.dataset.submitting;
      create.disabled = false;
    }
  } });
  function resetExample(example, message) {
    if (form.dataset.submitting || (dirtyDrafts.has(form) && !confirm(message))) return false;
    load(example);
    rawDirty = false;
    edit();
    raw.value = preview.textContent;
    alertBox(writeDiag, "");
    return true;
  }
  const initial = { params: { topic: "release notes" }, steps: [{ id: "step1", action: "echo", input: { text: "${/params/topic}" } }] };
  if (pluginDraft && stepTypes.includes(pluginDraft.type)) {
    addStep({ id: "step1", action: pluginDraft.type, input: pluginDraft.input });
    pluginDraft = null;
  } else load(initial);
  refresh();
  rawPanel.append(raw, h("div", { class: "row-actions" },
    h("button", { type: "button", text: "Apply JSON to builder", onclick: () => guarded(diag, async () => fromRaw()) }),
    h("button", { type: "button", text: "Reset JSON", onclick: () => {
      if (rawDirty && !confirm("Discard the unapplied JSON edits?")) return;
      raw.value = preview.textContent;
      rawDirty = false;
      edit(false);
      raw.focus();
    } })));
  const advanced = h("button", { type: "button", text: "Edit as JSON", "aria-controls": "wf-advanced", "aria-expanded": "false", onclick: () => {
    rawPanel.hidden = !rawPanel.hidden;
    advanced.setAttribute("aria-expanded", String(!rawPanel.hidden));
    if (!rawPanel.hidden) {
      if (!rawDirty) raw.value = preview.textContent;
      raw.focus();
    }
  } });
  form = h("section", { class: "card", id: "wf-builder" },
    h("h3", { text: "Workflow definition" }),
    h("p", { class: "hint" }, "Steps run in order. Use ", h("code", { text: "${/params/name}" }),
      " to read a parameter or ", h("code", { text: '{"$ref":"/steps/ID/output"}' }),
      " to read the output of a step selected under “Reads from”."),
    h("div", { class: "grid2" }, h("label", {}, "Workflow ID", idInput), h("label", {}, "Parameter defaults JSON", params)),
    stepsBox,
    h("div", { class: "row-actions" },
      h("button", { type: "button", id: "wf-add-step", text: "+ Add step", onclick: () => { const step = addStep(); edit(); step.id.focus(); } }),
      h("button", { type: "button", text: "Load example", onclick: () => resetExample(EXAMPLE, "Replace the current workflow draft with the example?") }),
      h("button", { type: "button", text: "Load Vela review example", onclick: () => resetExample(VELA_EXAMPLE, "Replace the current workflow draft with the Vela review example?") }),
      advanced),
    h("p", { class: "hint", text: "Vela choices are optional, require host and actor authorization, and send only the authored task and choices to the configured local service. Abstention stops the workflow; a human still decides the approval step. Do not include secrets." }),
    rawPanel,
    h("label", { class: "wide" }, "Output mapping JSON (optional)", output),
    h("details", {}, h("summary", { text: "Definition preview" }), preview),
    h("div", { class: "row-actions" },
      h("button", { type: "button", id: "wf-validate", text: "Validate", onclick: validate }), create,
      h("button", { type: "button", text: "Discard draft", onclick: () => {
        if (!resetExample(initial, "Discard this workflow draft?")) return;
        idInput.value = "";
        rawPanel.hidden = true;
        advanced.setAttribute("aria-expanded", "false");
        setDraftDirty(form, false);
        idInput.focus();
      } })),
    diag, writeDiag);
  return form;
}

async function workflowDetail(id, afterToggle = false) {
  const body = $("wf-body");
  const onDetail = () => {
    const current = parseHash();
    return current.view === "workflows" && current.id === id;
  };
  if (!onDetail()) return;
  const read = ++workflowDetailRead, generation = routeGeneration;
  const isCurrent = () => generation === routeGeneration && read === workflowDetailRead && onDetail();
  body.replaceChildren(h("p", { id: "wf-loading", role: "status", class: "hint", text: "Loading workflow…" }));
  let w;
  try { w = await F.call("work", { work_id: id }); }
  catch (error) {
    if (isCurrent()) {
      body.replaceChildren();
      const message = error.message || String(error);
      alertBox($("wf-alert"), afterToggle ? "The change was saved, but the workflow could not be reloaded: " + message : message);
      F.status("Failed / state may be stale: " + message);
    }
    return;
  }
  if (!isCurrent()) return;
  const d = w.definition;
  const runsBox = h("div", { id: "wf-recent" }, h("p", { class: "hint", text: "Loading recent runs…" }));
  const scheduleBox = h("div", { id: "wf-schedules" }, h("p", { class: "hint", text: "Loading schedules…" }));
  const diag = h("div");
  const downloadNotice = h("div");
  const download = h("button", { type: "button", text: "Download JSON", onclick: () => guarded(downloadNotice, async () => {
    const bundle = await F.call("definitions_export");
    const current = parseHash();
    if (!download.isConnected || current.view !== "workflows" || current.id !== id) return;
    const work = bundle?.format === "forge-definitions/v1" && Array.isArray(bundle.work)
      ? bundle.work.find((entry) => entry?.id === id) : null;
    if (!work) throw Error("This workflow is not available in your definitions export.");
    const data = JSON.stringify({ format: bundle.format, work: [work] }, null, 2) + "\n";
    const url = URL.createObjectURL(new Blob([data], { type: "application/json" }));
    const name = "workflow-" + id.replace(/[^A-Za-z0-9_.-]/g, "_").slice(0, 128) + ".json";
    h("a", { href: url, download: name }).click();
    setTimeout(() => URL.revokeObjectURL(url), 0);
  }) });
  const steps = (d.type === "workflow" ? d.input.steps || [] : []).map((s, i) => h("li", {},
    h("details", { class: "wf-step" }, h("summary", {},
      h("span", { class: "step-number", "aria-hidden": "true", text: String(i + 1).padStart(2, "0") }),
      h("strong", { text: s.id }), chip(s.action.work_id ? "Saved work" : s.action.type),
      h("small", { text: s.needs?.length ? "Reads from " + s.needs.join(", ") : "No step dependencies" })),
    s.action.work_id ? h("p", {}, "Saved work: ", h("code", { text: s.action.work_id })) : null,
    h("p", { class: "hint", text: s.action.work_id ? "Step parameters" : "Step input" }),
    pre(s.action.input ?? s.action.params ?? null))));
  const workflow = d.type === "workflow";
  const runDraft = workflowRunDrafts.get(id) ?? {
    params: JSON.stringify(d.input.params || {}, null, 2), key: newKey(),
    identityOpen: false, pending: false, uncertain: false, error: "",
  };
  workflowRunDrafts.set(id, runDraft);
  const paramsInput = h("textarea", { id: "run-params-json", rows: 4, text: runDraft.params,
    oninput: () => { runDraft.params = paramsInput.value; } });
  const keyInput = h("input", { id: "run-key", value: runDraft.key, size: 44,
    oninput: () => { runDraft.key = keyInput.value; } });
  const rotateKey = h("button", { type: "button", text: "New key", onclick: () => {
    if (runDraft.pending || !isCurrent() ||
        (runDraft.uncertain && !confirm("The previous request may already have started. Create a new key for a separate run?"))) return;
    keyInput.value = runDraft.key = newKey();
    runDraft.uncertain = false;
    runDraft.error = "";
    syncRun();
  } });
  const identity = h("details", { open: runDraft.identityOpen, ontoggle: () => {
    if (identity.isConnected) runDraft.identityOpen = identity.open;
  } },
    h("summary", { text: "Request identity" }),
    h("label", {}, "Request key (reuse after a lost response; a new key is a new run)", keyInput), rotateKey);
  const runButton = h("button", { type: "button", id: "wf-run", class: "primary", onclick: async () => {
    if (!isCurrent() || !w.enabled || runDraft.pending) return;
    runDraft.params = paramsInput.value;
    runDraft.key = keyInput.value;
    let params;
    try { params = F.parseJson(runDraft.params || "{}"); }
    catch (error) { runDraft.error = error.message; syncRun(); return; }
    runDraft.pending = true;
    runDraft.error = "";
    syncRun();
    try {
      const result = await F.call("run", { work_id: id, key: runDraft.key, params });
      if (typeof result?.run_id !== "string" || !result.run_id) throw Error("Forge returned no run ID.");
      workflowRunDrafts.delete(id);
      if (F.connected() && onDetail()) go("#/runs/" + encodeURIComponent(result.run_id));
    } catch (error) {
      runDraft.uncertain ||= !error.status || error.status >= 500;
      runDraft.error = error.message || String(error);
    } finally {
      runDraft.pending = false;
      // Refresh may have rendered a new form for this same in-flight request.
      runDraft.sync();
    }
  } });
  function syncRun() {
    const {pending, uncertain, error} = runDraft;
    paramsInput.readOnly = keyInput.readOnly = pending || uncertain;
    rotateKey.disabled = pending;
    runButton.disabled = pending || !w.enabled;
    runButton.textContent = pending ? "Starting…" : uncertain ? "Retry same request" : workflow ? "Run workflow" : "Run work";
    alertBox(diag, pending ? "Starting run…" : uncertain && error
      ? "Could not confirm the run. Retrying uses the same request key and parameters. " + error : error, pending ? "info" : "error");
  }
  runDraft.sync = syncRun;
  syncRun();
  const pendingToggle = pendingWorkflowToggles.get(id);
  const toggle = h("button", { type: "button", id: "wf-toggle", text: w.enabled ? "Disable" : "Enable",
    disabled: Boolean(pendingToggle), onclick: async () => {
      if (!isCurrent() || pendingWorkflowToggles.has(id)) return;
      // Keep the write pending across a refresh of the same workflow detail.
      const attempt = { button: toggle };
      pendingWorkflowToggles.set(id, attempt);
      toggle.disabled = true;
      try {
        await guarded(diag, async () => {
          await F.call("enable", { work_id: id, enabled: !w.enabled });
          if (onDetail()) await workflowDetail(id, true);
        });
      } finally {
        pendingWorkflowToggles.delete(id);
        attempt.button.disabled = false;
      }
    } });
  if (pendingToggle) pendingToggle.button = toggle;
  const runTitle = h("h3", { id: "wf-run-title", tabindex: "-1", text: "Run on demand" });
  const runHistory = "#/runs?work=" + encodeURIComponent(id);
  body.replaceChildren(
    workflowHeading(workflow ? "Automations / Workflow" : "Automations / Saved work", w.id,
      workflow ? "Inspect the definition, run it on demand, and follow the evidence." : "This saved work is not a multi-step workflow.",
      h("a", { class: "action-link", href: "#/workflows", text: "← Workflow library" }), workflow ? download : null),
    downloadNotice,
    h("div", { class: "wf-meta" }, chip(w.enabled ? "Enabled" : "Disabled"), h("span", { text: "Created " + when(w.created) }),
      workflow ? h("span", { text: `${steps.length} ${steps.length === 1 ? "step" : "steps"}` }) : chip(d.type)),
    h("div", { class: "wf-detail-grid" },
    workflow ? h("section", { class: "card", id: "wf-structure", "aria-labelledby": "wf-structure-title" },
      h("h3", { id: "wf-structure-title", text: "Workflow steps" }),
      h("p", { class: "hint", text: "Expand a step to inspect its full input. Definitions are immutable; register a new ID to make changes." }),
      h("ol", { class: "wf-chain" }, steps),
      h("p", {}, "Output: ", h("code", { text: Object.hasOwn(d.input, "output") ? JSON.stringify(d.input.output) : "last step's output" })),
      h("details", {}, h("summary", { text: "Complete definition JSON" }), pre(d))) : null,
    h("section", { class: "card wf-run-card", "aria-labelledby": "wf-run-title" },
      runTitle,
      h("label", { class: "wide" }, "Parameters JSON (overrides defaults shallowly)", paramsInput),
      identity,
      h("div", { class: "row-actions" }, runButton, toggle),
      diag)),
    ...(workflow ? [] : [h("section", { class: "card", "aria-labelledby": "wf-definition-title" },
      h("h3", { id: "wf-definition-title", text: "Definition" }),
      h("details", {}, h("summary", { text: "Complete definition JSON" }), pre(d)))]),
    h("section", { class: "card", "aria-labelledby": "wf-schedules-title" },
      h("div", { class: "wf-section-head" }, h("h3", { id: "wf-schedules-title", text: "Schedules" }),
        w.enabled ? h("a", { class: "action-link", href: "#/schedules?work=" + encodeURIComponent(id), text: "+ Add schedule" }) : null), scheduleBox),
    h("section", { class: "card", "aria-labelledby": "wf-recent-title" },
      h("div", { class: "wf-section-head" }, h("h3", { id: "wf-recent-title", text: "Recent runs" }),
        h("a", { href: runHistory, text: "View run history →" })), runsBox));
  // A library Run link opens review, not execution. Focus the heading rather
  // than an input so opening it on a phone does not summon the keyboard.
  if (workflow && w.enabled && isCurrent() && parseHash().query?.get("mode") === "run") runTitle.focus();
  async function hydrate(box, label, load) {
    try { box.replaceChildren(await load()); }
    catch (e) { alertBox(box, `${label} unavailable: ${e.message || e}`); }
  }
  await Promise.all([
    hydrate(runsBox, "Recent runs", async () => runTable((await F.call("runs", { work_id: id, limit: 10 })).runs)),
    hydrate(scheduleBox, "Schedules", async () => {
      const schedules = (await F.call("schedules")).filter((s) => s.context.work_id === id);
      return schedules.length ? h("ul", { class: "wf-schedule-list" }, schedules.map((s) => h("li", {},
        h("a", { href: "#/schedules/" + encodeURIComponent(s.schedule_name), text: s.schedule_name }), chip(s.status),
        h("code", { text: s.schedule }), h("small", { text: s.next_run ? "Next: " + iso(s.next_run) + " · " + (s.cron_timezone || "UTC") : "No upcoming tick" }))))
        : h("p", { class: "empty", text: "No schedules for this work." });
    }),
  ]);
}

// ------------------------------------------------------------------ runs
// A rejected call may have lost its response after admission. Keep its key
// for an explicit resubmission, including when the run detail is refreshed.
const retryAttempts = new Map();

function renderRetryButton(button, diag) {
  const attempt = retryAttempts.get(button.dataset.runId);
  button.disabled = Boolean(attempt?.pending);
  button.textContent = "Retry as new linked run";
  if (attempt?.pending) button.textContent = "Submitting retry…";
  if (attempt?.error) button.textContent = "Resubmit same retry";
  alertBox(diag, attempt?.error ? `${attempt.error} Resubmitting uses the same request key.` : "");
}

function retryButton(id, diag) {
  const showingRun = () => {
    const route = parseHash();
    return route.view === "runs" && route.id === id;
  };
  const button = h("button", { type: "button", id: "run-retry", "data-run-id": id, onclick: () => guarded(diag, async () => {
    const previous = retryAttempts.get(id);
    if (previous?.pending || !showingRun() || $("run-retry") !== button) return;
    const attempt = { key: previous?.key ?? newKey(), pending: true };
    retryAttempts.set(id, attempt);
    renderRetryButton(button, diag);
    let child;
    try {
      const result = await F.call("retry", { run_id: id, key: attempt.key });
      child = result?.run_id;
      if (typeof child !== "string" || !child || child === id) throw Error("The service returned no linked run ID.");
    } catch (error) {
      attempt.pending = false;
      attempt.error = error.message || String(error);
      const current = $("run-retry");
      if (showingRun() && current?.dataset.runId === id) renderRetryButton(current, $("run-retry-diag"));
      return;
    }
    retryAttempts.delete(id);
    if (showingRun()) go("#/runs/" + encodeURIComponent(child));
  }) });
  renderRetryButton(button, diag);
  return button;
}

function runTable(runs) {
  if (!runs.length) return h("p", { class: "empty", text: "No runs match." });
  return scrollTable("Run results", h("table", { class: "runs-table" },
    h("thead", {}, h("tr", {}, ["Run", "Status", "Work", "Type", "Created", "Result"].map((t) => h("th", { text: t })))),
    h("tbody", {}, runs.map((r) => h("tr", {},
      h("td", {}, h("a", { href: "#/runs/" + encodeURIComponent(r.run_id), text: r.run_id })),
      h("td", {}, chip(r.status)), h("td", { text: r.work_id }), h("td", { text: r.type || "-" }), h("td", { text: when(r.created) }),
      h("td", { text: r.failure ? (r.failure.location === "unknown" ? "failed (location unknown)" : "failed at " + (r.failure.step || "workflow") + ": " + brief(r.failure.reason, 80)) : brief(r.output) }))))));
}

async function runList(query) {
  const body = $("runs-body"), diag = $("runs-alert");
  const generation = routeGeneration, filters = query.toString();
  const showing = () => {
    const route = parseHash();
    return generation === routeGeneration && route.view === "runs" && !route.id && route.query.toString() === filters;
  };
  let nextSnapshot;
  try { nextSnapshot = snapshot || (await F.call("snapshot")); }
  catch (error) { if (showing()) throw error; return; }
  if (!showing()) return;
  snapshot = nextSnapshot;
  const requestedWork = query.get("work") || "";
  const workIds = new Set(snapshot.work.map((w) => w.id));
  if (requestedWork) workIds.add(requestedWork);
  const work = h("select", { name: "work", id: "runs-work" }, h("option", { value: "", text: "Any work" }), [...workIds].map((id) => h("option", { value: id, text: id })));
  const status = h("select", { name: "status", id: "runs-status" }, h("option", { value: "", text: "Any status" }), STATUSES.map((s) => h("option", { value: s, text: s })));
  const limit = h("input", { name: "limit", type: "number", min: 1, max: 100, value: query.get("limit") || 25 });
  work.value = requestedWork; status.value = query.get("status") || "";
  const results = h("div", { id: "runs-results" });
  const moreButton = h("button", { type: "button", id: "runs-more", hidden: true, "aria-disabled": "false",
    text: "Older runs", onclick: () => { if (nextBefore) return page(nextBefore); } });
  const more = h("div", {}, moreButton);
  const form = h("form", { id: "runs-filter", onsubmit: (e) => { e.preventDefault(); const q = new URLSearchParams(); if (work.value) q.set("work", work.value); if (status.value) q.set("status", status.value); if (limit.value) q.set("limit", limit.value); go("#/runs?" + q); } },
    h("label", {}, "Work", work), h("label", {}, "Status", status), h("label", {}, "Limit", limit), h("button", { text: "Search" }));
  body.replaceChildren(h("h2", { text: "Runs" }), h("p", { text: "Newest first. Choose a run to see each step's state, output and the reason for any failure." }), form, results, more);
  const params = { limit: Number(limit.value) || 25 };
  if (work.value) params.work_id = work.value;
  if (status.value) params.status = status.value;
  const all = [], seenRuns = new Set(), seenCursors = new Set();
  let nextBefore = null, paging = false, unreadableRecovery = false;
  async function page(before) {
    if (!showing() || paging || (before && seenCursors.has(before))) return;
    paging = true;
    if (before) {
      // Keep the same button focused. A native disabled button can drop focus.
      moreButton.setAttribute("aria-disabled", "true");
      moreButton.textContent = "Loading older runs…";
    }
    alertBox(diag, "");
    try {
      const r = await F.call("runs", before ? { ...params, before } : params);
      if (!showing()) return;
      if (before) seenCursors.add(before);
      for (const run of r.runs) {
        if (seenRuns.has(run.run_id)) continue;
        seenRuns.add(run.run_id);
        all.push(run);
      }
      nextBefore = r.next_before && !seenCursors.has(r.next_before) ? r.next_before : null;
      const recovery = params.status === "RECOVERY_REQUIRED";
      unreadableRecovery ||= recovery && r.unreadable > 0;
      const note = recovery && (r.coverage !== "complete" || unreadableRecovery)
        ? r.coverage === "unavailable" ? "This recovery page is unavailable." : "Recovery information is incomplete. More runs may need reconciliation."
        : "";
      const summary = h("p", { class: "hint", tabindex: "-1", text: `${all.length} run(s) shown · checked ${r.scanned} ${recovery ? "recovery candidates" : "admissions"} in this page` });
      results.replaceChildren(summary, note ? h("p", { class: "hint", text: note }) : "", all.length || !note ? runTable(all) : "");
      const focusSummary = !nextBefore && document.activeElement === moreButton;
      moreButton.hidden = !nextBefore;
      if (focusSummary) summary.focus();
    } catch (error) {
      if (showing()) alertBox(diag, error.message || String(error));
    } finally {
      paging = false;
      moreButton.setAttribute("aria-disabled", "false");
      moreButton.textContent = "Older runs";
    }
  }
  await page();
}

let runDetailRead = 0;

function checkpointTime(step) {
  if (!Number.isFinite(step.started_at) || !Number.isFinite(step.completed_at) || step.completed_at < step.started_at) return "—";
  const elapsed = step.completed_at - step.started_at;
  return elapsed < 1000 ? elapsed + " ms" : (elapsed / 1000).toFixed(3) + " s";
}

function runStepsTable(run, previousSteps) {
  const workflow = run.workflow;
  const authoredSteps = workflow && run.definition_matches_run === true ? run.definition?.input?.steps : null;
  const authored = Array.isArray(authoredSteps) ? new Map(authoredSteps.map((step) => [step.id, step.action])) : null;
  const steps = workflow ? workflow.steps : run.steps;
  const previousGroups = new Map(Array.from(previousSteps?.querySelectorAll("tbody") || [], (group) => [group.dataset.stepId, group]));
  return h("table", { id: "run-steps" },
    h("colgroup", {}, h("col", { class: "run-step-fit" }), h("col"), h("col", { class: "run-step-fit", span: "2" })),
    h("thead", {}, h("tr", {}, h("th", { scope: "col", text: "#" }), h("th", { scope: "col", text: workflow ? "Step" : "Native step" }),
      h("th", { scope: "col", text: workflow ? "State" : "Result" }),
      h("th", { scope: "col", class: "checkpoint-heading", text: "Checkpoint time" }))),
    steps.map((step, index) => {
      const nameId = "run-step-name-" + index;
      const key = String(workflow ? step.id : step.function_id);
      const previous = previousGroups.get(key);
      const action = authored?.get(step.id);
      const input = action?.input ?? action?.params;
      const failed = workflow ? step.state === "failed" : Boolean(step.error);
      const output = failed
        ? h("p", { class: "run-step-note danger", text: step.reason || step.error || "Failed. See native step checkpoints." })
        : stepOutput(run, step, previous);
      return h("tbody", { "data-step-id": key, class: failed ? "step-failed" : null },
        h("tr", { class: "run-step-summary" },
          h("td", { text: String(workflow ? step.index : step.function_id) }),
          h("th", { scope: "rowgroup", id: nameId }, h("strong", { text: workflow ? step.id : step.function_name })),
          h("td", {}, workflow ? chip(step.state.toUpperCase()) : failed ? "error" : "ok"),
          h("td", { class: "run-step-duration", text: checkpointTime(step) })),
        h("tr", { class: "run-step-evidence" },
          h("td", { colspan: "4", headers: nameId },
            workflow ? h("div", { class: "run-step-context" }, h("span", { class: "run-evidence-action", text: step.action }),
              step.needs?.length ? h("span", { class: "run-step-needs", text: "Reads from " + step.needs.join(", ") }) : null) : null,
            h("div", { class: "run-step-disclosures" },
              input !== undefined ? stepDisclosure(previous, "input", "Authored input", stepPayload(input, "input-value", "Authored input")) : null,
              h("div", { class: "run-evidence-output" }, output)))));
    }));
}

async function runDetail(id) {
  const body = $("runs-body");
  const diag = h("div", { id: "run-diag" });
  const onDetail = () => {
    const route = parseHash();
    return route.view === "runs" && route.id === id;
  };
  if (!onDetail()) return;
  const read = ++runDetailRead, generation = routeGeneration;
  const isCurrent = () => generation === routeGeneration && read === runDetailRead && onDetail();
  const poll = (delay) => {
    pollTimer = setTimeout(() => { if (isCurrent() && F.connected()) runDetail(id); }, delay);
  };
  const previousHead = $("run-head");
  const samePanel = previousHead?.dataset.runId === id;
  if (!samePanel) {
    stepPayloadObserver?.disconnect();
    body.replaceChildren(h("p", { role: "status", text: "Loading run…" }));
  }
  clearTimeout(pollTimer);
  let run;
  try {
    run = await F.call("inspect", { run_id: id });
  } catch (error) {
    if (isCurrent()) {
      if (!samePanel) body.replaceChildren();
      const message = samePanel ? "Could not refresh this run. Showing its last observed state." : "Could not open this run.";
      const retry = samePanel && ACTIVE.includes(previousHead.dataset.runStatus) &&
        error.status !== 401 && error.status !== 403;
      const notice = message + " " + error.message + (retry ? " Forge will retry automatically." : "");
      const alert = $("runs-alert");
      if (alert.textContent !== notice) alertBox(alert, notice);
      if (retry) poll(3000);
    }
    return;
  }
  if (!isCurrent()) return;
  alertBox($("runs-alert"), "");
  const previousIdentity = samePanel ? $("run-identity") : null;
  const focused = samePanel ? document.activeElement : null;
  const identityFocused = previousIdentity?.contains(focused);
  const visit = String(generation);
  const previousDisclosures = new Map(
    Array.from(samePanel && previousHead.dataset.runVisit === visit ? body.querySelectorAll("[data-run-disclosure]") : [],
      (panel) => [panel.dataset.runDisclosure, panel]));
  const focusedDisclosure = focused?.closest("[data-run-disclosure]");
  const disclosureScroll = [];
  let disclosureFocus = null;
  function runDisclosure(key, label, content, defaultOpen = false) {
    const previous = previousDisclosures.get(key);
    const summary = h("summary", { text: label });
    const previousContent = previous?.lastElementChild;
    if (previous && previous === focusedDisclosure) {
      disclosureFocus = focused === previousContent ? content : summary;
    }
    if (previous?.open && previousContent.tagName === "PRE") {
      disclosureScroll.push([content, previousContent.scrollTop, previousContent.scrollLeft]);
    }
    return h("details", { "data-run-disclosure": key, open: previous?.open ?? defaultOpen }, summary, content);
  }
  const runEvidence = (value, label) => pre(value, { role: "region", "aria-label": label, tabindex: "0" });
  const identity = h("details", { id: "run-identity", open: previousIdentity?.open },
    h("summary", { text: "Full run ID" }), h("code", { text: run.run_id }));
  const displayId = run.run_id.replace(/^forge-v1-(?=[a-f0-9]{64}$)/, "");
  const shortId = displayId.length > 20 ? displayId.slice(0, 8) + "…" + displayId.slice(-8) : displayId;
  const refreshRun = h("button", { type: "button", id: "run-refresh", text: "Refresh", onclick: () => runDetail(id) });
  const retryDiag = run.actions.retry ? h("div", { id: "run-retry-diag" }) : null;
  const wf = run.workflow;
  const workflowInputsNotice = !(wf || run.type === "workflow") ? ""
    : run.definition_matches_run !== true ? "Historical authored inputs are unavailable. Forge could not verify the workflow definition used by this run."
    : run.definition?.summary === true ? "The authored inputs exceed this view’s preview limit." : "";
  const header = h("div", { class: "card run-head", id: "run-head", "data-run-id": id, "data-run-visit": visit, "data-run-status": run.status },
    h("h2", {}, "Run ", h("code", { text: shortId })),
    h("div", { class: "run-meta" }, chip(run.status), h("a", { href: (run.type === "workflow" ? "#/workflows/" : "#/runs?work=") + encodeURIComponent(run.work_id), text: run.work_id }),
      h("span", { text: `${run.type} · created ${when(run.created)}` })),
    identity,
    run.parent ? h("p", {}, "Retry of ", h("a", { href: "#/runs/" + encodeURIComponent(run.parent), text: run.parent })) : "",
    run.diagnostic ? h("p", { class: "alert warn", text: run.diagnostic }) : "",
    wf && wf.failure ? failureBanner(wf.failure, run.run_id) : "");
  const actions = h("div", { class: "row-actions" },
    run.actions.cancel ? h("button", { type: "button", id: "run-cancel", class: "danger", text: "Cancel run", onclick: () => guarded(diag, async () => { await F.call("cancel", { run_id: id }); await runDetail(id); }) }) : "",
    retryDiag ? retryButton(id, retryDiag) : "",
    run.actions.reconcile ? h("button", { type: "button", id: "run-reconcile-jump", text: "Reconcile unknown effect",
      onclick: () => $("reconcile-panel")?.focus() }) : "",
    refreshRun);
  const previousSteps = body.querySelector("#run-steps")?.parentElement;
  const sameRun = previousSteps?.dataset.runId === id;
  const stepsScroll = sameRun ? previousSteps.scrollLeft : 0;
  const stepFocus = sameRun && previousSteps.contains(focused) ? focused : null;
  const focusStepId = stepFocus?.closest("tbody")?.dataset.stepId;
  const stepControl = stepFocus?.dataset.stepControl;
  const payloadScroll = stepFocus?.scrollTop;
  const completeScroll = sameRun ? [...previousSteps.querySelectorAll('[data-step-control="output-value"]')]
    .filter((pane) => loadedStepOutputs.has(pane) && pane.closest("details").open)
    .map((pane) => [pane, pane.scrollTop, pane.scrollLeft]) : [];
  const approvalFocus = focused?.closest("#run-approvals");
  const focusedTop = identityFocused || stepFocus || approvalFocus || focusedDisclosure ? focused.getBoundingClientRect().top : null;
  stepPayloadObserver?.disconnect();
  const steps = runStepsTable(run, sameRun ? previousSteps : null);
  const finalOutput = run.type === "workflow" && run.output ? run.output.output : run.output;
  const stepsRegion = scrollTable("Run steps", steps);
  stepsRegion.setAttribute("aria-describedby", "run-checkpoint-coverage");
  stepsRegion.dataset.runId = id;
  body.replaceChildren(
    h("p", {}, h("a", { href: "#/runs", text: "← All runs" })),
    header, actions, retryDiag || "", diag,
    h("h3", { text: "Steps" }),
    h("p", { class: "hint run-checkpoint-coverage", id: "run-checkpoint-coverage",
      text: "Checkpoint time uses recorded start and end timestamps and may omit waits. A dash means timing is unavailable. Per-step attempt counts are unavailable." }),
    ...(workflowInputsNotice ? [h("p", { class: "hint", text: workflowInputsNotice })] : []),
    stepsRegion,
    h("h3", { text: "Final output" }), finalOutput === null || finalOutput === undefined ? h("p", { class: "empty", text: ACTIVE.includes(run.status) ? "Not finished yet." : "No published output." }) : pre(finalOutput, { role: "region", "aria-label": "Final output", tabindex: "0" }),
    runDisclosure("parameters", "Parameters", runEvidence(run.params, "Run parameters")),
    run.effects && run.effects.length ? runDisclosure("effects", "External effects", runEvidence(run.effects, "External effects"), true) : "",
    runDisclosure("audit", "Audit log", h("ul", {}, (run.logs || []).map((l) => h("li", { text: `${when(l.created)} · ${l.actor} · ${l.action}${l.detail ? " · " + l.detail : ""}` })))),
    runDisclosure("checkpoints", "Native step checkpoints", runEvidence(run.steps, "Native step checkpoints")));
  watchStepPayloads(steps);
  stepsRegion.scrollLeft = stepsScroll;
  for (const [pane, top, left] of completeScroll) {
    if (!steps.contains(pane)) continue;
    pane.scrollTop = top;
    pane.scrollLeft = left;
  }
  for (const [pane, top, left] of disclosureScroll) {
    pane.scrollTop = top;
    pane.scrollLeft = left;
  }
  let restoreFocus = identityFocused ? identity.querySelector("summary") : disclosureFocus;
  let clampedDisclosureScroll;
  if (stepFocus) {
    const group = [...steps.tBodies].find((group) => group.dataset.stepId === focusStepId);
    const control = stepControl && group?.querySelector(`[data-step-control="${stepControl}"]`);
    restoreFocus = (loadedStepOutputs.has(stepFocus) && control !== stepFocus ? group?.querySelector('[data-step-control="output"]') : control)
      || group?.querySelector("summary") || stepsRegion;
  }
  if (restoreFocus) {
    restoreFocus.focus({ preventScroll: true });
    if (stepControl && restoreFocus.tagName === "PRE") restoreFocus.scrollTop = payloadScroll;
    if (focusedTop !== null) {
      const shift = restoreFocus.getBoundingClientRect().top - focusedTop;
      const target = window.scrollY + shift;
      window.scrollBy(0, shift);
      if (restoreFocus === disclosureFocus && target - window.scrollY > 1) clampedDisclosureScroll = window.scrollY;
    }
  } else if (focused?.id && actions.querySelector("#" + CSS.escape(focused.id))) {
    $(focused.id).focus({ preventScroll: true });
  }
  if (F.runExtras) {
    await F.runExtras(run, body, diag, isCurrent);
    // The shorter view can clamp scrolling until the lower run panels are mounted.
    if (clampedDisclosureScroll !== undefined && isCurrent() &&
        document.activeElement === disclosureFocus && window.scrollY === clampedDisclosureScroll) {
      window.scrollBy(0, disclosureFocus.getBoundingClientRect().top - focusedTop);
    }
    if (approvalFocus && isCurrent() && focused.isConnected && document.activeElement === document.body) {
      focused.focus({ preventScroll: true });
      window.scrollBy(0, focused.getBoundingClientRect().top - focusedTop);
    }
  }
  if (ACTIVE.includes(run.status) && isCurrent()) poll(1500);
}
// A located failure names its step; an unlocatable one says so and points at
// the raw native checkpoints and audit instead of guessing a step.
function failureBanner(f, runId) {
  if (f.location === "unknown") return h("div", { class: "alert error", id: "run-failure", role: "alert" },
    h("strong", { text: "Failed: " }), f.reason,
    (f.unverified_refusals || []).length ? h("ul", {}, f.unverified_refusals.map((d) => h("li", { text: "Unverified refusal (not located): " + d }))) : "",
    h("p", { class: "hint", text: "See “Native step checkpoints” and “Audit log” below." }));
  return h("div", { class: "alert error", id: "run-failure", role: "alert" }, h("strong", { text: "Failed at step " + (f.step || "(workflow)") + ": " }), f.reason,
    f.contradicted ? h("p", { class: "hint", text: "Other native evidence conflicts with this stop; see “Native step checkpoints” and “Audit log” below, or soulsteads-forge runs show " + runId + " --json." }) : "");
}
function stepDisclosure(previous, kind, label, ...children) {
  return h("details", { open: previous?.querySelector(`[data-step-control="${kind}"]`)?.parentElement.open,
    ontoggle: (event) => event.currentTarget.querySelectorAll("pre[data-step-control]").forEach(updateStepPayloadFocus) },
    h("summary", { "data-step-control": kind, text: label }), ...children);
}

function stepPayload(value, control, label) {
  return pre(value, { tabindex: "-1", role: "region", "aria-label": label, "data-step-control": control });
}

function updateStepPayloadFocus(payload) {
  const overflowing = payload.closest("details")?.open && payload.clientHeight > 0 &&
    payload.scrollHeight > payload.clientHeight + 1;
  payload.tabIndex = overflowing ? 0 : -1;
}

function watchStepPayloads(root) {
  if (typeof ResizeObserver !== "function") return;
  stepPayloadObserver ??= new ResizeObserver((entries) => entries.forEach(({ target }) => updateStepPayloadFocus(target)));
  for (const payload of root.querySelectorAll("pre[data-step-control]")) {
    updateStepPayloadFocus(payload);
    stepPayloadObserver.observe(payload);
  }
}

const loadedStepOutputs = new WeakMap();

function stepOutput(run, step, previous) {
  const output = step.output;
  const published = run.workflow ? run.output?.steps?.[step.id]?.output : undefined;
  if (output == null) {
    const waiting = step.state === "running" || step.state === "pending";
    if (published === null) return h("p", { class: "run-step-note" }, "Output ", h("code", { text: "null" }));
    return h("p", { class: "hint run-step-note", text: step.note || (waiting ? "Awaiting output" : "No recorded output") });
  }
  const preview = output.summary === true && typeof output.preview === "string" &&
    Number.isFinite(output.bytes) && output.bytes > 2048 && Object.keys(output).length === 3 &&
    (published === undefined || JSON.stringify(published) !== JSON.stringify(output));
  if (preview) {
    const checkpoint = run.workflow
      ? run.steps.find((native) => native.function_name === "forge.flow.root/step:" + step.id && step.native_steps.includes(native.function_id))
      : step;
    const checkpointId = checkpoint?.function_id;
    const previewLabel = "Output preview", completeLabel = "Complete output";
    if (published !== undefined || checkpointId != null) {
      // The published output is authoritative for a nested workflow.
      const source = published !== undefined ? "published" : String(checkpointId);
      let loadPanel = previous?.querySelector("[data-output-source]");
      const priorPane = loadPanel?.querySelector('[data-step-control="output-value"]');
      if (loadPanel && loadPanel.getAttribute("data-output-source") !== source) {
        // Carry the loaded pane across publication only when the full displayed JSON agrees.
        const priorExact = loadedStepOutputs.get(priorPane);
        if (published !== undefined && priorExact !== undefined &&
            !hasInexactReadbackNumber(priorExact) && !hasInexactReadbackNumber(published) &&
            JSON.stringify(priorExact) === JSON.stringify(published)) {
          loadPanel.setAttribute("data-output-source", source);
        } else {
          loadPanel = null;
        }
      }
      if (!loadPanel) {
        const previewPane = stepPayload(output.preview, "output-preview", previewLabel);
        const detail = h("div");
        const load = h("button", { type: "button", "data-step-control": "load-output", text: "Load complete", onclick: async () => {
          if (load.getAttribute("aria-disabled") === "true") return;
          load.setAttribute("aria-disabled", "true");
          const loaded = await guarded(detail, async () => {
            detail.replaceChildren(h("p", { class: "hint run-step-note", role: "status", text: "Loading output…" }));
            const exact = published !== undefined ? published
              : (await F.call("inspect", { run_id: run.run_id, step_id: checkpointId })).step?.output;
            if (exact === undefined || (published === undefined && exact === null)) {
              throw new Error("Complete step output is unavailable.");
            }
            const summary = loadPanel.closest("details").querySelector("summary");
            const restoreFocus = document.activeElement === load;
            const payload = stepPayload(exact, "output-value", completeLabel);
            loadedStepOutputs.set(payload, exact);
            stepPayloadObserver?.unobserve(previewPane);
            loadPanel.replaceChildren(payload);
            summary.textContent = completeLabel;
            const route = parseHash();
            if (loadPanel.isConnected && route.view === "runs" && route.id === run.run_id) {
              watchStepPayloads(loadPanel);
              if (restoreFocus) (payload.tabIndex === 0 ? payload : summary).focus();
            }
            return true;
          });
          if (!loaded) load.removeAttribute("aria-disabled");
        } });
        loadPanel = h("div", { "data-output-source": source }, previewPane, load, detail);
      } else {
        const previewPane = loadPanel.querySelector('[data-step-control="output-preview"]');
        if (previewPane && previewPane.textContent !== output.preview) previewPane.textContent = output.preview;
      }
      const label = loadPanel.querySelector('[data-step-control="output-value"]') ? completeLabel : previewLabel;
      return stepDisclosure(previous, "output", label, loadPanel);
    }
    return stepDisclosure(previous, "output", previewLabel, stepPayload(output.preview, "output-preview", previewLabel),
      h("p", { class: "hint run-step-note", text: "Complete step output is unavailable." }));
  }
  const structured = typeof output === "object";
  const text = structured ? null : String(output);
  const decision = step.action === "approval" && typeof output.decision === "string" ? " · " + brief(output.decision, 24) : "";
  if (text !== null && text.length <= 48 && !text.includes("\n")) {
    return h("p", { class: "run-step-note" }, "Output ", h("code", { text: text || '""' }));
  }
  return stepDisclosure(previous, "output", "Output" + decision, stepPayload(output, "output-value", "Output"));
}

// ------------------------------------------------------------------ schedules
// Schedules are native DBOS schedules: DBOS fires each due tick and Forge admits
// one run per tick. The handoff (native firing) and the run's own outcome are
// shown separately; a definition is immutable, so "editing" creates a replacement.
const OUTCOME_CLASS = { succeeded: "SUCCESS", failed: "ERROR", cancelled: "CANCELLED", running: "PENDING", handoff_pending: "ENQUEUED", not_admitted: "ERROR" };
const outcomeChip = (o) => h("span", { class: "chip st-" + String(OUTCOME_CLASS[o] || "").toLowerCase(), text: o || "-" });
// Ticks keep their explicit offset: schedule-zone wall time for upcoming ticks, UTC for fired ones.
const iso = (t) => (t ? String(t).replace("T", " ") : "-");
function timeValue(value) {
  if (!value) return "—";
  const [date, clock] = value.split("T");
  return h("time", { datetime: value, title: value },
    h("span", { text: date }), " ", h("span", { text: clock?.slice(0, 8) }));
}

let scheduleListRead = 0, scheduleDetailRead = 0, displayedScheduleQuery;
const scheduleWrites = new Set(), scheduleNeedsReadback = new Map();
const scheduleDrafts = new Map();
function scheduleDraftKey(query) {
  const key = new URLSearchParams(query);
  key.delete("tag");
  key.sort();
  return key.toString();
}
function retireScheduleForm(body) {
  const form = $("sc-create");
  if (form) body.replaceChildren(...[...body.children].filter((node) => node !== form));
}
async function scheduleList(query, preserveDraft = false) {
  const requestedQuery = query.toString();
  const onList = () => {
    const route = parseHash();
    return route.view === "schedules" && !route.id && route.query.toString() === requestedQuery;
  };
  if (!onList()) return;
  const read = ++scheduleListRead, generation = routeGeneration;
  const isCurrent = () => generation === routeGeneration && read === scheduleListRead && onList();
  const body = $("sc-body");
  const sameQuery = displayedScheduleQuery === requestedQuery;
  const priorReadback = new Map(scheduleNeedsReadback);
  if (!sameQuery) retireScheduleForm(body);
  const tagFilter = query.get("tag") || "";
  const requestedWork = query.get("work");
  let nextSnapshot, list, stats, exactWork;
  try {
    nextSnapshot = await F.call("snapshot");
    if (!isCurrent()) return;
    list = tagFilter ? await F.call("schedules", { tag: tagFilter }) : nextSnapshot.schedules;
    if (!isCurrent()) return;
    stats = Object.fromEntries(((await F.call("schedule_stats")).schedules || []).map((x) => [x.schedule_name, x]));
    if (!isCurrent()) return;
    if (requestedWork && !nextSnapshot.work.some((w) => w.id === requestedWork)) {
      // The snapshot is capped; a workflow deep link can reach an older ID.
      try { exactWork = await F.call("work", { work_id: requestedWork }); }
      catch { /* Keep the schedule list usable and show the unavailable selection in the form. */ }
    }
  } catch (error) {
    if (isCurrent()) {
      const message = error.message || String(error);
      const outcomes = [...scheduleNeedsReadback.values()].map((op) => op.uncertain
        ? `${op.label} not confirmed for ${op.name}.` : `Forge acknowledged ${op.label.toLowerCase()} for ${op.name}.`);
      alertBox($("sc-alert"), outcomes.length
        ? `${outcomes.join(" ")} The list could not refresh. Refresh before trying again; no retry was sent. ${message}`
        : message);
      F.status("Failed / state may be stale: " + message);
    }
    return;
  }
  if (!isCurrent()) return;
  const key = scheduleDraftKey(query);
  const keepDraft = scheduleDrafts.get(key) || (preserveDraft && sameQuery ? $("sc-create") : null);
  const active = document.activeElement;
  const draftFocus = active && keepDraft?.contains(active) ? active : null;
  const previousResults = sameQuery ? $("sc-table")?.parentElement : null;
  const resultsOffset = previousResults?.scrollLeft || 0;
  const searchValue = sameQuery ? $("sc-search")?.value || "" : "";
  const statusValue = sameQuery ? $("sc-status-filter")?.value || "" : "";
  const confirmations = [];
  let allVerified = true;
  for (const [name, op] of priorReadback) {
    if (scheduleNeedsReadback.get(name) !== op) continue;
    scheduleNeedsReadback.delete(name);
    const observed = nextSnapshot.schedules.find((s) => s.schedule_name === name);
    if (op.uncertain) {
      allVerified = false;
      confirmations.push(`${op.label} not confirmed for ${name}. ${observed ? `Current state: ${observed.status}.` : "Not present in the current snapshot."} No retry was sent.`);
      continue;
    }
    const confirmed = observed?.status === op.expected;
    allVerified &&= confirmed;
    confirmations.push(confirmed ? `${op.label} verified for ${name}.`
      : `Could not verify the change to ${name}. The list shows the latest state from Forge.`);
  }
  if (confirmations.length) alertBox($("sc-alert"), confirmations.join(" "), allVerified ? "ok" : "error");
  const rowAction = (s) => {
    const action = s.status === "ACTIVE" && s.actions?.pause === true ? "pause"
      : s.status === "PAUSED" && s.actions?.resume === true ? "resume" : null;
    if (!action) return "—";
    const name = s.schedule_name, label = action === "pause" ? "Pause" : "Resume";
    const button = h("button", { type: "button", text: label, "aria-label": `${label} schedule ${name}`,
      disabled: scheduleWrites.has(name) || scheduleNeedsReadback.has(name), onclick: async () => {
        if (!isCurrent() || scheduleWrites.has(name) || scheduleNeedsReadback.has(name)) return;
        const operation = { name, label, expected: action === "pause" ? "PAUSED" : "ACTIVE" };
        scheduleWrites.add(name);
        button.disabled = true;
        alertBox($("sc-alert"), `${label} requested for ${name}.`, "info");
        try {
          await F.call("schedule_action", { name, action });
        } catch (_) {
          operation.uncertain = true;
        } finally {
          scheduleNeedsReadback.set(name, operation);
          scheduleWrites.delete(name);
        }
        // A newer read may have started before this write settled. Only a read
        // started after settlement can confirm it, even when other rows changed.
        const route = parseHash();
        if (F.connected() && route.view === "schedules" && !route.id) {
          if (operation.uncertain) alertBox($("sc-alert"), `${label} not confirmed for ${name}. Reading current state; no retry was sent.`, "warn");
          await scheduleList(route.query, true);
        }
      } });
    return button;
  };
  const allTags = [...new Set(nextSnapshot.schedules.flatMap((s) => s.tags || []))].sort();
  const rows = list.map((s) => h("tr", { "data-schedule": s.schedule_name },
    h("td", {}, h("a", { href: "#/schedules/" + encodeURIComponent(s.schedule_name), text: s.schedule_name })),
    h("td", {}, chip(s.status)),
    h("td", { class: "schedule-clock" }, s.next_run ? timeValue(s.next_run) : "not firing"),
    h("td", {}, h("a", { href: "#/workflows/" + encodeURIComponent(s.context.work_id), text: s.context.work_id })),
    h("td", { class: "schedule-expression" }, h("code", { text: s.schedule }), h("small", { text: s.cron_timezone || "UTC" })),
    h("td", { class: "schedule-clock" }, timeValue(s.last_fired_at)),
    h("td", {}, (s.tags || []).length ? (s.tags || []).map((t) => h("a", { class: "chip", href: "#/schedules?tag=" + encodeURIComponent(t), text: t })) : "-"),
    h("td", { class: "stat-ok", text: String(stats[s.schedule_name]?.succeeded ?? 0) }),
    h("td", { class: "stat-bad", text: String(stats[s.schedule_name]?.failed ?? 0) }),
    h("td", { text: String((stats[s.schedule_name]?.cancelled ?? 0) + (stats[s.schedule_name]?.running ?? 0)) }),
    h("td", {}, stats[s.schedule_name]?.last_run_id ? h("a", { href: "#/runs/" + encodeURIComponent(stats[s.schedule_name].last_run_id), text: stats[s.schedule_name].last_outcome || "run" }) : "-"),
    h("td", {}, rowAction(s))));
  const search = h("input", { id: "sc-search", type: "search", maxlength: 160, "aria-label": "Search schedules", placeholder: "Name, work or tag" });
  search.value = searchValue;
  const statuses = [...new Set(["ACTIVE", "PAUSED", ...list.map((s) => s.status)])].filter(Boolean).sort();
  const status = h("select", { id: "sc-status-filter", "aria-label": "Filter schedules by status" },
    h("option", { value: "", text: "All statuses" }), statuses.map((state) => h("option", { value: state, text: state })));
  status.value = statuses.includes(statusValue) ? statusValue : "";
  const count = h("span", { class: "hint", role: "status" });
  const empty = h("p", { id: "sc-empty", class: "empty", text: "No schedules match these filters." });
  const applyFilters = () => {
    const term = search.value.slice(0, 160).trim().toLowerCase();
    let visible = 0;
    rows.forEach((row, i) => {
      const s = list[i];
      row.hidden = (status.value !== "" && s.status !== status.value) ||
        ![s.schedule_name, s.context.work_id, ...(s.tags || [])].some((value) => String(value).toLowerCase().includes(term));
      if (!row.hidden) visible++;
    });
    count.textContent = `Showing ${visible} of ${list.length} schedules`;
    empty.hidden = visible > 0 || !list.length;
  };
  search.addEventListener("input", applyFilters);
  status.addEventListener("change", applyFilters);
  applyFilters();
  snapshot = nextSnapshot;
  const form = keepDraft || scheduleForm(query, exactWork);
  const hasScheduleFilters = nextSnapshot.schedules.length || tagFilter;
  const scheduleResults = list.length ? scrollTable("Schedule results", h("table", { id: "sc-table" },
    h("thead", {}, h("tr", {}, ["Schedule", "Status", "Next due", "Work", "Timing", "Last fired (UTC)", "Tags", "Succeeded", "Failed", "Other", "Last run", "Actions"]
      .map((text) => h("th", { scope: "col", text })))), h("tbody", {}, rows))) : null;
  body.replaceChildren(
    h("header", { class: "wf-heading" }, h("h2", { text: "Schedules" }),
      h("button", { type: "button", class: "primary", text: "New schedule", onclick: () => form.focus() })),
    h("p", { text: "Schedules follow their selected time zone. Forge skips ticks missed while paused or offline." }),
    hasScheduleFilters ? h("div", { class: "row-actions", id: "sc-filter" }, h("label", {}, "Search schedules", search),
      h("label", {}, "Status", status), h("label", {}, "Filter by tag ", h("select", { id: "sc-tag-filter", onchange: (e) => go("#/schedules" + (e.target.value ? "?tag=" + encodeURIComponent(e.target.value) : "")) },
      [h("option", { value: "", text: "all schedules" }), ...allTags.map((t) => h("option", { value: t, text: t, selected: t === tagFilter }))])), count) : "",
    list.length ? h("p", { class: "hint", text: "Succeeded, failed and other counts cover each schedule's most recent occurrences (up to 100)." }) : "",
    scheduleResults || h("p", { class: "empty", text: tagFilter ? "No schedules have this tag." : "No schedules yet." }),
    empty, form);
  if (scheduleResults) {
    scheduleResults.scrollLeft = resultsOffset;
    if (previousResults && previousResults === active) scheduleResults.focus({ preventScroll: true });
  }
  draftFocus?.focus({ preventScroll: true });
  displayedScheduleQuery = requestedQuery;
  if (pendingScheduleEntryFocus) {
    const openingFocus = pendingScheduleEntryFocus;
    pendingScheduleEntryFocus = null;
    // A delayed read must not move focus after the operator has moved on.
    if (active === openingFocus || active === document.body) ($("sc-name") || form).focus();
  }
}

function scheduleTimingPreview(cron, tz, target, count) {
  let generation = 0;
  const invalidate = () => {
    generation++;
    target.replaceChildren();
  };
  cron.addEventListener("input", invalidate);
  tz.addEventListener("input", invalidate);
  const check = async () => {
    invalidate();
    const request = generation;
    try {
      const p = await F.call("schedule_preview", {
        cron: cron.value, tz: tz.value, ...(count === undefined ? {} : { count }),
      });
      if (request !== generation) return;
      const offset = (tick) => tick.local.slice(-6);
      const offsetChanges = p.upcoming.some((tick) => offset(tick) !== offset(p.upcoming[0]));
      target.replaceChildren(h("div", { class: "alert ok", role: "status" },
        h("h4", { text: "Timing preview" }),
        h("p", {}, h("strong", { text: "Valid expression " }), h("code", { text: p.schedule }), " in ", h("strong", { text: p.cron_timezone })),
        h("p", { text: "Next due ticks. Check Occurrence history after the scheduled time to verify execution." }),
        offsetChanges ? h("p", { text: "The UTC offset changes within this preview. The schedule follows its local clock." }) : null,
        h("ol", { class: "schedule-preview-ticks" }, p.upcoming.map((tick) => h("li", {},
          h("span", {}, h("small", { text: "Schedule time" }), h("time", { datetime: tick.local, title: tick.local, text: iso(tick.local) })),
          h("span", {}, h("small", { text: "UTC" }), h("time", { datetime: tick.utc, title: tick.utc, text: iso(tick.utc).replace(/\+00:00$/, "") })))))));
    } catch (error) {
      if (request === generation) alertBox(target, error.message || String(error));
    }
  };
  return { check, invalidate };
}

function presetCron(mode, minute, clock, day) {
  if (mode === "hourly") return minute === "" ? "" : Number(minute) + " * * * *";
  if (!clock) return "";
  const [hour, minutes] = clock.split(":").map(Number);
  const weekday = mode === "weekly" ? day : mode === "weekdays" ? "MON-FRI" : "*";
  return `${minutes} ${hour} * * ${weekday}`;
}

function schedulePresetFields(cron, requested, invalidate) {
  const modes = [["hourly", "Every hour"], ["daily", "Every day"], ["weekdays", "Monday to Friday"],
    ["weekly", "Every week"], ["advanced", "Advanced cron"]];
  const repeat = h("select", { id: "sc-repeat" }, modes.map(([value, label]) => h("option", { value, text: label })));
  repeat.value = requested ? "advanced" : "hourly";
  const minute = h("input", { id: "sc-minutes", type: "number", min: 0, max: 59, step: 1, value: 0, required: true });
  const clock = h("input", { id: "sc-time", type: "time", value: "09:00", required: true });
  const weekdays = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
  const day = h("select", { id: "sc-weekday" }, weekdays.map((label, index) => h("option", { value: index, text: label })));
  day.value = "1";
  const minuteLabel = h("label", {}, "Minute past the hour", minute);
  const clockLabel = h("label", {}, "Time of day", clock);
  const dayLabel = h("label", {}, "Day of week", day);
  const cronLabel = h("label", {}, "Cron expression", cron,
    h("small", { text: "Enter five fields, or six with seconds first." }));
  let mode = repeat.value, advancedCron = requested;
  function update() {
    if (mode === "advanced" && repeat.value !== mode) advancedCron = cron.value;
    const switching = mode !== repeat.value;
    mode = repeat.value;
    minuteLabel.hidden = mode !== "hourly";
    clockLabel.hidden = mode === "hourly" || mode === "advanced";
    dayLabel.hidden = mode !== "weekly";
    cronLabel.hidden = mode !== "advanced";
    if (mode !== "advanced") cron.value = presetCron(mode, minute.value, clock.value, day.value);
    else if (switching && advancedCron !== null) cron.value = advancedCron;
    invalidate();
  }
  repeat.addEventListener("change", update);
  for (const field of [minute, clock, day]) field.addEventListener("input", update);
  update();
  return {
    fields: h("div", { class: "row-actions schedule-timing-fields" },
      h("label", {}, "Repeat", repeat), minuteLabel, clockLabel, dayLabel, cronLabel),
    controls: [repeat, minute, clock, day],
    valid: () => (mode === "hourly" ? minute : mode === "advanced" ? cron : clock).reportValidity(),
  };
}

function hasInexactReadbackNumber(value) {
  if (typeof value === "number") {
    return !Number.isFinite(value) || Object.is(value, -0) || (Number.isInteger(value) && !Number.isSafeInteger(value));
  }
  return value !== null && typeof value === "object" && Object.values(value).some(hasInexactReadbackNumber);
}

function compareScheduleIntent(saved, requested, timing) {
  const jsonKey = (value) => JSON.stringify(value, (_key, item) => {
    if (!item || typeof item !== "object" || Array.isArray(item)) return item;
    return Object.fromEntries(Object.keys(item).sort().map((key) => [key, item[key]]));
  });
  const tagsKey = (tags) => JSON.stringify([...new Set(tags.map((tag) => tag.trim().toLowerCase()))].sort());
  const exactParams = !hasInexactReadbackNumber(saved.params);
  const differences = [
    saved.context.work_id !== requested.work_id && "work",
    saved.schedule !== timing.schedule && "cron",
    saved.cron_timezone !== timing.cron_timezone && "time zone",
    exactParams && jsonKey(saved.params) !== jsonKey(requested.params) && "parameters",
    tagsKey(saved.tags) !== tagsKey(requested.tags) && "tags",
    (saved.status !== "ACTIVE" || saved.pending_edit) && "state",
  ].filter(Boolean);
  return { differences, exactParams };
}

function scheduleForm(query, exactWork) {
  const key = scheduleDraftKey(query);
  const heading = query.get("replace") ? "Create replacement for " + query.get("replace") : "New schedule";
  const diag = h("div", { id: "sc-form-diag" });
  const previewBox = h("div", { id: "sc-preview" });
  const name = h("input", { id: "sc-name", required: true, pattern: "[a-zA-Z0-9][a-zA-Z0-9_.\\-]{0,79}", placeholder: "e.g. hourly-digest", value: query.get("name") || "" });
  const requestedWork = query.get("work");
  const choices = snapshot.work.filter((w) => w.enabled);
  if (exactWork?.id === requestedWork && exactWork?.enabled) choices.push(exactWork);
  if (!choices.length && !requestedWork) {
    return h("section", { class: "card", id: "sc-create", tabindex: "-1" },
      h("h3", { text: heading }),
      h("p", { text: "Create or enable a workflow before putting it on a schedule." }),
      h("div", { class: "row-actions" },
        h("a", { class: "action-link primary", href: "#/workflows?mode=new", text: "Create a workflow" }),
        h("a", { class: "action-link", href: "#/workflows", text: "Open workflow library" })));
  }
  const selected = choices.find((w) => w.id === requestedWork);
  const missing = requestedWork && !selected;
  const work = h("select", { id: "sc-work", required: true },
    missing || !choices.length ? h("option", { value: "", disabled: true, text: "Choose enabled work" }) : null,
    choices.map((w) => h("option", { value: w.id, text: w.id + " (" + w.definition.type + ")" })));
  if (requestedWork) work.value = selected?.id || "";
  const requestedCron = query.get("cron");
  const cron = h("input", { id: "sc-cron", required: true, value: requestedCron || "0 * * * *", size: 22 });
  const browserZone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  const tz = h("input", { id: "sc-tz", required: true, value: query.get("tz") || browserZone,
    list: "sc-time-zones", "aria-describedby": "sc-zone-help", size: 22 });
  const zoneNames = new Set(["UTC", browserZone, ...(Intl.supportedValuesOf?.("timeZone") || [])]);
  if (query.get("tz")) zoneNames.add(query.get("tz"));
  const zones = h("datalist", { id: "sc-time-zones" }, [...zoneNames].map((value) => h("option", { value })));
  const params = h("textarea", { id: "sc-params", rows: 3, text: query.get("params") || "{}" });
  const tags = h("input", { id: "sc-tags", size: 30, placeholder: "comma-separated, optional" });
  const timing = scheduleTimingPreview(cron, tz, previewBox);
  const preset = schedulePresetFields(cron, requestedCron, timing.invalidate);
  let form, pending = false, unconfirmed = false;
  const onForm = () => {
    const route = parseHash();
    return route.view === "schedules" && !route.id && scheduleDraftKey(route.query) === key && $("sc-create") === form;
  };
  const remember = () => {
    scheduleDrafts.set(key, form);
    setDraftDirty(form, true);
  };
  const forget = () => {
    scheduleDrafts.delete(key);
    setDraftDirty(form, false);
  };
  const showUnconfirmed = (request) => {
    const status = h("div"), found = h("div");
    alertBox(status, "Creation was not confirmed. Check saved schedules before starting over.", "warn");
    const readback = h("button", { type: "button", text: "Check saved schedules", onclick: async (event) => {
      event.target.disabled = true;
      found.replaceChildren();
      alertBox(status, "Checking the saved schedule…", "info");
      try {
        const list = await F.call("schedules");
        const existing = list.find((s) => s.schedule_name === s.context.actor + "." + request.name);
        if (!existing) {
          alertBox(status, "A saved schedule is not visible under this name. The request remains unconfirmed.", "warn");
          return;
        }
        const [saved, timing] = await Promise.all([
          F.call("schedule_show", { name: existing.schedule_name, limit: 1 }),
          F.call("schedule_preview", { cron: request.cron, tz: request.tz, count: 1 }),
        ]);
        const { differences, exactParams } = compareScheduleIntent(saved, request, timing);
        const result = differences.length
          ? `A saved schedule uses this name and differs in ${differences.join(", ")}.`
          : exactParams ? "A saved schedule matches the submitted values." : "A saved schedule uses this name.";
        const precision = exactParams ? "" : " The browser cannot compare the saved parameters exactly. Check them with the Forge CLI or MCP.";
        alertBox(status, result + precision + " The creation request remains unconfirmed. Your draft is still here.", "warn");
        found.append(h("a", { class: "action-link", href: "#/schedules/" + encodeURIComponent(existing.schedule_name),
          text: "Open saved schedule" }));
      } catch (error) {
        alertBox(status, "Could not check saved schedules. " + error.message, "warn");
      } finally {
        event.target.disabled = false;
      }
    } });
    diag.replaceChildren(status, h("div", { class: "row-actions" }, readback, found));
  };
  const check = h("button", { type: "button", id: "sc-check", text: "Check timing",
    onclick: () => { if (preset.valid() && tz.reportValidity()) return timing.check(); } });
  const create = h("button", { type: "button", id: "sc-submit", class: "primary", text: "Create schedule", onclick: async () => {
    if (!onForm() || pending || unconfirmed || ![name, work, tz].every((field) => field.reportValidity()) || !preset.valid()) return;
    let parsed;
    try { parsed = F.parseJson(params.value || "{}"); }
    catch (error) { alertBox(diag, "Check invocation parameters. " + error.message); return; }
    timing.invalidate();
    const local = name.value;
    const request = { name: local, work_id: work.value, cron: cron.value, tz: tz.value, params: parsed, tags: tags.value.split(",").map((t) => t.trim()).filter(Boolean) };
    const controls = [name, work, cron, tz, params, tags, check, create, discard, ...preset.controls];
    remember();
    pending = true;
    controls.forEach((control) => { control.disabled = true; });
    alertBox(diag, "Creating " + local + "…", "info");
    try {
      const list = await F.call("schedule", request);
      // A different dotted name can have the same suffix.
      const made = list.find((s) => s.schedule_name === s.context.actor + "." + local);
      if (!made) throw Error("The returned list did not include the new schedule.");
      forget();
      alertBox(diag, "Forge created " + made.schedule_name + ".", "ok");
      if (onForm()) go("#/schedules/" + encodeURIComponent(made.schedule_name));
    } catch (error) {
      if (error.status && error.status < 500) {
        alertBox(diag, error.message);
      } else {
        unconfirmed = true;
        showUnconfirmed(request);
      }
    } finally {
      pending = false;
      controls.forEach((control) => { control.disabled = false; });
      create.disabled = unconfirmed;
    }
  } });
  const discard = h("button", { type: "button", text: "Discard draft", onclick: () => {
    if (pending || (dirtyDrafts.has(form) && !confirm(unconfirmed
      ? "Discard this draft? Forge may already have created the schedule."
      : "Discard this schedule draft?"))) return;
    forget();
    const replacement = scheduleForm(parseHash().query, exactWork);
    form.replaceWith(replacement);
    replacement.focus();
  } });
  form = h("section", { class: "card", id: "sc-create", tabindex: "-1", oninput: remember, onchange: remember },
    h("h3", { text: heading }),
    query.get("replace") ? h("p", { class: "alert info", text: "This creates a new schedule under a new name (a schedule's work is fixed); the original keeps running until you pause or delete it. Cron, zone, params and tags can be edited in place on the schedule's own page." }) : "",
    h("div", { class: "row-actions" }, h("label", {}, "Name", name), h("label", {}, "Work", work)),
    missing ? h("p", { class: "hint", text: `Cannot select ${requestedWork}: it is unavailable or disabled. Choose enabled work.` }) : null,
    preset.fields,
    h("div", { class: "schedule-zone-picker" },
      h("label", {}, "IANA time zone", tz), zones,
      h("small", { id: "sc-zone-help", text: "Your browser uses " + browserZone + "." })),
    h("label", { class: "wide" }, "Invocation parameters JSON (workflow, agent or harness work only)", params),
    h("div", { class: "row-actions" }, h("label", {}, "Tags", tags)),
    h("div", { class: "row-actions" }, check, create, discard),
    previewBox, diag);
  return form;
}

const dirtyScheduleForms = new WeakSet();
const savingScheduleForms = new WeakSet();
const scheduleFormsNeedRefresh = new WeakSet();
function scheduleEditCard(s, name, diag, reload) {
  if (!s.actions.edit || typeof s.edit_snapshot !== "string") return "";
  const cron = h("input", { id: "sc-edit-cron", size: 22, value: s.schedule });
  const tz = h("input", { id: "sc-edit-tz", size: 22, value: s.cron_timezone || "UTC" });
  const exactParams = !hasInexactReadbackNumber(s.params);
  const params = h("textarea", { id: "sc-edit-params", rows: 3, text: s.params ? JSON.stringify(s.params, null, 1) : "{}" });
  const tags = h("input", { id: "sc-edit-tags", size: 30, value: (s.tags || []).join(", ") });
  const enabled = h("input", { id: "sc-edit-enabled", type: "checkbox" });
  enabled.checked = s.status === "ACTIVE";
  const initial = { cron: cron.value, tz: tz.value, params: params.value, enabled: enabled.checked, tags: tags.value };
  const preview = h("div", { id: "sc-edit-preview" });
  const timing = scheduleTimingPreview(cron, tz, preview, 6);
  const save = () => {
    if (savingScheduleForms.has(form) || scheduleFormsNeedRefresh.has(form) || $("sc-edit") !== form) return;
    return guarded(diag, saveEdit);
  };
  async function saveEdit() {
    const request = { name, expected_snapshot: s.edit_snapshot };
    if (cron.value !== initial.cron) request.cron = cron.value;
    if (tz.value !== initial.tz) request.tz = tz.value;
    if (enabled.checked !== initial.enabled) request.enabled = enabled.checked;
    if (tags.value !== initial.tags) request.tags = tags.value.split(",").map((t) => t.trim()).filter(Boolean);
    if (exactParams && params.value !== initial.params) {
      try { request.params = F.parseJson(params.value || "null"); }
      catch (error) { throw Error("Check parameters. " + error.message); }
    }
    if (Object.keys(request).length === 2) {
      alertBox(diag, "Nothing changed.", "info");
      return;
    }
    timing.invalidate();
    savingScheduleForms.add(form);
    // Keep an armed poll from superseding the authoritative save readback.
    clearTimeout(pollTimer);
    for (const control of controls) control.disabled = true;
    try {
      let r;
      try {
        r = await F.call("schedule_update", request);
      } catch (error) {
        if ($("sc-edit") !== form) return;
        // These are explicit service refusals. An interrupted or server-error
        // response does not establish whether the write took effect.
        if ([400, 401, 403, 409].includes(error.status)) throw error;
        scheduleFormsNeedRefresh.add(form);
        alertBox(diag, "Save not confirmed. Your draft is still here. Refresh the schedule before trying again; no retry was sent.", "warn");
        return;
      }
      if ($("sc-edit") !== form) return;
      scheduleFormsNeedRefresh.add(form);
      dirtyScheduleForms.delete(form);
      const notice = r.changed.length ? "Saved (" + r.changed.join(", ") + "). History kept; no tick fires twice." : "Nothing changed.";
      try {
        if (await reload(name, notice, { replaceDraft: true })) return;
      } catch (_) {
        // The write succeeded independently of this read.
      }
      if ($("sc-edit") === form) alertBox(diag, notice + " Could not refresh the schedule. Refresh before making another change.", "warn");
    } finally {
      savingScheduleForms.delete(form);
      if (!scheduleFormsNeedRefresh.has(form)) for (const control of controls) control.disabled = false;
    }
  }
  const checkButton = h("button", { type: "button", id: "sc-edit-check", text: "Check timing", onclick: timing.check });
  const saveButton = h("button", { type: "button", id: "sc-edit-save", class: "primary", text: "Save changes", onclick: save });
  const controls = [cron, tz, params, tags, enabled, checkButton, saveButton];
  const form = h("section", { class: "card", id: "sc-edit" }, h("h3", { text: "Edit in place" }),
    h("p", { class: "hint", text: "Changes cron, zone, parameters, enabled state and tags without a new name. The work is fixed. Previous revisions and the occurrence history are kept; a tick that already fired never fires again." }),
    h("div", { class: "row-actions" }, h("label", {}, "Cron", cron), h("label", {}, "IANA time zone", tz), h("label", {}, enabled, " Enabled")),
    exactParams ? h("label", { class: "wide" }, "Parameters JSON", params)
      : h("p", { class: "hint", text: "Use the Forge CLI or MCP to view and edit the exact parameters. Timing and tag changes keep those values." }),
    h("div", { class: "row-actions" }, h("label", {}, "Tags", tags)),
    h("div", { class: "row-actions" }, checkButton, saveButton),
    preview);
  form.addEventListener("input", () => dirtyScheduleForms.add(form));
  return form;
}

async function scheduleDetail(name, notice, { replaceDraft = false } = {}) {
  const onDetail = () => {
    const route = parseHash();
    return route.view === "schedules" && route.id === name;
  };
  if (!onDetail()) return;
  const read = ++scheduleDetailRead, generation = routeGeneration;
  const isCurrent = () => generation === routeGeneration && read === scheduleDetailRead && onDetail();
  const body = $("sc-body");
  retireScheduleForm(body);
  const diag = h("div", { id: "sc-diag" });
  if (notice) alertBox(diag, notice, "ok");
  let s;
  try { s = await F.call("schedule_show", { name, limit: 20 }); }
  catch (error) { if (isCurrent()) throw error; return; }
  if (!isCurrent()) return;
  // The form can become dirty while the background request is in flight.
  // Do not replace it or mix freshly fetched facts with an older draft.
  const currentForm = $("sc-edit");
  if (!replaceDraft && $("sc-head")?.dataset.name === name &&
      (dirtyScheduleForms.has(currentForm) || savingScheduleForms.has(currentForm))) {
    clearTimeout(pollTimer);
    alertBox($("sc-alert"), "Unsaved schedule edits. Automatic refresh is paused until you save or refresh the page.", "info");
    return;
  }
  clearTimeout(pollTimer);
  alertBox($("sc-alert"), "");
  const canAct = () => {
    // A read that preserved the draft still advanced the read counter. Only
    // a replaced panel or navigation invalidates the displayed controls.
    if (!onDetail() || $("sc-diag") !== diag) return false;
    const form = $("sc-edit");
    if (scheduleFormsNeedRefresh.has(form) && !savingScheduleForms.has(form)) {
      alertBox($("sc-alert"), "Refresh the schedule before making another change.", "info");
      return false;
    }
    if (savingScheduleForms.has(form) || dirtyScheduleForms.has(form)) {
      alertBox($("sc-alert"), "Save or discard your schedule edits first.", "info");
      return false;
    }
    return true;
  };
  const act = (action) => guarded(diag, async () => {
    if (!canAct()) return;
    if (action === "delete" && !confirm("Delete schedule " + name + "? Admitted runs continue; history stays readable.")) return;
    await F.call("schedule_action", { name, action });
    clearTimeout(pollTimer);
    await scheduleDetail(name, { pause: "Paused: no further ticks are admitted; ticks missed while paused are skipped.", resume: "Resumed: fires from the next due tick.", delete: "Deleted natively; retained definition and history remain readable." }[action]);
  });
  // Local name = canonical name minus the exact "<actor>." prefix (actors may contain dots).
  const prefix = s.context.actor + ".";
  const local = name.startsWith(prefix) ? name.slice(prefix.length) : name;
  const exactParams = !hasInexactReadbackNumber(s.params);
  const exactPending = !hasInexactReadbackNumber(s.pending_edit?.params);
  const replaceQuery = exactParams
    ? new URLSearchParams({ replace: name, name: local + "-v2", work: s.context.work_id, cron: s.schedule, tz: s.cron_timezone || "UTC", params: JSON.stringify(s.params || {}) })
    : null;
  const counts = Object.entries(s.outcome_counts || {});
  // Explicit one-shot manual run: only on click, disabled while in flight, never
  // retried. Each click is a new native trigger and a new run.
  const runOnce = h("button", { type: "button", id: "sc-run-once", class: "primary", text: "Run once now",
    title: "Start a new manual run of this schedule's frozen work and params now. Not a due tick; the schedule's status, cron and last-fired tick do not change." });
  runOnce.onclick = async () => {
    if (runOnce.disabled || !canAct()) return;
    runOnce.disabled = true; runOnce.textContent = "Starting…";
    clearTimeout(pollTimer);
    let r;
    try { r = await F.call("schedule_trigger", { name }); }
    catch (e) {
      alertBox(diag, e.message + " The manual run was not retried. Check the history below for a manual run before running again.");
      runOnce.disabled = false; runOnce.textContent = "Run once now";
      return;
    }
    const msg = r.run_id ? `Manual run started (trigger ${r.trigger_id}); run ${r.run_id}. Schedule stays ${r.schedule_status}.` : `Manual run enqueued (trigger ${r.trigger_id}) but not admitted yet. Do not run again; watch the history.`;
    await scheduleDetail(name, msg);
  };
  const edit = scheduleEditCard(s, name, diag, scheduleDetail);
  const history = s.occurrences.length ? scrollTable("Occurrence history", h("table", { id: "sc-occurrences" },
    h("thead", {}, h("tr", {}, ["Time", "Kind", "Handoff", "Outcome", "Run", "Result"].map((t) => h("th", { scope: "col", text: t })))),
    h("tbody", {}, s.occurrences.map((o) => h("tr", { "data-outcome": o.outcome, "data-kind": o.kind, "data-occurrence": o.occurrence_id },
      h("td", { text: iso(o.scheduled_time), title: "Browser local: " + new Date(o.scheduled_time).toLocaleString() }),
      h("td", {}, h("span", { class: "chip " + (o.kind === "manual" ? "st-admitted" : ""), text: o.kind === "manual" ? "Manual run" : "Due tick" })),
      h("td", {}, chip(o.handoff)),
      h("td", {}, outcomeChip(o.outcome)),
      h("td", {}, o.run_id ? h("a", { href: "#/runs/" + encodeURIComponent(o.run_id), text: o.run_id.slice(0, 18) + "…", title: o.run_id }) : h("span", { class: "hint", text: "none" })),
      h("td", {}, o.outcome === "failed" ? h("span", { class: "danger", text: o.failure && o.failure.reason ? "failed at " + (o.failure.step || "workflow") + ": " + brief(o.failure.reason, 80) : brief(o.run && (o.run.error || o.run.diagnostic), 80) })
        : o.outcome === "not_admitted" ? h("span", { class: "danger", text: o.handoff_error || "Handoff failed before admission" })
        : h("code", { text: brief(o.run && o.run.output && o.run.output.output !== undefined ? o.run.output.output : o.run && o.run.output, 120) }))))))) : null;
  const previousHistory = $("sc-head")?.dataset.name === name ? $("sc-occurrences")?.parentElement : null;
  const historyScroll = previousHistory?.scrollLeft || 0;
  const active = document.activeElement;
  const historyFocus = previousHistory?.contains(active) ? active : null;
  body.replaceChildren(
    h("p", {}, h("a", { href: "#/schedules", text: "← All schedules" })),
    h("div", { class: "card", id: "sc-head", "data-name": name },
      h("h2", {}, "Schedule ", h("code", { text: s.schedule_name })),
      h("p", {}, chip(s.status), " runs ", h("a", { href: "#/workflows/" + encodeURIComponent(s.context.work_id), text: s.context.work_id }), " · ", h("code", { text: s.schedule }), " in " + (s.cron_timezone || "UTC")),
      h("table", { id: "sc-facts" }, h("tbody", {},
        [["Last fired", iso(s.last_fired_at)],
         ["Next due", s.upcoming.length ? s.upcoming.map((t) => iso(t.local)).join(" · ") : "not firing while " + s.status],
         ["Catch-up", s.catchup],
         ["Timing", s.authority],
         ["Parameters", exactParams ? (s.params ? JSON.stringify(s.params) : "none") : "Exact values available through Forge CLI or MCP."],
         ["Tags", (s.tags || []).length ? s.tags.join(", ") : "none"],
         ["Revision", s.revision ? s.revision + " (edited in place; history kept)" : "original"],
         ["Outcomes (recent)", counts.length ? counts.map(([k, v]) => k + " " + v).join(" · ") : "none yet"]].map(([k, v]) => h("tr", {}, h("th", { text: k }), h("td", { text: v })))))),
    h("div", { class: "row-actions" },
      s.actions.pause ? h("button", { type: "button", id: "sc-pause", text: "Pause", onclick: () => act("pause") }) : "",
      s.actions.resume ? h("button", { type: "button", id: "sc-resume", class: "primary", text: "Resume", onclick: () => act("resume") }) : "",
      s.actions.delete ? h("button", { type: "button", id: "sc-delete", class: "danger", text: "Delete", onclick: () => act("delete") }) : "",
      s.status !== "DELETED" && !s.pending_edit ? runOnce : "",
      s.actions.replace && replaceQuery ? h("a", { href: "#/schedules?" + replaceQuery, id: "sc-replace", text: "Create replacement…" }) : "",
      h("button", { type: "button", text: "Refresh", onclick: () => {
        const form = $("sc-edit");
        if (savingScheduleForms.has(form)) return;
        if (dirtyScheduleForms.has(form) && !confirm("Discard unsaved schedule edits and refresh?")) return;
        // Only discard the acknowledged draft; input typed during readback is new.
        dirtyScheduleForms.delete(form);
        scheduleDetail(name).catch((e) => alertBox(diag, e.message));
      } })),
    h("p", { class: "hint", text: s.replacement }),
    s.pending_edit ? h("div", { class: "alert warn", id: "sc-pending-edit", role: "status" },
      s.pending_edit.native_present
        ? [exactPending ? "Use the pending cron, time zone and parameters from Canonical JSON with " : "Read exact pending parameters through Forge CLI or MCP before using ",
          h("code", { text: "soulsteads-forge schedules edit" }), " or ", h("code", { text: "forge_schedule_update" }),
          ". Use --clear-params or null to clear parameters. Omit enabled and tags. The current pause state is preserved."]
        : "The native schedule is missing. Resubmission requires the original native schedule. To schedule future work, use a different name.") : "",
    diag,
    edit,
    h("h3", { text: "Occurrence history (newest first)" }),
    h("p", { class: "hint", text: "Handoff is the native DBOS firing that admits the run; Outcome is the admitted run's own result. Kind separates a due tick from an explicit manual run." }),
    history || h("p", { class: "empty", id: "sc-no-occurrences", text: s.status === "ACTIVE" ? "No due occurrences yet. This page refreshes while the schedule is active." : "No due occurrences." }),
    exactParams && exactPending ? h("details", {}, h("summary", { text: "Canonical JSON" }), pre(s))
      : h("p", { class: "hint" }, "Read complete JSON with ", h("code", { text: "soulsteads-forge schedules show " + name + " --json" }),
        " or ", h("code", { text: "forge_schedule_show" }), ". Use the exact parameter values when creating a replacement."));
  if (history) {
    const focus = historyFocus && (historyFocus === previousHistory ? history
      : Array.from(history.querySelectorAll("a")).find((link) => link.href === historyFocus.href));
    focus?.focus({ preventScroll: true });
    history.scrollLeft = historyScroll;
  }
  // Refresh while the schedule can fire, or while any occurrence (e.g. a manual run
  // of a paused schedule) has not finished. A refresh only reads; it never triggers.
  const unfinished = s.occurrences.some((o) => ["running", "handoff_pending"].includes(o.outcome));
  if (s.status === "ACTIVE" || unfinished) pollTimer = setTimeout(() => {
    if (onDetail()) scheduleDetail(name, notice).catch((e) => alertBox(diag, e.message));
  }, unfinished ? 1500 : 5000);
  return true;
}

// ------------------------------------------------------------------ queues
// Native DBOS queues: stored limits, home-local counts, the caller's own waiting
// and running work with recorded reasons, and recent results. No position or
// start estimate is shown because DBOS does not expose one.
const stamp = (ms) => (typeof ms === "number" ? new Date(ms).toISOString().replace("T", " ").replace(/\.\d+Z$/, " UTC") : "-");
const secs = (ms) => (typeof ms === "number" ? (ms / 1000).toFixed(1) + "s" : "-");
const REASONS = { queue_capacity: "Queue capacity", native_delay: "Native delay", rate_limited: "Rate limited", not_determined: "Not determined" };
function policyText(q) {
  const p = q.policy;
  if (!p) return "No stored native policy (DBOS built-in queue)";
  const parts = [p.concurrency != null ? `concurrency ${p.concurrency}` : "no global concurrency limit"];
  if (p.worker_concurrency != null) parts.push(`per-executor ${p.worker_concurrency}`);
  if (p.partitioned) parts.push(`partitioned: ${p.partition_concurrency ?? "unlimited"} per partition`);
  parts.push(p.rate_limit ? `rate limit ${p.rate_limit.limit} per ${p.rate_limit.period_ms} ms` : "no rate limit");
  parts.push(`polls every ${p.polling_interval_ms} ms`);
  return parts.join(" · ");
}
function memberLink(m) {
  if (m.kind !== "run") return h("span", { text: "Tick handoff of " + m.schedule_name, title: m.handoff_id });
  return h("a", { href: "#/runs/" + encodeURIComponent(m.run_id), text: m.run_id.slice(0, 18) + "…", title: m.run_id });
}
function doing(a) {
  if (!a) return "Schedule tick handoff";
  if (a.kind === "durable_sleep") return "Durable sleep until " + stamp(a.until) + " (holds its slot)";
  if (a.kind === "executing") return `Executing · last checkpoint ${a.last_checkpoint.step_id} ${a.last_checkpoint.name}`;
  return "Dequeued; no checkpoint yet";
}
function queueCard(q, diag, reload) {
  const members = q.members || [];
  const running = members.filter((m) => m.state === "running");
  const waiting = members.filter((m) => m.state !== "running");
  const cancel = (m) => m.kind === "run" && m.actions.cancel ? h("button", { type: "button", class: "danger q-cancel", "data-run": m.run_id, text: "Cancel", title: m.cancel_note,
    onclick: () => guarded(diag, async () => {
      if (!confirm(`Cancel run ${m.run_id}?\n\n${m.cancel_note}`)) return;
      const r = await F.call("cancel", { run_id: m.run_id });
      alertBox(diag, `Cancelled ${m.run_id}: now ${r.status}.`, "ok");
      await reload(false);
    }) }) : "";
  const cap = q.capacity;
  const out = h("div", { class: "card q-card", id: "q-" + q.key, "data-saturated": cap.saturated === null ? "unknown" : String(!!cap.saturated) },
    h("h3", {}, "Queue ", h("code", { text: q.key }), " ", cap.saturated === true ? chip("SATURATED") : "", h("small", { text: "  " + q.name })),
    h("p", { class: "q-summary", text: q.summary }),
    scrollTable("Queue details", h("table", { class: "q-facts" }, h("tbody", {},
      [["Slots", cap.slots == null ? `${cap.running} running · no global limit` : cap.free == null ? `at least ${cap.running} of ${cap.slots} running · free slots unknown: native scan incomplete (${cap.kind})` : `${q.counts.complete ? "" : "at least "}${cap.running} of ${cap.slots} running · ${cap.free} free (${cap.kind})`],
       ["Waiting", `${q.counts.waiting} waiting · ${q.counts.delayed} delayed` + (q.counts.complete ? "" : ` (at least; first ${q.counts.scan_limit} records read)`)],
       ["Outside your scope", `${q.counts.outside_your_scope.running} running · ${q.counts.outside_your_scope.waiting} waiting (counted, not identified)`],
       ["Native policy", policyText(q)],
       ["Home policy", q.home_policy ? JSON.stringify(q.home_policy) : "DBOS-owned"],
       ["Role", q.role]].map(([k, v]) => h("tr", {}, h("th", { text: k }), h("td", { text: v })))))));
  if (q.key === "internal") return out;
  out.append(h("h4", { text: "Running — yours" }), running.length ? scrollTable(q.key + " queue running", h("table", { class: "q-running" },
    h("thead", {}, h("tr", {}, ["Run", "Work", "Params", "Started", "Doing", ""].map((t) => h("th", { text: t })))),
    h("tbody", {}, running.map((m) => h("tr", { "data-run": m.run_id || m.handoff_id },
      h("td", {}, memberLink(m)), h("td", { text: m.work_id }), h("td", {}, h("code", { text: brief(m.params, 60) })), h("td", { text: stamp(m.started_at) }), h("td", { text: doing(m.activity) }), h("td", {}, cancel(m)))))))
    : h("p", { class: "empty q-empty-running", text: emptyText(q, "running") }));
  out.append(h("h4", { text: "Waiting — yours" }), waiting.length ? scrollTable(q.key + " queue waiting", h("table", { class: "q-waiting" },
    h("thead", {}, h("tr", {}, ["Run", "Work", "Params", "Waiting for", "Reason", "Why", ""].map((t) => h("th", { text: t })))),
    h("tbody", {}, waiting.map((m) => h("tr", { "data-run": m.run_id || m.handoff_id, "data-reason": m.wait.reason },
      h("td", {}, memberLink(m)), h("td", { text: m.work_id }), h("td", {}, h("code", { text: brief(m.params, 60) })), h("td", { text: secs(m.wait.waiting_ms) }),
      h("td", {}, h("span", { class: "chip st-" + (m.wait.reason === "not_determined" ? "cancelled" : "enqueued"), text: REASONS[m.wait.reason] || m.wait.reason })),
      h("td", { class: "q-why", text: m.wait.explanation }), h("td", {}, cancel(m)))))))
    : h("p", { class: "empty q-empty-waiting", text: emptyText(q, "waiting") }));
  if (waiting.length) out.append(h("p", { class: "hint", text: "Position and start time are not shown: DBOS does not expose a queue position or start estimate. A waiting run cancelled before dequeue never starts." }));
  const listing = q.members_listing || {};
  if (listing.identities_listed && listing.complete !== true) out.append(h("div", { class: "alert warn q-incomplete", role: "status" },
    h("strong", { text: `Your listed work is incomplete: ${listing.shown} shown of ${listing.found_in_scan} found${listing.native_scan_complete ? "" : " in an incomplete native scan"}. ` }),
    listing.note || "", " ", h("a", { href: "#/runs", text: "Find your running, waiting and delayed runs in Runs" })));
  if (q.key === "work") {
    const win = q.recent_window || {};
    out.append(h("h4", { text: "Recent results — yours" + (win.complete === true ? "" : " (sampled)") }), (q.recent || []).length ? scrollTable(q.key + " queue recent results", h("table", { class: "q-recent" },
      h("thead", {}, h("tr", {}, ["Run", "Work", "Status", "Waited", "Ran", "Result"].map((t) => h("th", { text: t })))),
      h("tbody", {}, q.recent.map((r) => h("tr", { "data-run": r.run_id },
        h("td", {}, h("a", { href: "#/runs/" + encodeURIComponent(r.run_id), text: r.run_id.slice(0, 18) + "…", title: r.run_id })),
        h("td", { text: r.work_id }), h("td", {}, chip(r.status)), h("td", { text: secs(r.waited_ms) }), h("td", { text: secs(r.ran_ms) }),
        h("td", {}, h("code", { text: brief(r.output && r.output.output !== undefined ? r.output.output : r.output, 120) })))))))
      : h("p", { class: "empty q-recent-empty", text: win.complete === true ? "No finished runs of yours recorded on this queue." : win.unavailable > 0 ? "None of yours can be shown right now; some exist but could not be read." : "None of yours in the sampled window." }),
      win.complete === true ? "" : h("p", { class: "hint q-recent-sampled" }, win.note || "Sampled.", " ", h("a", { href: "#/runs", text: "Open Runs for full history" })),
      h("p", { class: "hint", text: "Waited = created until DBOS dequeued it; Ran = dequeued until finished. Cancelled runs leave the queue and are listed in Runs." }));
  }
  return out;
}
// Absence is stated only when the listing for that state is proven complete.
// The Waiting section holds both waiting (ENQUEUED) and delayed members, so it
// is proven empty only when both states are complete.
function emptyText(q, state) {
  const l = q.members_listing || {};
  const states = state === "waiting" ? ["waiting", "delayed"] : [state];
  if (states.every((s) => ((l.by_state || {})[s] || {}).complete === true)) return state === "waiting" ? "None of your work is waiting or delayed here." : `None of your work is ${state} here.`;
  if (state === "waiting") state = "waiting or delayed";
  if (l.native_scan_complete === false) return `None of yours found among the records read; the native scan was incomplete, so your ${state} work may exist (see the notice and Runs).`;
  return `None listed; some of your work was omitted by the member limit, so ${state} work of yours may exist.`;
}
let displayedQueue;
async function queueView(only, query) {
  const limit = query && query.get("limit") ? Number(query.get("limit")) : undefined;
  const hash = location.hash, generation = routeGeneration;
  const onView = () => generation === routeGeneration && hash === location.hash;
  const body = $("q-body");
  let latest = 0;
  if (displayedQueue !== hash) {
    const suffix = query?.size ? "?" + query.toString() : "";
    body.replaceChildren(
      h("h2", { text: only ? "Queue: " + only : "Queues" }),
      h("p", { text: "Counts cover this Forge home. Only runs you own are identified." }),
      h("div", { class: "row-actions" },
        h("button", { type: "button", id: "q-refresh", text: "Refresh" }),
        only ? h("a", { href: "#/queues" + suffix, text: "All queues" }) : h("a", { href: "#/queues/work" + suffix, text: "Work queue only" })),
      h("div", { id: "q-diag" }), h("div", { id: "q-results" }, h("p", { role: "status", text: "Loading queues…" })));
    displayedQueue = hash;
  }
  const diag = $("q-diag"), results = $("q-results"), refresh = $("q-refresh");
  async function reload() {
    if (!onView()) return;
    clearTimeout(pollTimer);
    const request = ++latest;
    const isCurrent = () => onView() && request === latest;
    let v;
    try {
      v = await F.call("queues", { ...(only ? { queue: only } : {}), ...(limit ? { limit } : {}) });
    } catch (error) {
      if (isCurrent()) {
        if (!$("q-observed")) results.replaceChildren();
        alertBox(diag, "Could not refresh queues. " + error.message);
      }
      return;
    }
    if (!isCurrent()) return;
    const previousError = diag.querySelector('[role="alert"]');
    if (previousError?.textContent.startsWith("Could not refresh queues.")) alertBox(diag, "");
    const busy = v.queues.some((q) => q.key !== "internal" && (q.capacity.running > 0 || q.counts.waiting > 0 || q.counts.delayed > 0)) || v.admitted_not_on_queue.yours.length > 0;
    const pending = v.admitted_not_on_queue.yours;
    const oldFocus = document.activeElement;
    const focused = results.contains(oldFocus);
    const focusCard = focused && oldFocus.closest(".q-card")?.id;
    const identity = (node) => node.getAttribute("href") || node.getAttribute("data-run") || node.getAttribute("aria-label") || node.textContent;
    const oldRegions = new Map([...results.querySelectorAll(".operator-table")].map((region) => [identity(region), region.scrollLeft]));
    const openDetails = new Set([...results.querySelectorAll("details[open] > summary")].map(identity));
    results.replaceChildren(
      h("p", { class: "hint", id: "q-observed", text: "Observed " + stamp(v.observed_at) + (busy ? " · refreshing every 2 s while work is active" : "") }),
      pending.length ? h("div", { class: "alert info", id: "q-unsubmitted" }, h("strong", { text: "Admitted, not yet on the native queue: " }), pending.map((p) => p.run_id).join(", "), h("br"), pending[0].explanation) : "",
      ...v.queues.map((q) => queueCard(q, diag, reload)),
      h("details", {}, h("summary", { text: "What these numbers mean" }), h("ul", {}, Object.values(v.observation).map((t) => h("li", { text: t })))),
      h("details", {}, h("summary", { text: "Canonical JSON" }), pre(v)));
    for (const region of results.querySelectorAll(".operator-table")) region.scrollLeft = oldRegions.get(identity(region)) || 0;
    for (const summary of results.querySelectorAll("details > summary")) summary.parentElement.open = openDetails.has(identity(summary));
    if (focused) {
      const replacement = [...results.querySelectorAll("a, button, summary, [tabindex]")].find((node) =>
        node.tagName === oldFocus.tagName && node.closest(".q-card")?.id === focusCard && identity(node) === identity(oldFocus));
      (replacement || refresh).focus({ preventScroll: true });
    }
    if (busy) pollTimer = setTimeout(reload, 2000);
  }
  refresh.onclick = () => reload();
  await reload();
}

route();

// Shared helpers for the views in forge-views.js (loaded after this module).
F.ui = { h, when, chip, brief, pre, newKey, alertBox, guarded, go, parseHash, registerView, route, scrollTable, STATUSES, ACTIVE, stamp, iso, snapshot: () => snapshot, routeGeneration: () => routeGeneration, setPoll: (fn, ms) => { clearTimeout(pollTimer); pollTimer = setTimeout(fn, ms); } };
