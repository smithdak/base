---
id: W-0063
title: Observe proof and G2
status: doing
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-1
---

# Observe proof and G2

## Acceptance Criteria

- [x] Three synthetic corpora prove expected metric values end to end through the real binary
- [x] A 20-item stratified agreement sample compares the metric view with a direct artifact audit
- [x] Corpus limitations are recorded, including 48 of 49 items without bound evidence
- [x] The G2 request names the frozen digests, the evidence, and what is not proven

## Evidence

- `tests/observe_e2e.rs` — 3 tests: 0.8 rate with unsigned exclusion, 0.2 rework, empty cost
  `inconclusive/missing_input`
- `scripts/observe_agreement.py` + `evidence/agreement.md` — stratified 20/20
- `evidence/report.{txt,json}` — real corpus report
- `approvals/observe-proof.md.request` — G2 decision
- `base verify base --run 2026-12-02-observe-proof` → Pass (214 tests)

## Note

The agreement test proves mechanical fidelity (the pipeline neither loses nor invents evidence).
It does not prove construct validity of "verified change" as delivered work; that is for the G2
reviewer to accept or reject.

## G2

Recorded 2026-12-02: approved, with outcome metrics advisory per D-056 until the receipted corpus is
representative. Phase 2 is unblocked.
