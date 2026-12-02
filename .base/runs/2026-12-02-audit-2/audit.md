# Adversarial audit #2 — v3.0 surface

Three independent auditors (packs/registry, run supervisor, observe/schema v4) reviewed the code
read-only and returned findings with reproductions. The lead reproduced every high/critical claim
before fixing it. This file records disposition; tests are named.

## Confirmed and fixed

| Sev | Finding | Disposition |
|---|---|---|
| critical | Budget kill terminated only the direct runner; descendants kept working and the stderr join wedged the supervisor | `kill_pid_tree` (taskkill `/T` on Windows, descendant walk on Unix) and a bounded stderr receive. Test: `run_budget::a_descendant_does_not_survive_the_budget_kill` |
| high | `run abort` did not kill a live runner, and the supervisor later overwrote the aborted receipt with `completed` | pid file at spawn, abort kills the tree and writes an `aborted` marker; the marker wins over the final write. Test: `run_start::abort_kills_a_live_runner_and_the_receipt_stays_aborted` |
| high | Resume reset the meter for stdout runners, so a breached run could re-spend the cap with a receipt showing only the last attempt | Resume carries prior `spent_usd`/tokens/events from the receipt. Test: `run_resume::resume_carries_spend_from_a_stdout_runner` |
| high | Runner-supplied `tokens_in` overflow panicked the supervisor (exit 101, child orphaned); negative `usd` rewound spend | Saturating token sums; `usd` must be finite and non-negative or the event is rejected. Tests: `run_budget::huge_token_counts_do_not_panic_the_supervisor`, `run_budget::negative_cost_is_rejected_not_credited` |
| high | `observe prune` compared dates as strings; a `26-1-1` cutoff deleted newer partitions and then panicked without a receipt | Canonical length + parsed `NaiveDate` comparison. Test: `observe_audit::two_digit_year_cutoff_is_rejected_before_deleting_anything` |
| high | Schema v4 load never hydrated `.base/base.lock`; pack hashes and generated hashes were lost | Load condition is now `>= v3`. Test: `schema_v4::upgrade_with_an_adopted_pack_is_idempotent` |
| high | `[observe] enabled = false` was never enforced | ingest/report/attribution refuse with the enable instruction. Test: `observe_audit::observe_disabled_refuses_ingest_and_report` |
| high | Redaction failed open on non-string `path`; `[observe] redact-paths` was unused | Non-string path drops the event; configured observe globs join the deny list. Test: `observe_audit::non_string_paths_and_configured_redact_paths_are_dropped` |
| medium | Configured `[budget]` caps ignored; `--budget` replaced rather than narrowed | Flags narrow to `min(flag, config)`; `[run].default-runner` is honoured. Test: `run_budget::configured_budget_narrows_the_flag_and_default_runner_is_used` |
| medium | Risk-tier guard bypassed by `docs/../.github/...` and absolute spellings | Paths are normalized; `..`, absolute, drive-letter, and empty segments fail closed as high. Test: `run_risk::traversal_and_absolute_spellings_fail_closed_as_high` |
| medium | Retention ignored `[observe].retention-days`; pruned events were resurrected from the never-drained spool | Retention drives the default cutoff; consumed spool files become `.jsonl.done`. Test: `observe_audit::retention_days_sets_the_prune_cutoff` |
| medium | Registry index `path` allowed traversal/absolute paths outside the vendored tree | Path must equal `packs/<id>/<version>`. Test: `audit_registry::index_paths_outside_the_expected_layout_are_rejected` |
| medium | Malformed `index.lock` failed open, disabling anti-rollback and persisting the lower version | Unparseable lock is an error. Test: `audit_registry::malformed_lock_fails_closed_and_vendor_does_not_destroy_a_good_index` |
| medium | Registry verify trusted the index's `requires_base` instead of the pack manifest | Verify reads the manifest requirement too. Test: `audit_registry::the_pack_manifest_requires_base_is_enforced_by_verify` |
| low | A failed vendor deleted the good index first | Source validated before any deletion. Same test as the lock |
| low | A failed `pack seal` left the pack unsealed | Tree validated before the checksum-stripping write. Test: `audit_registry::seal_failure_preserves_the_previous_checksum` |

## Residual risk (recorded, not fixed)

- **Registry control-plane symlinks** (medium): `.base/registry` or `index.lock` as a symlink/junction
  can redirect writes outside the project. Not fixed in this pass; the pack and observe paths reject
  reparse points, the registry path does not.
- **`pack check`/`adopt` still only parse `requires-base`** (medium): registry verify enforces it, but
  adopting a pack whose manifest demands a newer Base is still allowed.
- **Observe symlink coverage is partial** (medium): ingest refuses a linked events dir/file and prune
  skips linked partitions, but there is no automated regression for the junction case.
- **Live DSH and live GitHub** remain unverified for want of executables/credentials.

## Method note

Every fix above has a regression test that fails on the old behavior or exercises the new guard. The
auditors' speculative items without a reproduction were not accepted.
