# Task — run budget enforcement (W-0076)

## Request

Enforce the budget: meter `cost.tick` while the runner works, kill on a breach, and record exactly
what was spent or admit that pricing was unknown.

## Scope

- Replace the blocking wait with a streaming supervisor that reads stdout or tails the event file.
- Caps: `--budget <usd>` (required), `--max-tokens <n>`, `--max-wall-minutes <n>`.
- On breach: kill the runner, write `run.end` aborted, receipt `budget-exceeded` or `timeout`, exit 1.
- Receipt gains `spent_usd`, `tokens_in`, `tokens_out`, `budget_exceeded`, `cost_incomplete`.
- Scripted runner gains a `spend` scenario that exceeds the cap and then sleeps.

## Acceptance criteria

- A $6 tick under a $5 cap kills the runner within seconds and the receipt says `budget-exceeded`.
- Token and wall caps use the same abort path.
- Ticks without `usd` make `cost_incomplete` true; the supervisor never invents a price.
- Existing completed runs still pass and record the same fields (zeroed).
- Verifier green.
