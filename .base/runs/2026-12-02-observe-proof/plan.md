# Plan

1. `tests/observe_e2e.rs`: build three temp projects through `base init`; write spool events that
   reference real receipts under `.base/runs/`; ingest; report; assert exact numbers.
2. `scripts/observe_agreement.py`: for 20 sampled done items, compare the metric's evidence view
   (bound verifier events) with a direct audit of `.base/runs/*/result.md` and receipt files.
3. Record the limitations and prepare `.base/runs/2026-12-02-observe-proof/approvals/observe-proof.md.request`.
4. Full gate, commit, and request G2 from the owner.

## Material risks

- The agreement sample must not be circular: the audit reads files directly, not the event store.
- Synthetic corpora must exercise the real ingest path, not a shortcut into the store.
