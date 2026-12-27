# Pinned Soulsteads Platform source

The fixed `platform/` Git submodule is the reviewed source of truth:
[Soulsteads Platform at 9b1cd29](https://github.com/soulsteads/soulsteads-platform/tree/9b1cd292266ca56c4e20004e479198d3e01951dc).
Only the selected generated source snapshots are retained for reproducible
builds and standalone source archives.

- `rust-owner-input` supplies the username and password rules for local browser accounts. Enrollment, storage, and sign-in stay in this product.
- `python-release` supplies the release build helper; its source bytes are unchanged.
- `python-json-pairs` supplies duplicate JSON field rejection only. Forge retains its exact public-source classification, manifest and pin validation, and exception types/messages.

The bundle manifest SHA-256 is `48f4656a05923203dcbbf25699ebee6411868179ea7d9c74f635be7d11ff6068`.
The root LICENSE covers the same Apache-2.0 terms and the root NOTICE
retains the exact Platform attribution. Each is distributed once.
No new Cargo dependency, runtime fetch, or service authorization is introduced.

## Verify a fresh Git checkout

From the repository root, with the reviewed Gitlink and no initialized
submodule, run the same preflight as CI. It checks the exact canonical
declaration and pinned commit before initializing only `platform/`
(nonrecursive), then verifies the snapshot against committed Platform source.

```bash
bash scripts/verify-platform.sh
```

For an already initialized clean checkout, or when refreshing the reviewed
pin, follow the [canonical component distribution guide](https://github.com/soulsteads/soulsteads-platform/blob/9b1cd292266ca56c4e20004e479198d3e01951dc/docs/component-distribution.md).
Update the exact Gitlink, selected bundle, independent manifest pin, and
companion checksums together. Keep product-specific native packaging,
provenance, digest and publication gates in place.

## Verify a standalone source archive

A source archive includes the generated snapshot, not the submodule checkout.
No network or Git history is required to use these build inputs. Verify the
committed fallback bytes and consolidated root LICENSE/NOTICE pins before release tests:

```bash
(cd vendor && shasum -a 256 -c soulsteads-platform.sha256)
```

Do not use the archive-only check as a substitute for the Git checkout
source-verification gate in CI.

The build also includes the exact `rust-strict-json` component for bounded parsing with duplicate-key rejection. The optional `rust-local-decision` client uses it for local Vela choices. Operator consent, allowed inputs, and execution policy stay in this product.
