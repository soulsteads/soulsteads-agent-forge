# Contributing to Agent Forge

You’re welcome here. You don’t need to know the whole codebase or write code to help: a clear bug report, a tested example, or a documentation correction is enough.

## A good first contribution

Try the sample workflow, then improve a confusing setup step, an example, or a dashboard label. A small reproducible report about a run or schedule is welcome.

Use the [workflow guide](docs/flows.md). Run examples against a disposable PostgreSQL database, never a production database.

If you’re not sure where to start, open an [issue](https://github.com/soulsteads/soulsteads-agent-forge/issues) with what you tried and what you’d like to change. For a small, obvious fix, it’s fine to open a pull request directly. For a larger design or behavior change, start a discussion in an issue before investing a lot of time.

## Send a pull request

1. Fork the repository and create a branch from `main`.
2. Keep the change focused. Include a test or docs update where it will help the next person.
3. Open a PR against `main`. Say what changed, why, and what you verified. Link the issue if there is one. A draft PR is fine, especially if you want feedback early.

If you add a public file, update the exact publication classification with it; see the [source release guide](docs/source-release.md). For run reports, give the trigger and expected step result without real inputs or credentials.

For a bug report, include the version or commit, the steps to reproduce, and what you expected instead. Use disposable data. Don’t post access tokens, private logs, or security-sensitive reproductions in a public issue; ask a maintainer how to share them privately.

## Check your change locally

Run `./validate.sh` before requesting review. Include the results and any
skipped checks in your PR. GitHub runs a short Linux check on pull requests.
Dispatch full platform and packaging workflows for release candidates.

From the repository root, `./build.sh` builds the locked release profile and
reuses Cargo's incremental cache. It does not install anything by default. To
copy the binary into a directory you explicitly choose, run
`./build.sh --install-dir /path/to/bin` (requires Python 3). A different existing
binary is not silently overwritten. `./build.sh --help` lists the options.
The default executable is `target/release/soulsteads-forge` (Cargo honors your
configured target directory).

Use the Rust toolchain pinned by CI and Python 3. From the repository root, run the checks relevant to your change:

```sh
cargo fmt --all -- --check
python3 -m unittest discover -s tests -p 'test_*.py' -v
node --test tests/dashboard-*.test.cjs
```

You don’t need to run the whole CI matrix for a first PR. If you couldn’t run a relevant check, just say which one and why. See the [CI workflow](.github/workflows/ci.yml) for the full setup. Contributions follow the repository’s [license](LICENSE).
