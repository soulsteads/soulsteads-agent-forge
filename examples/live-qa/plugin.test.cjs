"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { join } = require("node:path");
const fs = require("node:fs");
const os = require("node:os");
const { handle, checkConfig, readResult, stages } = require("./plugin.cjs");
const file = join(__dirname, "profile.json");
const config = require("./profile.json");
const bundle = require("./import.json");
const { type, input } = bundle.work[0].definition.input.steps[0].action;
const execute = { api_version: 1, operation: "execute", input };

test("the manual workflow uses an advertised profile without disclosing config", () => {
  assert.equal(type, "plugin.live_qa");
  assert.equal(bundle.schedules, undefined);
  const { schema } = handle({ api_version: 1, operation: "describe" }, file);
  assert.deepEqual(schema.properties.case.enum, [input.case]);
  assert.deepEqual(schema.properties.profile.enum, Object.keys(config.profiles));
  assert(schema.properties.profile.enum.includes(input.profile));
  assert(!JSON.stringify(schema).includes(config.profiles[input.profile].prompt));
  assert.deepEqual(handle({ api_version: 1, operation: "close" }), {});
});
test("workflow input cannot add commands, override a prompt or supply a new destination", () => {
  for (const override of [
    { case: "custom" },
    { profile: "constructor" },
    { profile: "../x" },
    { prompt: "new" },
    { command: "whoami" },
    { url: "https://example.org" },
    { token: "secret" },
  ])
    assert.throws(() => handle({ ...execute, input: { ...input, ...override } }, file));
  assert.throws(() => handle({ ...execute, api_version: 2 }, file));
});
test("pins and real model settings are validated before launch", () => {
  for (const override of [
    { context: 0 },
    { context: 1.5 },
    { alias: 'x"\n' },
    { model: "--host" },
    { expected: " " },
    { key: "secret" },
  ]) {
    const c = structuredClone(config);
    Object.assign(c.profiles[input.profile], override);
    assert.throws(() => checkConfig(c));
  }
  const c = structuredClone(config);
  c.artifacts.weights.sha256 = "abcd";
  assert.throws(() => checkConfig(c));
  for (const version of [undefined, 123, "latest", "0.4.0\nprivate", "0.4.0\n"]) {
    const candidate = structuredClone(config);
    candidate.artifacts.router.version = version;
    assert.throws(() => checkConfig(candidate));
  }
});
test("a mismatched artifact stops before isolation and produces a safe review result", (t) => {
  const dir = fs.mkdtempSync(join(os.tmpdir(), "live-test-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const c = structuredClone(config);
  c.artifacts.router.path = __filename;
  const local = join(dir, "private.json");
  fs.writeFileSync(local, JSON.stringify(c));
  const { output } = handle(execute, local);
  assert.equal(output.outcome, "inconclusive");
  assert.equal(output.stopped_at, "preflight");
  assert.equal(output.review_required, true);
  assert.deepEqual(output.checks, []);
  for (const privateValue of [__filename, dir, c.profiles[input.profile].prompt])
    assert(!JSON.stringify(output).includes(privateValue));
});
const complete = {
  outcome: "passed",
  checks: stages,
  generated_tokens: 3,
  versions: ["soulsteads-router 0.4.0", "soulsteads-agent-messaging 0.9.1", "soulsteads-harness 0.4.0"],
  router_version: "soulsteads-router 0.5.0",
  chromium: "145.0.1.1",
  playwright: "1.60.0",
  chromium_sandbox: true,
};
const read = (overrides) => readResult(JSON.stringify({ ...complete, ...overrides }), config.artifacts);
test("passing requires an ordered complete run, model activity and browser identity", () => {
  assert.equal(read({}).outcome, "passed");
  for (const override of [
    { checks: [] },
    { checks: stages.slice(0, -1) },
    { checks: stages.slice().reverse() },
    { generated_tokens: 0 },
    { generated_tokens: "3" },
    { versions: [] },
    { versions: ["soulsteads-harness 0.4.0", complete.versions[1], complete.versions[2]] },
    { versions: [complete.versions[0], "soulsteads-agent-messaging 0.9.0", complete.versions[2]] },
    { router_version: "soulsteads-router 0.5.1" },
    { chromium: "secret" },
    { chromium_sandbox: false },
    { stopped_at: "answer" },
  ])
    assert.throws(() => read(override));
});
test("preserve a real mismatch separately from unavailable infrastructure and discard raw logs", () => {
  for (const outcome of ["failed", "inconclusive"]) {
    const partial = { checks: stages.slice(0, -2), stopped_at: "answer", outcome, stderr: "private" };
    const result = read(partial);
    assert.equal(result.outcome, outcome);
    assert.equal(result.stderr, undefined);
    assert.throws(() => read({ ...partial, stopped_at: "restart" }));
  }
});

test("the worker requests the native Chromium sandbox without a fallback", () => {
  const source = fs.readFileSync(join(__dirname, "worker.cjs"), "utf8");
  assert.equal((source.match(/chromium\.launch\(/g) || []).length, 1);
  assert.match(source, /chromium\.launch\(\{\s*executablePath: "\/usr\/lib\/chromium\/chromium",\s*chromiumSandbox: true,\s*\}\)/);
  assert.doesNotMatch(source, /--no-sandbox|chromiumSandbox:\s*false/);
});
