---
work-item: W-0083
run: 2026-12-02-docs-v3
---

# Handoff

**State:** `W-0083` is in `review`. Documentation now covers the v3 surfaces and states the gaps. The
next item is the release, which **cannot pass G5 while S5 is unverified**.

## Landed this round

- `docs/RUN.md`, `docs/REGISTRY.md`, `docs/README.md` index.
- `CHANGELOG.md` 3.0.0 release-candidate entry with a "Known gaps" section (S5, live GitHub,
  auto-approval, ingest throughput, Linux-only gates).
- `docs/UPGRADING.md` v3 path (schema v4 opt-in, pack migration, honest status).
- README outcomes pillar, v3 command table, project layout, docs links.
- Verifier Pass (262 tests).

## Next action — decision needed

`W-0084` (release v3.0.0) requires S5: a **live DSH end-to-end delivery proof**. There is no `dsh`
executable on PATH in this environment; only the adapter probe path is proven. Options:

1. Run the live proof where the DSH CLI is installed, attach the run, then cut the release.
2. Cut a release candidate / tag with S5 explicitly open (fails the frozen release gate).

`W-0085` (post-release dogfood) depends on the release.

## Still open

`W-0052`/`W-0053` native Linux CI (mutation/fuzz), live GitHub fleet, low-risk stage-gate
auto-approval, registry symlink residual.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
