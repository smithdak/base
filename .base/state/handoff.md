---
work-item: W-0067
run: 2026-12-02-fleet-remediate
---

# Handoff

**State:** `W-0067` is in `review`. Fleet has scan → report → plan/apply remediation. Phase 2
continues with policy packs and the GitHub App row.

## Landed this round

- `base fleet remediate [--plan|--apply] [--max-prs] [--offline]`: per-repo findings, capped apply
  that upgrades legacy checkouts with the current binary, receipts for plan and apply.
- GitHub PR campaigns are explicitly not implemented; `--apply` requires `--offline`.
- Verifier Pass (224 tests).

## Next action

1. `W-0068` — org policy packs: a versioned pack adopted by pin, compared with
   `fleet policy --check`.
2. `W-0069` — GitHub App + scheduled workflow row.
3. Then Registry (`W-0070`+); `W-0052`/`W-0053` still need native Linux CI; `W-0056` owes the DSH
   bundle.

Reminders: `.\target\debug\base.exe`; no token on disk; snapshots committed, cache ignored.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
