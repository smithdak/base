---
work-item: W-0052
run: 2026-12-02-mutation
---

# Handoff

**State:** `W-0052` (mutation gating) is in progress. `W-0054` is 2/3 green; `W-0056` still owes the
DSH bundle; `W-0051` is in review pending three-OS CI.

## In flight

- Installing `cargo-mutants` (background job).
- Building `mutants.toml`, `scripts/mutation_gate.py`, `.github/workflows/mutation.yml`, and
  `docs/VERIFICATION.md`.
- Baseline will run bounded on `src/capability.rs` first, then the four-module scope.

## Blocker found

Local mutation runs on Windows are impractical: a sandboxed baseline exceeded 20 minutes, and
in-place ran one mutant in over 12 minutes. Infrastructure is landed and the gate script is proved
against synthetic reports; the real score must come from WSL/Linux or CI. The in-place attempt left
`src/capability.rs` mutated when killed — it was restored and the suite re-verified.

## Next action

1. Finish `W-0052`: real baseline score, survivor triage, gate enforced at 0.80, docs written.
2. `W-0053`: nightly toolchain + `cargo-fuzz` targets and a committed bypass corpus.
3. `W-0056`: DSH integration bundle under `integrations/dsh/`.
4. Then Phase 1 `W-0057`: observe event store, spool, redaction.

Reminder: this repo declares `dsh`; use `.\target\debug\base.exe` — installed `base` 2.0.0 cannot
parse it.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
