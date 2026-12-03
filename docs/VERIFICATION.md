# Verification model

This document defines every verification layer Base uses, how to run it, how to read it, and what it
does **not** prove. It implements D-053: verification strength is a release gate, not optional
quality work.

A result is one of `pass`, `fail`, or `inconclusive`. A missing tool, an unavailable runtime, or a
skipped layer is `inconclusive` — never silently `pass`.

## Layers

| Layer | Command | Proves | Gate |
|---|---|---|---|
| Format | `cargo fmt --all -- --check` | style is canonical | every change |
| Lint | `cargo clippy --all-targets --all-features -- -D warnings` | no known lints | every change |
| Tests | `cargo test --all-targets --all-features` | behavior matches assertions | every change |
| Conformance | `cargo test --test conformance` | every adapter output matches its golden | every change |
| Generated surfaces | `base sync --check` | no drift between canon and committed output | every change |
| Mutation | `cargo mutants` (scoped) | the tests actually detect behavior changes | scheduled + release |
| Fuzzing | `cargo +nightly fuzz run <target>` | no crash on adversarial input | scheduled + release |
| Benchmarks | `cargo bench` | performance budgets hold | release |

`base verify base` runs the first five through the repository verifier and retains evidence under
`.base/runs/<slug>/evidence/verifications/`.

## Mutation testing

Mutation testing changes the source slightly (for example, flipping a comparison) and checks whether
a test fails. A mutant that survives means the behavior change was not detected: either a test is
missing, or the mutant is semantically equivalent.

Scope: `src/config.rs`, `src/capability.rs`, `src/integrity.rs`, `src/pack.rs` — the modules whose
invariants the rest of the system trusts.

```console
cargo mutants    # scope comes from .cargo/mutants.toml
```

Configuration lives in `.cargo/mutants.toml`. The scheduled workflow
(`.github/workflows/mutation.yml`) runs the full scope and enforces a **0.80** score through
`scripts/mutation_gate.py`.

**Recorded scoped run (2026-12-03, WSL Linux, cargo-mutants 27.1.0).** `src/capability.rs` first
scored 14 caught / 9 missed / 2 unviable (**0.61**, below the floor). The nine survivors were real
gaps: network-tool classification, MCP surface paths, and sandbox fidelity. Adding those tests moved
the scoped run to 23 caught / 0 missed / 2 unviable (**1.000**, gate PASS). The full four-file scope is
567 mutants and still runs only in the scheduled workflow.

**Triage every survivor.** Do not exclude a mutant to make the score pass:

- **Real gap** — add the missing test. This is the normal outcome.
- **Equivalent** — add an `exclude_re` entry with a comment explaining why the change cannot alter
  behavior.
- **Timeout** — raise `timeout_multiplier` (tests that legitimately take longer than the default).

## Fuzzing

Targets live under `fuzz/` (currently `hook_pre_tool`, which drives the pre-tool evaluator on
arbitrary JSON) with seeds under `fuzz/corpus/<target>/`. The `Fuzz` workflow runs them weekly and on
demand on Linux. On the reference Windows machine the target **builds** with nightly + cargo-fuzz but cannot **run**
(no ASan runtime DLL; WSL has no clang). CI execution is real: the first run found a panic in
`strip_trailing_fd_number` on multibyte command text (fixed, crash seed committed), and the rerun
passed (`Fuzz` run 47124417074).

```console
cargo +nightly fuzz run hook_pre_tool -- -max_total_time=60
```

Required before release: **100,000 executions with zero crashes** across the pre-tool and observe
hook targets. Windows is not a supported libFuzzer host; the job runs on Linux CI. Local Windows
coverage comes from the deterministic corpus tests, which run in the normal suite.

## Conformance fixtures

`tests/fixtures/conformance/` defines a canonical project and `golden/` holds every rendered output
for all seven targets. The suite compares bytes and path sets, and asserts semantic invariants that
do not depend on the goldens (DSH fallback text, gate descriptions, native path-scoping behavior).

After an intentional adapter change:

```console
UPDATE_CONFORMANCE_GOLDENS=1 cargo test --test conformance
git diff -- tests/fixtures/conformance/golden   # review like code
```

Never regenerate to turn a red test green unless the output change is the change you intended.

## Benchmarks and budgets

Performance is part of the contract where scale is claimed:

| Operation | Budget |
|---|---|
| Fleet scan, 100 repositories | ≤ 10 minutes |
| Incremental fleet scan | ≤ 60 seconds |
| Observe report over 1M events | ≤ 10 seconds |

A regression beyond budget fails the release gate; a regression within noise is recorded, not
ignored.

## Evidence and honesty

- Every `fail` and `inconclusive` is named in the run's `result.md`, with the reason.
- Verifier receipts are signed (Ed25519 DSSE) when a key is configured and always retained.
- A local pass never proves a remote runtime: the model distinguishes **repository-local proof**
  from **infrastructure proof** (three-OS CI, live SCM APIs, other harnesses' hooks).

## Scale (W-0080)

`scripts/scale_check.py` generates fixtures and drives the release binary; the JSON result is stored
in the run folder.

| Surface | Fixture | Result |
|---|---|---|
| Fleet scan | 1,000 repos (800 governed / 150 legacy / 50 unmanaged) | cold 1.0 s, warm 0.11 s, 0 errors, 1,000 cache hits |
| Observe ingest | 1,000,000 events (221 MB spool) | 10.6 s (~94,000 events/s), 1,000,000 committed, 0 duplicates |
| Sync | second run | 0 files written, 25 unchanged, `AGENTS.md` mtime unchanged |

These are single-machine Windows measurements, not service-level guarantees. v3.0.0 ingested the same
1M-event corpus in 904 s (~1,100 events/s) because it opened the partition file per event; v3.0.1
batches per partition and measures 10.6 s, roughly 85× faster, with the same assertions.

## Not covered

- Other harnesses' hook payload shapes without a real capture from that harness.
- Live GitHub API behavior without credentials.
- Model behavior: Base verifies the process and its evidence, not the quality of an agent's reasoning.
