//! Incremental fleet caching (W-0065).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::fleet::model::{CacheStats, FleetSnapshot, RepoPosture};
use crate::fleet::scan;
use crate::fleet::source::FleetSource;

pub const CACHE_SCHEMA: &str = "base.fleet.cache/v1";
pub const DEFAULT_TTL_MINUTES: i64 = 60;

#[derive(Debug, Serialize, Deserialize)]
pub struct CacheEntry {
    pub checked_at: String,
    pub posture: RepoPosture,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FleetCache {
    pub schema: String,
    pub org: String,
    pub entries: BTreeMap<String, CacheEntry>,
}

impl FleetCache {
    /// A missing, corrupt, or foreign-org cache is a cold cache, never an error.
    pub fn load(path: &Path, org: &str) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        let cache: Self = serde_json::from_str(&text).ok()?;
        (cache.schema == CACHE_SCHEMA && cache.org == org).then_some(cache)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self).context("cannot encode fleet cache")?;
        fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))?;
        Ok(())
    }
}

pub fn scan_incremental(
    source: &dyn FleetSource,
    org: &str,
    cache_path: &Path,
    ttl_minutes: i64,
    incremental: bool,
) -> Result<FleetSnapshot> {
    let names = source.list()?;
    let previous = if incremental {
        FleetCache::load(cache_path, org)
    } else {
        None
    };
    let now = chrono::Utc::now();
    let stamp = now.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();

    let mut stats = CacheStats::default();
    let mut entries = BTreeMap::new();
    let mut repos = Vec::new();

    for name in names {
        let reused = previous
            .as_ref()
            .and_then(|cache| cache.entries.get(&name))
            .filter(|entry| {
                entry.posture.status != "error" && fresh(&entry.checked_at, now, ttl_minutes)
            });
        let posture: RepoPosture = match reused {
            Some(entry) => {
                stats.hits += 1;
                entry.posture.clone()
            }
            None => {
                stats.misses += 1;
                scan::posture(source, &name)
            }
        };
        entries.insert(
            name.clone(),
            CacheEntry {
                checked_at: stamp.clone(),
                posture: posture.clone(),
            },
        );
        repos.push(posture);
    }

    let mut snapshot = scan::build(org, source.label(), repos, stats);
    FleetCache {
        schema: CACHE_SCHEMA.to_owned(),
        org: org.to_owned(),
        entries,
    }
    .save(cache_path)?;
    snapshot.cache.written = true;
    Ok(snapshot)
}

fn fresh(checked_at: &str, now: chrono::DateTime<chrono::Utc>, ttl_minutes: i64) -> bool {
    if ttl_minutes <= 0 {
        return false;
    }
    chrono::DateTime::parse_from_rfc3339(checked_at)
        .ok()
        .is_some_and(|checked| {
            (now - checked.with_timezone(&chrono::Utc)).num_minutes() < ttl_minutes
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::source::OfflineSource;

    fn write_repo(root: &Path, name: &str) {
        let base = root.join(name).join(".base");
        fs::create_dir_all(&base).unwrap();
        fs::write(
            base.join("base.toml"),
            "version = 3\ntargets = [\"claude\"]\ndefault_branch = \"main\"\n",
        )
        .unwrap();
        fs::write(base.join("base.lock"), "version = 1\n").unwrap();
    }

    #[test]
    fn incremental_reuses_fresh_entries_and_refreshes_stale() {
        let root = tempfile::tempdir().unwrap();
        write_repo(root.path(), "alpha");
        write_repo(root.path(), "beta");
        let source = OfflineSource::new(root.path()).unwrap();
        let cache = root.path().join(".base/fleet/cache.json");

        let cold = scan_incremental(&source, "acme", &cache, 60, true).unwrap();
        assert_eq!(cold.cache.misses, 2);
        assert_eq!(cold.cache.hits, 0);
        assert_eq!(cold.summary.total, 2);

        let warm = scan_incremental(&source, "acme", &cache, 60, true).unwrap();
        assert_eq!(warm.cache.hits, 2);
        assert_eq!(warm.cache.misses, 0);

        let stale = scan_incremental(&source, "acme", &cache, 0, true).unwrap();
        assert_eq!(stale.cache.misses, 2);

        fs::remove_dir_all(root.path().join("beta")).unwrap();
        let removed = scan_incremental(&source, "acme", &cache, 60, true).unwrap();
        assert_eq!(removed.summary.total, 1);
        let cache = FleetCache::load(&cache, "acme").unwrap();
        assert!(!cache.entries.contains_key("beta"));
    }

    #[test]
    fn corrupt_or_foreign_cache_is_cold_not_fatal() {
        let root = tempfile::tempdir().unwrap();
        write_repo(root.path(), "alpha");
        let source = OfflineSource::new(root.path()).unwrap();
        let cache = root.path().join(".base/fleet/cache.json");
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        fs::write(&cache, "{ not json").unwrap();

        let snapshot = scan_incremental(&source, "acme", &cache, 60, true).unwrap();
        assert_eq!(snapshot.cache.misses, 1);

        let other_org = scan_incremental(&source, "other", &cache, 60, true).unwrap();
        assert_eq!(other_org.cache.misses, 1);
    }
}
