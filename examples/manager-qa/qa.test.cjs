"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { classify, checkResult, handle } = require("./qa.cjs");
const pass = {immediate:true, persisted:true, duplicate_rejected:true, preapproval_contacts:0};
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
  for (const change of [{immediate:"yes"},{preapproval_contacts:-1},{secret:"redact"}])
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
