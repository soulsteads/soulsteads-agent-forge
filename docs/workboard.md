# Review a Forge run in Workboard

Use Workboard to assign and review a task, and Forge to execute the workflow
that produces its evidence. The example passes a Workboard issue key as an
ordinary Forge parameter. A reviewer checks the exact run before closing the
issue. Each product uses its own authentication and local data.

## Prepare a small task

Start [Forge](install.md#2-set-up-your-home-and-start-forge) with a private
home and dedicated PostgreSQL database. Open Workboard, create a project and
a task, and add an acceptance criterion such as “Check that the report names
the exact issue.” Mark the task ready and claim it as the worker. Retain the
issue key, current revision, and scope-limited claim token privately.
[Workboard setup and task coordination](https://github.com/soulsteads/soulsteads-agent-workboard/blob/main/docs/operations.md)

## Run the workflow

Use a Forge actor that can register and run workflows. Load its token as
described in the [Forge CLI guide](operations.md#operational-cli). From a
source checkout, use the [two-step workflow](../examples/workboard-report/workflow.json)
below. For an installed CLI, save the example JSON to a private file and pass
that path to `--file`.

```bash
issue=TRIAL-1  # Replace with your claimed Workboard issue key.
workflow=examples/workboard-report/workflow.json

soulsteads-forge workflows validate --file "$workflow" &&
soulsteads-forge workflows create local-project-report --file "$workflow" &&
soulsteads-forge workflows run local-project-report \
  --param "issue=$issue" --key "${issue}-report" --wait
```

Reuse the registered workflow for later issues. The two echo steps run without
a model, plugin, or Workboard connection. Confirm `SUCCESS` and the final report
for the selected issue. Inspect the exact run with the printed ID, or go to
**Runs** in the Forge dashboard and open the run to see **Final output**.

```bash
soulsteads-forge runs show RUN_ID
```

## Submit and review the evidence

As the assigned worker, attach the run ID to the Workboard issue as an
evidence reference. A reference can be `forge-run:RUN_ID`, with a short
summary of the final report. Submit using the current issue revision and
claim token. The different reviewer opens that exact Forge run using their
own authorized access, checks the final output, and approves the current
Workboard submission before closing the issue. On a closed issue, expand
**Submission record** to see the retained run reference.
[Workboard evidence-backed closure](https://github.com/soulsteads/soulsteads-agent-workboard/blob/main/docs/operations.md#evidence-backed-closure)

If the Forge client loses its response, inspect the known run ID or repeat
the same invocation with the same request key and parameters. After a service
restart, use the same Forge home and database to read the retained run. For a
failed or uncertain run, inspect its steps and follow the
[Forge recovery guide](recovery.md) before requesting another attempt.
