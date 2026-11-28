---
id: W-0020
title: Fix canon pack root discovery, add cross-platform CI, releases, and OSS hygiene
status: review
verdict: pending
created: 2026-11-28
tags:
- ci
- release
- fix
- hygiene
---

# Fix canon pack root discovery, add cross-platform CI, releases, and OSS hygiene

## Acceptance Criteria

- [ ] base canon new --pack works outside a project root and base verify base passes
- [ ] Cross-platform CI runs fmt, clippy, tests, and sync --check on Ubuntu, macOS, and Windows
- [ ] Tag-triggered release workflow builds prebuilt binaries with SHA-256 checksums
- [ ] Dependabot, SECURITY.md, CHANGELOG.md, and *.local.json gitignore are in place
