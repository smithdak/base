# v3 baseline — measured 2026-12-02

## Repository

- Branch: `v3` (from `main` @ `17d68aa`)
- Baseline commit: `9f06ebe` (`chore(v2): record the W-0049 pass verdict…`)
- Toolchain: Rust `1.93` (pinned by `rust-toolchain.toml`), Windows x86_64
- Composition: six targets, schema v3, one adopted pack (`software-delivery 1.2.0`)

## Gate timings

Measured by `base verify base --run 2026-12-02-canon-export`:

| Stage | Time |
|---|---|
| format | 1.02 s |
| clippy (`-D warnings`) | 0.68 s |
| tests | 32.03 s |
| generated-surfaces | 0.56 s |
| **verifier total** | **~34.3 s** |

Test counts at baseline: **183 passed, 0 failed** — 75 unit, 102 CLI integration, 5 contract export
(C8), 1 spec tether.

Other gates: `base sync --check` → 76 files, pass. `base check` → exit 0. `base doctor` → not
re-run in this record.

## Residual proof gap

The GitHub Actions matrix (`ubuntu-latest`, `macos-latest`, `windows-latest`) has **not** run for
`v3`: the branch is local only. All timings above are Windows-local. Consequently `W-0051`'s
"builds green on all three operating systems" criterion is **inconclusive**, not passed, until the
branch is pushed and CI runs.

## Reproduce

```console
base verify base --run <slug>
base sync --check
```
