"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { classify, checkResult, handle, readAdvice } = require("./qa.cjs");
const pass = {immediate:true, persisted:true, duplicate_rejected:true, preapproval_contacts:0, chromium_sandbox:true};
const fail = {...pass, immediate:false};
const good = [pass, pass];
const bad = [fail, fail];

test("target regression and fixed build require repeated observations", () => {
  assert.equal(classify(good,bad),"regression");
  assert.equal(classify(bad,good),"fix_verified");
  assert.equal(classify(good,good),"clean");
  assert.equal(classify(bad,bad),"still_failing");
});
test("unstable or missing evidence never verifies a fix", () => {
  assert.equal(classify([pass,fail],good),"inconsistent");
  assert.equal(classify([null,fail],good),"inconclusive");
  assert.equal(classify([fail],good),"inconclusive");
  for (const change of [{persisted:false},{duplicate_rejected:false},{preapproval_contacts:1}])
    assert.equal(classify(bad,[pass,{...pass,...change}]),"control_failed");
});
test("workers cannot return arbitrary evidence fields", () => {
  assert.equal(checkResult(JSON.stringify(pass)).immediate,true);
  for (const change of [{immediate:"yes"},{preapproval_contacts:-1},{chromium_sandbox:false},{secret:"redact"}])
    assert.throws(() => checkResult(JSON.stringify({...pass,...change})));
});
test("only the operator profile can supply binaries", () => {
  const request = {api_version:1,operation:"describe"};
  const description = handle(request);
  assert.equal(description.schema.additionalProperties,false);
  const id = description.schema.properties.case.enum[0];
  for (const input of [{case:id, path:"/tmp/test"}, {case:"unknown"}, {}])
    assert.throws(() => handle({...request,operation:"execute",input}));
});

test("missing Harness cannot authorize a decision", () => {
  const { shadow } = require("./qa.cjs");
  assert.equal(shadow({executable:"relative", snapshot:"missing"}).reason,"unavailable");
});

test("shadow advice must name a profile that satisfies the operator snapshot", () => {
  const pick = {id: "offline", revision: "r1"};
  const profile = {...pick, local_only: true, available: true, capabilities: ["structured_output"],
    complexity: "difficult", cost_micros: 10};
  const request = {complexity: "standard", required: ["structured_output"], budget_micros: 10,
    profiles: [profile]};
  const reply = {version: 1, mode: "shadow", stage: "diagnose", reason: "only_eligible",
    recommendation: pick};
  assert.deepEqual(readAdvice(reply, request), pick);
  assert.equal(readAdvice({...reply, recommendation: null}, request), null);
  for (const changed of [{local_only: false}, {available: false}, {revision: "r2"},
    {capabilities: []}, {complexity: "routine"}, {cost_micros: 11}])
    assert.throws(() => readAdvice(reply, {...request, profiles: [{...profile, ...changed}]}));
  for (const changed of [{manual: "other"}, {pin: {...pick, revision: "r2"}},
    {profiles: [profile, profile]}])
    assert.throws(() => readAdvice(reply, {...request, ...changed}));
});

test("import bundle uses the advertised case without scheduling work", () => {
  const bundle = require("./import.json");
  assert.equal(bundle.format, "forge-definitions/v1");
  assert.equal(bundle.schedules, undefined);
  assert.equal(bundle.work.length, 1);
  const [entry] = bundle.work;
  const definition = entry.definition;
  assert.equal(definition.type, "workflow");
  assert.equal(definition.input.steps.length, 1);
  const [step] = definition.input.steps;
  const schema = handle({api_version: 1, operation: "describe"}).schema;
  assert.equal(step.action.type, "plugin.manager_qa");
  assert.deepEqual(step.action.input, {case: schema.properties.case.enum[0]});
  assert.equal(definition.input.output.report.$ref, "/steps/" + step.id + "/output");
});
