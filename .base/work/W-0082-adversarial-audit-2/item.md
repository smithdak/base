---
id: W-0082
title: Adversarial audit 2
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-4
---

# Adversarial audit 2

## Acceptance Criteria

- [x] Independent auditors reviewed packs/registry, the run supervisor, and observe/redaction/schema v4
- [x] Every high-severity finding is reproduced or dismissed with evidence
- [x] Confirmed high findings are fixed with regression tests
- [x] An audit report records severity, disposition, and residual risk
- [x] Verifier green

## Evidence

- `.base/runs/2026-12-02-audit-2/audit.md` — 16 findings, dispositions, and 4 recorded residuals
- Fixes with named regressions:
  - `run_budget::a_descendant_does_not_survive_the_budget_kill`
  - `run_start::abort_kills_a_live_runner_and_the_receipt_stays_aborted`
  - `run_resume::resume_carries_spend_from_a_stdout_runner`
  - `run_budget::huge_token_counts_do_not_panic_the_supervisor`
  - `run_budget::negative_cost_is_rejected_not_credited`
  - `run_budget::configured_budget_narrows_the_flag_and_default_runner_is_used`
  - `run_risk::traversal_and_absolute_spellings_fail_closed_as_high`
  - `observe_audit::*` (4 tests)
  - `audit_registry::*` (4 tests)
  - `schema_v4::upgrade_with_an_adopted_pack_is_idempotent`
- `base verify base --run 2026-12-02-audit-2` → Pass (262 tests)

## Residual risk

Registry control-plane symlinks, `pack check`/`adopt` not enforcing `requires-base`, partial observe
symlink coverage, and the live DSH/GitHub proofs. All four are written down in the audit report; none
is silently accepted.
