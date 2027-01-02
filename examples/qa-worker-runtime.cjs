"use strict";
const {createHash} = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");

function digest(file) {
  const hash = createHash("sha256");
  const buffer = Buffer.alloc(1024 * 1024);
  const fd = fs.openSync(file, "r");
  try {
    for (;;) {
      const count = fs.readSync(fd, buffer);
      if (count === 0) return hash.digest("hex");
      hash.update(buffer.subarray(0, count));
    }
  } finally {
    fs.closeSync(fd);
  }
}

function moduleEntries(root, directory = root) {
  const result = [];
  for (const entry of fs.readdirSync(directory, {withFileTypes: true})) {
    const item = path.join(directory, entry.name);
    const name = path.relative(root, item);
    if (entry.isDirectory()) {
      result.push(...moduleEntries(root, item));
    } else if (entry.isFile()) {
      result.push([name, digest(item)]);
    } else if (entry.isSymbolicLink()) {
      const target = fs.readlinkSync(item);
      if (path.isAbsolute(target) || !fs.realpathSync(item).startsWith(root + path.sep))
        throw Error("Worker module links must stay within the modules directory");
      result.push([name, target, "link"]);
    } else {
      throw Error("Unsupported file in worker modules");
    }
  }
  return result;
}

function workerIdentity(modules) {
  const root = fs.realpathSync(modules);
  const files = [process.execPath, "/usr/bin/bwrap", "/usr/lib/chromium/chromium"];
  const inputs = [files.map(digest), moduleEntries(root).sort((a, b) => a[0] < b[0] ? -1 : 1)];
  return createHash("sha256").update(JSON.stringify(inputs)).digest("hex");
}

function verifyWorker(modules, expected) {
  if (typeof expected !== "string" || !/^[a-f0-9]{64}$/.test(expected)
      || workerIdentity(modules) !== expected) throw Error("Worker runtime digest mismatch");
}

module.exports = {digest, verifyWorker};
if (require.main === module) console.log(workerIdentity(process.argv[2]));
