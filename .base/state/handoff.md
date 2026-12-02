---
work-item: W-0084
run: 2026-12-02-release-rc
---

# Handoff

**State:** `W-0084` is back in progress: the installed DSH CLI **works** (`dsh headless`), so the S5
path is no longer blocked by a missing executable — only by a valid DeepSeek credential.

## Found this round

- `dsh` exists at
  `C:\Users\dakot\AppData\Local\Programs\DeepSeek Harness\resources\runtime\cli\bin\dsh.cmd`
  and runs `0.2.2-rc.5`.
- `dsh headless --json` works and emits NDJSON (`session`, `status`, `final`).
- It needs `DEEPSEEK_API_KEY` in the launching environment. The stored `CLIPROXY_API_KEY` and the
  profile `jev-agent-key` are **not** DeepSeek keys (the latter authenticates but returns 401).

## Landed

- `integrations/dsh/runner.py` live mode now invokes `dsh headless --json --permission-mode
  workspace-write --approval-policy never <task>` and parses the final event.
- `scripts/dsh_live_proof.py` — creates a temp project, runs a real DSH delivery under a $5 cap,
  verifies `base-e2e.txt`, copies the run into `.base/runs/<slug>/`, and writes `dsh-live.json`.
- Without the key it exits `2` with a clear message; the probe path is unchanged.

## Next action

1. Put a valid DeepSeek key at `%TEMP%\base-dsh-key` (single line; deleted after use).
2. Run `python scripts/dsh_live_proof.py`; it should write the marker.
3. `python scripts/release_check.py --strict-clean` should become `ready`.
4. Ask the user again before bumping `Cargo.toml` / tagging `v3.0.0`.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
