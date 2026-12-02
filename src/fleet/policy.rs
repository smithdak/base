//! Organization policy checks and rollout plans (W-0068).

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::fleet::model::FleetSnapshot;

pub const SCHEMA: &str = "base.fleet.policy/v1";
pub const REPORT_SCHEMA: &str = "base.fleet.policy.report/v1";
pub const ROLLOUT_SCHEMA: &str = "base.fleet.rollout/v1";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub schema: String,
    pub id: String,
    pub version: String,
    #[serde(rename = "min-schema", default = "default_min_schema")]
    pub min_schema: u32,
    #[serde(rename = "required-targets", default)]
    pub required_targets: Vec<String>,
    #[serde(rename = "required-packs", default)]
    pub required_packs: Vec<String>,
}

fn default_min_schema() -> u32 {
    3
}

pub fn load(directory: &Path) -> Result<(Policy, String)> {
    let path = directory.join(".base/fleet/policy.toml");
    let bytes = fs::read(&path).with_context(|| {
        format!(
            "no org policy at {}; create a `{SCHEMA}` file",
            path.display()
        )
    })?;
    let text = std::str::from_utf8(&bytes).context("policy is not UTF-8")?;
    let policy: Policy = toml::from_str(text).context("policy is not valid TOML")?;
    if policy.schema != SCHEMA {
        bail!("policy schema must be `{SCHEMA}`, got `{}`", policy.schema);
    }
    let digest = crate::integrity::digest(&bytes);
    Ok((policy, digest))
}

#[derive(Debug, Serialize)]
pub struct PolicyStamp {
    pub id: String,
    pub version: String,
    pub digest: String,
    pub min_schema: u32,
    pub required_targets: Vec<String>,
    pub required_packs: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct RepoCheck {
    pub repo: String,
    pub compliant: bool,
    pub violations: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct PolicySummary {
    pub total: usize,
    pub compliant: usize,
    pub non_compliant: usize,
}

#[derive(Debug, Serialize)]
pub struct PolicyReport {
    pub schema: &'static str,
    pub generated_at: String,
    pub policy: PolicyStamp,
    pub repos: Vec<RepoCheck>,
    pub summary: PolicySummary,
}

pub fn stamp(policy: &Policy, digest: &str) -> PolicyStamp {
    PolicyStamp {
        id: policy.id.clone(),
        version: policy.version.clone(),
        digest: digest.to_owned(),
        min_schema: policy.min_schema,
        required_targets: policy.required_targets.clone(),
        required_packs: policy.required_packs.clone(),
    }
}

pub fn check(snapshot: &FleetSnapshot, policy: &Policy, digest: &str) -> PolicyReport {
    let mut repos = Vec::new();
    let mut summary = PolicySummary::default();
    for repo in &snapshot.repos {
        let violations = violations_for(repo, policy);
        summary.total += 1;
        if violations.is_empty() {
            summary.compliant += 1;
        } else {
            summary.non_compliant += 1;
        }
        repos.push(RepoCheck {
            repo: repo.name.clone(),
            compliant: violations.is_empty(),
            violations,
        });
    }
    PolicyReport {
        schema: REPORT_SCHEMA,
        generated_at: now(),
        policy: stamp(policy, digest),
        repos,
        summary,
    }
}

fn violations_for(repo: &crate::fleet::model::RepoPosture, policy: &Policy) -> Vec<String> {
    if repo.status == "error" {
        return vec!["scan error".to_owned()];
    }
    if repo.status == "unmanaged" {
        return vec!["not managed by Base".to_owned()];
    }
    let mut violations = Vec::new();
    if repo.schema.is_some_and(|schema| schema < policy.min_schema) {
        violations.push(format!(
            "schema {} below minimum {}",
            repo.schema.unwrap_or(0),
            policy.min_schema
        ));
    }
    for target in &policy.required_targets {
        if !repo.targets.contains(target) {
            violations.push(format!("missing target `{target}`"));
        }
    }
    for pack in &policy.required_packs {
        if !repo.packs.contains(pack) {
            violations.push(format!("missing pack `{pack}`"));
        }
    }
    violations
}

#[derive(Debug, Serialize)]
pub struct RolloutAction {
    pub repo: String,
    pub action: &'static str,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct RolloutPlan {
    pub schema: &'static str,
    pub generated_at: String,
    pub policy: PolicyStamp,
    pub actions: Vec<RolloutAction>,
    pub receipt: Option<String>,
}

pub fn rollout(snapshot: &FleetSnapshot, policy: &Policy, digest: &str) -> RolloutPlan {
    let mut actions = Vec::new();
    for repo in &snapshot.repos {
        if repo.status == "unmanaged" {
            actions.push(RolloutAction {
                repo: repo.name.clone(),
                action: "onboard",
                detail: "base start --pack software-delivery".to_owned(),
            });
            continue;
        }
        if repo.status == "error" {
            actions.push(RolloutAction {
                repo: repo.name.clone(),
                action: "investigate",
                detail: "resolve the scan error before policy rollout".to_owned(),
            });
            continue;
        }
        if repo.schema.is_some_and(|schema| schema < policy.min_schema) {
            actions.push(RolloutAction {
                repo: repo.name.clone(),
                action: "upgrade",
                detail: format!("base upgrade (schema below {})", policy.min_schema),
            });
        }
        let missing_targets: Vec<&str> = policy
            .required_targets
            .iter()
            .filter(|target| !repo.targets.contains(target))
            .map(String::as_str)
            .collect();
        if !missing_targets.is_empty() {
            actions.push(RolloutAction {
                repo: repo.name.clone(),
                action: "configure-targets",
                detail: format!("add targets: {}", missing_targets.join(", ")),
            });
        }
        let missing_packs: Vec<&str> = policy
            .required_packs
            .iter()
            .filter(|pack| !repo.packs.contains(pack))
            .map(String::as_str)
            .collect();
        if !missing_packs.is_empty() {
            actions.push(RolloutAction {
                repo: repo.name.clone(),
                action: "adopt-packs",
                detail: format!("adopt packs: {}", missing_packs.join(", ")),
            });
        }
    }
    RolloutPlan {
        schema: ROLLOUT_SCHEMA,
        generated_at: now(),
        policy: stamp(policy, digest),
        actions,
        receipt: None,
    }
}

pub fn write_receipt(directory: &Path, plan: &mut RolloutPlan) -> Result<()> {
    let receipts = directory.join(".base/fleet/rollout");
    fs::create_dir_all(&receipts)
        .with_context(|| format!("cannot create {}", receipts.display()))?;
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%.3fZ").to_string();
    let path = receipts.join(format!("{stamp}.json"));
    let text = serde_json::to_string_pretty(plan).context("cannot encode rollout receipt")?;
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
    plan.receipt = Some(format!(".base/fleet/rollout/{stamp}.json"));
    Ok(())
}

fn now() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}
