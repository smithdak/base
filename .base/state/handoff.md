---
work-item: W-0088
run: 2026-12-02-observe-throughput
---

# Handoff

**State:** v3.0.0 is tagged locally (protected from tag pruning). v3.0.1 hardening is complete in
`review`: reparse guards, `requires-base` enforcement, v1→v2 pack migration, and observe batching.

## Landed

- `W-0087` — registry reparse guards; `pack check`/`adopt` enforce `requires-base`.
- `W-0086` — `adopt --upgrade --force` migrates an installed v1 pack to v2 at the same version.
- `W-0088` — observe ingest batches per partition: **1M events in 10.6 s** (was 904 s), with tests.
- Tag audit — global `fetch.pruneTags=true` deleted the unpushed tag; repo-local override set, tag
  retagged at `dc8d7b6`.

## Next action

1. Optional: `publish --index` reparse guard if arbitrary index targets are untrusted.
2. Hand back to the user for: push `v3` + `v3.0.0`, human verdicts, GitHub token, native Linux CI.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git describe`.
