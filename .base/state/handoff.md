---
work-item: W-0084
run: 2026-12-02-release-rc
---

# Handoff

**State:** **Base v3.0.0 is cut locally** (`git tag v3.0.0`, not pushed). The release gate reports
`ready` with `tagged: true` and no blocking failures.

## Release facts

- `Cargo.toml` = `3.0.0`; default `requires-base` = `">=3.0.0, <4.0.0"`.
- Conformance goldens updated (only the requirement string changed).
- This repository's `.base/base.toml` migrated and surfaces re-synced.
- Changelog dated `## [3.0.0] - 2026-12-02`.
- `scripts/release_check.py --strict-clean` → `ready`, blockers `[]`, S1–S8 pass, S4 pass, S10
  configured (three-OS CI runs on a push).
- S5 proven by live run `2026-12-02-w-0001`.

## Next action

`W-0085` — post-release dogfood. Start with **this repository**: adopt v3.0.0 in its own workflow,
run observe/fleet/registry/run against it, and record friction. External repositories remain blocked
by credentials.

## Still open / residual

- `v3.0.0` is **not pushed**; publishing archives needs a remote.
- Mutation/fuzz gates need native Linux CI; live GitHub fleet remains unverified.
- Registry control-plane symlinks and `pack check`/`adopt` `requires-base` remain residual.
- No credential is on disk.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git describe`.
