# Plan

1. Add receipt fields with serde defaults (so older receipts still parse).
2. Spawn the child, reader threads for stdout/stderr, and a polling loop that parses new events from
   the channel or the tail of the event file.
3. Account `cost.tick`; check caps every tick; kill and finalize on breach.
4. Join readers, write the receipt, and map the outcome.
5. Extend the scripted runner with `spend`; test prompt termination and receipt fields.
6. Full gate + commit.

## Material risks

- Reading a file while the child writes can catch a partial line; only parse complete lines and keep
  the remainder for the next poll.
- `child.kill()` on Windows terminates the process but not grandchildren; the scripted runner has
  none, and this limitation is recorded.
