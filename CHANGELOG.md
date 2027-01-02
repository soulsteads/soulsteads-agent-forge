# Changelog

## 0.6.0-pre

Make the first workflow runnable, support plugin installation and QA workflows, and apply Manager roles to Forge actors. Require a namespace when an image export is ambiguous.

### Earlier packaging changes


### Highlights

- Repair macOS package dependency notices using the verified upstream objc2 notice.
- Re-running the root installer updates a verified standard user installation while preserving Forge home and workflow data. Explicit incomplete prereleases can install the verified package for the selected platform.
- Offer a verified local console URL if the Linux desktop companion cannot open.
- Clarify Linux installer compatibility and add a sample workflow-run walkthrough.

### Upgrade notes

- PostgreSQL remains required for durable DBOS workflows. Back up Forge home and its database; the installer does not provision a database automatically.
- Default installation still selects and verifies the complete stable release. Exact prereleases remain opt-in. The combined native desktop build is not included in this release.

## 0.5.0

Changes since [`v0.4.0`](https://github.com/soulsteads/soulsteads-agent-forge/releases/tag/v0.4.0).

### Highlights

- Add optional first-owner browser enrollment and scoped revocable browser sessions, independent of workflow actor credentials. Improve desktop sign-in, service setup and local application launch.
- Expand Workflow Library actions and direct-run review, keep run monitoring and workflow requests usable across refresh failures, and improve settings, operations and keyboard navigation.
- Add reviewed standalone settings storage and configuration editing, preserving unrelated files and established DBOS queue policy. Provide optional local Vela choices and clearer database/startup diagnostics.
- Use the standard Soulsteads user paths, improve private user-service registration and source/package verification, and make the root installer install the real released CLI while keeping the PostgreSQL demo separate. The root installer now selects the latest stable release by default, supports an exact published version or explicit locked-source build, and refuses to overwrite a differing executable.

### Upgrade notes

- Back up the Forge home and its dedicated PostgreSQL database before replacing an installed executable. Preserve existing service settings and workflow data.
- SQLite metadata settings do not replace the PostgreSQL requirement of the durable DBOS workflow executor. Test-only team schedule references do not enable production multiuser authority.
- The released CLI does not provision PostgreSQL or initialize a database automatically. Verify the checksum manifest from the same release and the absolute installed binary's version.

## 0.4.0

Changes since [`v0.3.0`](https://github.com/soulsteads/soulsteads-agent-forge/releases/tag/v0.3.0).

### Highlights

- Show workflow progress, approvals and recovery state consistently in the
  dashboard. Retain schedule occurrence history and make operator actions
  accessible on narrow screens.
- Update the Forge dashboard, documentation links and keyboard navigation.
- Build native Intel and ARM64 release archives for Linux and macOS. Keep
  native Debian packages for both Linux architectures. Check every extracted
  release CLI against a fresh PostgreSQL fixture.

### Upgrade notes

- Back up the Forge home and PostgreSQL database before replacing an installed
  executable. Keep the existing home, service configuration and database.
- Use the checksum manifest from the same GitHub release as the archive.

## 0.3.0

Changes since [`v0.2.0`](https://github.com/soulsteads/soulsteads-agent-forge/releases/tag/v0.2.0).

### Highlights

- Refresh the operator dashboard and expand browser-based workflow and schedule operations.
- Keep runs that require recovery visible and clarify when workflow retries are restricted.
- Support OpenCode 2.x one-shot runs.
- Document concurrent agent access and exercise concurrent Streamable HTTP MCP actors in installed CI.
- Build and test native amd64 and arm64 Debian packages and Linux tarballs in CI. Tagged releases include all four downloads under one `SHA256SUMS` manifest.

### Included commits

- [`5da40d5`](https://github.com/soulsteads/soulsteads-agent-forge/commit/5da40d55827d) test: construct the synthetic database URL at runtime
- [`efb9fff`](https://github.com/soulsteads/soulsteads-agent-forge/commit/efb9fff9f5c7) Fix Runs link locator in browser smoke
- [`0510923`](https://github.com/soulsteads/soulsteads-agent-forge/commit/0510923a9a76) Clarify workflow retry restriction in recovery guide
- [`9478a2f`](https://github.com/soulsteads/soulsteads-agent-forge/commit/9478a2f12dff) Constrain schedule tags field on mobile
- [`d6c0bf8`](https://github.com/soulsteads/soulsteads-agent-forge/commit/d6c0bf8169ae) fix(forge): use the Agent Forge favicon
- [`56a7623`](https://github.com/soulsteads/soulsteads-agent-forge/commit/56a7623dc81d) feat(web): expand Forge browser operations
- [`76664ee`](https://github.com/soulsteads/soulsteads-agent-forge/commit/76664ee3df64) test: qualify concurrent Forge MCP actors in CI
- [`48ce9cc`](https://github.com/soulsteads/soulsteads-agent-forge/commit/48ce9cc0fee5) fix(ci): classify the dashboard visual regression test
- [`c454b34`](https://github.com/soulsteads/soulsteads-agent-forge/commit/c454b34bb92e) feat(ui): refresh the Forge dashboard
- [`b5f6640`](https://github.com/soulsteads/soulsteads-agent-forge/commit/b5f6640da481) fix: support OpenCode 2.x one-shot runs
- [`707b22e`](https://github.com/soulsteads/soulsteads-agent-forge/commit/707b22e5d42e) fix: keep recovery-required runs visible
- [`e23aa90`](https://github.com/soulsteads/soulsteads-agent-forge/commit/e23aa900a470) docs: explain concurrent agent access to Forge
- [`586744b`](https://github.com/soulsteads/soulsteads-agent-forge/commit/586744b08fb6) docs: add a high-level architecture guide
- [`2e11813`](https://github.com/soulsteads/soulsteads-agent-forge/commit/2e1181327a8e) test: verify Debian prerelease version ordering
- [`873d913`](https://github.com/soulsteads/soulsteads-agent-forge/commit/873d913063bb) build: add Debian binary packaging

## 0.2.0 — 2026-11-24

First tagged release: the earlier `v0.1.1` draft was not tagged. The list below covers the public `main` history before the release preparation.

### Highlights

- Rename the executable to `soulsteads-forge`, including the container entrypoint and the binary in GitHub Release archives. Existing Forge homes and database settings are unchanged.
- Preview and install a Linux systemd system unit under an explicit non-root account. The existing per-user service workflow remains available; the system command installs a unit without enabling or starting it.
- Include the native Rust/DBOS workflow runtime, dashboard, managed workflow credentials, Workflow Studio, and importable examples. Add Streamable HTTP MCP with optional TLS and Docker/Podman deployment.
- Preserve scanner child exit status. Build the Linux release asset with the required dependency notices and verify its checksum before attaching it to a published GitHub Release.

### Included commits

- [`b83da83`](https://github.com/soulsteads/soulsteads-agent-forge/commit/b83da83fbc8e) fix(ci): verify the Forge release asset handoff
- [`5f37f70`](https://github.com/soulsteads/soulsteads-agent-forge/commit/5f37f7014436) ci: build Forge release assets with dependency notices
- [`1f085d1`](https://github.com/soulsteads/soulsteads-agent-forge/commit/1f085d1e74db) fix: preserve Forge child exit status during scan cleanup
- [`4d9b00e`](https://github.com/soulsteads/soulsteads-agent-forge/commit/4d9b00e67e21) feat: add Docker and Podman deployment
- [`d786a02`](https://github.com/soulsteads/soulsteads-agent-forge/commit/d786a02a851e) test: use a boolean assertion for MCP success
- [`223dc95`](https://github.com/soulsteads/soulsteads-agent-forge/commit/223dc955f9d6) fix(ci): classify the Forge TLS source
- [`24382a7`](https://github.com/soulsteads/soulsteads-agent-forge/commit/24382a7f6b8e) feat: serve Streamable HTTP MCP with optional TLS
- [`9adcc2d`](https://github.com/soulsteads/soulsteads-agent-forge/commit/9adcc2d7b67b) feat: add pinned release-readiness report example
- [`9bcc307`](https://github.com/soulsteads/soulsteads-agent-forge/commit/9bcc30794673) chore(release): prepare v0.1.1
- [`ef28f22`](https://github.com/soulsteads/soulsteads-agent-forge/commit/ef28f2247d6f) fix(dashboard): serialize workflow toggles and clear failed loading states
- [`d18210e`](https://github.com/soulsteads/soulsteads-agent-forge/commit/d18210e78a95) fix(dashboard): retire stale workflow controls and surface reload failures
- [`bb30267`](https://github.com/soulsteads/soulsteads-agent-forge/commit/bb30267b3a91) fix(package): ship the workflow examples
- [`835f1a4`](https://github.com/soulsteads/soulsteads-agent-forge/commit/835f1a4a04dd) feat(dashboard): add Workflow Studio and importable examples
- [`18a7d75`](https://github.com/soulsteads/soulsteads-agent-forge/commit/18a7d757f6cd) docs: list third-party dependency licenses in one file
- [`3d3a636`](https://github.com/soulsteads/soulsteads-agent-forge/commit/3d3a636856a3) ci: delegate cgroups to the Rust test service
- [`08615da`](https://github.com/soulsteads/soulsteads-agent-forge/commit/08615daf22bc) chore(release): prepare Agent Forge v0.1.0
- [`a179189`](https://github.com/soulsteads/soulsteads-agent-forge/commit/a179189b85fc) docs: refresh the Agent Forge README
- [`8698f80`](https://github.com/soulsteads/soulsteads-agent-forge/commit/8698f80dcc74) Add scoped workflow credentials and a dashboard preview
- [`5aa6cd0`](https://github.com/soulsteads/soulsteads-agent-forge/commit/5aa6cd0b7df5) Update Agent Forge runtime and operator dashboard
- [`cbe32ca`](https://github.com/soulsteads/soulsteads-agent-forge/commit/cbe32ca5c7ca) Publish Soulsteads Agent Forge source

## 0.1.1 (proposed)

No previous GitHub tag. These notes cover the full public source history.

### Highlights

- First tagged-source candidate for Agent Forge: the Rust workflow and scheduling runtime, operator dashboard, and CLI/MCP interfaces.
- Include the expanded runtime and dashboard, scoped workflow credentials, and Workflow Studio for authoring and importing runnable workflows.
- Ship the release-readiness and Rust PR-review examples. Improve the Rust CI test service and consolidate dependency license information.
- Prevent overlapping workflow toggles, ignore superseded details, and clear stale loading states after failed refreshes.
- Standardize `LICENSE` and `NOTICE` with author Scott Glover and `Copyright (c) 2026 Soulsteads`. The Apache-2.0 terms are unchanged.

### Included commits

All commits already on the public default branch in this release range, before this version and attribution update. Unmerged branches are not included.

- [`cbe32ca`](https://github.com/soulsteads/soulsteads-agent-forge/commit/cbe32ca5c7ca) Publish Soulsteads Agent Forge source
- [`5aa6cd0`](https://github.com/soulsteads/soulsteads-agent-forge/commit/5aa6cd0b7df5) Update Agent Forge runtime and operator dashboard
- [`8698f80`](https://github.com/soulsteads/soulsteads-agent-forge/commit/8698f80dcc74) Add scoped workflow credentials and a dashboard preview
- [`a179189`](https://github.com/soulsteads/soulsteads-agent-forge/commit/a179189b85fc) docs: refresh the Agent Forge README
- [`08615da`](https://github.com/soulsteads/soulsteads-agent-forge/commit/08615daf22bc) chore(release): prepare Agent Forge v0.1.0
- [`3d3a636`](https://github.com/soulsteads/soulsteads-agent-forge/commit/3d3a636856a3) ci: delegate cgroups to the Rust test service
- [`18a7d75`](https://github.com/soulsteads/soulsteads-agent-forge/commit/18a7d757f6cd) docs: list third-party dependency licenses in one file
- [`835f1a4`](https://github.com/soulsteads/soulsteads-agent-forge/commit/835f1a4a04dd) feat(dashboard): add Workflow Studio and importable examples
- [`bb30267`](https://github.com/soulsteads/soulsteads-agent-forge/commit/bb30267b3a91) fix(package): ship the workflow examples
- [`d18210e`](https://github.com/soulsteads/soulsteads-agent-forge/commit/d18210e78a95) fix(dashboard): retire stale workflow controls and surface reload failures
- [`ef28f22`](https://github.com/soulsteads/soulsteads-agent-forge/commit/ef28f2247d6f) fix(dashboard): serialize workflow toggles and clear failed loading states
