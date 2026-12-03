---
work-item: W-0053
run: 2026-12-03-fuzz
---

# Handoff

**State:** v3.0.1 is released; the release chain has pass verdicts. The mutation workflow is merged to
`main` and running there. The fuzz harness is landing under `W-0053`.

## Next action

1. Commit the fuzz crate, corpus, and workflow; push `v3`.
2. Record the local build result and the execution blockers in the item.
3. When the main mutation run finishes, read its score; open a fuzz PR to `main` if the harness
   should be dispatchable there.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git describe`.
