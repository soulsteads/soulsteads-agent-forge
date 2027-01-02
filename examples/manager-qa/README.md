# Verify Manager machine enrollment

> **Qualification pending:** This is a local synthetic QA prototype. Manager #119 has merged. The optional Harness advisory revision and the complete worker still require independent qualification. Keep the example unscheduled and use disposable environments. Review drafts and advice against the run evidence before acting.

Compare two trusted Linux Manager binaries with a single Forge workflow. Each browser saves a synthetic SSH machine, checks visibility before restarting Manager, tries a duplicate, then checks persistence after restart. A local listener counts unexpected SSH attempts. The review draft stays in the run output.

## Worker prerequisites (qualification pending)

Use a dedicated Debian Linux worker with Bubblewrap at `/usr/bin/bwrap`, working unprivileged namespaces, Node 22 or newer, Playwright in a dedicated node_modules directory and Chromium at `/usr/lib/chromium/chromium`. Both builds need Vault. Use a consistent build environment, keep each build in its own directory and verify the two artifacts independently. The original comparison uses Manager `de248d6e` and `38d9ff51` from [#119](https://github.com/soulsteads/soulsteads-agent-manager/pull/119).

The plugin runs with Forge’s OS privileges. Use only reviewed builds and dependencies in operator-controlled, immutable paths. The browser worker gets a fresh temporary home, an isolated network, read-only system tools, fonts, Node, Playwright, the test script and one Manager binary. Apply CPU and memory limits at the worker boundary. Reserve a separate VM for untrusted sources. The plugin never retries without isolation. Chromium sandboxing must also be enabled; native qualification must independently verify that the browser starts with its sandbox active inside the worker, and that a sandbox startup failure is recorded as inconclusive without an unsandboxed retry. This source setting alone is not evidence of effective runtime containment.

Save a private `profile.json` outside the checkout. Set the binary paths and full SHA-256 values. From the reviewed worker, use the Node executable that runs the plugin to run `node examples/qa-worker-runtime.cjs /opt/qa/node_modules` and copy its output to `worker_sha256`. The digest covers Node, Bubblewrap, Chromium and the dedicated modules tree. Qualify the host libraries and OS image separately.

```json
{
  "reference": {"path": "/opt/qa/reference/manager", "sha256": "REFERENCE_DIGEST"},
  "candidate": {"path": "/opt/qa/candidate/manager", "sha256": "CANDIDATE_DIGEST"},
  "modules": "/opt/qa/node_modules",
  "worker_sha256": "WORKER_DIGEST"
}
```

While Forge is stopped add this entry to the existing `plugins` object in the private configuration. Use absolute paths. Add `plugin.manager_qa` to the intended actor’s allowed types. Preserve the other settings and restart Forge.

```json
{
  "plugin.manager_qa": {
    "command": ["/usr/bin/node", "/opt/qa/manager-qa/qa.cjs", "/opt/qa/profile.json"],
    "timeout_seconds": 290
  }
}
```

## Expected dashboard flow after qualification

1. Open **Plugins** and check that **plugin.manager_qa** appears. Open **Workflows → New workflow** and name it `manager-enrollment-qa`.
2. Choose **Edit as JSON**. Copy the **definition** object from the first work entry in [import.json](import.json), then choose **Apply JSON to builder → Validate → Create workflow**. Alternatively, use the complete file for Forge’s definitions import.
3. Choose **Run**. In **Runs**, open **Final output** and check the report outcome. A successful Forge run means the comparison completed. The report determines whether the product passed.
4. Preserve the qualified run ID and evidence before evaluating a reported finding. Keep recurring schedules disabled while worker isolation and teardown remain unqualified. Review before posting or closing a finding.

## Interpret the evidence

The plugin alternates reference and candidate twice. Each attempt has a 60-second deadline. Each visibility assertion allows four seconds after closing the successful save dialog. A valid comparison needs duplicate rejection, successful persistence and zero preapproval contacts.

| Outcome | Meaning |
| --- | --- |
| fix_verified | The reference failed twice and the candidate passed twice. |
| regression | Only the candidate failed twice. |
| still_failing | Both builds failed the target assertion twice. |
| clean | Both passed twice. |
| inconsistent | Repeats disagree. Investigate timing before reporting a defect. |
| control_failed | Another prerequisite assertion failed. Review the recorded checks. |
| inconclusive | A worker failed, timed out or returned invalid evidence. Check the worker prerequisites. |

Compare a fixed build with itself for the clean control. An empty modules directory provides a broken-fixture control. Neither should create a draft. Digests bind the report to binaries and recipe. Worker stdout, credentials and raw browser logs stay out of the report.

## Proposed local diagnosis advice (qualification pending)

With an Agent Harness build supporting `backend-shadow`, add a `harness` object to the private profile. Set `executable` to its absolute binary path, `sha256` to the full digest of the reviewed binary, and `snapshot` to an absolute operator-owned backend comparison JSON file. Use stage `diagnose` with cloud access disabled. Optionally set `vela_port` to a trusted local Vela service port.

Only reproducible findings request advice. The plugin passes the snapshot alone and checks the recommendation against the snapshot's availability, locality, capabilities, complexity, budget and any manual choice or session pin. The report records the recommended profile and revision, reason and digests of the binary and snapshot. An unavailable advisor leaves the evidence intact. Advice cannot change the runner or dispatch a task.
