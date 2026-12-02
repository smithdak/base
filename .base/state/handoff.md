---
work-item: W-0088
run: 2026-12-02-observe-throughput
---

# Handoff

**State:** v3.0.0 is tagged locally and protected from tag pruning. v3.0.1 hardening has three fixes in
review; observe ingest batching is in progress.

## Landed since the release

- `W-0087`: registry reparse guards; `pack check`/`adopt` enforce `requires-base`.
- `W-0086`: `adopt --upgrade --force` migrates an installed v1 pack to v2 at the same version.
- Tag audit: global `fetch.pruneTags=true` deleted the unpushed tag; repo-local override set and
  `v3.0.0` retagged at `dc8d7b6`.

## Next action

1. Finish `W-0088`: update `docs/VERIFICATION.md` and the changelog with the 1M measurement, run the
   full verifier, and commit.
2. Optionally add the `publish --index` reparse guard if arbitrary index targets are untrusted.
3. Hand back to the user for: push `v3` + `v3.0.0`, human verdicts, GitHub token, native Linux CI.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git describe`.
