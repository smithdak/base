# Plan

1. Write `scripts/scale_check.py` with three independent sections and hard assertions.
2. Build the release binary for representative timings.
3. Run at 1,000 repos and 1,000,000 events; capture JSON + timings into the run folder.
4. Fix anything the scale run exposes (e.g., sync rewriting unchanged files).
5. Full gate + commit; record results in the item.

## Material risks

- 1M events need ~250 MB of temp disk and a few minutes; the script cleans its temporary directories.
- Fleet scan snapshots may be written under the fleet root; the script uses a temp dir.
