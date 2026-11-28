---
id: W-0025
title: Deduplicate Base-managed generated surfaces in base ingest and release v0.3.1
status: done
verdict: pass
created: 2026-11-28
tags:
- ingest
- scorecard
- release
- hygiene
---

# Deduplicate Base-managed generated surfaces in base ingest and release v0.3.1

## Acceptance Criteria

- [ ] base ingest deduplicates base.toml-tracked generated outputs across targets so Base-managed repos score Grade A without false cross-target sprawl
- [ ] W-0020 through W-0024 verdicts recorded as pass and orphaned approval request resolved
- [ ] v0.3.1 passes cross-platform CI, GitHub Release, and cargo publish --dry-run
