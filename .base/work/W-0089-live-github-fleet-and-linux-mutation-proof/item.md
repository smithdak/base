---
id: W-0089
title: Live GitHub fleet and Linux mutation proof
status: review
verdict: pending
created: 2026-12-03
tags:
- v3.0.1
- proof
---

# Live GitHub fleet and Linux mutation proof

## Acceptance Criteria

- [x] Live fleet scan runs against real GitHub orgs with `gh` auth
- [x] Incremental scan reuses the cache and the report renders
- [x] Linux mutation evidence is produced for a scoped module
- [x] Blocked paths (CI dispatch, fuzz harness) are recorded honestly

## Evidence

- `.base/runs/2026-12-03-live-proof/proof.md` — full narrative and command results
- Fleet: `rezidnt` (2 repos, 0 errors, warm scan 2 cache hits), `twofold-lab` (1 repo, 0 errors),
  `report.json`; snapshots under `.base/fleet/`
- Mutation (WSL Linux, cargo-mutants 27.1.0, `src/capability.rs`): first run 14 caught / 9 missed /
  2 unviable (**0.61**); the nine survivors were real gaps; after adding tests, 23 caught / 0 missed /
  2 unviable → `mutation_gate.py` reports **1.000 PASS**
- `base verify base --run 2026-12-03-live-proof` → Pass
- Blocked: CI dispatch needs the workflow on `main`; fuzz has no `fuzz/` target yet (`W-0053`)

## Notes

`W-0052` stays open: 1.000 is one file of the four-file scope (567 mutants). The scheduled workflow
remains the full gate.
