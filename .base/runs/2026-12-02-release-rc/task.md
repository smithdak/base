# Task — release candidate readiness (W-0084)

## Request

Prepare the v3.0 release **without tagging**, per the G5 decision. Produce a machine-checkable gate
that refuses to release while S5 is unproven, and leave a handoff for the live proof.

## Scope

- `scripts/release_check.py`: evaluates S1–S10, writes JSON evidence, exits non-zero on blocking gaps.
- `action.yml`: resolve `v3.*` once released while still resolving `v2.*` today.
- `docs/RELEASE.md`: gate matrix, RC status, and the exact steps to attach the live DSH run and tag.
- No tag, no Cargo version bump, no release notes claiming S5.

## Acceptance criteria

- Running the check today exits non-zero **only** because S5 is unproven.
- Every other gate reports pass with concrete evidence (verifier receipt, scale JSON, audit report,
  changelog section, clean tree).
- `action.yml` accepts v3 and v2 release tags.
- `docs/RELEASE.md` states that the tag is deliberately absent.
- Verifier green.
