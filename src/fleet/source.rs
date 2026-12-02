//! Fleet sources: an offline directory of checkouts, and the GitHub API via `gh`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use base64::Engine;

/// A source of repository names and file contents. Implementations never persist credentials.
pub trait FleetSource {
    fn label(&self) -> &'static str;
    fn list(&self) -> Result<Vec<String>>;
    fn read(&self, repo: &str, path: &str) -> Result<Option<Vec<u8>>>;
}

/// Reads immediate child directories of `root` as repository checkouts.
pub struct OfflineSource {
    root: PathBuf,
}

impl OfflineSource {
    pub fn new(root: &Path) -> Result<Self> {
        if !root.is_dir() {
            bail!(
                "offline fleet directory `{}` does not exist",
                root.display()
            );
        }
        Ok(Self {
            root: root.to_path_buf(),
        })
    }
}

impl FleetSource for OfflineSource {
    fn label(&self) -> &'static str {
        "offline"
    }

    fn list(&self) -> Result<Vec<String>> {
        let mut repos: Vec<String> = fs::read_dir(&self.root)
            .with_context(|| format!("cannot read {}", self.root.display()))?
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect();
        repos.sort();
        Ok(repos)
    }

    fn read(&self, repo: &str, path: &str) -> Result<Option<Vec<u8>>> {
        if repo.contains(['/', '\\']) || repo.contains("..") {
            bail!("invalid repository name `{repo}`");
        }
        let candidate = self.root.join(repo).join(path);
        if !candidate.is_file() {
            return Ok(None);
        }
        fs::read(&candidate)
            .map(Some)
            .with_context(|| format!("cannot read {}", candidate.display()))
    }
}

/// Reads an organization through the GitHub API using the `gh` CLI. Authentication lives in the
/// user's environment; headers, tokens, and responses are never written to Base artifacts.
pub struct GhSource {
    org: String,
}

impl GhSource {
    pub fn new(org: &str) -> Self {
        Self {
            org: org.to_owned(),
        }
    }

    fn gh(&self, args: &[&str]) -> Result<std::process::Output> {
        let output = Command::new("gh").args(args).output().map_err(|error| {
            anyhow::anyhow!(
                "cannot run `gh` ({error}); install the GitHub CLI or use `--offline <dir>`"
            )
        })?;
        Ok(output)
    }
}

impl FleetSource for GhSource {
    fn label(&self) -> &'static str {
        "gh"
    }

    fn list(&self) -> Result<Vec<String>> {
        let endpoint = format!("/orgs/{}/repos", self.org);
        let output = self.gh(&["api", "--paginate", &endpoint, "--jq", ".[].name"])?;
        if !output.status.success() {
            bail!(
                "`gh api {endpoint}` failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let mut repos: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        repos.sort();
        repos.dedup();
        Ok(repos)
    }

    fn read(&self, repo: &str, path: &str) -> Result<Option<Vec<u8>>> {
        if repo.contains(['/', '\\']) || repo.contains("..") {
            bail!("invalid repository name `{repo}`");
        }
        let endpoint = format!("/repos/{}/{repo}/contents/{path}", self.org);
        let output = self.gh(&["api", &endpoint, "--jq", ".content"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("Not Found") || stderr.contains("404") {
                return Ok(None);
            }
            bail!("`gh api {endpoint}` failed: {}", stderr.trim());
        }
        let encoded: String = String::from_utf8_lossy(&output.stdout)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        if encoded.is_empty() || encoded == "null" {
            return Ok(None);
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded.as_bytes())
            .context("GitHub content is not valid base64")?;
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_source_lists_and_reads_without_path_escape() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("alpha/.base")).unwrap();
        fs::write(root.path().join("alpha/.base/base.toml"), "version = 3\n").unwrap();
        fs::create_dir_all(root.path().join("beta")).unwrap();

        let source = OfflineSource::new(root.path()).unwrap();
        assert_eq!(source.list().unwrap(), vec!["alpha", "beta"]);
        assert!(source.read("alpha", ".base/base.toml").unwrap().is_some());
        assert!(source.read("beta", ".base/base.toml").unwrap().is_none());
        assert!(source.read("../alpha", ".base/base.toml").is_err());
    }
}
