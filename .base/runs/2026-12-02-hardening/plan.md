# Plan

1. `pack::ensure_runtime_compatible` used by `pack check` and `adopt`.
2. `registry::reject_reparse` guards for `.base/registry`, its index, and the lock.
3. Tests: junction/symlink rejection (skip if the OS refuses creation) and the `>=99` pack.
4. Full gate; commit; leave W-0086 and throughput as the remaining v3.0.1 candidates.

## Material risks

- Junction creation needs no admin on Windows but symlinks may; tests skip gracefully.
- Enforcing `requires-base` must not break legacy packs that declare none.
