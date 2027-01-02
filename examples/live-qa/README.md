# Test a local model from a browser

Run **live-model-qa** to check whether an installed stack can answer a real chat after Router restarts. A pass requires 13 checks, including a saved agent reply in Chromium, new tokens measured by llama.cpp and the same reply after reloading Messaging without further generation.

## Prepare a dedicated Linux worker

Use a Debian x86-64 worker with Node 22+, Playwright in a dedicated `node_modules`, Chromium at `/usr/lib/chromium/chromium`, fonts, the system CA bundle, tar, gzip and Bubblewrap at `/usr/bin/bwrap`. Unprivileged user namespaces are required. The worker explicitly requests Chromium's native sandbox, in addition to the Bubblewrap isolation. The worker must support both; an unsupported browser sandbox leaves the run inconclusive, never retries with sandboxing disabled. Independently verify the native browser sandbox before using this preview. Reserve enough memory for the model, browser, servers and temporary files. This example uses two CPU threads. Use a dedicated account with resource limits and reviewed, immutable artifacts. The plugin has Forge's OS privileges.

Copy [profile.json](profile.json) outside the checkout. Set absolute paths to your dedicated Playwright modules directory and these six files. Verify releases against upstream checksums and compare full file digests using `sha256sum`. On the reviewed worker, use the Node executable that runs the plugin to run `node examples/qa-worker-runtime.cjs /opt/qa/node_modules` and replace the placeholder `worker_sha256` with its output. The digest covers Node, Bubblewrap, Chromium and the dedicated modules tree. Qualify the host libraries and OS image separately. Keep the profile private and read-only to the service. The four product artifact entries also declare the expected numeric release versions. Keep the version and hash aligned when replacing a product pin.

| Profile field | Tested input |
| --- | --- |
| router | Linux x86-64 archive from [Router v0.4.0](https://github.com/soulsteads/soulsteads-model-router/releases/tag/v0.4.0) |
| candidate | Extracted `soulsteads-router` binary from [Router v0.5.0](https://github.com/soulsteads/soulsteads-model-router/releases/tag/v0.5.0) |
| messaging | Linux x86-64 archive from [Messaging v0.9.1](https://github.com/soulsteads/soulsteads-agent-messaging/releases/tag/v0.9.1) |
| harness | Linux amd64 archive from [Harness v0.4.0](https://github.com/soulsteads/soulsteads-agent-harness/releases/tag/v0.4.0) |
| runtime | Ubuntu x64 CPU archive from [llama.cpp b13844](https://github.com/ggml-org/llama.cpp/releases/tag/b13844) |
| weights | [Qwen2.5 0.5B Instruct GGUF](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF), Q4_K_M, revision `9217f5db79a2` |

The worker extracts each product executable into a fresh home, checks versions, reinstalls and compares the binaries. It replaces Router with the candidate for browser setup. The tests use an isolated network with loopback only, temporary filesystems and fresh accounts. Chromium drives Router enrollment, live discovery and route setup. After restarting Router, it signs in again and checks the alias and unchanged configuration. Messaging starts Harness over ACP with an empty tool list and the saved Router alias. Only the saved agent response counts. There is no external model fallback.

## Run from Forge

While Forge is stopped, add this entry to the private configuration's `plugins` object. Change the three paths and allow `plugin.live_qa` in the intended actor's `types`. Start Forge and confirm the profiles appear under **Plugins**.

```json
{
  "plugin.live_qa": {
    "command": ["/usr/bin/node", "/opt/forge/examples/live-qa/plugin.cjs", "/opt/qa/profile.json"],
    "timeout_seconds": 290
  }
}
```

1. Choose **Transfer → Work and schedule definitions**, load [import.json](import.json), then **Validate (dry run) → Import**. The bundle creates a manual workflow.
2. Open **Workflows → live-model-qa → Run**. In **Runs**, check **Final output → report**. Forge can finish successfully while the product check fails.
3. To try the 2,048-token configuration, make a new workflow with the same definition and change the action's `profile` to `short-context`. Each profile supplies the model's public serving name, route alias, context size, synthetic prompt and exact trimmed answer. The weights pin identifies the model file. To change weights or builds, review and update the file and pin together, adjust the profiles and restart Forge.

Only the case and profile name come from workflow input. Profiles share the same pinned artifacts. Use public labels and synthetic, non-sensitive prompts. Reports include reported versions, hashes, completed checks, token count and duration. Version strings are self-reports checked against the expected role/version, not independent attestation of artifact identity or executed bytes. The supplied archive hashes do not attest the host Node, Chromium, Playwright dependencies or OS/runtime isolation; this example remains a preview until those dependencies, the browser sandbox and cleanup have been independently qualified. Reports omit prompts, responses, credentials, paths and raw logs.

- **passed** means all checks succeeded for this specific model and configuration.
- **failed** identifies a failed assertion. For a negative control, copy a profile, set `expected` to `999999` and check for `stopped_at` equal to `answer` with positive generated tokens.
- **inconclusive** means the run could not establish a result. Check artifact pins at preflight, worker prerequisites at isolation and the last completed check for startup or UI timeouts. The isolated run has a four-minute deadline.

Review failures and inconclusive runs before creating issues or changing deployments. A model mismatch alone cannot identify a product defect.

## Check the official installer separately

The optional operator-run online check needs direct GitHub access and the worker's system trust store. Run it from a private, user-owned directory on a disposable Linux worker with a reviewed copy of Router's `install.sh` from revision `c09a05ca41`. The script and installed binaries must match [installer.json](installer.json). The check gives the installer a fresh environment and a temporary home, runs the actual v0.4.0 installation twice, upgrades to v0.5.0 and removes the home on exit. It prints a JSON result and exits nonzero on failure.

```sh
node /opt/forge/examples/live-qa/install-check.cjs /opt/qa/router/install.sh
```

The browser workflow never invokes this networked check. Run `node --test examples/live-qa/plugin.test.cjs` from the Forge checkout for offline contract tests.
