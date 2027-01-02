"use strict";

const { createHash } = require("node:crypto");
const { readFileSync, realpathSync } = require("node:fs");
const { spawnSync } = require("node:child_process");
const path = require("node:path");
const { digest, verifyWorker } = require("../qa-worker-runtime.cjs");

const recipe = "manager.enrollment.visibility.v1";
const script = path.join(__dirname, "enrollment.cjs");
const schema = {
  type: "object", additionalProperties: false, required: ["case"],
  properties: { case: { type: "string", enum: [recipe] } },
};
const complexity = ["routine", "standard", "difficult"];
const identifier = /^[A-Za-z0-9._-]{1,80}$/;

function sameProfile(profile, choice) {
  return profile.id === choice.id && profile.revision === choice.revision;
}

function readAdvice(result, request) {
  if (result.version !== 1 || result.mode !== "shadow" || result.stage !== "diagnose"
      || typeof result.reason !== "string" || !/^[a-z_]{1,48}$/.test(result.reason)) throw Error();
  const pick = result.recommendation;
  if (pick === null) return null;
  if (typeof pick?.id !== "string" || !identifier.test(pick.id)
      || typeof pick.revision !== "string" || !identifier.test(pick.revision)) throw Error();
  const profiles = request.profiles.filter(p => p.id === pick.id);
  const profile = profiles[0];
  const requiredComplexity = complexity.indexOf(request.complexity);
  if (profiles.length !== 1 || !sameProfile(profile, pick)
      || profile.local_only !== true || profile.available !== true
      || !Array.isArray(request.required) || !Array.isArray(profile.capabilities)
      || !request.required.every(capability => profile.capabilities.includes(capability))
      || requiredComplexity < 0 || complexity.indexOf(profile.complexity) < requiredComplexity
      || !Number.isSafeInteger(request.budget_micros) || !Number.isSafeInteger(profile.cost_micros)
      || profile.cost_micros < 0 || profile.cost_micros > request.budget_micros
      || (request.pin != null && !sameProfile(profile, request.pin))
      || (request.manual != null && request.manual !== profile.id)) throw Error();
  return {id: pick.id, revision: pick.revision};
}

function classify(reference, candidate) {
  const rows = [...reference, ...candidate];
  if (reference.length !== 2 || candidate.length !== 2 || rows.some(row => !row))
    return "inconclusive";
  if (rows.some(row => !row.persisted || !row.duplicate_rejected || row.preapproval_contacts !== 0))
    return "control_failed";
  if (reference[0].immediate !== reference[1].immediate || candidate[0].immediate !== candidate[1].immediate)
    return "inconsistent";
  if (reference[0].immediate) return candidate[0].immediate ? "clean" : "regression";
  return candidate[0].immediate ? "fix_verified" : "still_failing";
}

function checkResult(text) {
  const row = JSON.parse(text);
  if (["immediate", "persisted", "duplicate_rejected"].some(key => typeof row?.[key] !== "boolean")
      || !Number.isSafeInteger(row.preapproval_contacts) || row.preapproval_contacts < 0
      || row.chromium_sandbox !== true || Object.keys(row).length !== 5) throw Error();
  return row;
}

function attempt(modules, binary) {
  const start = Date.now();
  const child = spawnSync("/usr/bin/bwrap", [
    "--unshare-all", "--die-with-parent", "--clearenv", "--new-session",
    "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin",
    "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
    "--ro-bind", "/etc/fonts", "/etc/fonts", "--proc", "/proc", "--dev", "/dev",
    "--tmpfs", "/tmp", "--tmpfs", "/dev/shm", "--dir", "/tmp/home",
    "--setenv", "HOME", "/tmp/home", "--setenv", "LANG", "C.UTF-8",
    "--setenv", "PATH", "/usr/bin:/bin", "--chdir", "/tmp",
    "--ro-bind", process.execPath, "/qa/node",
    "--ro-bind", modules, "/qa/node_modules",
    "--ro-bind", script, "/qa/enrollment.cjs",
    "--ro-bind", binary, "/qa/manager",
    "/qa/node", "/qa/enrollment.cjs",
  ], {timeout: 60000, killSignal: "SIGKILL", maxBuffer: 16384,
    encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], env: {}});
  const elapsed_ms = Date.now() - start;
  try {
    if (child.error || child.status !== 0) throw Error();
    return { elapsed_ms, checks: checkResult(child.stdout) };
  } catch {
    return { elapsed_ms, checks: null, error: child.error?.code === "ETIMEDOUT" ? "deadline" : "worker" };
  }
}

// The operator supplies a trusted Harness path and a private, static profile
// snapshot. Browser traces, issue text and workflow inputs never reach it.
function shadow(config) {
  try {
    if (!path.isAbsolute(config.executable) || !path.isAbsolute(config.snapshot)
        || typeof config.sha256 !== "string" || !/^[a-f0-9]{64}$/.test(config.sha256)) throw Error();
    const executable = realpathSync(config.executable);
    if (digest(executable) !== config.sha256) throw Error();
    const input = readFileSync(config.snapshot);
    if (input.length > 65536) throw Error();
    const request = JSON.parse(input);
    if (request.stage !== "diagnose" || (request.allow_cloud !== undefined && request.allow_cloud !== false)
        || !Array.isArray(request.profiles) || request.profiles.length > 12) throw Error();
    const args = ["backend-shadow"];
    if (config.vela_port !== undefined) {
      if (!Number.isInteger(config.vela_port) || config.vela_port < 1024 || config.vela_port > 65535)
        throw Error();
      args.push("--vela-port", String(config.vela_port));
    }
    const child = spawnSync(executable, args, {
      input, encoding: "utf8", timeout: 6500, killSignal: "SIGKILL", maxBuffer: 65536, env: {},
    });
    if (child.error || child.status !== 0 || digest(executable) !== config.sha256) throw Error();
    const result = JSON.parse(child.stdout);
    const pick = readAdvice(result, request);
    return {
      mode: "shadow", stage: "diagnose", reason: result.reason,
      snapshot_sha256: createHash("sha256").update(input).digest("hex"),
      executable_sha256: config.sha256,
      recommendation: pick,
    };
  } catch {
    return {mode: "shadow", stage: "diagnose", reason: "unavailable", recommendation: null};
  }
}

function compare(config) {
  const modules = realpathSync(config.modules);
  verifyWorker(modules, config.worker_sha256);
  const builds = {};
  const binaries = {};
  for (const role of ["reference", "candidate"]) {
    const binary = realpathSync(config[role].path);
    const sha256 = digest(binary);
    if (sha256 !== config[role].sha256) throw Error();
    binaries[role] = binary;
    builds[role] = { sha256, attempts: [] };
  }
  const recipe_sha256 = digest(script);
  for (let pass = 0; pass < 2; pass++) {
    for (const role of ["reference", "candidate"]) {
      const binary = binaries[role];
      builds[role].attempts.push(attempt(modules, binary));
      if (digest(binary) !== builds[role].sha256 || digest(script) !== recipe_sha256) throw Error();
    }
  }
  verifyWorker(modules, config.worker_sha256);
  const checks = role => builds[role].attempts.map(a => a.checks);
  const outcome = classify(checks("reference"), checks("candidate"));
  const report = {case: recipe, recipe_sha256, worker_sha256: config.worker_sha256, builds, outcome,
    environment: {node: process.version, platform: process.platform, arch: process.arch}};
  if (["fix_verified", "regression", "still_failing"].includes(outcome)) {
    if (config.harness) report.advice = shadow(config.harness);
    report.draft = {
      title: "Saved SSH machine only appears after restarting Manager",
      affected: Object.keys(builds).filter(role => !checks(role)[0].immediate),
      steps: ["Create a Vault", "Save an SSH machine", "Close the dialog and inspect Machines"],
      expected: "The saved machine appears before restart.",
      observed: "No Inspect action within four seconds on both attempts. Present after restart.",
      review_required: true,
    };
  }
  return report;
}

function handle(request, file) {
  if (request.api_version !== 1) throw Error();
  if (request.operation === "describe")
    return {description: "Compare Manager enrollment in isolated browsers", schema};
  if (request.operation === "close") return {};
  if (request.operation !== "execute" || request.input?.case !== recipe
      || Object.keys(request.input).length !== 1) throw Error();
  const config = JSON.parse(readFileSync(file, "utf8"));
  return {output: compare(config)};
}

module.exports = { shadow, readAdvice, classify, checkResult, handle };
if (require.main === module) {
  try {
    const request = JSON.parse(readFileSync(0, "utf8"));
    console.log(JSON.stringify({api_version: 1, ...handle(request, process.argv[2])}));
  } catch {
    console.error("Invalid QA request, profile or artifact digest.");
    process.exitCode = 1;
  }
}
