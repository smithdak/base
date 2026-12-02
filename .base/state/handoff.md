---
work-item: W-0082
run: 2026-12-02-audit-2
---

# Handoff

**State:** `W-0082` is in `review`. The audit found one critical and six high defects; all are fixed
with regressions, and the residuals are recorded.

## Fixed this round

- **Critical**: budget kill now terminates the runner's descendants; the stderr reader has a timeout.
- **High**: `run abort` kills a live runner and the aborted receipt wins over the final write.
- **High**: resume carries prior spend for stdout runners.
- **High**: token overflow saturates instead of panicking; negative USD is rejected.
- **High**: prune parses dates (a `26-1-1` cutoff no longer deletes newer partitions or panics).
- **High**: schema v4 hydrates `.base/base.lock`.
- **High**: `[observe] enabled = false` refuses ingest/report; redaction fails closed on non-string
  paths and honours `[observe] redact-paths`.
- **Mediums**: configured `[budget]` narrowing, risk-path normalization, retention/spool drain,
  registry path traversal, fail-closed index lock, pack-manifest `requires-base` on verify, atomic
  vendor and seal.

Audit report: `.base/runs/2026-12-02-audit-2/audit.md`. Verifier Pass (262 tests).

## Residual risk (recorded, not fixed)

Registry control-plane symlinks; `pack check`/`adopt` not enforcing `requires-base`; partial observe
symlink coverage; live DSH and live GitHub unverified.

## Next action

1. `W-0083` — docs, changelog, migration guide for v3.
2. `W-0084` — release v3.0.0 (**blocked by unverified S5**); `W-0085` post-release dogfood.
3. Still open: `W-0052`/`W-0053` native Linux CI; low-risk stage-gate auto-approval deferred.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
