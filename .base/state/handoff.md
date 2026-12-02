---
work-item: W-0071
run: 2026-12-02-registry-index
---

# Handoff

**State:** `W-0071` is in `review`. Registry can vendor and verify an index offline. Next: signed
publish and official pack migration.

## Landed this round

- `base.registry/v1` index with vendoring (commit recorded), offline digest and `requires-base`
  verification, anti-rollback lock, and a DSSE path for signed indexes.
- `base registry index [--from] [--verify] [--public-key]`; SPEC tether updated for twenty-two verbs.
- Verifier Pass (235 tests).

## Next action

1. `W-0072` — `registry publish`: sign the index, bump `index_version`, emit `index.json.dsse`, and
   dry-run a PR; this is where the DSSE verification path gets its fixture.
2. `W-0074` — migrate the five official packs to `base.pack/v2` and seal them.
3. Then Phase 3 Run (`W-0075`+).

Still open: `W-0052`/`W-0053` native Linux CI; `W-0056` DSH bundle; live GitHub unverified.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
