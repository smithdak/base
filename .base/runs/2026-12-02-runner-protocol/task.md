# Task — runner protocol v1 (W-0074)

## Request

Define the contract between Base and a harness runner: a descriptor, a spawn environment, an event
stream, and explicit exit codes — provable with a scripted runner and no model.

## Scope

- `src/run/descriptor.rs`: `base.runner/v1` parse + strict validation.
- `src/run/protocol.rs`: token substitution, environment construction (including scrubbing
  `BASE_SIGNING_KEY`/`BASE_ATTEST_KEY`), NDJSON event validation, exit-code mapping.
- `tests/fixtures/runners/scripted.py`: emits a scripted event sequence and exits with a chosen code.
- `tests/runner_protocol.rs`: parse a descriptor, substitute tokens, spawn the script, validate the
  stream, and assert code mapping.

## Deferred to schema v4

`[run.runners.<name>]` in `.base/base.toml` lands with `W-0081` (schema v4). This slice reads
`.base/runners/<name>.toml`, which the contract defines as the identical repo-local form.

## Acceptance criteria

- Unknown descriptor keys, bad schema, empty command, and a file source without `event-file` fail.
- Every declared token is substituted; unknown `{token}` fails rather than passing through.
- The child environment carries the documented `BASE_*` values and none of the signing keys.
- Runner exit codes 0/10/20/30/40 map to the documented outcomes; anything else is a failure that
  retains the raw code.
- The scripted runner's events all validate.
- Verifier green.
