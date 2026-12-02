# Plan

1. Add `metrics.rs` with `Window`, `MetricDescriptor`, `MetricsReport`, `Diagnostics`, and an
   `EvidenceIndex` that hashes retained verifier receipts and approval artifacts.
2. Implement window filtering, per-item joins, medians, and the six definitions with explicit
   `inconclusive` reasons.
3. Implement grouped `gate_block_rate` keyed by `rule_id`, with an `unattributed` bucket.
4. Unit-test each metric: empty input, below threshold, sufficient data, unsigned exclusion, window
   boundaries, and the >24h approval exclusion.
5. Full gate + commit; `W-0059` will render this through `base observe report`.

## Material risks

- Joining events by `work_item` when the envelope allows it to be absent: orphan events must be
  counted, never silently dropped into a denominator.
- Receipt hashing must accept both `sha256:`-prefixed and bare hex without double-prefixing.
- Clock skew: windows are UTC date strings; events outside the window are excluded before joining.
