// One clean network and temporary home per attempt, provided by the QA worker.
"use strict";
const { spawn } = require("node:child_process");
const { randomBytes } = require("node:crypto");
const { once } = require("node:events");
const fs = require("node:fs");
const net = require("node:net");
const { chromium } = require("playwright");

async function main() {
  const root = fs.mkdtempSync("/tmp/enrollment-");
  const write = (name, data) => fs.writeFileSync(root + "/" + name, data, { mode: 0o600 });
  const key = randomBytes(32).toString("hex");
  write("key", key);
  write("fleet.toml", "[[machine]]\nid='local'\nlocal='" + root + "/node.toml'\n");
  write("node.toml", "id='local'\n");
  const {publicKey} = require("node:crypto").generateKeyPairSync("ed25519");
  const raw = Buffer.from(publicKey.export({format:"jwk"}).x, "base64url");
  const pin = "ssh-ed25519 " + Buffer.concat([Buffer.from([0,0,0,11]), Buffer.from("ssh-ed25519"),
    Buffer.from([0,0,0,32]), raw]).toString("base64");
  let contacts = 0;
  const peer = net.createServer(s => { contacts++; s.destroy(); }).listen(0,"127.0.0.1");
  await once(peer, "listening");
  let manager, browser;
  async function stop() {
    if (manager && manager.exitCode === null && manager.signalCode === null) {
      const done = once(manager, "exit");
      manager.kill();
      await done;
    }
  }
  try {
    browser = await chromium.launch({executablePath:"/usr/lib/chromium/chromium", chromiumSandbox:true});
    const sandbox = await browser.newPage();
    await sandbox.goto("chrome://sandbox");
    const status = await sandbox.locator("body").innerText();
    await sandbox.close();
    if (!/PID namespaces\s+Yes/.test(status) || !/Seccomp-BPF sandbox\s+Yes/.test(status)) throw Error();
    const page = await browser.newPage();
    page.setDefaultTimeout(12000);
    const button = (name, scope=page) => scope.getByRole("button",{name,exact:true});
    const dialog = page.getByRole("dialog",{name:"Add machine"});
    async function signIn() {
      manager = spawn("/qa/manager", ["serve",root,"--port","0"], {stdio:["ignore","pipe","ignore"]});
      const [line] = await once(manager.stdout,"data");
      const origin = line.toString().trim();
      if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(origin)) throw Error();
      await page.goto(origin + "/?view=machines");
      await page.getByLabel("Access key").fill(key);
      await button("Sign in").click();
      await button("Add machine").waitFor();
    }
    async function enroll() {
      await button("Add machine").click();
      for (const [name,value] of [
        ["Hostname or IP address","127.0.0.1"],
        ["Machine ID (must match the remote helper)","lab"],
        ["SSH username","operator"],
        ["SSH port",String(peer.address().port)],
        ["Trusted SSH host public key",pin],
      ]) await dialog.getByLabel(name).fill(value);
      await dialog.getByRole("checkbox").check();
      await button("Save machine",dialog).click();
    }
    await signIn();
    await button("Vault").click();
    await page.getByLabel("Vault passphrase").fill(randomBytes(24).toString("hex"));
    await button("Create vault").click();
    await button("Add credential").waitFor({timeout:30000});
    await button("Machines").click();
    const saved = page.waitForResponse(r => r.url().endsWith("/api/machine-enrollments") && r.request().method()==="POST");
    await enroll();
    if ((await saved).status() !== 201) throw Error();
    await dialog.getByRole("status").filter({hasText:/Restart Agent Manager|Open Vault/}).waitFor();
    await button("Close",dialog).click();
    const machine = button("Inspect machine lab");
    const visible = async () => {
      try { await machine.waitFor({timeout:4000}); return true; }
      catch (e) {
        if (e.name !== "TimeoutError" || !await button("Add machine").isVisible() || manager.exitCode !== null) throw e;
        return false;
      }
    };
    const immediate = await visible();
    await enroll();
    await dialog.getByRole("status").filter({hasText:"already registered"}).waitFor();
    await stop();
    await signIn();
    const persisted = await visible();
    await stop();
    console.log(JSON.stringify({immediate,persisted,duplicate_rejected:true,preapproval_contacts:contacts,chromium_sandbox:true}));
  } finally {
    await browser?.close();
    await stop();
    peer.close();
  }
}
main().catch(() => { process.exitCode = 1; });
