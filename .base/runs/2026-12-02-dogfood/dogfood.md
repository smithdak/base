# Dogfood report — Base v3.0.0 on its own repository

Date: 2026-12-02. Binary: `target/debug/base.exe` (3.0.0). Evidence lives in this folder.

## What was exercised

| Surface | Command | Result | Evidence |
|---|---|---|---|
| Upgrade | `base upgrade --check` | already on schema v3, exit 0 | command output |
| Observe | `base observe report --json` | `verified_change_rate 0.0256`, n=39, window 2026-11-02 → 2026-12-02 | `observe.json` |
| Fleet | `base fleet scan --org self --offline .agents/worktrees --json` | 7 repos, all governed, 0 errors, 7 cold misses | `fleet.json` |
| Installed pack | `base pack check .base/packs/software-delivery` | valid, **schema v1 (no checksum)** | `pack-installed.json` |
| Bundled pack | `base pack check assets/packs/software-delivery` | valid, schema v2, checksum `sha256:178eaad3…` | `pack-bundled.json` |
| Registry | `registry publish` → `registry index --from … --verify --public-key` | index v1, signature **verified** `ed25519:5158ea35ce2136fb` | `registry-verify.json`, `registry-check/` |
| Run | `base run start W-0085 --runner dsh-probe --budget 1` | `completed`, 3 events, $1 cap, 0.2 s | `.base/runs/2026-12-02-w-0085/` |

The live DSH proof remains `2026-12-02-w-0001` (see `docs/RELEASE.md`); this dogfood used the probe
path so it spent no model tokens.

## Friction and disposition

1. **Installed packs stay v1 after the v3.0.0 upgrade.** `.base/packs/software-delivery` is still
   `base.pack/v1` (no checksum, no `requires-base`), while the bundled source is v2. Re-adoption
   refuses the same version, and sealing the installed copy in place would break the lockfile hashes.
   There is no migration path for an already-adopted v1 pack. **Disposition: backlog (`W-0086`)** —
   document the manual path now, fix in v3.0.1.
2. **`registry index --verify` only reads the project-vendored index.** After
   `registry publish --index <dir>`, verification needs `registry index --from <dir>` first; there is
   no `--index` flag on verify. **Disposition: fixed in `docs/REGISTRY.md`** (workflow documented).
3. **`--directory` must exist before `registry index --from`.** Passing a not-yet-created path fails
   with a bare `os error 2`. **Disposition: expected behavior, documented**; a clearer error belongs
   in v3.0.1 ergonomics.
4. **Fleet counts linked worktrees as repositories.** Scanning `.agents/worktrees` reports 7 governed
   repos because each worktree has a `.base`. Correct for "directories with Base", worth knowing for
   worktree-heavy setups. **Disposition: expected; noted here.**
5. **Observe works with `[observe]` absent** (v3 config): metrics compute from the existing corpus.
   No friction.

## What this dogfood did not cover

- Three external repositories: no credentials or remotes here.
- Published archives / installers: the tag is local and nothing was pushed.
- Mutation and fuzz gates: they need native Linux CI.
- Live GitHub fleet operations: no token.

These are the same gaps recorded in `docs/RELEASE.md`, `docs/VERIFICATION.md`, and the audit report.
