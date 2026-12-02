# Adapter conformance fixtures

Verified against the seven-target renderer on **2026-12-02** (Base `3.0.0-dev`, DSH `0.2.2-rc.5`).

- `.base/canon/` is the canonical input: every canon kind, one path-scoped rule, a gated pipeline,
  context and guard policies, a skill with a resource, a verifier, and knowledge.
- `golden/` is the rendered output for all seven targets, byte for byte.

Regenerate after an intentional adapter change, then review the diff like code:

```console
UPDATE_CONFORMANCE_GOLDENS=1 cargo test --test conformance
cargo test --test conformance
```

Do not regenerate to make a red test green unless the output change is the change you intended.
