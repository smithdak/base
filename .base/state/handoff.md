---
work-item: W-0054
run: 2026-12-02-conformance
---

# Handoff

**State:** G1 frozen. `W-0054` has 2 of 3 criteria green (goldens + drift detection); real-harness
hook capture is environment-bound. `W-0056` still owes the DSH integration bundle. `W-0051` is in
review pending three-OS CI.

## Landed this round

- `tests/fixtures/conformance/` — canonical fixture project + **30 golden files** across seven
  targets, verified-as-of 2026-12-02.
- `tests/conformance.rs` — byte comparison, set equality, semantic assertions, explicit regeneration
  flag. Drift proved to fail with a target-specific diff and restore cleanly.
- Verifier Pass: `base-20261202T162449.937Z-s1-p44196.json` (187 tests).

## Next action

1. `W-0052` mutation gating: install `cargo-mutants`, add `mutants.toml` + scheduled CI, run a
   bounded baseline on `config`, `capability`, `integrity`, `pack`, document in
   `docs/VERIFICATION.md`.
2. `W-0053`: install a nightly toolchain for `cargo-fuzz`; land the pre-tool/observe targets and a
   committed bypass corpus (the corpus can run without libFuzzer).
3. `W-0056`: DSH integration bundle under `integrations/dsh/` (never installed into the profile by
   this program).
4. Then Phase 1 `W-0057`: observe event store + spool + redaction.

Reminder: this repo declares `dsh`, so use `.\target\debug\base.exe`; installed `base` 2.0.0 cannot
parse it.

## Still open

- `W-0051` three-OS CI; `W-0054` real-harness hook capture; `W-0056` bundle.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
