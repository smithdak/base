---
work-item: W-0069
run: 2026-12-02-fleet-workflow
---

# Handoff

**State:** Phase 2 (Fleet) is complete: `W-0064`–`W-0069` are in `review`. Next is Registry (Phase
2b): `W-0070` manifest v2, `W-0071` index/verify, `W-0072` publish, `W-0074` official pack migration
(`W-0073` field score deferred to v3.1).

## Landed this round

- `templates/fleet/fleet.yml` — scheduled/manual workflow: install, scan, policy gate, report,
  artifact upload; read-only permissions; token only from `secrets.BASE_FLEET_TOKEN`.
- `docs/FLEET.md` — App-first auth contract, scopes, cadence, offline mode, and the unverified-live
  disclaimer.
- `tests/fleet_template.rs` — YAML parsed; steps, permissions, secret usage, no token literal.
- Verifier Pass (228 tests).

## Next action

1. `W-0070` — pack manifest v2 (`base.pack/v2`): capabilities, dependencies, provenance, checksum.
2. `W-0071` — git-backed registry index with offline `--verify`.
3. `W-0072` — signed publish; `W-0074` migrate the five official packs.
4. Then Phase 3 Run (`W-0075`+).

Still open: `W-0052`/`W-0053` need native Linux CI; `W-0056` owes the DSH bundle; live GitHub remains
unverified.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
