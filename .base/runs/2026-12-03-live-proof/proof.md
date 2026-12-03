# Live proof — GitHub fleet, Linux mutation, blocked paths

Date: 2026-12-03. Binary: `target/debug/base.exe` (3.0.1).

## Live GitHub fleet

`gh` is authenticated as `smithdak` (keyring, `repo` + `workflow` scopes). `smithdak` is a **user**,
not an org, so `/orgs/smithdak/repos` 404s; the accessible orgs are `rezidnt` and `twofold-lab`.

| Command | Result |
|---|---|
| `fleet scan --org rezidnt` | 2 repos, all unmanaged, 0 errors, 2 cold misses; snapshot written |
| `fleet scan --org rezidnt --incremental` | same posture, **2 cache hits**, 0 misses |
| `fleet scan --org twofold-lab` | 1 repo (`harness`), unmanaged, 0 errors |
| `fleet report --format json` | rendered from the live snapshots |

Evidence: `rezidnt-cold.json`, `rezidnt-warm.json`, `twofold-cold.json`, `report.json`.

## Linux mutation

`cargo mutants --list` reports **567** mutants across the configured scope
(`config.rs`, `capability.rs`, `integrity.rs`, `pack.rs`). A full run is an overnight/CI job, so a
scoped Linux run on `src/capability.rs` (**25 mutants**) was started under WSL (cargo 1.93,
cargo-mutants 27.1.0). Output: `mutants-capability/` (progress; final score recorded when it ends).

## Blocked, honestly

- **CI dispatch**: `gh workflow run mutation.yml --ref v3` fails with 404 because `workflow_dispatch`
  requires the workflow on the default branch (`main`), which is still v2.0.0. Dispatching needs a
  PR/merge of the v3 workflow files to `main` — a release decision, not done here.
- **Fuzz (`W-0053`)**: there is no `fuzz/` harness or fuzz workflow in the repository, so there is
  nothing to dispatch. A corpus/fuzz target still has to be written.
- **`W-0052` remains open**: the scoped WSL run is Linux evidence but not the full four-file gate.
