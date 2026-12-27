# Vendored Platform build helper

This source-only snapshot is the `python-release` component of
[Soulsteads Platform at d036642](https://github.com/soulsteads/soulsteads-platform/tree/d036642ebb17d26dd33fc299cff35f9639c768e2).
It is used only by the release build tooling, not installed with the product
or downloaded at runtime. Platform is Apache-2.0; the exact upstream
license and notice are beside this bundle.

The manifest SHA-256 is
`fe3e6e2b08680f20d72494d59a718bc9253f7dd17eb5b1c91f5f0e29b52cb7bf`.
From the product repository root, verify the reviewed manifest, component
and license pins before release tests:

```bash
(cd vendor && shasum -a 256 -c soulsteads-platform.sha256)
```

To refresh, obtain a reviewed public Platform commit by the normal Git
source process. Use the
[canonical component exporter](https://github.com/soulsteads/soulsteads-platform/blob/f9efef3e5ef0945962360a83533f7fa8f66d9d33/tooling/component_bundle.py)
with `--component python-release`, exact full source commit, and a new
temporary output directory; verify the bundle using the independently
reviewed manifest pin. Replace the checked-in snapshot and the companion
pin file only through an explicit reviewed source update. Include the
upstream license/notice if changed. The product-specific release, native
packaging, provenance, digest and publication gates remain required.
No network access or publication is needed to use the checked-in helper.
