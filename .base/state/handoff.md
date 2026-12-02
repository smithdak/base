---
work-item: W-0085
run: 2026-12-02-dogfood
---

# Handoff

**State:** **Base v3.0.0 is cut locally** (`git tag v3.0.0`, not pushed), the release gate is `ready`,
and `W-0085` dogfood is complete on this repository. `W-0086` is a v3.1 backlog item.

## Dogfood outcome

Observe, fleet, pack check, registry publish/verify, and a budgeted probe run all worked at 3.0.0.
Five friction points recorded in `.base/runs/2026-12-02-dogfood/dogfood.md`:

1. Installed packs stay v1 (backlog `W-0086`).
2. `registry index --verify` needs a prior `--from` vendor (documented).
3. `--directory` must exist (documented as expected).
4. Fleet counts worktrees as repos (expected, noted).
5. Observe works without an `[observe]` table (no friction).

## Remaining program gaps

- The tag is local; archives/installers and three-OS CI require a push.
- Mutation/fuzz need native Linux CI; live GitHub fleet needs credentials.
- Residual security items from audit #2 are recorded in `docs/REGISTRY.md` and the audit report.
- External-repository dogfood was not possible here.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git describe`.
