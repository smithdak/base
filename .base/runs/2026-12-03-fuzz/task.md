# Task — hook parser fuzzing and bypass corpus (W-0053)

## Request

Give the pre-tool hook parser a libFuzzer target and a committed corpus, plus a scheduled CI run.

## Scope

- `fuzz/` crate (`base-fuzz`) with a `hook_pre_tool` target driving
  `base_cli::commands::hook::evaluate_pre_tool` on arbitrary JSON, with no config or project root.
- Corpus seeds: `git push origin main`, `.env` read, denied command, empty payload.
- `Fuzz` workflow: weekly + manual, Linux, 60s per target, artifact upload.
- Expose the hook module (`pub mod hook`) so the target can link.

## Acceptance criteria

- `cargo +nightly fuzz build hook_pre_tool` succeeds.
- Corpus seeds are committed and are valid hook payloads.
- Execution is possible on Linux CI; local blockers are stated.

## Honest limit

The target **builds** on this machine (nightly 1.102, cargo-fuzz 0.13.2) but cannot **run** here:
Windows lacks the ASan runtime DLL and WSL has no clang. Execution is delegated to the Linux `Fuzz`
workflow; this item does not claim a local fuzz run.
