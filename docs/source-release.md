# Source snapshots

**[Agent Forge](../README.md)**  /  [All guides](guide.md)

Use this page before publishing a source snapshot. Confirm the exact tracked source and notice metadata; source checks alone do not qualify binary packaging.

A public source snapshot contains the files needed to build, inspect and test Agent Forge. `public-source.allowlist` lists its complete tracked file set. `THIRD_PARTY_NOTICES.md` lists the locked dependencies and their declared licenses. This check is for source snapshots; binary distributions and vendored dependencies must carry their required license texts and notices separately. Check the exact committed tree with:

```sh
python3 scripts/check_public_source.py --revision HEAD --scope public
python3 scripts/check_notices.py --revision HEAD
```

To export a source archive, run `python3 scripts/export_source.py HEAD OUTPUT`, where `OUTPUT` is a new directory outside the repository. The exporter reads only regular files from the selected Git commit and records mode, size and SHA-256 in a separate manifest. Local edits, untracked files, and Git history are not included. Use an operator-owned output directory; neither it nor its parents may be symbolic links.

See [verification](support.md#verification) for build and test commands. A verified source archive is not evidence of a deployed service or a hosted CI result.

## Maintain the root installer

`install.sh` is self-contained generated Bash from [Platform at `147755ea`](https://github.com/soulsteads/soulsteads-platform/tree/147755eab640fb8271acab05cb8f6dd97f81062c/tooling/installer). Maintainers can reproduce it from that exact Platform checkout with `python3 -B tooling/installer/generate_dynamic.py forge --check /absolute/path/to/install.sh`. The existing source verification hook checks the independently fixed generated-script SHA-256. No runtime Platform fetch is needed. The installed CLI is checked against the selected release version; a differing existing executable is not overwritten. PostgreSQL provisioning remains a separate operator step.
