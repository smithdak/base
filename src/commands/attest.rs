use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use chrono::Utc;

use crate::attest::{
    AgentChangePredicate, ApprovalActor, ApprovalRecord, ChangeDetails, DiffSummary, DsseEnvelope,
    InTotoStatement, ModelClaim, ObservedCheck, ReceiptTier, RepoInfo, RunRecord, SCHEMA_VERSION,
    ScmSnapshot, SignerInfo, StatementSubject, SubjectDigest, TrustBlock, TrustClass,
    VerifyOptions, WitnessInfo, compute_git_change, default_scope_excluded, fetch_github_snapshot,
    key_id_for_verifying_key, load_public_keys, load_secret_key, reconcile_population,
    render_reconciliation_html, render_reconciliation_markdown, sign_statement, unsigned_envelope,
    verify_canonical_diff_vectors, verify_receipt,
};
use crate::cli::{
    AttestArgs, AttestCommand, AttestCreateArgs, AttestReconcileArgs, AttestVerifyArgs,
    ReceiptTierArg,
};
use crate::integrity::read_to_string_no_link;

use super::{print_json, write_output_file};

pub fn run(start: &Path, args: AttestArgs, json: bool) -> Result<()> {
    match args.command {
        AttestCommand::Create(create) => run_create(start, create, json),
        AttestCommand::Verify(verify) => run_verify(start, verify, json),
        AttestCommand::Reconcile(reconcile) => run_reconcile(start, reconcile, json),
        AttestCommand::Vectors => run_vectors(json),
    }
}

fn to_receipt_tier(arg: ReceiptTierArg) -> ReceiptTier {
    match arg {
        ReceiptTierArg::SelfAsserted => ReceiptTier::SelfAsserted,
        ReceiptTierArg::LocalSigned => ReceiptTier::LocalSigned,
        ReceiptTierArg::CiIssued => ReceiptTier::CiIssued,
    }
}

fn resolve_from(start: &Path, path: &Path) -> std::path::PathBuf {
    if path.is_relative() {
        start.join(path)
    } else {
        path.to_path_buf()
    }
}

fn resolve_public_key_inputs(start: &Path, inputs: &[String]) -> Vec<String> {
    inputs
        .iter()
        .map(|item| {
            let trimmed = item.trim();
            if trimmed.starts_with(crate::attest::PUBLIC_KEY_PREFIX) || trimmed.starts_with('{') {
                trimmed.to_owned()
            } else {
                let p = Path::new(trimmed);
                if p.is_relative() {
                    start.join(p).to_string_lossy().into_owned()
                } else {
                    trimmed.to_owned()
                }
            }
        })
        .collect()
}

fn parse_check_arg(raw: &str) -> Result<ObservedCheck> {
    let (id, status_raw) = raw.split_once('=').with_context(|| {
        format!("invalid --check-result `{raw}` (expected `<id>=<exit_code_or_pass|fail>`)")
    })?;
    let id = id.trim();
    if id.is_empty() {
        bail!("--check-result check id cannot be empty");
    }
    let val = status_raw.trim();
    if val.eq_ignore_ascii_case("pass") {
        Ok(ObservedCheck {
            id: id.to_owned(),
            verdict: "pass".to_owned(),
            exit: 0,
        })
    } else if val.eq_ignore_ascii_case("fail") {
        Ok(ObservedCheck {
            id: id.to_owned(),
            verdict: "fail".to_owned(),
            exit: 1,
        })
    } else {
        let code: i32 = val.parse().with_context(|| {
            format!(
                "invalid --check-result `{raw}`: `{val}` is neither pass/fail nor integer exit code"
            )
        })?;
        Ok(ObservedCheck {
            id: id.to_owned(),
            verdict: if code == 0 {
                "pass".to_owned()
            } else {
                "fail".to_owned()
            },
            exit: code,
        })
    }
}

fn run_create(start: &Path, args: AttestCreateArgs, json: bool) -> Result<()> {
    let tier = to_receipt_tier(args.tier);
    let git_facts = compute_git_change(start, &args.base, &args.head)?;

    let (repo_host, repo_name) = match &args.repo_name {
        Some(custom) => {
            let parts: Vec<&str> = custom.splitn(2, '/').collect();
            if custom.matches('/').count() >= 2 && parts[0].contains('.') {
                (parts[0].to_owned(), parts[1].to_owned())
            } else {
                (git_facts.repo_host.clone(), custom.clone())
            }
        }
        None => (git_facts.repo_host.clone(), git_facts.repo_name.clone()),
    };

    let now = Utc::now().to_rfc3339();
    let signing_key = match tier {
        ReceiptTier::SelfAsserted => None,
        ReceiptTier::LocalSigned | ReceiptTier::CiIssued => {
            let key_path = args.key_file.as_deref().map(|p| resolve_from(start, p));
            Some(load_secret_key(key_path.as_deref())?)
        }
    };

    let key_id = signing_key
        .as_ref()
        .map(|sk| key_id_for_verifying_key(&sk.verifying_key()))
        .unwrap_or_else(|| "self-asserted".to_owned());
    let principal = args.principal.clone().unwrap_or_else(|| {
        if tier == ReceiptTier::CiIssued {
            "ci-issuer".to_owned()
        } else {
            "local-developer".to_owned()
        }
    });

    let mut checks = Vec::with_capacity(args.check_result.len());
    for raw in &args.check_result {
        checks.push(parse_check_arg(raw)?);
    }

    let mut harvested_harness: Option<String> = None;
    let mut harvested_exhibit_hash: Option<String> = None;
    let mut harvested_approvals: Vec<ApprovalRecord> = Vec::new();
    let run_record_id = args
        .run
        .clone()
        .unwrap_or_else(|| format!("run_{}", Utc::now().timestamp_millis()));

    if let Some(run_slug) = args.run.as_deref() {
        super::validate_run_slug(run_slug)?;
        let project_root = crate::find_project_root(start)?;
        let harvested = harvest_run_evidence(&project_root, run_slug, &git_facts.diff_sha256)?;
        checks.extend(harvested.checks);
        harvested_harness = harvested.harness;
        harvested_exhibit_hash = harvested.exhibit_hash;
        harvested_approvals = harvested.approvals;
    }

    let effective_harness = args.harness.or(harvested_harness);

    let mut trust_classes = BTreeMap::new();
    let diff_class = match tier {
        ReceiptTier::CiIssued => TrustClass::ScmAttested,
        ReceiptTier::LocalSigned => TrustClass::IssuerObserved,
        ReceiptTier::SelfAsserted => TrustClass::SelfAsserted,
    };
    trust_classes.insert("change.diff.sha256".to_owned(), diff_class);
    trust_classes.insert("change.headTree".to_owned(), diff_class);
    if !checks.is_empty() {
        trust_classes.insert(
            "predicate.runs[0].checks".to_owned(),
            if tier == ReceiptTier::SelfAsserted {
                TrustClass::SelfAsserted
            } else {
                TrustClass::IssuerObserved
            },
        );
    }

    let mut runs = Vec::new();
    if effective_harness.is_some()
        || args.model.is_some()
        || !checks.is_empty()
        || harvested_exhibit_hash.is_some()
    {
        let model = args.model.map(|id| {
            // Model identity is ALWAYS caller-asserted for coding harnesses.
            trust_classes.insert(
                "predicate.runs[0].model.id".to_owned(),
                TrustClass::SelfAsserted,
            );
            ModelClaim {
                id,
                source: "harness-config".to_owned(),
            }
        });
        runs.push(RunRecord {
            id: run_record_id,
            harness: effective_harness,
            model,
            exhibit_hash: harvested_exhibit_hash,
            checks,
        });
    }

    let mut approvals = Vec::new();
    for (idx, approval) in harvested_approvals.into_iter().enumerate() {
        let approval_class = match (approval.by.credential.as_str(), tier) {
            ("ed25519-dsse", _) => TrustClass::IssuerObserved,
            ("scm-pr", _) => TrustClass::ScmAttested,
            (_, ReceiptTier::SelfAsserted) => TrustClass::SelfAsserted,
            _ => TrustClass::IssuerObserved,
        };
        trust_classes.insert(format!("predicate.approvals[{idx}]"), approval_class);
        approvals.push(approval);
    }
    if let Some(human) = args.approver {
        let idx = approvals.len();
        let credential = args.approval_source;
        let approval_class = match (credential.as_str(), tier) {
            ("scm-pr", _) => TrustClass::ScmAttested,
            ("passkey", _) => TrustClass::IssuerObserved,
            (_, ReceiptTier::SelfAsserted) => TrustClass::SelfAsserted,
            _ => TrustClass::IssuerObserved,
        };
        trust_classes.insert(format!("predicate.approvals[{idx}]"), approval_class);
        approvals.push(ApprovalRecord {
            gate: if credential == "scm-pr" {
                "pr-review".to_owned()
            } else {
                "change-approval".to_owned()
            },
            verdict: "approved".to_owned(),
            by: ApprovalActor {
                human: human.clone(),
                credential: credential.clone(),
                key_id: if credential == "scm-pr" {
                    Some(format!("github:{human}"))
                } else {
                    Some(key_id.clone())
                },
            },
            at: now.clone(),
            subject_diff_sha256: git_facts.diff_sha256.clone(),
            single_use: true,
            expires_at: None,
        });
    }

    let witness = if tier == ReceiptTier::CiIssued {
        Some(WitnessInfo {
            witness_type: "ci-workflow".to_owned(),
            workflow: std::env::var("GITHUB_WORKFLOW").ok(),
            run_id: std::env::var("GITHUB_RUN_ID").ok(),
        })
    } else {
        None
    };

    let mut included = vec!["repo-diff".to_owned()];
    if !approvals.is_empty() {
        included.push("approvals".to_owned());
    }
    if runs.iter().any(|r| !r.checks.is_empty()) {
        included.push("checks".to_owned());
    }

    let statement = InTotoStatement {
        statement_type: crate::attest::IN_TOTO_STATEMENT_TYPE.to_owned(),
        subject: vec![StatementSubject {
            name: format!("{repo_host}/{repo_name}"),
            digest: SubjectDigest {
                git_tree: git_facts.head_tree.clone(),
                diff_sha256: git_facts.diff_sha256.clone(),
                merge_group: args.merge_group,
            },
        }],
        predicate_type: crate::attest::AGENT_CHANGE_PREDICATE_TYPE.to_owned(),
        predicate: AgentChangePredicate {
            schema: SCHEMA_VERSION.to_owned(),
            repo: RepoInfo {
                host: repo_host,
                name: repo_name,
                default_branch: git_facts.default_branch,
            },
            change: ChangeDetails {
                base_tree: git_facts.base_tree,
                head_tree: git_facts.head_tree,
                diff: DiffSummary {
                    sha256: git_facts.diff_sha256,
                    files: git_facts.files,
                    additions: git_facts.additions,
                    deletions: git_facts.deletions,
                },
                derivation: if tier == ReceiptTier::CiIssued {
                    "scm-ci".to_owned()
                } else {
                    "git-diff".to_owned()
                },
                merge_strategy: args.merge_strategy,
                pr_number: args.pr,
            },
            scope: crate::attest::ScopeBlock {
                included,
                excluded: default_scope_excluded(),
            },
            runs,
            approvals,
            trust_classes,
            trust: TrustBlock {
                tier,
                signed_at: now,
                signer: SignerInfo { key_id, principal },
                witness,
            },
        },
    };

    let envelope = match signing_key {
        Some(sk) => sign_statement(&sk, &statement)?,
        None => unsigned_envelope(&statement)?,
    };
    let serialized = serde_json::to_string_pretty(&envelope)?;

    if let Some(out) = &args.out {
        let dest = resolve_from(start, out);
        write_output_file(&dest, &format!("{serialized}\n"))?;
    }

    if json || args.out.is_none() {
        println!("{serialized}");
    } else if let Some(out) = &args.out {
        println!(
            "Wrote {} receipt (`{}`) -> {}",
            tier.as_str(),
            statement.subject[0].digest.diff_sha256,
            resolve_from(start, out).display()
        );
    }
    Ok(())
}

fn run_verify(start: &Path, args: AttestVerifyArgs, json: bool) -> Result<()> {
    let receipt_path = resolve_from(start, &args.file);
    let raw = read_to_string_no_link(&receipt_path)?;
    let envelope: DsseEnvelope = serde_json::from_str(&raw)
        .with_context(|| format!("invalid DSSE receipt JSON at {}", receipt_path.display()))?;

    let mut key_inputs = resolve_public_key_inputs(start, &args.public_keys);
    let project_trust = crate::find_project_root(start).ok().and_then(|root| {
        crate::config::Config::load(&root)
            .ok()
            .map(|cfg| (root, cfg.trust))
    });
    if let Some((ref root, ref trust)) = project_trust
        && args.public_keys.is_empty()
    {
        for k in &trust.trusted_keys {
            let trimmed = k.trim();
            if trimmed.starts_with(crate::attest::PUBLIC_KEY_PREFIX) || trimmed.starts_with('{') {
                key_inputs.push(trimmed.to_owned());
            } else if !trimmed.starts_with("sha256:") {
                let p = Path::new(trimmed);
                if p.is_relative() {
                    key_inputs.push(root.join(p).to_string_lossy().into_owned());
                } else {
                    key_inputs.push(trimmed.to_owned());
                }
            }
        }
    }
    let trusted_keys = load_public_keys(&key_inputs)?;

    let git_expected = if args.base.is_some() || args.head.is_some() {
        let base = args.base.as_deref().unwrap_or("HEAD~1");
        let head = args.head.as_deref().unwrap_or("HEAD");
        Some(compute_git_change(start, base, head)?)
    } else {
        None
    };

    let expected_tree = args
        .expected_tree
        .as_deref()
        .or_else(|| git_expected.as_ref().map(|g| g.head_tree.as_str()));
    let expected_diff = args
        .expected_diff
        .as_deref()
        .or_else(|| git_expected.as_ref().map(|g| g.diff_sha256.as_str()));

    let effective_require_tier = args.require_tier.map(to_receipt_tier).or_else(|| {
        project_trust
            .as_ref()
            .and_then(|(_, t)| t.require_tier)
            .map(|tier| match tier {
                crate::config::TrustTier::SelfAsserted => ReceiptTier::SelfAsserted,
                crate::config::TrustTier::LocalSigned => ReceiptTier::LocalSigned,
                crate::config::TrustTier::CiIssued => ReceiptTier::CiIssued,
            })
    });
    let effective_require_approval = args.require_approval
        || args.require_passkey
        || project_trust
            .as_ref()
            .is_some_and(|(_, t)| t.require_approval);

    let report = verify_receipt(
        &envelope,
        &VerifyOptions {
            trusted_keys: &trusted_keys,
            require_tier: effective_require_tier,
            expected_tree,
            expected_diff,
            expected_merge_group: args.expected_merge_group.as_deref(),
            require_approval: effective_require_approval,
            require_passkey: args.require_passkey,
            require_model_attested: args.require_model_attested,
            max_age_hours: args.max_age_hours,
        },
    );

    if json {
        print_json(&report)?;
    } else {
        println!(
            "attest verify: {} (tier: {}, signer: {})",
            if report.passed { "PASS" } else { "FAIL" },
            report.tier.as_str(),
            report.signer_key_id.as_deref().unwrap_or("none")
        );
        println!(
            "  axes: signature={} subjectBinding={} approvals={} verification={} modelIdentity={} populationCompleteness={}",
            report.attestation_result.signature.as_str(),
            report.attestation_result.subject_binding.as_str(),
            report.attestation_result.approvals.as_str(),
            report.attestation_result.verification.as_str(),
            report.attestation_result.model_identity.as_str(),
            report.attestation_result.population_completeness.as_str(),
        );
        for reason in &report.reasons {
            println!("  note: {reason}");
        }
    }

    if !report.passed {
        bail!(
            "attestation verification failed: {}",
            report.reasons.join("; ")
        );
    }
    Ok(())
}

fn run_reconcile(start: &Path, args: AttestReconcileArgs, json: bool) -> Result<()> {
    if let Some(fleet_dir) = &args.fleet {
        return run_reconcile_fleet(start, fleet_dir, &args, json);
    }
    let snapshot: ScmSnapshot = if let Some(input_path) = &args.input {
        let resolved = resolve_from(start, input_path);
        let raw = read_to_string_no_link(&resolved)?;
        serde_json::from_str(&raw)
            .with_context(|| format!("invalid SCM snapshot JSON at {}", resolved.display()))?
    } else if let Some(repo) = &args.repo {
        fetch_github_snapshot(repo, args.branch.as_deref(), args.days)?
    } else {
        let facts = compute_git_change(start, "HEAD", "HEAD")?;
        if facts.repo_host == "github.com" {
            fetch_github_snapshot(&facts.repo_name, args.branch.as_deref(), args.days)?
        } else {
            bail!(
                "pass `--repo <owner/repo>` or `--input <snapshot.json>` when current git remote is not GitHub"
            );
        }
    };

    let key_inputs = resolve_public_key_inputs(start, &args.public_keys);
    let trusted_keys = load_public_keys(&key_inputs)?;
    let receipts_dir = args.receipts.as_deref().map(|p| resolve_from(start, p));
    let report = reconcile_population(&snapshot, receipts_dir.as_deref(), &trusted_keys)?;

    if let Some(out) = &args.out {
        let dest = resolve_from(start, out);
        let ext = dest
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let body = match ext.as_str() {
            "html" | "htm" => render_reconciliation_html(&report),
            "md" | "markdown" => render_reconciliation_markdown(&report),
            _ => format!("{}\n", serde_json::to_string_pretty(&report)?),
        };
        write_output_file(&dest, &body)?;
    }

    if json {
        print_json(&report)?;
    } else {
        println!(
            "Reconciliation `{}` ({}) — window: {}d",
            report.repo, report.default_branch, report.window_days
        );
        println!(
            "  populationCompleteness: {} ({}/{} verified merges, {:.1}%, {} unmatched)",
            report.population_completeness.as_str(),
            report.matched_verified,
            report.total_merges,
            report.coverage_pct,
            report.unmatched_merges
        );
        if let Some(out) = &args.out {
            println!("  wrote packet: {}", resolve_from(start, out).display());
        }
    }

    if args.fail_on_gaps && report.population_completeness != crate::attest::AxisLevel::Affirming {
        bail!(
            "population reconciliation reported `{}` ({} unmatched merges, bypass_allowed={})",
            report.population_completeness.as_str(),
            report.unmatched_merges,
            report.protection.bypass_allowed
        );
    }
    Ok(())
}

fn run_vectors(json: bool) -> Result<()> {
    let vectors = verify_canonical_diff_vectors()?;
    if json {
        return print_json(&serde_json::json!({
            "algorithm": "sha256(\"base-diff-v1\\n\" || normalize_crlf(patch))",
            "count": vectors.len(),
            "vectors": vectors,
        }));
    }
    println!(
        "Canonical diff test vectors (`base-diff-v1`, {} verified):",
        vectors.len()
    );
    for v in &vectors {
        println!("  {} -> {} ({})", v.name, v.expected_sha256, v.description);
    }
    Ok(())
}

struct HarvestedRunEvidence {
    checks: Vec<ObservedCheck>,
    approvals: Vec<ApprovalRecord>,
    harness: Option<String>,
    exhibit_hash: Option<String>,
}

fn harvest_run_evidence(
    project_root: &Path,
    run_slug: &str,
    diff_sha256: &str,
) -> Result<HarvestedRunEvidence> {
    let run_rel = format!(".base/runs/{run_slug}");
    match crate::integrity::probe_relative_path(project_root, &run_rel)? {
        crate::integrity::RelativePathState::RegularDir => {}
        crate::integrity::RelativePathState::LinkOrReparse(at) => {
            bail!("run folder `{at}` traverses a symlink or reparse point");
        }
        _ => bail!("no run folder at `{run_rel}`"),
    }

    let mut checks = Vec::new();
    let verif_rel = format!("{run_rel}/evidence/verifications");
    if matches!(
        crate::integrity::probe_relative_path(project_root, &verif_rel)?,
        crate::integrity::RelativePathState::RegularDir
    ) {
        let mut entries: Vec<_> = std::fs::read_dir(project_root.join(&verif_rel))?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        // Track latest report per suite by (sequence, finished_at)
        let mut latest_per_suite: BTreeMap<String, (u64, String, Vec<ObservedCheck>)> =
            BTreeMap::new();
        for entry in entries {
            let path = entry.path();
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if path.extension().and_then(|e| e.to_str()) != Some("json")
                || fname.ends_with(".dsse.json")
            {
                continue;
            }
            let rel = format!("{verif_rel}/{fname}");
            let Some(bytes) = crate::integrity::read_safe_relative_file(project_root, &rel)? else {
                continue;
            };
            let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
                continue;
            };
            let Some(suite) = val.get("suite").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let seq = val
                .get("sequence")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let finished = val
                .get("finished_at")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let mut suite_checks = Vec::new();
            if let Some(arr) = val.get("checks").and_then(serde_json::Value::as_array) {
                for item in arr {
                    let id = item
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("check");
                    let verdict = item
                        .get("verdict")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("inconclusive")
                        .to_owned();
                    let exit = item
                        .get("exit_code")
                        .and_then(serde_json::Value::as_i64)
                        .and_then(|c| i32::try_from(c).ok())
                        .unwrap_or(if verdict == "pass" { 0 } else { 1 });
                    suite_checks.push(ObservedCheck {
                        id: format!("{suite}:{id}"),
                        verdict,
                        exit,
                    });
                }
            }
            let replace = match latest_per_suite.get(suite) {
                None => true,
                Some((prev_seq, prev_ts, _)) => (seq, &finished) >= (*prev_seq, prev_ts),
            };
            if replace {
                latest_per_suite.insert(suite.to_owned(), (seq, finished, suite_checks));
            }
        }
        for (_, (_, _, suite_checks)) in latest_per_suite {
            checks.extend(suite_checks);
        }
    }

    let mut approvals = Vec::new();
    let approvals_rel = format!("{run_rel}/approvals");
    if matches!(
        crate::integrity::probe_relative_path(project_root, &approvals_rel)?,
        crate::integrity::RelativePathState::RegularDir
    ) {
        let mut entries: Vec<_> = std::fs::read_dir(project_root.join(&approvals_rel))?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if !fname.ends_with(".md") || fname.ends_with(".request") {
                continue;
            }
            let rel = format!("{approvals_rel}/{fname}");
            let Some(bytes) = crate::integrity::read_safe_relative_file(project_root, &rel)? else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let mut gate = fname.trim_end_matches(".md").to_owned();
            let mut verdict = String::new();
            let mut by = String::from("unknown");
            let mut at = Utc::now().to_rfc3339();
            let mut alg = String::from("base-approval");
            let mut key_id = None;
            for line in text.lines() {
                let t = line.trim();
                if let Some(v) = t.strip_prefix("- gate:") {
                    gate = v.trim().to_owned();
                } else if let Some(v) = t.strip_prefix("- verdict:") {
                    verdict = v.trim().to_owned();
                } else if let Some(v) = t.strip_prefix("- by:") {
                    by = v.trim().to_owned();
                } else if let Some(v) = t.strip_prefix("- at:") {
                    at = v.trim().to_owned();
                } else if let Some(v) = t.strip_prefix("- signature-alg:") {
                    alg = v.trim().to_owned();
                } else if let Some(v) = t.strip_prefix("- signer-key-id:") {
                    key_id = Some(v.trim().to_owned());
                }
            }
            if !verdict.is_empty() {
                approvals.push(ApprovalRecord {
                    gate,
                    verdict,
                    by: ApprovalActor {
                        human: by,
                        credential: alg,
                        key_id,
                    },
                    at,
                    subject_diff_sha256: diff_sha256.to_owned(),
                    single_use: true,
                    expires_at: None,
                });
            }
        }
    }

    let mut harness = None;
    let mut exhibit_hash = None;
    let session_rel = format!("{run_rel}/session.jsonl");
    if let Some(bytes) = crate::integrity::read_safe_relative_file(project_root, &session_rel)? {
        exhibit_hash = Some(crate::integrity::digest(&bytes));
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines() {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(line)
                && let Some(target) = val.get("target").and_then(serde_json::Value::as_str)
            {
                harness = Some(match target {
                    "claude" => "claude-code".to_owned(),
                    "gemini" => "gemini-cli".to_owned(),
                    other => other.to_owned(),
                });
                break;
            }
        }
    }

    Ok(HarvestedRunEvidence {
        checks,
        approvals,
        harness,
        exhibit_hash,
    })
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FleetReconciliationReport {
    generated_at: String,
    root: String,
    population_completeness: crate::attest::AxisLevel,
    total_repos: usize,
    affirming_repos: usize,
    warning_repos: usize,
    contraindicated_repos: usize,
    total_merges: usize,
    matched_verified: usize,
    unmatched_merges: usize,
    fleet_coverage_pct: f64,
    repos: Vec<crate::attest::ReconciliationReport>,
}

fn run_reconcile_fleet(
    start: &Path,
    fleet_dir: &Path,
    args: &AttestReconcileArgs,
    json: bool,
) -> Result<()> {
    let root = resolve_from(start, fleet_dir);
    let root_meta = std::fs::symlink_metadata(&root)
        .with_context(|| format!("cannot stat fleet directory {}", root.display()))?;
    if crate::integrity::is_link_or_reparse_point(&root_meta) || !root_meta.is_dir() {
        bail!(
            "fleet reconciliation path {} must be a regular non-symlink directory",
            root.display()
        );
    }

    let key_inputs = resolve_public_key_inputs(start, &args.public_keys);
    let trusted_keys = load_public_keys(&key_inputs)?;
    let shared_receipts = args.receipts.as_deref().map(|p| resolve_from(start, p));

    let mut bundles: Vec<(std::path::PathBuf, Option<std::path::PathBuf>)> = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&root)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if crate::integrity::is_link_or_reparse_point(&meta) {
            continue;
        }
        if meta.is_dir() {
            let snap = path.join("snapshot.json");
            if snap.is_file() {
                let rec = path.join("receipts");
                let rec_opt = if rec.is_dir() {
                    Some(rec)
                } else {
                    shared_receipts.clone()
                };
                bundles.push((snap, rec_opt));
            }
        } else if meta.is_file()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".snapshot.json"))
        {
            bundles.push((path, shared_receipts.clone()));
        }
    }

    if bundles.is_empty() {
        bail!(
            "no SCM snapshot bundles found under {} (expected `<repo>/snapshot.json` or `*.snapshot.json`)",
            root.display()
        );
    }

    let mut repos = Vec::with_capacity(bundles.len());
    for (snap_path, rec_dir) in bundles {
        let raw = read_to_string_no_link(&snap_path)?;
        let snapshot: ScmSnapshot = serde_json::from_str(&raw)
            .with_context(|| format!("invalid SCM snapshot JSON at {}", snap_path.display()))?;
        let report = reconcile_population(&snapshot, rec_dir.as_deref(), &trusted_keys)?;
        repos.push(report);
    }

    let total_repos = repos.len();
    let affirming_repos = repos
        .iter()
        .filter(|r| r.population_completeness == crate::attest::AxisLevel::Affirming)
        .count();
    let contraindicated_repos = repos
        .iter()
        .filter(|r| r.population_completeness == crate::attest::AxisLevel::Contraindicated)
        .count();
    let warning_repos = total_repos.saturating_sub(affirming_repos + contraindicated_repos);
    let total_merges: usize = repos.iter().map(|r| r.total_merges).sum();
    let matched_verified: usize = repos.iter().map(|r| r.matched_verified).sum();
    let unmatched_merges: usize = repos.iter().map(|r| r.unmatched_merges).sum();
    let fleet_coverage_pct = if total_merges == 0 {
        100.0
    } else {
        (matched_verified as f64 / total_merges as f64) * 100.0
    };
    let population_completeness = if contraindicated_repos > 0 {
        crate::attest::AxisLevel::Contraindicated
    } else if warning_repos > 0 {
        crate::attest::AxisLevel::Warning
    } else {
        crate::attest::AxisLevel::Affirming
    };

    let fleet_report = FleetReconciliationReport {
        generated_at: Utc::now().to_rfc3339(),
        root: root.display().to_string().replace('\\', "/"),
        population_completeness,
        total_repos,
        affirming_repos,
        warning_repos,
        contraindicated_repos,
        total_merges,
        matched_verified,
        unmatched_merges,
        fleet_coverage_pct,
        repos,
    };

    if let Some(out) = &args.out {
        let dest = resolve_from(start, out);
        let ext = dest
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let body = match ext.as_str() {
            "md" | "markdown" => render_fleet_reconciliation_markdown(&fleet_report),
            "html" | "htm" => render_fleet_reconciliation_html(&fleet_report),
            _ => format!("{}\n", serde_json::to_string_pretty(&fleet_report)?),
        };
        write_output_file(&dest, &body)?;
    }

    if json {
        print_json(&fleet_report)?;
    } else {
        println!(
            "Fleet Reconciliation ({} repos) — populationCompleteness: {}",
            fleet_report.total_repos,
            fleet_report.population_completeness.as_str()
        );
        println!(
            "  merges: {}/{} verified ({:.1}%), {} unmatched | repos: {} affirming, {} warning, {} contraindicated",
            fleet_report.matched_verified,
            fleet_report.total_merges,
            fleet_report.fleet_coverage_pct,
            fleet_report.unmatched_merges,
            fleet_report.affirming_repos,
            fleet_report.warning_repos,
            fleet_report.contraindicated_repos
        );
        for repo in &fleet_report.repos {
            println!(
                "  - {:<32} {:<15} {}/{} ({:.1}%)",
                repo.repo,
                repo.population_completeness.as_str(),
                repo.matched_verified,
                repo.total_merges,
                repo.coverage_pct
            );
        }
    }

    if args.fail_on_gaps
        && fleet_report.population_completeness != crate::attest::AxisLevel::Affirming
    {
        bail!(
            "fleet population reconciliation reported `{}` ({} unmatched merges across {} repo(s))",
            fleet_report.population_completeness.as_str(),
            fleet_report.unmatched_merges,
            fleet_report.total_repos
        );
    }
    Ok(())
}

fn render_fleet_reconciliation_markdown(report: &FleetReconciliationReport) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "# Fleet Population Reconciliation Report");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "- **Population completeness:** `{}`",
        report.population_completeness.as_str()
    );
    let _ = writeln!(out, "- **Repositories:** {}", report.total_repos);
    let _ = writeln!(
        out,
        "- **Verified merges:** {}/{} ({:.1}%)",
        report.matched_verified, report.total_merges, report.fleet_coverage_pct
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "| Repository | Branch | Status | Verified / Total | Coverage |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|");
    for r in &report.repos {
        let _ = writeln!(
            out,
            "| `{}` | `{}` | `{}` | {}/{} | {:.1}% |",
            r.repo,
            r.default_branch,
            r.population_completeness.as_str(),
            r.matched_verified,
            r.total_merges,
            r.coverage_pct
        );
    }
    out
}

fn render_fleet_reconciliation_html(report: &FleetReconciliationReport) -> String {
    use std::fmt::Write as _;
    let mut rows = String::new();
    for r in &report.repos {
        let _ = writeln!(
            rows,
            "<tr><td><code>{}</code></td><td><code>{}</code></td><td>{}</td><td>{}/{}</td><td>{:.1}%</td></tr>",
            super::escape_html(&r.repo),
            super::escape_html(&r.default_branch),
            super::escape_html(r.population_completeness.as_str()),
            r.matched_verified,
            r.total_merges,
            r.coverage_pct
        );
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Base Fleet Reconciliation</title>\
<style>body{{font-family:system-ui,sans-serif;max-width:960px;margin:2rem auto;padding:0 1rem;background:#0b1020;color:#eef3fb}}\
table{{width:100%;border-collapse:collapse;margin-top:1rem}}th,td{{padding:.6rem;border-bottom:1px solid #24304d;text-align:left}}</style></head>\
<body><h1>Fleet Population Reconciliation</h1>\
<p>Posture: <strong>{}</strong> · Repos: <strong>{}</strong> · Verified merges: <strong>{}/{} ({:.1}%)</strong></p>\
<table><thead><tr><th>Repository</th><th>Branch</th><th>Status</th><th>Verified / Total</th><th>Coverage</th></tr></thead>\
<tbody>{}</tbody></table></body></html>\n",
        super::escape_html(report.population_completeness.as_str()),
        report.total_repos,
        report.matched_verified,
        report.total_merges,
        report.fleet_coverage_pct,
        rows
    )
}
