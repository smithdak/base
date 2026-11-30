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
    if args.harness.is_some() || args.model.is_some() || !checks.is_empty() {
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
            id: format!("run_{}", Utc::now().timestamp_millis()),
            harness: args.harness,
            model,
            exhibit_hash: None,
            checks,
        });
    }

    let mut approvals = Vec::new();
    if let Some(human) = args.approver {
        let credential = args.approval_source;
        let approval_class = match (credential.as_str(), tier) {
            ("scm-pr", _) => TrustClass::ScmAttested,
            ("passkey", _) => TrustClass::IssuerObserved,
            (_, ReceiptTier::SelfAsserted) => TrustClass::SelfAsserted,
            _ => TrustClass::IssuerObserved,
        };
        trust_classes.insert("predicate.approvals[0]".to_owned(), approval_class);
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

    let key_inputs = resolve_public_key_inputs(start, &args.public_keys);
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

    let report = verify_receipt(
        &envelope,
        &VerifyOptions {
            trusted_keys: &trusted_keys,
            require_tier: args.require_tier.map(to_receipt_tier),
            expected_tree,
            expected_diff,
            expected_merge_group: args.expected_merge_group.as_deref(),
            require_approval: args.require_approval || args.require_passkey,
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
