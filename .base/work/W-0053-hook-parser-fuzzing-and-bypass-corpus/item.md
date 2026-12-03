---
id: W-0053
title: Hook parser fuzzing and bypass corpus
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-0
---

# Hook parser fuzzing and bypass corpus

## Acceptance Criteria

- [x] `cargo +nightly fuzz build hook_pre_tool` succeeds
- [x] Corpus seeds are committed and are valid hook payloads
- [x] A Linux `Fuzz` workflow runs the target weekly and on demand
- [x] Local execution blockers are stated

## Evidence

- `fuzz/` crate (`base-fuzz`) with `fuzz_targets/hook_pre_tool.rs` driving
  `evaluate_pre_tool` on arbitrary JSON with no config/root.
- Corpus: push-to-main, `.env` read, denied command, empty payload.
- `src/commands/mod.rs` exposes the hook module so the target can link.
- `.github/workflows/fuzz.yml` — weekly + manual, 60s per target, artifact upload.
- Build verified locally: nightly 1.102.0, cargo-fuzz 0.13.2, `fuzz build hook_pre_tool` finished
  successfully.
- Full verifier: `base verify base --run 2026-12-03-fuzz` → Pass.

## Honest limit

The target **builds** but cannot **run** on this machine: Windows has no ASan runtime DLL and WSL has
no clang. Execution is delegated to the Linux `Fuzz` workflow, which is not yet on `main`.

## Fuzz finding (2026-12-03)

The first CI run crashed: `strip_trailing_fd_number` advanced `rfind`'s byte offset by one, slicing
inside a multi-byte character and panicking the PreToolUse hook for arbitrary command text
(`hook.rs:4446`, artifact `crash-1d8708…`). Fixed with `char_indices` + `len_utf8`; the crash input is
committed as a corpus seed and a unit regression test was added. Rerun (GitHub Actions run
47124417074) passed 60 seconds clean.