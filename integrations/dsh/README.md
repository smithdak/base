# DeepSeek Harness runner adapter

This directory holds a `base.runner/v1` descriptor and a wrapper that lets Base supervise a
DeepSeek Harness session.

## Install

Copy `runner.toml` to `.base/runners/dsh.toml` in the project and adjust `command` (`python3` on
Unix). It uses the repo-relative wrapper path, so run Base from the repository root.

## Probe mode (default)

```console
base run start W-0001 --runner dsh --budget 5 --json
```

Probe mode performs a real `base canon export --json`, validates its schema, writes
`canon.json` into the run directory, and emits a protocol-correct event stream. It does **not**
invoke a model and does not claim a verifier ran.

## Live mode

Pass `--live` in the descriptor args (or add it to the args list) to invoke `dsh exec <prompt>`.
Live mode requires the `dsh` CLI on `PATH`. In the reference workspace no such executable exists —
the harness runs from the Electron app — so live mode exits `30` with an explicit reason and the run
receipt records a failure.

Consequently the release gate's live end-to-end delivery proof (S5) remains **unverified** until a
real DSH run is captured and attached as evidence. Probe mode proves the integration surface only.
