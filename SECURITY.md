# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| `2.x` | Yes |
| `1.x` | Security fixes during migration (upgrade via `base upgrade`) |
| `< 1.0` | No (upgrade to `2.x`) |

## Reporting a Vulnerability

Please report suspected security vulnerabilities privately using
[GitHub Security Advisories](https://github.com/smithdak/base/security/advisories/new) rather than
opening a public issue. Include steps to reproduce, the affected `base` version, and your target
harness or operating system.

## Security Model & Boundaries

- **Repository hooks are workflow guardrails, not authorization.** Client-side hooks generated for
  Claude Code, Codex, GitHub Copilot, Cursor, Gemini CLI, and Antigravity (Hook Protocol `2`) can be
  bypassed by shell aliases, wrappers, disabled or untrusted hooks, or host timeouts (which may fail
  open). Server-side branch protection and rulesets on your Git host remain the authoritative
  security boundary — declare them in `[scm]` and drift-check with `base scm export` / `base scm check`.
- **Unified asymmetric DSSE proof graph (`base verify`, `base approve`, `base attest`, `base log`).**
  Since `v2.0.0`, verifier reports, stage approvals, change receipts, and pack manifests share an
  Ed25519 DSSE (`in-toto` v1) signature model anchored to `[trust].trusted-keys` (or explicit
  `--public-key` / `BASE_ATTEST_KEY`). Legacy symmetric RFC 2104 HMAC-SHA256 signatures (`v0.8.0`–`v1.x`)
  remain supported for migration and verification via `BASE_SIGNING_KEY`, with the caveat that any
  operator or CI runner possessing a shared HMAC secret can produce valid MACs (`D-039`, `D-047`).
- **Treat third-party packs as code.** Packs under `.base/packs/` and `~/.base/canon/packs/` can
  define lifecycle policy commands, hooks, and verifier suites executed on your machine. Base v2
  packs can declare a `capabilities` manifest in `pack.md` and carry an Ed25519 `pack.dsse.json`
  signature (`base pack sign` / `base pack check`). Enforce `[trust].require-signed-packs = true`
  and `allowed-pack-signers` before adopting or upgrading third-party packs.
