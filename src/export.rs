//! Deterministic projection of composed canon for runtime adapters.
//!
//! Implements `base.canon-export/v1` from `docs/v3/CONTRACT.md` §1. The payload is a pure function
//! of the repository's intent, lockfile, and composed canon: identical inputs produce identical
//! bytes unless `--stamp` is passed, which adds a non-hashed `generated_at` field.
//!
//! Object keys serialize in sorted order because `serde_json::Map` is a `BTreeMap` unless the
//! `preserve_order` feature is enabled. Do not enable that feature: the RFC 8785 JCS digest below
//! depends on sorted keys.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};

use crate::canon::{Canon, Layer, Source, split_frontmatter};
use crate::capability::{McpSurface, RuleScopingSupport, SandboxSupport, adapter_profile};
use crate::config::{Config, Target};
use crate::integrity::digest;

pub const SCHEMA: &str = "base.canon-export/v1";

#[derive(Debug, Serialize)]
pub struct Export {
    pub schema: &'static str,
    pub config_digest: String,
    pub definitions: Vec<Definition>,
    pub targets: BTreeMap<String, TargetExport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generated_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Definition {
    pub kind: &'static str,
    pub id: String,
    pub source_tier: String,
    pub body_path: String,
    pub frontmatter: Value,
    pub resources: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct TargetExport {
    pub class: &'static str,
    pub surfaces: BTreeMap<&'static str, &'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub target: Option<Target>,
    pub include_global: bool,
    pub stamp: bool,
}

pub fn build(
    project_root: &Path,
    config: &Config,
    canon: &Canon,
    options: Options,
) -> Result<Export> {
    let mut definitions = Vec::new();

    for (id, rule) in &canon.rules {
        push(
            &mut definitions,
            project_root,
            options,
            "rule",
            id,
            &rule.source,
            Vec::new(),
        )?;
    }
    for (id, agent) in &canon.agents {
        push(
            &mut definitions,
            project_root,
            options,
            "agent",
            id,
            &agent.source,
            Vec::new(),
        )?;
    }
    for (id, skill) in &canon.skills {
        push(
            &mut definitions,
            project_root,
            options,
            "skill",
            id,
            &skill.source,
            skill.resources.keys().cloned().collect(),
        )?;
    }
    for (id, stage) in &canon.stages {
        push(
            &mut definitions,
            project_root,
            options,
            "stage",
            id,
            &stage.source,
            Vec::new(),
        )?;
    }
    for (id, pipeline) in &canon.pipelines {
        push(
            &mut definitions,
            project_root,
            options,
            "pipeline",
            id,
            &pipeline.source,
            Vec::new(),
        )?;
    }
    for (id, policy) in &canon.policies {
        push(
            &mut definitions,
            project_root,
            options,
            "policy",
            id,
            &policy.source,
            Vec::new(),
        )?;
    }
    for (id, verifier) in &canon.verifiers {
        push(
            &mut definitions,
            project_root,
            options,
            "verifier",
            id,
            &verifier.source,
            Vec::new(),
        )?;
    }
    for (path, knowledge) in &canon.knowledge {
        push(
            &mut definitions,
            project_root,
            options,
            "knowledge",
            path,
            &knowledge.source,
            Vec::new(),
        )?;
    }

    definitions.sort_by(|left, right| {
        left.kind
            .cmp(right.kind)
            .then_with(|| left.id.cmp(&right.id))
    });

    let mut targets = BTreeMap::new();
    for target in &config.targets {
        if let Some(selected) = options.target
            && *target != selected
        {
            continue;
        }
        targets.insert(target.to_string(), target_export(*target));
    }
    if let Some(selected) = options.target
        && targets.is_empty()
    {
        bail!("target `{selected}` is not active in .base/base.toml");
    }

    Ok(Export {
        schema: SCHEMA,
        config_digest: config_digest(project_root)?,
        definitions,
        targets,
        generated_at: options.stamp.then(|| {
            chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.3fZ")
                .to_string()
        }),
    })
}

fn push(
    definitions: &mut Vec<Definition>,
    project_root: &Path,
    options: Options,
    kind: &'static str,
    id: &str,
    source: &Source,
    resources: Vec<String>,
) -> Result<()> {
    if !options.include_global && !source.repo_resident() {
        return Ok(());
    }
    definitions.push(Definition {
        kind,
        id: id.to_owned(),
        source_tier: source_tier(source),
        body_path: body_path(project_root, source)?,
        frontmatter: frontmatter(source, kind)?,
        resources,
    });
    Ok(())
}

fn source_tier(source: &Source) -> String {
    match source.layer {
        Layer::Project => "project".to_owned(),
        Layer::Pack => format!("pack:{}", source.pack.as_deref().unwrap_or("unknown")),
        Layer::Global => "global".to_owned(),
    }
}

fn body_path(project_root: &Path, source: &Source) -> Result<String> {
    if source.repo_resident() {
        let relative = source.path.strip_prefix(project_root).with_context(|| {
            format!(
                "canon source {} is outside the project root {}",
                source.path.display(),
                project_root.display()
            )
        })?;
        return Ok(relative.to_string_lossy().replace('\\', "/"));
    }
    let canon_root = crate::base_home()?.join("canon");
    let relative = source
        .path
        .strip_prefix(&canon_root)
        .unwrap_or(&source.path);
    Ok(format!(
        "<global>/canon/{}",
        relative.to_string_lossy().replace('\\', "/")
    ))
}

fn frontmatter(source: &Source, kind: &str) -> Result<Value> {
    let text = fs::read_to_string(&source.path)
        .with_context(|| format!("cannot read {}", source.path.display()))?;
    match split_frontmatter(&text) {
        Ok((raw, _body)) if !raw.trim().is_empty() => serde_yaml::from_str(raw)
            .with_context(|| format!("invalid frontmatter in {}", source.path.display())),
        Ok(_empty) => Ok(json!({})),
        // Knowledge documents are plain Markdown and carry no frontmatter.
        Err(_) if kind == "knowledge" => Ok(json!({})),
        Err(error) => {
            Err(error).with_context(|| format!("invalid document {}", source.path.display()))
        }
    }
}

fn config_digest(project_root: &Path) -> Result<String> {
    let intent_path = project_root.join(".base/base.toml");
    let lock_path = project_root.join(".base/base.lock");
    let intent =
        fs::read(&intent_path).with_context(|| format!("cannot read {}", intent_path.display()))?;
    let lock =
        fs::read(&lock_path).with_context(|| format!("cannot read {}", lock_path.display()))?;
    // JCS for this payload reduces to sorted keys with no insignificant whitespace.
    let payload = json!({"intent": digest(&intent), "lock": digest(&lock)});
    let canonical = serde_json::to_vec(&payload).context("cannot canonicalize config digest")?;
    Ok(format!("sha256:{}", digest(&canonical)))
}

fn target_export(target: Target) -> TargetExport {
    let profile = adapter_profile(target);
    let mut surfaces = BTreeMap::new();
    surfaces.insert("root-instructions", "native");
    surfaces.insert(
        "path-scoped-rules",
        match profile.rule_scoping {
            RuleScopingSupport::NativePathScoped => "native",
            RuleScopingSupport::AdvisoryInline => "advisory",
        },
    );
    surfaces.insert(
        "agents",
        if matches!(target, Target::Antigravity | Target::Dsh) {
            "advisory"
        } else {
            "native"
        },
    );
    surfaces.insert("skills", "native");
    surfaces.insert("pipelines", "native");
    surfaces.insert(
        "mcp",
        if matches!(profile.mcp_surface, McpSurface::AdvisoryOnly) {
            "advisory"
        } else {
            "native"
        },
    );
    surfaces.insert(
        "sandbox",
        match profile.sandbox_support {
            SandboxSupport::NativeSettings | SandboxSupport::NativeConfigToml => "native",
            SandboxSupport::AdvisoryOnly => "advisory",
        },
    );
    TargetExport {
        class: if matches!(target, Target::Dsh) {
            "runtime"
        } else {
            "render"
        },
        surfaces,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_export_reports_class_and_surfaces() {
        let export = target_export(Target::Cursor);
        assert_eq!(export.class, "render");
        assert_eq!(export.surfaces.get("sandbox"), Some(&"advisory"));
        assert_eq!(export.surfaces.get("skills"), Some(&"native"));
    }

    #[test]
    fn dsh_exports_as_runtime_with_advisory_fallback_surfaces() {
        let export = target_export(Target::Dsh);
        assert_eq!(export.class, "runtime");
        assert_eq!(export.surfaces.get("agents"), Some(&"advisory"));
        assert_eq!(export.surfaces.get("skills"), Some(&"native"));
        assert_eq!(export.surfaces.get("mcp"), Some(&"advisory"));
    }
}
