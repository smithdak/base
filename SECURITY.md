# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| `0.2.x` | Yes |
| `0.1.x` | No |

## Reporting a Vulnerability

Please report suspected security vulnerabilities privately using
[GitHub Security Advisories](https://github.com/smithdak/base/security/advisories/new) rather than
opening a public issue. Include steps to reproduce, the affected `base` version, and your target
harness or operating system.

## Security Model & Boundaries

- **Repository hooks are workflow guardrails, not authorization.** Client-side hooks generated for
  Claude Code, Codex, and GitHub Copilot can be bypassed by shell aliases, wrappers, disabled or
  untrusted hooks, or host timeouts (which may fail open). Server-side branch protection on your Git
  host remains the authoritative security boundary.
- **Stage-approval records (`base approve`) are plain files in git.** They are not cryptographically
  signed or protected against a same-account process writing files directly.
- **Treat third-party packs as code.** Packs under `.base/packs/` and `~/.base/canon/packs/` can
  define lifecycle policy commands and verifier suites executed on your machine. Review pack
  manifests, policies, and verifiers before adopting or upgrading them.
