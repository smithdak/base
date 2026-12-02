# Upgrading Base

## Upgrading from Base v1.x to v2.0

Base `v2.0.0` introduces schema `version = 3` (separating human-authored intent in `.base/base.toml`
from machine-owned pack and generated hashes in `.base/base.lock`), Hook Protocol `2`, unified
Ed25519 DSSE signing, and `smithdak/base@v2`.

Because active `v1.x` PreToolUse hooks reject schema `version = 3` (and `v2.0` hooks require a
`2.x` binary), upgrade binary and repository schema cleanly in one step:

1. **Install Base `2.0.0` and run `base upgrade`:**
   ```console
   # Install Base v2.0.0 (Homebrew, Scoop, install.sh / install.ps1, cargo-binstall, or cargo install --path .)
   base --version          # confirm base 2.0.0
   base upgrade --dry-run  # preview schema v2 -> v3 + .base/base.lock split
   base upgrade            # atomically migrate .base/base.toml -> v3 and create .base/base.lock
   ```
2. **Re-sync and verify:**
   ```console
   base sync
   base check
   base doctor
   ```
3. **Commit together:** stage `.base/base.toml`, `.base/base.lock`, and regenerated harness surfaces
   in a single commit.
4. **Update CI workflows** from `uses: smithdak/base@v1` to `uses: smithdak/base@v2` (the `v1`
   floating tag stays on `1.x`). Optionally enable `upgrade-check: true`, `scm-check: true`, or
   `public-key` / `attest-receipt` verification.

> **Tip:** Legacy HMAC-SHA256 approvals and verifier receipts remain verifiable in `base log --verify`
> throughout `2.x`. To migrate to asymmetric Ed25519 DSSE signing, generate a keypair with
> `base keygen --out <key>`, add the `.pub` key to `[trust].trusted-keys` in `.base/base.toml`, and
> pass `--sign --key-file <key>` (or `BASE_ATTEST_KEY`) on `base verify` and `base approve`.

---

## Upgrading from Base v0.x to v1.0

Upgrading an existing repository from `v0.2`–`v0.9` to **`v1.0.1`** (or `v1.0.x`) keeps schema `version = 2` intact and requires **no directory rewrites**. Because Base's own PreToolUse / Copilot hooks check `requires-base` dynamically at runtime, widen the range before installing `1.0.1` so hooks never reject commands mid-upgrade:

1. **Widen the bridge range while your current `0.x` binary is installed.** Edit `.base/base.toml`:
   ```toml
   requires-base = ">=0.9.0, <2.0.0" # replace 0.9.0 with your current minimum 0.x version
   ```
   Run `base sync` so hook configs accept both `0.x` and `1.0.x`.
2. **Install Base `1.0.1`** via Homebrew (`brew upgrade smithdak/tap/base`), Scoop (`scoop update base`), `install.sh` / `install.ps1`, or `cargo binstall --git https://github.com/smithdak/base base-cli`, and confirm `base --version` prints `base 1.0.1`.
3. **Lock to the `1.x` contract.** Update `.base/base.toml` to:
   ```toml
   requires-base = ">=1.0.0, <2.0.0"
   ```
   Run `base sync && base check && base doctor` and commit the synced files.
4. **Update CI workflows** from `uses: smithdak/base@v0` to `uses: smithdak/base@v1` (the `v0` tag remains pinned at `v0.9.0` for repositories still on `0.x`).

---

## Upgrading a Base v0.1 project to v0.2

This procedure migrates an existing v0.1 repository to the v0.2 contract. It is for repositories
already running Base; new projects should follow the [Quick start](../README.md#quick-start) instead.

> **Do this on a branch, with one operator.** Do not ask the v0.1 binary to migrate itself — the
> order below is load-bearing, and a concurrent second operator can lose config updates.

## Why the order matters

`requires-base` cannot protect a project from a v0.1 runtime until schema `version = 2` first forces
that old binary to stop. So the schema bump (step 2) must land before any content migration, and the
v0.2 binary must be invoked explicitly until it is confirmed on `PATH`.

## Procedure

1. **Install v0.2 and pin it.** Build or install v0.2 and invoke it by explicit path until
   `base --version` reports `0.2.0`.

2. **Bump the schema and fence the runtime.** Edit `.base/base.toml` to `version = 2` and add
   `requires-base = ">=0.2.0, <0.3.0"`. This fence makes v0.1 reject the project before it can
   mutate anything.

3. **Preserve target-owned files.** Move existing target-owned files that must survive into the
   allowlisted `.base/native/` mirror (for example, `CLAUDE.md` becomes `.base/native/CLAUDE.md`
   and `.claude/settings.json` becomes `.base/native/.claude/settings.json`). Promote portable
   content into `.base/canon/`. Add `.base/.gitignore` containing `.lock`.

4. **Refresh the library and re-adopt.** Refresh the bundled library with the explicit v0.2 binary
   using `base init --global --packs-only --force`, then run `base adopt software-delivery`.

5. **Validate and commit together.** Run `base check`, `base sync`, and `base sync --check`, then
   review and commit the config, pack, overlays, work reservations, and generated surfaces in one
   change.

## Native migration overlays

Base owns generated target files, but existing project-specific configuration can be kept under
`.base/native/` at any of ten mirrored paths:

| Overlay path | Composes into | Targets |
|---|---|---|
| `.base/native/CLAUDE.md` | `CLAUDE.md` | `claude` |
| `.base/native/AGENTS.md` | `AGENTS.md` | `codex`, `gemini`, `antigravity` |
| `.base/native/.github/copilot-instructions.md` | `.github/copilot-instructions.md` | `copilot` |
| `.base/native/.cursor/rules/base.mdc` | `.cursor/rules/base.mdc` | `cursor` |
| `.base/native/.claude/settings.json` | `.claude/settings.json` | `claude` |
| `.base/native/.codex/hooks.json` | `.codex/hooks.json` | `codex` |
| `.base/native/.github/hooks/base.json` | `.github/hooks/base.json` | `copilot` |
| `.base/native/.cursor/hooks.json` | `.cursor/hooks.json` | `cursor` |
| `.base/native/.gemini/settings.json` | `.gemini/settings.json` | `gemini` |
| `.base/native/.agents/hooks.json` | `.agents/hooks.json` | `antigravity` |

Markdown supplements are appended to Base output after a visible source marker. JSON inputs must be
objects: recursive object keys compose, overlay arrays run **before** Base arrays, and Base wins
scalar/type conflicts so required hooks cannot be replaced. An overlay for a disabled target is
invalid. Agent or skill files that collide by generated ID must still be promoted into canon or
renamed. Prefer promoting portable rules into `.base/canon/`; the native escape hatch is for
target-specific configuration only.

See the [canon contract](CANON.md#native-migration-overlays) for the full merge semantics.
