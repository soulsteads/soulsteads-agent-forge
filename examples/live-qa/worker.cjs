// This worker only runs inside the network-isolated namespace created by plugin.cjs.
"use strict";
const { spawn, execFileSync } = require("node:child_process");
const { randomBytes, createHash } = require("node:crypto");
const { once } = require("node:events");
const fs = require("node:fs");
const { setTimeout: sleep } = require("node:timers/promises");
const { chromium } = require("playwright");
if (__filename !== "/qa/worker.cjs" || process.env.HOME !== "/tmp/home")
  throw Error("Run plugin.cjs to create an isolated environment");
const { readFileSync: read, writeFileSync: write, mkdirSync: mkdir } = fs;
const config = JSON.parse(read(0, "utf8"));
const bin = "/tmp/home/.soulsteads/bin/";
const router = bin + "soulsteads-router";
const messaging = bin + "soulsteads-messaging";
const harness = bin + "soulsteads-harness";
const endpoint = "http://127.0.0.1:18081";
const dashboard = "http://127.0.0.1:18082/dashboard";
const api = "http://127.0.0.1:18083/v1";
const workspace = "http://127.0.0.1:18084";
const state = "/tmp/router";
const digest = (file) => createHash("sha256").update(read(file)).digest("hex");
const secret = () => randomBytes(24).toString("hex");
const children = new Set();
const evidence = { checks: [], outcome: "inconclusive" };
let stage = "install",
  browser;
const step = (name) => {
  stage = name;
};
const pass = () => evidence.checks.push(stage);
function expect(ok) {
  if (!ok) {
    evidence.outcome = "failed";
    throw Error("assertion");
  }
}
function run(command, args) {
  return execFileSync(command, args, {
    timeout: 15000,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}
function start(path, args, env = {}, cwd = "/tmp") {
  const child = spawn(path, args, { stdio: "ignore", cwd, env: { ...process.env, ...env } });
  children.add(child);
  child.on("error", () => {
    child.failed = true;
  });
  return child;
}
async function stop(child) {
  if (!child.pid || child.exitCode !== null || child.signalCode !== null) return;
  const done = once(child, "exit");
  child.kill("SIGTERM");
  const force = setTimeout(() => child.kill("SIGKILL"), 3000);
  try {
    await done;
  } finally {
    clearTimeout(force);
  }
}
async function ready(child, url) {
  for (let i = 0; i < 120; i++) {
    if (child.failed || child.exitCode !== null || child.signalCode !== null)
      throw Error("process exited");
    try {
      const r = await fetch(url, { signal: AbortSignal.timeout(800) });
      await r.body?.cancel();
      if (r.ok) return;
    } catch {}
    await sleep(200);
  }
  throw Error("not ready");
}
function install(archive, member, target) {
  const contents = execFileSync("/usr/bin/tar", ["-xOzf", archive, "--", member], {
    maxBuffer: 256 * 1024 * 1024,
    timeout: 20000,
    stdio: ["ignore", "pipe", "pipe"],
  });
  write(target + ".new", contents, { flag: "wx", mode: 0o700 });
  fs.renameSync(target + ".new", target);
}
function installProducts() {
  mkdir(bin, { recursive: true, mode: 0o700 });
  const packages = [
    ["/qa/router", "soulsteads-model-router-linux-x86_64/soulsteads-router", router],
    ["/qa/messaging", "soulsteads-agent-messaging-linux-x86_64/soulsteads-messaging", messaging],
    ["/qa/harness", "soulsteads-harness", harness],
  ];
  for (const args of packages) install(...args);
  const versions = () => packages.map(([, , file]) => run(file, ["--version"]));
  const before = versions();
  expect(before.every((v) => /^[a-z-]+ \d+\.\d+\.\d+$/.test(v)));
  evidence.versions = before;
  pass();
  step("repeat_install");
  const first = packages.map(([, , file]) => digest(file));
  for (const args of packages) install(...args);
  expect(packages.every(([, , file], i) => digest(file) === first[i]));
  pass();
  step("router_candidate");
  fs.copyFileSync("/qa/candidate", router + ".new");
  fs.chmodSync(router + ".new", 0o700);
  fs.renameSync(router + ".new", router);
  expect(digest(router) === digest("/qa/candidate"));
  const version = run(router, ["--version"]);
  expect(/^soulsteads-router \d+\.\d+\.\d+$/.test(version));
  evidence.router_version = version;
  run(router, ["setup", "init", state, "--port", "18083"]);
  pass();
}
async function startRouter() {
  const child = start(
    router,
    ["./config.yaml"],
    {
      SOULSTEADS_ROUTER_DASHBOARD_PORT: "18082",
      SOULSTEADS_ROUTER_DASHBOARD_STATE_DIR: state + "/dashboard",
      SOULSTEADS_ROUTER_FIRST_ENDPOINT: "1",
    },
    state,
  );
  await ready(child, dashboard);
  return child;
}
async function login(password, first) {
  const page = await browser.newPage();
  page.setDefaultTimeout(15000);
  await page.goto(dashboard);
  if (first)
    await page
      .getByLabel("One-time enrollment code")
      .fill(read(state + "/dashboard/setup-code", "utf8").trim());
  await page.locator("#operator-fields:enabled").waitFor();
  const method = page.getByLabel("Sign-in method");
  if (await method.isVisible()) await method.selectOption("password");
  await page.getByLabel("Username").fill("qa-owner");
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByRole("button", { name: first ? "Create account" : "Sign in", exact: true }).click();
  await page.getByRole("link", { name: "Model endpoints", exact: true }).click();
  return page;
}
async function configure() {
  step("router_owner");
  const password = secret();
  const child = await startRouter();
  const page = await login(password, true);
  pass();
  step("model_discovery");
  await page.getByLabel("Server URL").fill(endpoint + "/v1");
  await page.getByRole("button", { name: "Check live models", exact: true }).click();
  await page.locator("#first-endpoint-model").selectOption(config.model);
  await page.locator("#first-endpoint-alias").fill(config.alias);
  await page.locator("#first-endpoint-context").fill(String(config.context));
  await page.locator("#first-endpoint-first-auto").uncheck();
  pass();
  step("save_route");
  const [saved] = await Promise.all([
    page.waitForResponse(
      (r) => r.url() === dashboard + "/setup/endpoints" && r.request().method() === "POST",
      { timeout: 40000 },
    ),
    page.getByRole("button", { name: "Save endpoint", exact: true }).click(),
  ]);
  expect(saved.status() === 201);
  await page
    .getByText(/restart required/i)
    .first()
    .waitFor();
  await page.close();
  pass();
  step("restart");
  const before = digest(state + "/config.yaml");
  await stop(child);
  run(router, ["--check-config", state + "/config.yaml"]);
  await startRouter();
  const reopened = await login(password, false);
  await reopened.getByRole("button", { name: "Remove " + config.alias, exact: true }).waitFor();
  expect(digest(state + "/config.yaml") === before);
  await reopened.close();
  pass();
}
async function tokens() {
  const r = await fetch(endpoint + "/metrics", { signal: AbortSignal.timeout(3000) });
  const match = (await r.text()).match(/^llamacpp:tokens_predicted_total(?:\{[^}]*\})?\s+([\d.]+)/m);
  if (!r.ok || !match) throw Error("metrics unavailable");
  return Number(match[1]);
}
async function chat() {
  step("workspace_login");
  mkdir("/tmp/gateway/qa", { recursive: true, mode: 0o700 });
  mkdir("/tmp/work", { mode: 0o700 });
  mkdir("/tmp/project", { mode: 0o700 });
  write(
    "/tmp/agent.toml",
    `[agent]
id = "qa"
instructions = "Answer directly and briefly. Return only the requested answer. No tools."
[provider]
kind = "openai-compat"
stream = false
temperature = 0.0
max_tokens = 64
base_url_env = "HARNESS_BASE_URL"
api_key_env = "HARNESS_API_KEY"
model = "${config.alias}"
[grants]
workspace = "/tmp/project"
tools = []
`,
    { mode: 0o600 },
  );
  const backend = {
    agentHome: "/tmp/project",
    command: harness,
    args: ["--config", "/tmp/agent.toml", "--home", "/tmp/agent", "acp"],
    env: { HARNESS_BASE_URL: api, HARNESS_API_KEY: "{env:HARNESS_API_KEY}" },
  };
  const acp = { defaultBackend: "soulsteads", backends: { soulsteads: backend } };
  write(
    "/tmp/gateway.json",
    JSON.stringify({
      stateDir: "/tmp/gateway",
      agents: [{ id: "qa", config: { rateLimitSeconds: 0, acp } }],
      privateWorkspace: {
        directory: "/tmp/work",
        owner: "tester",
        origin: workspace,
        browserLogin: true,
        agents: ["qa"],
      },
    }),
    { mode: 0o600 },
  );
  const key = run(messaging, ["workspace", "issue-key", "--directory", "/tmp/work"]);
  const gateway = start(messaging, ["--serve", "--config", "/tmp/gateway.json"], {
    HARNESS_API_KEY: read(state + "/client.key", "utf8").trim(),
  });
  await ready(gateway, workspace);
  const page = await browser.newPage();
  page.setDefaultTimeout(15000);
  await page.goto(workspace);
  await page.getByLabel("Workspace access key").fill(key);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  const input = page.getByLabel("Message", { exact: true });
  await input.waitFor();
  pass();
  step("chat_generation");
  const before = await tokens();
  await input.fill(config.prompt);
  await input.press("Enter");
  const answer = page.locator("#transcript .chat-agent .message");
  const status = page.locator("#transcript .chat-status .message");
  await answer.or(status).first().waitFor({ timeout: 60000 });
  expect((await answer.isVisible()) && !(await status.isVisible()));
  const delta = (await tokens()) - before;
  expect(Number.isFinite(delta) && delta > 0);
  evidence.generated_tokens = delta;
  pass();
  step("answer");
  expect((await answer.innerText()).trim() === config.expected);
  pass();
  step("chat_reload");
  await page.reload();
  await answer.waitFor();
  expect((await answer.innerText()).trim() === config.expected);
  expect((await tokens()) === before + delta);
  pass();
}
async function main() {
  process.umask(0o077);
  try {
    installProducts();
    step("local_model");
    run("/usr/bin/tar", ["-xzf", "/qa/runtime", "-C", "/tmp", "--strip-components=1"]);
    const server = start(
      "/tmp/llama-server",
      [
        "--model",
        "/qa/weights",
        "--alias",
        config.model,
        "--host",
        "127.0.0.1",
        "--port",
        "18081",
        "--ctx-size",
        String(config.context),
        "--threads",
        "2",
        "--parallel",
        "1",
        "--metrics",
        "--temp",
        "0",
        "--seed",
        "42",
      ],
      { LD_LIBRARY_PATH: "/tmp" },
    );
    await ready(server, endpoint + "/health");
    await tokens();
    pass();
    step("browser");
    browser = await chromium.launch({
      executablePath: "/usr/lib/chromium/chromium",
      chromiumSandbox: true,
    });
    const sandbox = await browser.newPage();
    await sandbox.goto("chrome://sandbox");
    const status = await sandbox.locator("body").innerText();
    await sandbox.close();
    if (!/PID namespaces\s+Yes/.test(status) || !/Seccomp-BPF sandbox\s+Yes/.test(status))
      throw Error("Chromium sandbox unavailable");
    evidence.chromium_sandbox = true;
    evidence.chromium = browser.version();
    evidence.playwright = require("playwright/package.json").version;
    pass();
    await configure();
    await chat();
    evidence.outcome = "passed";
  } catch (error) {
    evidence.stopped_at = stage;
  } finally {
    await browser?.close();
    await Promise.all([...children].map(stop));
  }
  console.log(JSON.stringify(evidence));
}
main().catch(() => {
  process.exitCode = 1;
});
