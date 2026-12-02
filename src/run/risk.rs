//! Risk-tier policy for supervised runs (W-0077).

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "base.run.tiers/v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiskPolicy {
    pub schema: String,
    #[serde(default)]
    pub low: Vec<String>,
    #[serde(default)]
    pub high: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LoadedPolicy {
    pub policy: RiskPolicy,
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskTier {
    Low,
    Medium,
    High,
}

impl RiskTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

pub fn load(root: &Path) -> Result<LoadedPolicy> {
    let path = root.join(".base/run-tiers.toml");
    if !path.is_file() {
        return Ok(LoadedPolicy {
            policy: RiskPolicy {
                schema: SCHEMA.to_owned(),
                low: Vec::new(),
                high: Vec::new(),
            },
            digest: None,
        });
    }
    let bytes = fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
    let text = std::str::from_utf8(&bytes).context("run-tiers policy is not UTF-8")?;
    let policy: RiskPolicy = toml::from_str(text).context("invalid run-tiers policy")?;
    if policy.schema != SCHEMA {
        bail!(
            "run-tiers schema must be `{SCHEMA}`, got `{}`",
            policy.schema
        );
    }
    for (kind, globs) in [("low", &policy.low), ("high", &policy.high)] {
        for glob in globs {
            crate::config::validate_path_glob(glob, &format!("run-tiers.{kind}"))?;
        }
    }
    Ok(LoadedPolicy {
        policy,
        digest: Some(crate::integrity::digest(&bytes)),
    })
}

/// Normalize a declared path; `None` means the spelling is ambiguous and must fail closed.
fn normalize(path: &str) -> Option<String> {
    let text = path.replace('\\', "/");
    let text = text.strip_prefix("./").unwrap_or(&text);
    if text.is_empty() || text.starts_with('/') {
        return None;
    }
    if text.len() >= 2 && text.as_bytes()[1] == b':' {
        return None;
    }
    if text
        .split('/')
        .any(|segment| segment.is_empty() || segment == "..")
    {
        return None;
    }
    Some(text.to_owned())
}

/// High wins; a non-empty set that is not all-low is medium; an unknown (empty) scope is medium.
/// Any path that cannot be normalized is treated as high (fail closed).
pub fn tier_for(policy: &RiskPolicy, paths: &[String]) -> (RiskTier, Vec<String>) {
    if paths.is_empty() {
        return (RiskTier::Medium, Vec::new());
    }
    let mut normalized = Vec::new();
    let mut invalid = Vec::new();
    for path in paths {
        match normalize(path) {
            Some(path) => normalized.push(path),
            None => invalid.push(path.clone()),
        }
    }
    if !invalid.is_empty() {
        return (RiskTier::High, invalid);
    }
    let high: Vec<String> = normalized
        .iter()
        .filter(|path| {
            policy
                .high
                .iter()
                .any(|glob| crate::integrity::glob_match(glob, path))
        })
        .cloned()
        .collect();
    if !high.is_empty() {
        return (RiskTier::High, high);
    }
    let all_low = normalized.iter().all(|path| {
        policy
            .low
            .iter()
            .any(|glob| crate::integrity::glob_match(glob, path))
    });
    if all_low {
        (RiskTier::Low, normalized)
    } else {
        (RiskTier::Medium, Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> RiskPolicy {
        RiskPolicy {
            schema: SCHEMA.to_owned(),
            low: vec!["docs/**".to_owned(), "tests/**".to_owned()],
            high: vec![".github/**".to_owned(), "src/security/**".to_owned()],
        }
    }

    #[test]
    fn high_precedence_and_low_classification() {
        let (tier, matched) = tier_for(
            &policy(),
            &[
                ".github/workflows/ci.yml".to_owned(),
                "docs/a.md".to_owned(),
            ],
        );
        assert_eq!(tier, RiskTier::High);
        assert_eq!(matched, vec![".github/workflows/ci.yml".to_owned()]);

        let (tier, matched) = tier_for(
            &policy(),
            &["docs/a.md".to_owned(), "tests/x.rs".to_owned()],
        );
        assert_eq!(tier, RiskTier::Low);
        assert_eq!(matched.len(), 2);

        let (tier, _) = tier_for(&policy(), &["src/main.rs".to_owned()]);
        assert_eq!(tier, RiskTier::Medium);
    }

    #[test]
    fn unknown_scope_is_medium_never_low() {
        let (tier, matched) = tier_for(&policy(), &[]);
        assert_eq!(tier, RiskTier::Medium);
        assert!(matched.is_empty());
    }
}
