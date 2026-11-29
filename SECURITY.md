# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| `1.x` | Yes |
| `< 1.0` | No (upgrade to `1.x`; `v0.9.0` is the final `0.x` tag) |

## Reporting a Vulnerability

Please report suspected security vulnerabilities privately using
[GitHub Security Advisories](https://github.com/smithdak/base/security/advisories/new) rather than
opening a public issue. Include steps to reproduce, the affected `base` version, and your target
harness or operating system.

## Security Model & Boundaries

- **Repository hooks are workflow guardrails, not authorization.** Client-side hooks generated for
  Claude Code, Codex, GitHub Copilot, Cursor, Gemini CLI, and Antigravity can be bypassed by shell
  aliases, wrappers, disabled or untrusted hooks, or host timeouts (which may fail open).
  Server-side branch protection on your Git host remains the authoritative security boundary.
- **Stage-approval records (`base approve`) support content binding and optional HMAC-SHA256 signing.**
  Since `v0.8.0`, approval files bind `request-sha256`, `evidence-sha256`, and `git-head`, and
  `base approve --sign` adds pure-Rust RFC 2104 HMAC-SHA256 signatures verified fail-closed by
  `base log --verify --require-signed`. Because HMAC-SHA256 uses a symmetric shared secret, any
  operator or CI runner possessing that secret can produce valid MACs (`D-039`).
- **Treat third-party packs as code.** Packs under `.base/packs/` and `~/.base/canon/packs/` can
  define lifecycle policy commands and verifier suites executed on your machine. Review pack
  manifests, policies, and verifiers before adopting or upgrading them.
