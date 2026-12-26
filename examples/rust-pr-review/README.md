# Rust PR reviewer

**[Agent Forge](../../README.md)**  /  [All guides](../../docs/guide.md)

Use this example for a bounded, reviewable report on one exact patch. It is not an independent human approval or automated merge action.

**On this page:** [Setup](#setup) · [Import the workflow](#import-the-workflow) · [Run a review](#run-a-review) · [Failure and scope limits](#failure-and-scope-limits)

This workflow reviews the textual changes introduced by a specific pull request. It records the repository label, PR number, base, head, merge base and patch SHA-256, then sends the bounded patch to a configured model for one review pass. Forge validates the response schema and stores the result with the run. The separate citation check verifies that each finding quotes a line added or removed in the exact patch.

The report covers concrete regressions such as incorrect error handling, panics, overflow, async and cancellation problems, unsafe invariants, and missing tests. It contains a summary, up to four prioritized findings (`P1`–`P3`), and review limitations. **No approval, comment, merge, checkout, build, or test is performed by this example.** An empty `findings` array means the model reported none, not that the PR is safe to merge. Citation verification proves the location and quote, not the model's interpretation.

## Setup

- A running Forge instance and an actor allowed to register and execute `workflow`, `echo`, `agent` and `model` work.
- An operator-configured OpenAI-compatible model alias named `rust-review`. Use a model with enough context for the patch and capable of emitting compact JSON in one turn. The agent has no tools or harness. Add the alias to the `models` object in the private Forge `config.json` while the service is stopped. For example, for a model you actually serve locally:

  ```json
  {
    "rust-review": {
      "base_url": "http://127.0.0.1:8000/v1",
      "model": "your-served-model-id"
    }
  }
  ```

  When authentication is required, set `key_env` to a credential variable **name** available to the Forge service. Do not put the credential value in the definition or parameters. Restart the service to load the configuration. Submit only code you are authorized to send to that model. Forge retains run evidence, including submitted parameters; keep review files private and out of Git.
- Python 3 and a Git version that supports `--attr-source` (tested with Git 2.43 and 2.51). Use a trusted local clone, including its local Git configuration and `info/attributes`, with the PR's base and head commits and their history already fetched. The helper disables lazy fetching and Git transports. `--project` and `--pr` are operator-supplied labels.

## Import the workflow

In the dashboard, open **Transfer → Work and schedule definitions**, choose [`import.json`](import.json), leave replacement off, select **Validate (dry run)**, and then select **Import** if the preview is clean. Or use the CLI from the Agent Forge source root:

```sh
soulsteads-forge definitions import examples/rust-pr-review/import.json --dry-run
soulsteads-forge definitions import examples/rust-pr-review/import.json
```

This installs `rust-pr-review` without creating a schedule or starting a review. Re-importing the same definition is a no-op. If an earlier import reports a collision, inspect the stored definition with `soulsteads-forge workflows show rust-pr-review`. To replace it after reviewing the changes, preview with `definitions import examples/rust-pr-review/import.json --replace --dry-run` before applying the import with `--replace`. Forge blocks replacement while a run is unsettled.

## Run a review

From the Agent Forge source root, set `REPO` to the trusted clone, `PROJECT` to `owner/repo`, `PR` to the PR number, and `BASE_SHA` and `HEAD_SHA` to the **full** commit IDs from the same PR metadata observation. Create a fresh private `REVIEW_DIR` for generated files. Set `REVIEW_KEY` to a unique key for this review, such as `review-42-v1`. If you use GitHub CLI, `gh pr view "$PR" --repo "$PROJECT" --json baseRefOid,headRefOid` gives the IDs. Fetch any missing objects separately before preparing the review.

```sh
(
  set -eu
  umask 077
  python3 examples/rust-pr-review/review_packet.py prepare \
    --repo "$REPO" --project "$PROJECT" --pr "$PR" \
    --base "$BASE_SHA" --head "$HEAD_SHA" > "$REVIEW_DIR/params.json"
  soulsteads-forge workflows run rust-pr-review --params "$REVIEW_DIR/params.json" \
    --key "$REVIEW_KEY" --wait --json > "$REVIEW_DIR/submission.json"
  RUN_ID=$(python3 -c 'import json, sys; print(json.load(sys.stdin)["run_id"])' \
    < "$REVIEW_DIR/submission.json")
  soulsteads-forge runs show "$RUN_ID" --json > "$REVIEW_DIR/run.json"
  python3 examples/rust-pr-review/review_packet.py verify \
    "$REVIEW_DIR/params.json" "$REVIEW_DIR/run.json" > "$REVIEW_DIR/review.json"
)
```

`review.json` records checks of the native run's workflow and submitted parameters, the prepared patch digest, and changed-line citations. The summary, diagnoses, priorities, and recommendations are unverified model assessments. Forge can show **SUCCESS** on the dashboard's **Runs** page as soon as the model output passes schema validation. Use the verifier's exit status to confirm the separate evidence checks. Keep the original `params.json` with the run export, compare the live PR base and head before using the result, and independently check CI and the findings before sharing them.

The inspection shows small parameter objects in full. For larger packets, Forge retains the original input and shows a bounded preview with a verified `params_sha256` alongside it. The verifier compares that digest with the complete prepared packet. Some older servers only provide the preview. Forge also withholds the digest when it redacts the original input.

If the inspection omits `work_id`, `params`, or the digest needed for a preview, read the original run again with `soulsteads-forge runs show RUN_ID --json` from the Forge instance that owns it. Use that record and the retained packet to verify offline. Leave the result unchecked if the evidence remains unavailable. Reading the original run does not dispatch a new review.

If waiting times out or a request outcome is uncertain, inspect the known run ID with `soulsteads-forge runs show RUN_ID`. If admission returned no ID, repeat only the `workflows run` command with the original parameter file and key to recover the existing admission. For a recovery-required state, inspect the retained effects and follow the [recovery guide](../../docs/recovery.md) before taking further action. A run can retain a completed provider call even when Forge rejects the output. Before deciding whether to start a separate review, confirm the previous run status and effect state, then compare both PR commit IDs with `params.json`. Prepare a fresh packet for changed commits and use a new key for any deliberate new review.

## Failure and scope limits

- Only the committed merge-base-to-head patch is included. The helper rejects patches above 32 KiB, numbered evidence above 48 KiB, or a serialized parameter file above 256 KiB rather than silently truncating them. Binary changes, submodule changes and unsupported paths are refused. For a large PR, review smaller independently pinned changes or use a different review process.
- The model does not see unchanged source outside diff context, CI results, or repository history. Generated code and changes without textual hunks may require separate inspection. Do not interpret this as repository-wide coverage.
- If Forge rejects the model response or the verifier rejects a citation, inspect the exact run and failing step. Do not treat a malformed or unanchored finding as a review result, and do not hide ambiguous provider effects by retrying automatically.
