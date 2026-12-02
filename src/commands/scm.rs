use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};

use crate::attest::{BranchProtectionPosture, ScmSnapshot, fetch_github_snapshot};
use crate::cli::{ScmArgs, ScmCheckArgs, ScmCommand, ScmExportArgs};
use crate::config::{Config, GateKind, ScmPolicy};
use crate::integrity::read_to_string_no_link;

use super::{print_json, write_output_file};

pub fn run(project_root: &Path, args: ScmArgs, json: bool) -> Result<()> {
    let config = Config::load(project_root)?;
    match args.command {
        ScmCommand::Export(export_args) => run_export(project_root, &config, export_args, json),
        ScmCommand::Check(check_args) => run_check(project_root, &config, check_args, json),
    }
}

fn effective_scm_policy(config: &Config) -> ScmPolicy {
    if let Some(scm) = &config.scm {
        return scm.clone();
    }
    let has_standing_branch_denial = config
        .gates
        .iter()
        .any(|g| g.kind == GateKind::StandingDenial);
    ScmPolicy {
        require_branch_protection: has_standing_branch_denial,
        disallow_bypass: has_standing_branch_denial,
        ..ScmPolicy::default()
    }
}

/// Compile `.base/base.toml` (`default_branch`, `never-push-default-branch`, `[scm]`)
/// into a GitHub Repository Ruleset API payload (`POST /repos/{owner}/{repo}/rulesets`).
pub fn compile_github_ruleset(config: &Config) -> Value {
    let scm = effective_scm_policy(config);
    let mut rules = Vec::new();
    if scm.require_branch_protection {
        rules.push(json!({ "type": "deletion" }));
        rules.push(json!({ "type": "non_fast_forward" }));
    }
    if scm.min_approving_reviews > 0 || scm.dismiss_stale_reviews || scm.require_code_owners {
        rules.push(json!({
            "type": "pull_request",
            "parameters": {
                "required_approving_review_count": scm.min_approving_reviews,
                "dismiss_stale_reviews_on_push": scm.dismiss_stale_reviews,
                "require_code_owner_review": scm.require_code_owners,
                "require_last_push_approval": false,
                "required_review_thread_resolution": false
            }
        }));
    }
    if !scm.required_checks.is_empty() {
        let checks: Vec<Value> = scm
            .required_checks
            .iter()
            .map(|ctx| json!({ "context": ctx }))
            .collect();
        rules.push(json!({
            "type": "required_status_checks",
            "parameters": {
                "strict_required_status_checks_policy": true,
                "required_status_checks": checks
            }
        }));
    }

    json!({
        "name": format!("base-protect-{}", config.default_branch),
        "target": "branch",
        "enforcement": "active",
        "bypass_actors": [],
        "conditions": {
            "ref_name": {
                "include": [format!("refs/heads/{}", config.default_branch)],
                "exclude": []
            }
        },
        "rules": rules
    })
}

fn run_export(
    project_root: &Path,
    config: &Config,
    args: ScmExportArgs,
    json_flag: bool,
) -> Result<()> {
    let ruleset = compile_github_ruleset(config);
    let serialized = serde_json::to_string_pretty(&ruleset)?;
    if let Some(out) = &args.out {
        let dest = if out.is_relative() {
            project_root.join(out)
        } else {
            out.clone()
        };
        write_output_file(&dest, &format!("{serialized}\n"))?;
        if json_flag {
            return print_json(&json!({
                "provider": effective_scm_policy(config).provider.as_str(),
                "default_branch": config.default_branch,
                "output": dest.display().to_string().replace('\\', "/"),
                "ruleset": ruleset,
            }));
        }
        println!(
            "exported GitHub ruleset for `{}` -> {}",
            config.default_branch,
            dest.display()
        );
        return Ok(());
    }
    println!("{serialized}");
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct ScmControlCheck {
    pub control: String,
    pub passed: bool,
    pub expected: String,
    pub actual: String,
}

#[derive(Debug, Serialize)]
pub struct ScmCheckReport {
    pub passed: bool,
    pub provider: String,
    pub default_branch: String,
    pub source: String,
    pub checks: Vec<ScmControlCheck>,
    pub drift: Vec<String>,
}

pub fn evaluate_scm_posture(config: &Config, posture: &BranchProtectionPosture) -> ScmCheckReport {
    let scm = effective_scm_policy(config);
    let mut checks = Vec::new();
    let mut drift = Vec::new();

    if scm.require_branch_protection {
        let ok = posture.protection_active;
        if !ok {
            drift.push(format!(
                "branch protection is not active on `{}` (required by `[scm]` / `never-push-default-branch`)",
                config.default_branch
            ));
        }
        checks.push(ScmControlCheck {
            control: "branch-protection".to_owned(),
            passed: ok,
            expected: "active".to_owned(),
            actual: if ok { "active" } else { "inactive" }.to_owned(),
        });
    }

    if scm.disallow_bypass {
        let ok = !posture.bypass_allowed;
        if !ok {
            drift.push(format!(
                "branch protection allows bypass actors ({})",
                if posture.bypass_actors.is_empty() {
                    "unspecified".to_owned()
                } else {
                    posture.bypass_actors.join(", ")
                }
            ));
        }
        checks.push(ScmControlCheck {
            control: "disallow-bypass".to_owned(),
            passed: ok,
            expected: "no-bypass".to_owned(),
            actual: if ok { "no-bypass" } else { "bypass-allowed" }.to_owned(),
        });
    }

    if scm.min_approving_reviews > 0 {
        let ok = posture.required_approving_review_count >= scm.min_approving_reviews;
        if !ok {
            drift.push(format!(
                "required approving reviews is {} (expected >= {})",
                posture.required_approving_review_count, scm.min_approving_reviews
            ));
        }
        checks.push(ScmControlCheck {
            control: "min-approving-reviews".to_owned(),
            passed: ok,
            expected: format!(">= {}", scm.min_approving_reviews),
            actual: posture.required_approving_review_count.to_string(),
        });
    }

    if scm.dismiss_stale_reviews {
        let ok = posture.dismiss_stale_reviews;
        if !ok {
            drift.push("dismiss-stale-reviews is disabled on default branch".to_owned());
        }
        checks.push(ScmControlCheck {
            control: "dismiss-stale-reviews".to_owned(),
            passed: ok,
            expected: "true".to_owned(),
            actual: ok.to_string(),
        });
    }

    if scm.require_code_owners {
        let ok = posture.require_code_owner_reviews;
        if !ok {
            drift.push("CODEOWNERS review requirement is disabled".to_owned());
        }
        checks.push(ScmControlCheck {
            control: "require-code-owners".to_owned(),
            passed: ok,
            expected: "true".to_owned(),
            actual: ok.to_string(),
        });
    }

    for required in &scm.required_checks {
        let ok = posture
            .required_status_checks
            .iter()
            .any(|c| c.eq_ignore_ascii_case(required));
        if !ok {
            drift.push(format!("missing required status check `{required}`"));
        }
        checks.push(ScmControlCheck {
            control: format!("required-check:{required}"),
            passed: ok,
            expected: "present".to_owned(),
            actual: if ok { "present" } else { "missing" }.to_owned(),
        });
    }

    ScmCheckReport {
        passed: drift.is_empty(),
        provider: scm.provider.as_str().to_owned(),
        default_branch: config.default_branch.clone(),
        source: posture.source.clone(),
        checks,
        drift,
    }
}

fn load_posture_from_snapshot(path: &Path) -> Result<BranchProtectionPosture> {
    let raw = read_to_string_no_link(path)?;
    if let Ok(snapshot) = serde_json::from_str::<ScmSnapshot>(&raw) {
        return Ok(snapshot.protection);
    }
    serde_json::from_str::<BranchProtectionPosture>(&raw).with_context(|| {
        format!(
            "invalid SCM snapshot or BranchProtectionPosture JSON at {}",
            path.display()
        )
    })
}

fn run_check(
    project_root: &Path,
    config: &Config,
    args: ScmCheckArgs,
    json_flag: bool,
) -> Result<()> {
    let posture = if let Some(snapshot_path) = &args.snapshot {
        let resolved = if snapshot_path.is_relative() {
            project_root.join(snapshot_path)
        } else {
            snapshot_path.clone()
        };
        load_posture_from_snapshot(&resolved)?
    } else if let Some(repo) = &args.repo {
        fetch_github_snapshot(repo, Some(&config.default_branch), 7)?.protection
    } else {
        let facts = crate::attest::compute_git_change(project_root, "HEAD", "HEAD")?;
        if facts.repo_host == "github.com" {
            fetch_github_snapshot(&facts.repo_name, Some(&config.default_branch), 7)?.protection
        } else {
            bail!(
                "pass `--snapshot <JSON>` or `--repo <owner/repo>` when current git remote is not GitHub"
            );
        }
    };

    let report = evaluate_scm_posture(config, &posture);
    if json_flag {
        print_json(&report)?;
    } else {
        println!(
            "scm check ({} `{}`): {}",
            report.provider,
            report.default_branch,
            if report.passed { "PASS" } else { "DRIFT" }
        );
        for item in &report.checks {
            println!(
                "  {:<28} {:<6} expected={} actual={}",
                item.control,
                if item.passed { "pass" } else { "fail" },
                item.expected,
                item.actual
            );
        }
    }
    if !report.passed {
        bail!("SCM guardrail drift detected: {}", report.drift.join("; "));
    }
    Ok(())
}
