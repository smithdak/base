---
work-item: W-0070
run: 2026-12-02-pack-manifest
---

# Handoff

**State:** `W-0070` is in `review`. Registry continues with the git-backed index.

## Landed this round

- `base.pack/v2` manifest: schema, requires-base, dependencies, provenance, checksum with strict
  validation; legacy v1 still accepted.
- Canonical tree checksum (checksum line stripped) + `base pack seal`; `pack new` scaffolds a sealed
  v2 pack; `pack check` verifies.
- Drafting a v2 pack via `canon new --pack` re-seals automatically.
- Verifier Pass (232 tests).

## Next action

1. `W-0071` — `base registry index --from <git-url> --verify`: git-backed index, pinned lock,
   offline verification of signatures/digests/requires-base.
2. `W-0072` — signed publish; `W-0074` migrate the five official packs to v2.
3. Then Phase 3 Run (`W-0075`+).

Still open: `W-0052`/`W-0053` native Linux CI; `W-0056` DSH bundle; live GitHub unverified.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
