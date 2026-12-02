---
work-item: W-0074
run: 2026-12-02-runner-protocol
---

# Handoff

**State:** `W-0074` is in `review`. The runner contract is proven with a scripted runner. Next:
`base run` itself.

## Landed this round

- `base.runner/v1` descriptors with strict validation, token substitution, spawn environment and
  key scrubbing, NDJSON event validation, and explicit exit-code mapping.
- Scripted fake runner + integration test spawning it and validating four events.
- Verifier Pass (243 tests).

## Next action

1. `W-0075` — `base run start/status/abort`: create the run folder, bind state, spawn a descriptor,
   stream events, apply gates.
2. `W-0076` budget enforcement; `W-0077` risk tiers; `W-0078` resume; `W-0079` DSH E2E.
3. Still open: `W-0052`/`W-0053` native Linux CI; `W-0056` DSH bundle; live GitHub unverified.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
