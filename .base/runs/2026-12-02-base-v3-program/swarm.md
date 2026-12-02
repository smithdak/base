# v3 swarm — operating protocol (quick reference)

Companion to `plan.md`. Every squad agent reads `plan.md`, `docs/SPEC.md`, the last five entries in
`docs/DECISIONS.md`, and this file before its first edit.

## Seats and worktrees

| Seat | Worktree | Branch | Session id |
|---|---|---|---|
| Lead | `.agents/worktrees/dsh-8c435b37-fccf` | `v3` | `lead` |
| Architect | lead worktree (contract files only) | `v3` | `architect` |
| Verification | `.agents/worktrees/v3-verify` | `feat/v3-verify` | `v3-verify` |
| Observe | `.agents/worktrees/v3-observe` | `feat/v3-observe` | `v3-observe` |
| Fleet | `.agents/worktrees/v3-fleet` | `feat/v3-fleet` | `v3-fleet` |
| Registry | `.agents/worktrees/v3-registry` | `feat/v3-registry` | `v3-registry` |
| Runtime | `.agents/worktrees/v3-runtime` | `feat/v3-runtime` | `v3-runtime` |
| Platform | `.agents/worktrees/v3-platform` | `feat/v3-platform` | `v3-platform` |

Set the session before any `base` call:

```console
$env:BASE_SESSION = "v3-observe"
base state set W-0057 --run <slug>
```

The Architect is the only agent that edits `docs/SPEC.md`, `docs/DECISIONS.md`, `src/cli.rs`,
`src/commands/mod.rs`, and `src/config/mod.rs`. Squads submit contract changes as an ADR proposal;
the Lead signs off.

## Item loop

1. **Claim.** `base work move <id> doing` before the first edit. Never work an item claimed by
   someone else.
2. **Plan.** Write the approach into `.base/runs/<slug>/plan.md`; no code before the approach is
   written down.
3. **Build.** Stay inside owned paths (plan Appendix A). Small commits; the branch is yours.
4. **Prove.** `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -D warnings`,
   `cargo test --all-targets --all-features`, `base sync --check`, `base check`, plus the item's
   own checks. Retain output under `.base/runs/<slug>/evidence/`.
5. **Review.** A different agent checks the evidence against the acceptance criteria and records a
   verdict. The author never merges their own item.
6. **Merge.** Lead merges `feat/v3-*` into `v3` only when the full gate is green.

## Rules that are not negotiable

- Contract freeze: `base.event/v1`, `base.metrics/v1`, `base.runner/v1`, `base.registry/v1`,
  config v4, CLI surface, and adapter classes change only through an ADR approved by the Lead.
- No secret, file content, prompt, or command output in telemetry. `redact.rs` tests must fail
  closed.
- No fleet write without plan mode, a cap, a scoped token, and a receipt.
- No `base run` without a budget cap and a working kill switch.
- No new runtime dependency without an ADR.
- `inconclusive` is a valid result. Guessed numbers are not.
- If blocked for more than 48 agent-hours, write a handoff and escalate. No silent stalls.

## Reporting

Squad → Lead message contains: item id, status, evidence path, blocker (if any), and the next
action. Decisions go to `docs/DECISIONS.md`; lessons go to
`.base/canon/knowledge/v3-<squad>.md`. Nothing durable lives only in a conversation.
