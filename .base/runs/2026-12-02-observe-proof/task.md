# Task — observe proof and G2 (W-0063)

## Request

Prove the Observe layer end to end and prepare the G2 decision: the report must match constructed
ground truth on synthetic corpora, and the real corpus must be auditable item by item.

## Scope

- Three synthetic repositories with known event corpora and bound receipts; assert exact metric
  values through the real binary.
- A 20-item agreement sample over the real corpus: metric classification vs. direct artifact audit.
- An explicit limitations section (the 48/49 evidence gap, the skipped runs).
- The G2 approval request.

## Acceptance criteria

- Synthetic corpora: verified-change rate 0.8 (4/5), unsigned events excluded, rework counted.
- Agreement sample: 20/20 mechanical agreement, with every row traceable to a file.
- G2 request exists with digests, evidence paths, and what remains unproven.
- Verifier green.
