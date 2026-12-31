// Operator-only online check. This file is never invoked by the Forge workflow.
"use strict";
const fs = require("node:fs");
const { execFileSync } = require("node:child_process");
const { createHash } = require("node:crypto");
const { join } = require("node:path");
const pins = require("./installer.json");
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

function check(script) {
  const source = fs.readFileSync(script);
  if (sha256(source) !== pins.sha256) throw Error();
  const home = fs.mkdtempSync(join(process.cwd(), ".router-install-"));
  const env = {
    HOME: home,
    PATH: "/usr/bin:/bin",
    TMPDIR: home,
    XDG_CONFIG_HOME: join(home, ".config"),
    XDG_DATA_HOME: join(home, ".local/share"),
  };
  for (const key of ["HTTPS_PROXY", "https_proxy", "NO_PROXY", "no_proxy", "SSL_CERT_FILE"])
    if (process.env[key]) env[key] = process.env[key];
  const exe = join(home, ".soulsteads/bin/soulsteads-router");
  try {
    const options = { env, cwd: home, timeout: 120000, stdio: ["ignore", "pipe", "pipe"] };
    fs.writeFileSync(join(home, "install.sh"), source, { flag: "wx" });
    for (const release of [pins, pins, pins.upgrade]) {
      execFileSync("/usr/bin/bash", ["install.sh", "--version", release.tag], options);
      if (
        sha256(fs.readFileSync(exe)) !== release.binary_sha256 ||
        execFileSync(exe, ["--version"], options).toString().trim() !==
          "soulsteads-router " + release.tag.slice(1)
      )
        throw Error();
    }
    return {
      product: "router",
      tag: pins.tag,
      upgrade: pins.upgrade,
      checks: ["fresh_install", "repeat_install", "upgrade"],
      outcome: "passed",
      installer_sha256: pins.sha256,
      binary_sha256: pins.binary_sha256,
    };
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
}
try {
  process.umask(0o077);
  console.log(JSON.stringify(check(process.argv[2])));
} catch {
  console.error("Router installer verification failed. Check script pin, network and release.");
  process.exitCode = 1;
}
