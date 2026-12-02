---
id: W-0049
title: Apply unified workflows guardrails proof messaging and ship Base v2.0.0
status: done
verdict: pass
created: 2026-12-02
tags: []
run: 2026-12-02-base-v2-0-0
---

# Apply unified workflows guardrails proof messaging and ship Base v2.0.0

## Acceptance Criteria

- [x] Unified "workflows, guardrails, and proof" messaging applied across README, docs/SPEC.md, docs/README.md, website/index.html, and Cargo.toml
- [x] Schema v3 separates human intent (`.base/base.toml`) from machine lockfile (`.base/base.lock`), with `base upgrade` migrating `version = 2` repos cleanly
- [x] Canonical Capability IR (`src/capability.rs`), path-scoped rules (`paths:`), context-budget auditing in `base check`, declarative `[mcp]` compilation, and `[security.sandbox]` profiles implemented and tested
- [x] Hook Protocol v2 (`base __hook observe` session flight recorder, `.base/base.lock` control-plane protection) and multi-worktree/session state (`--session`, `BASE_SESSION`, `base state list`, `--run`) implemented and tested
- [x] Unified asymmetric DSSE proof graph across `verify`, `approve`, `log --verify`, `attest create --run`, `[trust]` policy, and signed capability-checked packs (`base pack sign` / `check` / `adopt`) implemented and tested
- [x] Forge/SCM governance (`[scm]`, `base scm export|check`), fleet remediation (`base ingest --fleet --remediate`), fleet population reconciliation (`base attest reconcile --fleet`), and `action.yml` v2 implemented and tested
- [x] Full proof passes: `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets --all-features`, `base sync --check`, `base check`, `base doctor`

## Verdict

- 2026-12-02 — **pass** (human, recorded in a DSH session), bound to run `2026-12-02-base-v2-0-0`
  with verifier suite `base`.
- Caveat recorded at verdict time: repository-local proof is complete; the remote multi-OS CI matrix
  and live GitHub Rulesets reconciliation remain unproven. See the run result's "Residual Proof
  Gaps".
