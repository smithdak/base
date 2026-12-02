# Plan

1. `RunContext.resume` + `BASE_RESUME` export in the protocol builder.
2. Split start into validation + `attempt`; add `resume` that loads the receipt, clears the finished
   state, and calls the same attempt with replay.
3. Replay existing events into the meter before spawning, set the file offset, and normalize CRLF so
   replayed and live lines hash identically.
4. Tests: crash → resume → completed, deduplicated total, appended file, completed-resume refusal.
5. Full gate + commit.

## Material risks

- Python on Windows writes CRLF; without trimming `\r`, replay and live keys differ and dedupe fails
  (this actually happened and is covered by the test).
- Replaying cost matters: a resumed run must not get a fresh budget for money already spent.
