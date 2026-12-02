//! Fleet remediation plans and capped apply (W-0067).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::fleet::model::FleetSnapshot;

pub const SCHEMA: &str = "base.fleet.remediation/v1";

#[derive(Debug, Serialize)]
pub struct RemediationPlan {
    pub schema: &'static str,
    pub generated_at: String,
    pub org: String,
    pub apply: bool,
    pub findings: Vec<Finding>,
    pub applied: Vec<ApplyOutcome>,
    pub receipt: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub repo: String,
    pub status: String,
    pub action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ApplyOutcome {
    pub repo: String,
    pub action: &'static str,
    pub success: bool,
    pub detail: String,
}

pub fn findings_from(snapshot: &FleetSnapshot, offline: Option<&Path>) -> Vec<Finding> {
    let mut findings = Vec::new();
    for repo in &snapshot.repos {
        let (action, command) = match repo.status.as_str() {
            "legacy" => (
                "upgrade",
                Some(match offline {
                    Some(root) => format!(
                        "base upgrade --directory {}",
                        root.join(&repo.name).display()
                    ),
                    None => format!("base upgrade --directory <offline>/{}", repo.name),
                }),
            ),
            "unmanaged" => ("adopt", Some("base start".to_owned())),
            "error" => ("investigate", None),
            _ => continue,
        };
        findings.push(Finding {
            repo: repo.name.clone(),
            status: repo.status.clone(),
            action,
            command,
        });
    }
    findings
}

pub fn plan(snapshot: &FleetSnapshot, apply: bool, offline: Option<&Path>) -> RemediationPlan {
    let findings = findings_from(snapshot, offline);
    RemediationPlan {
        schema: SCHEMA,
        generated_at: chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string(),
        org: snapshot.org.clone(),
        apply,
        findings,
        applied: Vec::new(),
        receipt: None,
    }
}

/// Apply automated fixes, at most `max_mutations` of them. Only `upgrade` is automated; adopt and
/// investigate stay manual and are not counted against the cap.
pub fn apply(plan: &mut RemediationPlan, offline: &Path, max_mutations: usize) -> Result<()> {
    let executable = std::env::current_exe().context("cannot resolve the current base binary")?;
    let mut mutations = 0usize;
    let findings = plan.findings.clone();
    for finding in &findings {
        if mutation_outcome(
            plan,
            finding,
            &executable,
            offline,
            &mut mutations,
            max_mutations,
        )? {
            continue;
        }
    }
    Ok(())
}

fn mutation_outcome(
    plan: &mut RemediationPlan,
    finding: &Finding,
    executable: &PathBuf,
    offline: &Path,
    mutations: &mut usize,
    max_mutations: usize,
) -> Result<bool> {
    if finding.action != "upgrade" {
        plan.applied.push(ApplyOutcome {
            repo: finding.repo.clone(),
            action: finding.action,
            success: false,
            detail: "manual action; not automated".to_owned(),
        });
        return Ok(true);
    }
    if *mutations >= max_mutations {
        plan.applied.push(ApplyOutcome {
            repo: finding.repo.clone(),
            action: finding.action,
            success: false,
            detail: "skipped: --max-prs cap reached".to_owned(),
        });
        return Ok(true);
    }
    *mutations += 1;
    let checkout = offline.join(&finding.repo);
    let output = Command::new(executable)
        .arg("--directory")
        .arg(&checkout)
        .arg("upgrade")
        .output()
        .with_context(|| format!("cannot run upgrade in {}", checkout.display()))?;
    let success = output.status.success();
    let detail = if success {
        "upgraded".to_owned()
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        format!("upgrade failed: {}", stderr.trim())
    };
    plan.applied.push(ApplyOutcome {
        repo: finding.repo.clone(),
        action: finding.action,
        success,
        detail,
    });
    Ok(true)
}

pub fn write_receipt(directory: &Path, plan: &mut RemediationPlan) -> Result<()> {
    let receipts = directory.join(".base/fleet/remediation");
    fs::create_dir_all(&receipts)
        .with_context(|| format!("cannot create {}", receipts.display()))?;
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%.3fZ").to_string();
    let path = receipts.join(format!("{stamp}.json"));
    let text = serde_json::to_string_pretty(plan).context("cannot encode remediation receipt")?;
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
    plan.receipt = Some(format!(".base/fleet/remediation/{stamp}.json"));
    Ok(())
}

pub fn require_offline(apply: bool, offline: Option<&Path>) -> Result<()> {
    if apply && offline.is_none() {
        bail!(
            "--apply requires --offline <dir> with local checkouts; GitHub PR campaigns are not implemented in this slice"
        );
    }
    Ok(())
}
