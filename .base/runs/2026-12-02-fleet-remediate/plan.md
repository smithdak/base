# Plan

1. `src/fleet/remediate.rs`: `RemediationPlan`, `Finding`, `ApplyOutcome`; derive findings from a
   snapshot; render text/JSON.
2. `plan` never mutates; `apply` runs `<current_exe> --directory <repo> upgrade` for `legacy`
   findings, capped, and records exit status and a short reason.
3. Receipts under `.base/fleet/remediation/<UTC>.json` for plan and apply.
4. CLI `fleet remediate`; default is plan; `--apply` requires `--offline`.
5. Integration test: v2 fixture → scan → plan → apply → v3 + lock; cap and missing-offline errors.
6. Full gate + commit.

## Material risks

- Running a child process per repo must not inherit a destructive environment; pass only what is
  needed and never a token.
- A failed upgrade must not stop the campaign silently: record it and continue to the cap.
