---
id: W-0083
title: Docs changelog and migration for v3
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-4
---

# Docs changelog and migration for v3

## Acceptance Criteria

- [x] `docs/RUN.md` documents descriptors, budget, risk, resume, receipts, and limits
- [x] `docs/REGISTRY.md` documents sealed packs, index verification, publishing, and residual risk
- [x] CHANGELOG has a 3.0.0 entry that separates shipped from unverified
- [x] `docs/UPGRADING.md` has a v3 migration path including schema v4
- [x] README describes the outcomes pillar and v3 commands

## Evidence

- `docs/RUN.md` — tokens, environment scrubbing, closed event attributes, narrowing caps, risk
  normalization, resume dedupe, DSH probe/live, known limits
- `docs/REGISTRY.md` — manifest v2, seal, index format, offline verification, anti-rollback,
  publishing, residual symlink and `requires-base` risk
- `CHANGELOG.md` — `3.0.0 (release candidate)` with Added/Changed/Security and a "Known gaps" block
  naming S5, live GitHub, auto-approval, ingest throughput, and Linux-only gates
- `docs/UPGRADING.md` — v2.x → v3.0 steps, schema v4 opt-in semantics, pack migration loop
- `README.md` + `docs/README.md` — outcomes pillar, v3 command table, doc index
- `base verify base --run 2026-12-02-docs-v3` → Pass (262 tests)

## Honesty note

Every "known gap" from the audit and S5 appears in the changelog and the run reference. No document
claims the live DSH or live GitHub paths are proven.
