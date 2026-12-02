use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::base_home;
use crate::canon::Canon;
use crate::cli::DoctorArgs;
use crate::config::{Config, Target};
use crate::lock::{LockMode, RepositoryLock};
use crate::pack;
use crate::templates;

use super::{init, print_json, state, sync, work};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum DoctorStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub id: &'static str,
    pub category: &'static str,
    pub status: DoctorStatus,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DoctorReport {
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_root: Option<String>,
    pub passed: usize,
    pub warnings: usize,
    pub failed: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fixed: Vec<String>,
    pub checks: Vec<DoctorCheck>,
}

pub fn run(project_root: Option<&Path>, args: DoctorArgs, json: bool) -> Result<()> {
    let home = base_home()?;
    let mut fixed = Vec::new();

    if args.fix {
        let software_delivery_dir = home.join("canon/packs/software-delivery");
        if !software_delivery_dir.is_dir() {
            let _global_lock = RepositoryLock::global(&home, LockMode::Exclusive)?;
            if !software_delivery_dir.is_dir() {
                let all = templates::global_files();
                let seed_rule = home.join("canon/rules/working-agreements.md");
                let (scope, files): (&'static str, std::collections::BTreeMap<String, String>) =
                    if seed_rule.is_file() {
                        (
                            "global-packs",
                            all.into_iter()
                                .filter(|(key, _)| {
                                    key.starts_with("canon/packs/software-delivery/")
                                })
                                .collect(),
                        )
                    } else {
                        ("global", all)
                    };
                let scaffolded = init::scaffold(&home, scope, files, false)?;
                if !scaffolded.created.is_empty() {
                    fixed.push(format!(
                        "initialized global library at {} ({} files)",
                        home.display(),
                        scaffolded.created.len()
                    ));
                }
            }
        }
        if let Some(root) = project_root
            && let Ok(config) = Config::load(root)
            && Canon::load(&home, root, &config).is_ok()
            && sync::synchronize(root, true, false).is_ok_and(|preview| !preview.drift.is_empty())
            && let Ok(synced) = sync::synchronize(root, false, false)
        {
            let touched = synced.written.len() + synced.removed.len();
            if touched > 0 {
                fixed.push(format!("re-synced {touched} generated surface(s)"));
            } else if config.version >= crate::config::CONFIG_SCHEMA_V3 {
                fixed.push("reconciled `.base/base.lock` manifest hashes".to_owned());
            } else {
                fixed.push("reconciled `.base/base.toml` manifest hashes".to_owned());
            }
        }
    }

    let current_version = semver::Version::parse(env!("CARGO_PKG_VERSION"))
        .expect("Cargo package version is semantic");
    let raw_requires_base = project_root.and_then(read_raw_requires_base);
    let config_result = project_root.map(Config::load);

    let mut checks = Vec::new();

    // 1. CLI version vs project requires-base (checked independently of Config::validate)
    match &raw_requires_base {
        Some(req_str) => match semver::VersionReq::parse(req_str) {
            Ok(req) if !req.matches(&current_version) => checks.push(DoctorCheck {
                id: "cli-version",
                category: "environment",
                status: DoctorStatus::Fail,
                summary: format!(
                    "running base {current_version}, but .base/base.toml requires `{req_str}`"
                ),
                hint: Some("install a compatible Base release matching `requires-base`".to_owned()),
            }),
            Ok(_) => checks.push(DoctorCheck {
                id: "cli-version",
                category: "environment",
                status: DoctorStatus::Pass,
                summary: format!(
                    "base {current_version} satisfies project requires-base `{req_str}`"
                ),
                hint: None,
            }),
            Err(err) => checks.push(DoctorCheck {
                id: "cli-version",
                category: "environment",
                status: DoctorStatus::Fail,
                summary: format!("invalid `requires-base` `{req_str}` in .base/base.toml: {err}"),
                hint: Some("fix the semver requirement under `requires-base`".to_owned()),
            }),
        },
        None => checks.push(DoctorCheck {
            id: "cli-version",
            category: "environment",
            status: DoctorStatus::Pass,
            summary: format!("base {current_version}"),
            hint: None,
        }),
    }

    // 2. PATH availability for harness hooks
    checks.push(check_base_on_path(
        &current_version,
        raw_requires_base.as_deref(),
    ));

    // 3. Git availability
    checks.push(check_git_tooling());

    // 4. Global library readiness
    let seed_pack = home.join("canon/packs/software-delivery");
    if seed_pack.is_dir() {
        checks.push(DoctorCheck {
            id: "global-home",
            category: "environment",
            status: DoctorStatus::Pass,
            summary: format!("global canon library ready at {}", home.display()),
            hint: None,
        });
    } else {
        checks.push(DoctorCheck {
            id: "global-home",
            category: "environment",
            status: DoctorStatus::Warn,
            summary: format!("global canon library missing under {}", home.display()),
            hint: Some("run `base init --global` or `base doctor --fix`".to_owned()),
        });
    }

    // Project-specific checks when inside a repository
    if let Some(root) = project_root {
        let config_ok = match &config_result {
            Some(Ok(config)) => {
                if config.version < crate::config::CONFIG_SCHEMA_V3 {
                    checks.push(DoctorCheck {
                        id: "project-config",
                        category: "project",
                        status: DoctorStatus::Warn,
                        summary: format!(
                            ".base/base.toml uses legacy schema v{} ({} target(s), {} pack(s))",
                            config.version,
                            config.targets.len(),
                            config.packs.len()
                        ),
                        hint: Some(
                            "run `base upgrade` to split hashes into `.base/base.lock` (schema v3)"
                                .to_owned(),
                        ),
                    });
                } else {
                    checks.push(DoctorCheck {
                        id: "project-config",
                        category: "project",
                        status: DoctorStatus::Pass,
                        summary: format!(
                            ".base/base.toml v{} + .base/base.lock valid ({} target(s), {} pack(s))",
                            config.version,
                            config.targets.len(),
                            config.packs.len()
                        ),
                        hint: None,
                    });
                }
                Some(config)
            }
            Some(Err(err)) => {
                checks.push(DoctorCheck {
                    id: "project-config",
                    category: "project",
                    status: DoctorStatus::Fail,
                    summary: format!(".base/base.toml invalid: {err:#}"),
                    hint: Some(
                        "fix `.base/base.toml` or run `base start` in an uninitialized repo"
                            .to_owned(),
                    ),
                });
                None
            }
            None => None,
        };

        if let Some(config) = config_ok {
            // 6. Packs integrity
            let mut pack_errors = Vec::new();
            for installed in &config.packs {
                if let Err(err) = pack::verify_installed(root, installed) {
                    pack_errors.push(format!("{}: {err:#}", installed.id));
                }
            }
            if pack_errors.is_empty() {
                checks.push(DoctorCheck {
                    id: "packs-integrity",
                    category: "project",
                    status: DoctorStatus::Pass,
                    summary: if config.packs.is_empty() {
                        "no vendored packs configured".to_owned()
                    } else {
                        format!(
                            "all {} vendored pack(s) match SHA-256 checksums",
                            config.packs.len()
                        )
                    },
                    hint: None,
                });
            } else {
                checks.push(DoctorCheck {
                    id: "packs-integrity",
                    category: "project",
                    status: DoctorStatus::Fail,
                    summary: format!("pack verification failed ({})", pack_errors.join("; ")),
                    hint: Some(
                        "re-adopt clean packs with `base adopt <pack> --upgrade`".to_owned(),
                    ),
                });
            }

            // 7. Canon composition
            let canon_loaded = match Canon::load(&home, root, config) {
                Ok(canon) => {
                    checks.push(DoctorCheck {
                        id: "canon-composition",
                        category: "project",
                        status: DoctorStatus::Pass,
                        summary: format!(
                            "canon valid ({} rules, {} agents, {} skills, {} pipelines, {} policies, {} verifiers)",
                            canon.rules.len(),
                            canon.agents.len(),
                            canon.skills.len(),
                            canon.pipelines.len(),
                            canon.policies.len(),
                            canon.verifiers.len()
                        ),
                        hint: None,
                    });
                    Some(canon)
                }
                Err(err) => {
                    checks.push(DoctorCheck {
                        id: "canon-composition",
                        category: "project",
                        status: DoctorStatus::Fail,
                        summary: format!("canon composition invalid: {err:#}"),
                        hint: Some(
                            "inspect `.base/canon/` definitions and re-run `base check`".to_owned(),
                        ),
                    });
                    None
                }
            };

            // 8. Generated surface sync drift
            match sync::synchronize(root, true, false) {
                Ok(report) if report.drift.is_empty() => checks.push(DoctorCheck {
                    id: "sync-drift",
                    category: "project",
                    status: DoctorStatus::Pass,
                    summary: format!(
                        "all {} generated file(s) match manifest",
                        report.unchanged.len()
                    ),
                    hint: None,
                }),
                Ok(report) => checks.push(DoctorCheck {
                    id: "sync-drift",
                    category: "project",
                    status: DoctorStatus::Fail,
                    summary: format!("generated surface drift: {}", report.drift.join(", ")),
                    hint: Some("run `base sync` or `base doctor --fix`".to_owned()),
                }),
                Err(err) => checks.push(DoctorCheck {
                    id: "sync-drift",
                    category: "project",
                    status: DoctorStatus::Fail,
                    summary: format!("unable to check generated surfaces: {err:#}"),
                    hint: Some("resolve canon/config errors, then run `base sync`".to_owned()),
                }),
            }

            // 9. Work & state integrity
            let mut ws_issues = Vec::new();
            if let Err(err) = work::validate(root) {
                ws_issues.push(format!("work: {err:#}"));
            }
            if let Err(err) = state::validate(root) {
                ws_issues.push(format!("state: {err:#}"));
            }
            if ws_issues.is_empty() {
                checks.push(DoctorCheck {
                    id: "work-and-state",
                    category: "project",
                    status: DoctorStatus::Pass,
                    summary: "work items, ID reservations, and state/handoff valid".to_owned(),
                    hint: None,
                });
            } else {
                checks.push(DoctorCheck {
                    id: "work-and-state",
                    category: "project",
                    status: DoctorStatus::Fail,
                    summary: ws_issues.join("; "),
                    hint: Some(
                        "fix invalid work/handoff files or run `base state clear`".to_owned(),
                    ),
                });
            }

            // 10. Git branch check
            checks.push(check_git_branch(root, &config.default_branch));

            // 11. Security rules & generated hook files
            checks.push(check_security_and_hooks(
                root,
                config,
                canon_loaded.as_ref(),
            ));
        }
    }

    let passed = checks
        .iter()
        .filter(|c| c.status == DoctorStatus::Pass)
        .count();
    let warnings = checks
        .iter()
        .filter(|c| c.status == DoctorStatus::Warn)
        .count();
    let failed = checks
        .iter()
        .filter(|c| c.status == DoctorStatus::Fail)
        .count();

    let report = DoctorReport {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        project_root: project_root.map(|p| {
            let s = p.display().to_string();
            s.strip_prefix(r"\\?\")
                .or_else(|| s.strip_prefix("//?/"))
                .unwrap_or(&s)
                .to_owned()
        }),
        passed,
        warnings,
        failed,
        fixed,
        checks,
    };

    if json {
        print_json(&report)?;
    } else {
        println!(
            "base doctor (v{}){}",
            report.version,
            report
                .project_root
                .as_deref()
                .map(|r| format!(" — {r}"))
                .unwrap_or_default()
        );
        if !report.fixed.is_empty() {
            println!("fixed:");
            for item in &report.fixed {
                println!("  - {item}");
            }
        }
        for check in &report.checks {
            let tag = match check.status {
                DoctorStatus::Pass => "PASS",
                DoctorStatus::Warn => "WARN",
                DoctorStatus::Fail => "FAIL",
            };
            println!("  [{tag}] {}: {}", check.id, check.summary);
            if let Some(hint) = &check.hint {
                println!("         hint: {hint}");
            }
        }
        println!(
            "summary: {} passed, {} warning(s), {} failed",
            report.passed, report.warnings, report.failed
        );
    }

    if report.failed > 0 {
        bail!("doctor found {} failing check(s)", report.failed);
    }
    Ok(())
}

fn check_base_on_path(current: &semver::Version, requires_base: Option<&str>) -> DoctorCheck {
    let Ok(output) = Command::new("base").arg("--version").output() else {
        return DoctorCheck {
            id: "base-on-path",
            category: "environment",
            status: DoctorStatus::Warn,
            summary: "`base` binary not found on PATH (harness hooks invoke `base __hook ...`)"
                .to_owned(),
            hint: Some(
                "ensure the `base` binary directory is on PATH for runtime hooks".to_owned(),
            ),
        };
    };
    if !output.status.success() {
        return DoctorCheck {
            id: "base-on-path",
            category: "environment",
            status: DoctorStatus::Warn,
            summary: "`base --version` on PATH exited non-zero".to_owned(),
            hint: Some("reinstall Base and verify `base --version` works".to_owned()),
        };
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let path_ver = stdout
        .strip_prefix("base ")
        .and_then(|v| semver::Version::parse(v.trim()).ok());
    if let (Some(req_str), Some(ver)) = (requires_base, &path_ver)
        && let Ok(req) = semver::VersionReq::parse(req_str)
        && !req.matches(ver)
    {
        return DoctorCheck {
            id: "base-on-path",
            category: "environment",
            status: DoctorStatus::Warn,
            summary: format!(
                "PATH `base {ver}` does not satisfy project requires-base `{req_str}`"
            ),
            hint: Some("upgrade `base` on PATH so harness hooks do not fail closed".to_owned()),
        };
    }
    if let Some(ver) = &path_ver
        && ver != current
    {
        return DoctorCheck {
            id: "base-on-path",
            category: "environment",
            status: DoctorStatus::Warn,
            summary: format!("PATH resolves `{stdout}` while running binary is `{current}`"),
            hint: Some(
                "reinstall or reorder PATH if harness hooks should use this binary".to_owned(),
            ),
        };
    }
    DoctorCheck {
        id: "base-on-path",
        category: "environment",
        status: DoctorStatus::Pass,
        summary: format!("PATH resolves `{stdout}`"),
        hint: None,
    }
}

fn check_git_tooling() -> DoctorCheck {
    match Command::new("git").arg("--version").output() {
        Ok(out) if out.status.success() => DoctorCheck {
            id: "git-tooling",
            category: "environment",
            status: DoctorStatus::Pass,
            summary: String::from_utf8_lossy(&out.stdout).trim().to_owned(),
            hint: None,
        },
        _ => DoctorCheck {
            id: "git-tooling",
            category: "environment",
            status: DoctorStatus::Warn,
            summary: "`git` CLI not found on PATH".to_owned(),
            hint: Some(
                "install Git for branch detection, remote pack adoption, and work-item IDs"
                    .to_owned(),
            ),
        },
    }
}

fn check_git_branch(root: &Path, default_branch: &str) -> DoctorCheck {
    let Ok(out) = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(root)
        .output()
    else {
        return DoctorCheck {
            id: "git-branch",
            category: "project",
            status: DoctorStatus::Warn,
            summary: "unable to inspect current Git branch".to_owned(),
            hint: None,
        };
    };
    if !out.status.success() {
        return DoctorCheck {
            id: "git-branch",
            category: "project",
            status: DoctorStatus::Warn,
            summary: "project directory is not inside a Git worktree".to_owned(),
            hint: Some(
                "initialize Git with `git init` for work-item ID collision protection".to_owned(),
            ),
        };
    }
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if let Some(detected) = super::start::detect_repo_default_branch(root)
        && detected != default_branch
    {
        return DoctorCheck {
            id: "git-branch",
            category: "project",
            status: DoctorStatus::Warn,
            summary: format!(
                "configured default_branch `{default_branch}` differs from repository default branch `{detected}` (current branch: `{branch}`)"
            ),
            hint: Some(format!(
                "set `default_branch = \"{detected}\"` in `.base/base.toml` and run `base sync`"
            )),
        };
    }
    if branch == default_branch {
        DoctorCheck {
            id: "git-branch",
            category: "project",
            status: DoctorStatus::Warn,
            summary: format!(
                "on default branch `{branch}` (`never-push-default-branch` blocks direct pushes)"
            ),
            hint: Some("switch to a feature branch before making changes".to_owned()),
        }
    } else {
        DoctorCheck {
            id: "git-branch",
            category: "project",
            status: DoctorStatus::Pass,
            summary: format!("working on branch `{branch}` (default: `{default_branch}`)"),
            hint: None,
        }
    }
}

fn hook_path_for_target(target: Target) -> Option<&'static str> {
    match target {
        Target::Claude => Some(".claude/settings.json"),
        Target::Codex => Some(".codex/hooks.json"),
        Target::Copilot => Some(".github/hooks/base.json"),
        Target::Cursor => Some(".cursor/hooks.json"),
        Target::Gemini => Some(".gemini/settings.json"),
        Target::Antigravity => Some(".agents/hooks.json"),
        // DSH is a runtime adapter with no harness-native hook surface.
        Target::Dsh => None,
    }
}

fn read_raw_requires_base(root: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(Config::path(root)).ok()?;
    let val: toml::Value = toml::from_str(&raw).ok()?;
    val.get("requires-base")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
}

fn check_security_and_hooks(root: &Path, config: &Config, canon: Option<&Canon>) -> DoctorCheck {
    let expected_hooks: Vec<&'static str> =
        match canon.and_then(|c| crate::render::render(c, config).ok()) {
            Some(rendered) => config
                .targets
                .iter()
                .filter_map(|&target| {
                    let rel = hook_path_for_target(target)?;
                    rendered.contains_key(rel).then_some(rel)
                })
                .collect(),
            None => Vec::new(),
        };
    let mut missing_hooks = Vec::new();
    for rel in &expected_hooks {
        if !root.join(rel).is_file() {
            missing_hooks.push(*rel);
        }
    }
    if !missing_hooks.is_empty() {
        return DoctorCheck {
            id: "security-and-hooks",
            category: "project",
            status: DoctorStatus::Fail,
            summary: format!(
                "missing generated hook surface(s): {}",
                missing_hooks.join(", ")
            ),
            hint: Some("run `base sync` or `base doctor --fix`".to_owned()),
        };
    }

    let sec = &config.security;
    let total_rules = sec.protected_paths.len()
        + sec.deny_read_paths.len()
        + sec.deny_commands.len()
        + sec.mcp.len()
        + usize::from(sec.sandbox.is_some());
    if total_rules == 0 {
        DoctorCheck {
            id: "security-and-hooks",
            category: "project",
            status: DoctorStatus::Warn,
            summary: format!(
                "{} active hook surface(s) present, but no declarative `[security]` rules configured",
                expected_hooks.len()
            ),
            hint: Some(
                "add `[security]` rules (`deny-read-paths = [\".env\", \".env.*\"]`, `deny-commands`, etc.) in `.base/base.toml`".to_owned(),
            ),
        }
    } else {
        DoctorCheck {
            id: "security-and-hooks",
            category: "project",
            status: DoctorStatus::Pass,
            summary: format!(
                "{} active hook surface(s) ready; [security]: {} protected-paths, {} deny-read-paths, {} deny-commands, {} mcp policy(s)",
                expected_hooks.len(),
                sec.protected_paths.len(),
                sec.deny_read_paths.len(),
                sec.deny_commands.len(),
                sec.mcp.len()
            ),
            hint: None,
        }
    }
}
