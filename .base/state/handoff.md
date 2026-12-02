---
work-item: W-0084
run: 2026-12-02-release-rc
---

# Handoff

**State:** `W-0084` is in `review` with **S5 proven** and the gate **ready**. The user approved cutting
`v3.0.0` locally. The version bump/tag is the next action.

## S5 evidence

- `dsh` exists at
  `C:\Users\dakot\AppData\Local\Programs\DeepSeek Harness\resources\runtime\cli\bin\dsh.cmd`.
- Run `2026-12-02-w-0001`: live `dsh headless` delivery, `completed`, exit 0, 3 events, $5 cap,
  delivered `base-e2e.txt` = `BASE_DSH_E2E`.
- Retained: `.base/runs/2026-12-02-w-0001/{run.json,session.jsonl,dsh.jsonl,canon.json,dsh-live.json}`.
- `scripts/release_check.py` → `ready`, blocking failures `[]`.

## Approved next action: cut v3.0.0 locally

1. `Cargo.toml` version `2.0.0` → `3.0.0`; rebuild so `Cargo.lock` follows.
2. `default_base_requirement()` → `">=3.0.0, <4.0.0"`; update fixtures/tests that still say
   `">=2.0.0, <3.0.0"` for packs and repositories.
3. Migrate this repository's `.base/base.toml` `requires-base` with the new binary, then `base sync`.
4. Changelog: `## [3.0.0] - 2026-12-02` (drop "release candidate"); update `docs/RELEASE.md` status and
   `release_check.py` expectations if needed.
5. Run the full verifier, then `python scripts/release_check.py --strict-clean` and expect `ready`.
6. Commit everything, `git tag -a v3.0.0 -m "Base v3.0.0"`, and verify `git describe`.
7. Then start `W-0085` dogfood on this repository (external repos remain blocked by credentials).

## Reminders

- Do not push the tag; the user approved a local tag only.
- The API key file was deleted; no credential is on disk.
- Residual risks remain recorded in the audit and registry docs.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
