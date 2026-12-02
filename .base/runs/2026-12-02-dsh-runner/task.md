# Task — DSH runner integration (W-0079)

## Request

Wire DeepSeek Harness into the runner contract: a descriptor, a wrapper that consumes
`base canon export --json`, and an event stream Base can supervise.

## Environment finding

There is **no `dsh` executable on PATH** in this workspace. The harness runs from the Electron app
(`DSH_NODE_EXECUTABLE` is `DeepSeek Harness.exe`) and exposes no CLI. A live DSH model invocation
cannot be executed from this shell.

## Scope

- `integrations/dsh/runner.toml` — descriptor template (`base.runner/v1`).
- `integrations/dsh/runner.py` — exports canon, validates it, emits `base.event/v1`; a `--live` mode
  invokes `dsh` when present and fails clearly when absent.
- Probe mode (default) emits a real run.start/tool/run.end stream without a model.
- `tests/dsh_runner.rs` — runs the descriptor through `base run start` in probe mode.

## Explicitly not proven

The **live** end-to-end delivery (S5) is not proven: no DSH CLI is available here. The integration is
proven at the transport/protocol level only. This must be recorded at the release gate, not papered
over with a synthetic "verifier pass".
