# Task — fleet report and trend (W-0066)

## Request

Turn snapshots into a reviewed artifact: `base fleet report` renders the current posture and the
change since the previous scan, as JSON or a self-contained HTML page.

## Scope

- Every `fleet scan` writes `.base/fleet/snapshots/<UTC>-...json` (committed history).
- `base fleet report [--format html|json] [--out <path>]` reads the two newest snapshots.
- Delta: governed/legacy/unmanaged/error counts plus added and removed repo names.
- HTML: self-contained, escaped, same numbers as JSON.

## Acceptance criteria

- JSON carries `current`, `previous`, and `delta`.
- HTML names every repo and shows the delta; no external assets.
- `--out` writes the file and keeps stdout clean.
- No snapshots → explicit error with the next action.
- Tests cover first scan, changed posture, added repo, and removal.
- Verifier green.
