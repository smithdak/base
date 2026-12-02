---
work-item: W-0086
run: 2026-12-02-hardening
---

# Handoff

**State:** v3.0.0 is tagged locally; the v3.0.1 hardening now includes registry reparse guards,
`requires-base` enforcement, and the installed v1 → v2 pack migration. All are in `review`.

## Landed this pass

- `base adopt <id> --upgrade --from <dir> --force` re-vendors a same-version pack and rehashes the
  lockfile (action `reinstalled`); without `--force` immutability still wins.
- `tests/pack_migrate.rs` proves adopt-v1 → seal-v2 → refuse → force → `pack check` v2.
- `docs/CANON.md` + changelog updated; verifier Pass (31 suites).

## Remaining v3.0.1 candidates

1. Observe ingest throughput (~1,100 events/s).
2. Tag-disappearance anomaly: the first `v3.0.0` ref vanished before the dogfood commit; recreated and
   verified, cause unknown. Run `git fsck --lost-found` / inspect `packed-refs` before publishing.
3. `publish --index` reparse checks if arbitrary index targets are treated as untrusted.

## External steps (need the user)

- Push `v3` + `v3.0.0`; three-OS CI and archives run there.
- Human verdicts on the ~33 review items.
- GitHub token for fleet dogfood; native Linux CI for mutation/fuzz.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git describe`.
