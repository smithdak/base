---
work-item: W-0073
run: 2026-12-02-pack-migrate
---

# Handoff

**State:** `W-0073` is in `review`; Phase 2 (Fleet + Registry) is complete. Next is Phase 3 Run
(`W-0075`), with `W-0074` unused.

## Landed this round

- `pack seal --to-v2` upgrades a legacy manifest (schema, requires-base floor, empty dependencies)
  and seals it; idempotent, capabilities and body preserved.
- Bundled `software-delivery` pack migrated to v2 and verified (18 files, checksum).
- `docs/CANON.md` documents the v2 manifest and the catalogue migration loop.
- Verifier Pass (240 tests).

## Next action

1. `W-0075` — runner protocol `base.runner/v1`: descriptor, spawn contract, NDJSON events, exit
   codes, fake-runner conformance.
2. `W-0076` — `base run start/status/abort`; `W-0077` budget; `W-0078` risk tiers; `W-0079` resume;
   `W-0080` DSH runner E2E.
3. Still open: `W-0052`/`W-0053` native Linux CI; `W-0056` DSH bundle; live GitHub unverified.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
