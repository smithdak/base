---
work-item: W-0087
run: 2026-12-02-hardening
---

# Handoff

**State:** v3.0.0 is tagged locally; the first v3.0.1 hardening pass is in `review`. Registry
reparse redirection and unenforced pack `requires-base` are closed.

## Landed

- `src/registry.rs`: reparse guards on `.base/registry`, its index, and `index.lock`.
- `src/pack.rs::ensure_runtime_compatible`; enforced by `pack check` and `adopt`.
- `tests/hardening.rs` covers both; docs/changelog updated; verifier Pass.

## Remaining v3.0.1 candidates

1. `W-0086` — installed v1 pack migration path (same-version re-adopt + lock rehash).
2. Observe ingest throughput (~1,100 events/s).
3. Tag-disappearance anomaly: first `v3.0.0` ref vanished; recreated and verified, cause unknown.
4. `publish --index` reparse checks if the target is treated as repo-controlled.

## External steps (need the user)

- Push `v3` + `v3.0.0` to origin; run three-OS CI and publish archives.
- Human verdicts on the 30+ review items (`base work move <id> done --verdict pass`).
- GitHub token for fleet dogfood; native Linux CI for mutation/fuzz.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git describe`.
