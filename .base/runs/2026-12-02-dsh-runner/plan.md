# Plan

1. Wrapper: `base canon export --json` → validate schema + write canon.json → emit events to the
   event file; `--live` path shells to `dsh` and reports a clear error when missing.
2. Descriptor template with `{run_dir}`/`{work_item}` tokens and file event source.
3. Integration test: init a project, install the descriptor, `run start` in probe mode, assert
   receipt `completed`, events, and canon.json schema.
4. README with the live procedure and the unverified status.
5. Full gate + commit; record S5 as unverified in the handoff.

## Material risks

- Probe mode must not pretend a verifier ran; it emits only run.start, a tool decision, and run.end.
- `canon export` prints JSON even without `--json` (machine contract), so the wrapper must parse
  stdout directly.
