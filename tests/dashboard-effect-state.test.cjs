"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

test("an unsettled receipt does not put a running workflow into recovery", () => {
  const source = fs.readFileSync(path.join(__dirname, "../assets/forge-views.js"), "utf8");
  const render = vm.runInNewContext(source.slice(source.indexOf("function effectsTable("),
    source.indexOf("function reconcilePanel(")) + "\neffectsTable", {
    h: (tag, attrs, ...children) => [attrs.text, ...children],
    chip: value => value, td: cell => cell, brief: () => "",
    table: (_, rows) => rows, U: { scrollTable: (_, rows) => rows },
  });
  const display = status => JSON.stringify(render({ status, effects: [
    { effect_id: "a", state: "uncertain" }, { effect_id: "b", state: "completed" },
  ] }));
  const active = display("PENDING");
  assert.match(active, /UNSETTLED/);
  assert.match(active, /COMPLETED/);
  assert.doesNotMatch(active, /RECOVERY_REQUIRED|recovery action/);
  const interrupted = display("RECOVERY_REQUIRED");
  assert.match(interrupted, /RECOVERY_REQUIRED/);
  assert.match(interrupted, /recovery action/);
});
