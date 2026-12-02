//! Fleet posture model (`base.fleet/v1`).

use serde::Serialize;

pub const SCHEMA: &str = "base.fleet/v1";

#[derive(Debug, Serialize)]
pub struct FleetSnapshot {
    pub schema: &'static str,
    pub org: String,
    pub source: &'static str,
    pub generated_at: String,
    pub repos: Vec<RepoPosture>,
    pub summary: Summary,
}

#[derive(Debug, Serialize)]
pub struct RepoPosture {
    pub name: String,
    /// `governed` (schema >= 3 with a lockfile), `legacy` (older schema or no lock), `unmanaged`
    /// (no `.base/base.toml`), or `error`.
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<u32>,
    pub targets: Vec<String>,
    pub packs: Vec<String>,
    pub has_lock: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub total: usize,
    pub governed: usize,
    pub legacy: usize,
    pub unmanaged: usize,
    pub errors: usize,
}

impl FleetSnapshot {
    pub fn summarize(&mut self) {
        let mut summary = Summary::default();
        for repo in &self.repos {
            summary.total += 1;
            match repo.status {
                "governed" => summary.governed += 1,
                "legacy" => summary.legacy += 1,
                "unmanaged" => summary.unmanaged += 1,
                _ => summary.errors += 1,
            }
        }
        self.summary = summary;
    }
}
