---
id: W-0054
title: Adapter conformance fixtures for seven targets
status: doing
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-0
---

# Adapter conformance fixtures for seven targets

## Acceptance Criteria

- [x] Golden render fixtures for all seven targets with a verified-as-of date
- [x] Fixture drift fails the suite with a target-specific diff
- [ ] Hook payload fixtures captured from real harnesses cover pre and post tool events (DSH and
      Claude are the only runtimes available locally; DSH has no hook surface, so five harnesses
      remain uncaptured)

## Evidence

- `tests/fixtures/conformance/golden/` — 30 files across seven targets
- `tests/conformance.rs` — byte comparison, set equality, semantic assertions
- `.base/runs/2026-12-02-conformance/evidence/fixtures.md` — byte-stability and drift proof

## Notes

The remaining capture criterion is environment-bound, not implementation-bound: it needs the Codex,
Copilot, Cursor, Gemini, and Antigravity runtimes running with their hooks enabled. Until then the
synthetic payload tests in `tests/cli.rs` are the only hook-shape oracle.
