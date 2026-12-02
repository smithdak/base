# Release gate and v3.0 status

**Status: release candidate. No `v3.0.0` tag exists.** The G5 decision was to prepare the release and
leave tagging until the live DeepSeek Harness proof (S5) is attached.

`scripts/release_check.py` is the machine gate. It writes `.base/runs/2026-12-02-release-rc/release.json`
and exits non-zero while any blocking gate fails.

```console
python scripts/release_check.py            # today: blocked by S5
python scripts/release_check.py --strict-clean   # at tag time
```

## Gate matrix

| Gate | Requirement | Today |
|---|---|---|
| S1 | Full verifier passes with retained evidence | pass |
| S2 | Docs cover spec, run, registry, upgrade | pass |
| S3 | GitHub Action resolves a v3 release | pass |
| S4 | Working tree clean (strict at tag time) | warn in the RC rehearsal |
| **S5** | **Live DSH end-to-end delivery** | **fail — no `dsh` CLI in the reference environment** |
| S6 | 1k fleet / 1M observe / incremental sync evidence | pass |
| S7 | Adversarial audit #2 report | pass |
| S8 | `3.0.0` changelog section | pass |
| S9 | Backlog posture (informational) | warn |
| S10 | Three-OS CI | configured; runs on the tag |

## Attaching the S5 proof

On a machine with the DSH CLI installed:

1. Add `--live` to the adapter args in `.base/runners/dsh.toml` (or a copy).
2. Run a real, budgeted delivery:
   ```console
   base run start W-0001 --runner dsh --budget 5 --live
   ```
   The adapter exports canon, invokes `dsh exec`, and emits `run.start`/`session.tool`/`run.end`.
3. Record the proof next to the run:
   ```json
   // .base/runs/<run-slug>/dsh-live.json
   {
     "schema": "base.dsh.live/v1",
     "mode": "live",
     "harness": "dsh",
     "outcome": "completed",
     "run": "<run-slug>",
     "evidence": "<where the transcript/model output is retained>"
   }
   ```
4. `python scripts/release_check.py` — S5 must flip to `pass`.

The check requires the marker **and** a completed `run.json` in the same folder, so a hand-written
marker alone is not enough to fake a release.

## Cutting the tag (after S5)

1. Bump `Cargo.toml` to `3.0.0` and set the changelog date (`## [3.0.0] - YYYY-MM-DD`).
2. Run the full verifier and `python scripts/release_check.py --strict-clean`.
3. Commit, tag `v3.0.0`, push the tag. `release.yml` refuses a tag whose version differs from
   `Cargo.toml`, then builds and publishes the archives.
4. `W-0085` (post-release dogfood) starts after the release exists.

## Why no tag now

Tagging while S5 fails would pass the frozen gate on paper only. The release workflow would build
binaries, but the program's S5 requirement — a real DSH delivery under budget — would remain unproven.
The tag is deliberately absent.
