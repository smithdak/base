# Release gate and v3.0 status

**Status: v3.0.1 released on 2026-12-02.** It contains the v3.0.0 release plus the v3.0.1 hardening (registry reparse guards, `requires-base` enforcement, v1→v2 pack migration, batched observe ingest). Branch `v3` and tags `v3.0.0`, `v3.0.1` are on origin. Both release workflows succeeded: four archives each (linux x86_64, macOS x86_64/aarch64, Windows x86_64) plus `SHA256SUMS.txt` and build provenance. `v3.0.1` is the latest release. S5 was proven on
2026-12-02 by run `2026-12-02-w-0001`: a live `dsh headless` delivery created `base-e2e.txt` under a
$5 cap, and the run was receipts-recorded with its transcript. The tag is still absent because
tagging is a human G5 decision, not because evidence is missing.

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
| **S5** | **Live DSH end-to-end delivery** | **pass — `2026-12-02-w-0001`** |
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

## Tag durability

The developer environment's global git config sets `fetch.pruneTags=true`. Any background fetch
therefore deletes local tags that are not on the remote, which silently removed the unpushed
`v3.0.0` ref twice (the tag object survived as unreachable). This repository now sets
`fetch.pruneTags=false` locally, and the tag points at the release-gate commit `dc8d7b6`.

The tag is still **local only**: push it (`git push origin v3 v3.0.0`) to make it durable and to
trigger the release workflow.

## Cut the tag

1. Bump `Cargo.toml` to `3.0.0` and set the changelog date (`## [3.0.0] - YYYY-MM-DD`).
2. Run the full verifier and `python scripts/release_check.py --strict-clean`.
3. Commit, tag `v3.0.0`, push the tag. `release.yml` refuses a tag whose version differs from
   `Cargo.toml`, then builds and publishes the archives.
4. `W-0085` (post-release dogfood) starts after the release exists.

## Why no tag yet

The evidence gate is green, but cutting `v3.0.0` changes the shipped version and `requires-base`
defaults, and publishes archives. That is a human release decision; the tag remains absent until it
is approved.
