---
work-item: W-0072
run: 2026-12-02-registry-publish
---

# Handoff

**State:** `W-0072` is in `review`. The registry is writable and the DSSE path is proven end to end.
Next: migrate the official packs to v2, then Phase 3 Run.

## Landed this round

- `base registry publish --pack <path> [--index] [--key-file] [--dry-run]`: validates sealed v2,
  vendors the pack tree, bumps `index_version`, signs the exact serialized index bytes, writes
  `index.json` + `index.json.dsse`.
- Verify with the published public key reports `verified`; tampering fails coverage.
- Verifier Pass (238 tests).

## Next action

1. `W-0074` — migrate the five official packs (`software-delivery` bundled plus the base-packs
   catalogue) to `base.pack/v2` and seal them; `W-0073` stays deferred to v3.1.
2. Then Phase 3 Run (`W-0075`+): runner protocol, `base run`, budget enforcement.
3. Still open: `W-0052`/`W-0053` native Linux CI; `W-0056` DSH bundle; live GitHub unverified.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
