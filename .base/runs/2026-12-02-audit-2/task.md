# Task — adversarial audit #2 (W-0082)

## Request

Red-team the v3.0 surface that shipped after the first audit: sealed packs, registry trust, the run
supervisor (budget, risk, resume), the DSH adapter, observe redaction, and the schema v4 upgrade.

## Scope

Three independent auditors, each read-only on tracked files, each returning findings with severity,
file:line, and a reproduction. The lead reproduces every high finding before accepting it, fixes
confirmed highs with regression tests, and records dismissed findings with the reason.

## Out of scope

Live GitHub API behavior, other harness hook payloads, and the DSH live model path — all already
recorded as unverified.

## Acceptance criteria

- Audit report with severity, disposition, and residual risk.
- Each high finding is either reproduced and fixed, or dismissed with evidence.
- Regression tests for confirmed highs.
- Verifier green.
