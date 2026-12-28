# Pinned Soulsteads Platform source

The `platform/` Git submodule points to the reviewed Soulsteads Platform
source. The [verification script](../scripts/verify-platform.sh) records the
independent Git revision, component list, and manifest SHA-256. Forge keeps
the selected generated files in this directory for reproducible builds and
standalone source archives.

- `rust-desktop-session` pairs a revocable UI session cookie with the current native window. The product controls sign-in, expiry, and permissions.
- `rust-owner-input` supplies the username and password rules for local browser accounts. Enrollment, storage, and sign-in stay in this product.
- `python-release` supplies the release build helper; its source bytes are unchanged.
- `python-json-pairs` supplies duplicate JSON field rejection only. Forge retains its exact public-source classification, manifest and pin validation, and exception types/messages.

The common database API, SQLite and PostgreSQL drivers, CLI, and settings web
component implement reviewed copies of Forge's portable capacity fields.
The shared review container holds short-lived browser intents. Forge supplies
session authorization, the field allowlist, and native config validation and
publication. The JSON field helper preserves the rest of the operator's file.

The local registration, desktop launcher, and user service components
support first-owner setup and service controls. Forge supplies the service
definition and grants owner privileges through its own account transaction.

The root LICENSE covers the same Apache-2.0 terms and the root NOTICE
retains the exact Platform attribution. Each is distributed once.
The selected Platform sources are compiled or served locally.

## Verify a fresh Git checkout

From the repository root, with the reviewed Gitlink and no initialized
submodule, run the same preflight as CI. It checks the exact canonical
declaration and pinned commit before initializing only `platform/`
(nonrecursive), then verifies the snapshot against committed Platform source.

```bash
bash scripts/verify-platform.sh
```

For an already initialized clean checkout, or when refreshing the reviewed
pin, follow the [canonical component distribution guide](https://github.com/soulsteads/soulsteads-platform/blob/main/docs/component-distribution.md).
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
