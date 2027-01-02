"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { createHash } = require("node:crypto");
const { digest, verifyWorker } = require("../qa-worker-runtime.cjs");

const worker = path.join(__dirname, "worker.cjs");
const roles = ["router", "messaging", "harness", "candidate", "runtime", "weights"];
// These are receipt identities, not an attestation of the executed binary.
const releaseNames = {
  router: ["soulsteads-router"],
  messaging: ["soulsteads-messaging", "soulsteads-agent-messaging"],
  harness: ["soulsteads-harness"],
  candidate: ["soulsteads-router"],
};
const installedRoles = ["router", "messaging", "harness"];
const versionNumber = /^\d+\.\d+\.\d+$/;
const validVersion = (v) => typeof v === "string" && v.trim() === v && versionNumber.test(v);
function versionMatches(observed, role, artifacts) {
  const expected = artifacts?.[role]?.version;
  return validVersion(expected) &&
    releaseNames[role].some((name) => observed === name + " " + expected);
}
const stages = [
  "install",
  "repeat_install",
  "router_candidate",
  "local_model",
  "browser",
  "router_owner",
  "model_discovery",
  "save_route",
  "restart",
  "workspace_login",
  "chat_generation",
  "answer",
  "chat_reload",
];
const recipe = "router.messaging.live.v1";
const slug = /^[a-z0-9][a-z0-9_-]{0,57}$/;
function requireValid(ok) {
  if (!ok) throw Error("Invalid live QA data");
}
function fields(value, names) {
  requireValid(
    value &&
      typeof value === "object" &&
      !Array.isArray(value) &&
      Object.keys(value).length === names.length &&
      names.every((k) => Object.hasOwn(value, k)),
  );
}
function checkConfig(config) {
  fields(config, ["modules", "worker_sha256", "artifacts", "profiles"]);
  requireValid(path.isAbsolute(config.modules) && typeof config.worker_sha256 === "string"
    && /^[a-f0-9]{64}$/.test(config.worker_sha256));
  fields(config.artifacts, roles);
  for (const [role, pin] of Object.entries(config.artifacts)) {
    const product = Object.hasOwn(releaseNames, role);
    fields(pin, product ? ["path", "sha256", "version"] : ["path", "sha256"]);
    requireValid(path.isAbsolute(pin.path) && /^[a-f0-9]{64}$/.test(pin.sha256));
    if (product) requireValid(validVersion(pin.version));
  }
  const names = Object.keys(config.profiles);
  requireValid(typeof config.profiles === "object" && !Array.isArray(config.profiles));
  requireValid(names.length && names.every((name) => slug.test(name)));
  for (const profile of Object.values(config.profiles)) {
    fields(profile, ["model", "alias", "context", "prompt", "expected"]);
    requireValid(
      typeof profile.model === "string" &&
        /^[\w][\w./-]{0,119}$/.test(profile.model) &&
        typeof profile.alias === "string" &&
        slug.test(profile.alias) &&
        Number.isInteger(profile.context) &&
        profile.context >= 2048 &&
        profile.context <= 16384,
    );
    for (const text of [profile.prompt, profile.expected])
      requireValid(
        typeof text === "string" && text.trim() === text && text.length && text.length <= 1024,
      );
    requireValid(profile.prompt !== profile.expected);
  }
  return names;
}

function readResult(text, artifacts) {
  const result = JSON.parse(text);
  const { checks, outcome, stopped_at, generated_tokens, versions, router_version } = result;
  requireValid(Array.isArray(checks) && checks.every((v, i) => v === stages[i]));
  if (outcome === "passed") {
    requireValid(checks.length === stages.length && stopped_at === undefined);
  } else {
    requireValid(
      ["failed", "inconclusive"].includes(outcome) &&
        checks.length < stages.length &&
        stopped_at === stages[checks.length],
    );
  }
  const evidence = { checks, outcome, stopped_at };
  if (checks.includes("install")) {
    requireValid(
      Array.isArray(versions) &&
        versions.length === 3 &&
        versions.every((v, i) => versionMatches(v, installedRoles[i], artifacts)),
    );
    evidence.versions = versions;
  }
  if (checks.includes("router_candidate")) {
    requireValid(
      versionMatches(router_version, "candidate", artifacts),
    );
    evidence.router_version = router_version;
  }
  if (checks.includes("browser")) {
    for (const key of ["chromium", "playwright"]) {
      requireValid(typeof result[key] === "string" && /^\d+\.\d+\.\d+(?:\.\d+)?$/.test(result[key]));
      evidence[key] = result[key];
    }
    requireValid(result.chromium_sandbox === true);
    evidence.chromium_sandbox = true;
  }
  if (checks.includes("chat_generation")) {
    requireValid(Number.isSafeInteger(generated_tokens) && generated_tokens > 0);
    evidence.generated_tokens = generated_tokens;
  }
  return evidence;
}
function isolatedRun({ modules, artifacts }, profile) {
  const child = spawnSync(
    "/usr/bin/bwrap",
    [
      "--unshare-all",
      "--die-with-parent",
      "--clearenv",
      "--new-session",
      "--ro-bind",
      "/usr",
      "/usr",
      "--symlink",
      "usr/bin",
      "/bin",
      "--symlink",
      "usr/lib",
      "/lib",
      "--symlink",
      "usr/lib64",
      "/lib64",
      "--ro-bind",
      "/etc/ssl/certs/ca-certificates.crt",
      "/etc/ssl/certs/ca-certificates.crt",
      "--ro-bind",
      "/etc/fonts",
      "/etc/fonts",
      "--proc",
      "/proc",
      "--dev",
      "/dev",
      "--tmpfs",
      "/tmp",
      "--tmpfs",
      "/dev/shm",
      "--dir",
      "/tmp/home",
      "--setenv",
      "HOME",
      "/tmp/home",
      "--setenv",
      "LANG",
      "C.UTF-8",
      "--setenv",
      "PATH",
      "/usr/bin:/bin",
      "--chdir",
      "/tmp",
      "--ro-bind",
      process.execPath,
      "/qa/node",
      "--ro-bind",
      modules,
      "/qa/node_modules",
      "--ro-bind",
      worker,
      "/qa/worker.cjs",
      ...roles.flatMap((k) => ["--ro-bind", artifacts[k].path, "/qa/" + k]),
      "/qa/node",
      "/qa/worker.cjs",
    ],
    {
      env: {},
      timeout: 240000,
      killSignal: "SIGKILL",
      input: JSON.stringify(profile),
      encoding: "utf8",
      maxBuffer: 65536,
    },
  );
  if (child.status !== 0) throw Error();
  return readResult(child.stdout, artifacts);
}

function execute(config, name) {
  const start = Date.now();
  const profile = config.profiles[name];
  const report = {
    case: recipe,
    profile: name,
    model: profile.model,
    alias: profile.alias,
    context: profile.context,
    profile_sha256: createHash("sha256").update(JSON.stringify(profile)).digest("hex"),
    recipe_sha256: digest(worker),
    artifacts: {},
    environment: { node: process.version, platform: process.platform, arch: process.arch },
    outcome: "inconclusive",
    checks: [],
    stopped_at: "preflight",
  };
  try {
    const verify = () => {
      requireValid(digest(worker) === report.recipe_sha256);
      for (const k of roles) {
        const { path, sha256 } = config.artifacts[k];
        requireValid(fs.statSync(path).isFile() && digest(path) === sha256);
        report.artifacts[k] = sha256;
      }
    };
    verify();
    const modules = fs.realpathSync(config.modules);
    verifyWorker(modules, config.worker_sha256);
    report.worker_sha256 = config.worker_sha256;
    report.stopped_at = "isolation";
    const result = isolatedRun({ ...config, modules }, profile);
    report.stopped_at = "integrity";
    verify();
    verifyWorker(modules, config.worker_sha256);
    Object.assign(report, result);
  } catch {
    // Never relay process output, file names or credentials to Forge.
  }
  report.duration_ms = Date.now() - start;
  report.review_required = report.outcome !== "passed";
  return report;
}

function handle(request, file) {
  requireValid(request.api_version === 1);
  if (request.operation === "close") return {};
  const config = JSON.parse(fs.readFileSync(file, "utf8"));
  const names = checkConfig(config);
  if (request.operation === "describe")
    return {
      description:
        "Install releases, configure Router and test a real local model through Messaging and Harness",
      schema: {
        type: "object",
        additionalProperties: false,
        required: ["case", "profile"],
        properties: {
          case: { type: "string", enum: [recipe] },
          profile: { type: "string", enum: names },
        },
      },
    };
  requireValid(request.operation === "execute");
  fields(request.input, ["case", "profile"]);
  requireValid(request.input.case === recipe && names.includes(request.input.profile));
  return { output: execute(config, request.input.profile) };
}
module.exports = { handle, readResult, checkConfig, stages };
if (require.main === module) {
  try {
    const request = JSON.parse(fs.readFileSync(0, "utf8"));
    console.log(JSON.stringify({ api_version: 1, ...handle(request, process.argv[2]) }));
  } catch {
    console.error("Invalid QA request or operator profile.");
    process.exitCode = 1;
  }
}
