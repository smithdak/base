# Task — observe retention and prune (W-0061)

## Request

Give operators a safe, explicit way to bound the observe store: `base observe prune` deletes event
partitions older than a cutoff, refuses to touch anything newer, and writes a receipt every time.

## Scope

- `base observe prune [--before <date>] [--dry-run] [--json]`, default cutoff = 90 UTC days.
- Deletes only whole date partitions strictly older than the cutoff; rollups follow the same rule.
- A receipt under `.base/observe/prune/` records the cutoff, mode, and deleted files.
- SPEC/README alternation update.

## Deferred

`[observe]` config (`enabled`, `retention-days`, `pricing`) is schema v4 per CONTRACT §6 and lands
with `W-0082`; this slice keeps retention explicit and CLI-driven, with the 90-day default.

## Acceptance criteria

- Nothing newer than the cutoff is deleted; a same-day partition survives.
- `--dry-run` reports the same plan without deleting.
- The receipt is written on both dry-run and real runs, and names every file.
- Unit tests cover cutoff, dry-run, receipt, and an empty store.
- Verifier green.
