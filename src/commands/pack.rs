use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::attest::{load_public_keys, load_secret_key};
use crate::base_home;
use crate::canon::Canon;
use crate::cli::{PackArgs, PackCommand};
use crate::config::validate_id;
use crate::lock::{LockMode, RepositoryLock};
use crate::pack::{self, PackCapabilities, PackSignatureStatus};

use super::print_json;

pub fn run(args: PackArgs, json: bool) -> Result<()> {
    match args.command {
        PackCommand::New { id } => new(&id, json),
        PackCommand::Check {
            path,
            public_keys,
            require_signed,
        } => check(&path, &public_keys, require_signed, json),
        PackCommand::Sign { path, key_file } => sign(&path, key_file.as_deref(), json),
        PackCommand::Seal { path, to_v2 } => seal(&path, to_v2, json),
    }
}

fn seal(path: &Path, to_v2: bool, json: bool) -> Result<()> {
    let checksum = if to_v2 {
        pack::upgrade_manifest_v2(path)?
    } else {
        pack::seal_manifest(path)?
    };
    if json {
        return print_json(&serde_json::json!({
            "schema": "base.pack.seal/v1",
            "pack": path.display().to_string().replace('\\', "/"),
            "checksum": checksum,
            "upgraded_to_v2": to_v2,
        }));
    }
    println!(
        "{} pack at {} with {checksum}",
        if to_v2 {
            "upgraded and sealed"
        } else {
            "sealed"
        },
        path.display()
    );
    Ok(())
}

#[derive(Debug, Serialize)]
struct NewReport {
    pack: String,
    root: String,
    files: Vec<String>,
    next_steps: Vec<String>,
}

fn new(id: &str, json: bool) -> Result<()> {
    validate_id(id, "pack")?;
    let home = base_home()?;
    let _lock = RepositoryLock::global(&home, LockMode::Exclusive)?;
    let destination = pack::library_root(&home, id);
    if destination.exists() {
        bail!(
            "pack `{id}` already exists at {}; choose another id or edit it in place",
            destination.display()
        );
    }

    let files = scaffold(id);
    let staged = destination.with_file_name(format!(
        ".base-new-{id}-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    if let Err(error) = write_tree(&staged, &files) {
        let _ = fs::remove_dir_all(&staged);
        return Err(error);
    }
    pack::seal_manifest(&staged)?;
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create pack library {}", parent.display()))?;
    }
    fs::rename(&staged, &destination).with_context(|| {
        format!(
            "cannot install scaffolded pack at {}",
            destination.display()
        )
    })?;

    let report =
        NewReport {
            pack: id.to_owned(),
            root: destination.display().to_string().replace('\\', "/"),
            files: files.keys().cloned().collect(),
            next_steps: vec![
            "author canonical definitions under the kind folders (authored rewrites, not copies)"
                .to_owned(),
            format!("validate with `base pack check {}`", report_root(&destination)),
            format!(
                "optionally sign with `base pack sign {} --key-file <KEY>`",
                report_root(&destination)
            ),
            "then `base adopt` the pack into a project".to_owned(),
        ],
        };
    if json {
        print_json(&report)
    } else {
        println!("scaffolded pack `{}` at {}", report.pack, report.root);
        for step in &report.next_steps {
            println!("  - {step}");
        }
        Ok(())
    }
}

fn report_root(destination: &Path) -> String {
    destination.display().to_string().replace('\\', "/")
}

fn scaffold(id: &str) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    files.insert(
        "pack.md".to_owned(),
        format!(
            "---\nschema: base.pack/v2\nid: {id}\nversion: 0.1.0\ndescription: TODO one-line description of the {id} pack.\nrequires-base: \">=3.0.0, <4.0.0\"\ncapabilities:\n  hooks: false\n  verifiers: false\n  commands: []\n  network: false\ndependencies: []\n---\n\n# {id} pack\n\nTODO: inventory, provenance, and adoption notes.\n\nAuthor canonical definitions under `rules/`, `agents/`, `skills/`, `pipelines/`,\n`policies/`, `verifiers/`, and `knowledge/`. Keep this pack immutable per version.\n"
        ),
    );
    files.insert(
        "knowledge/overview.md".to_owned(),
        format!("# {id} overview\n\nTODO: what this pack encodes and where it came from.\n"),
    );
    files
}

fn write_tree(root: &Path, files: &BTreeMap<String, String>) -> Result<()> {
    for kind in [
        "rules",
        "agents",
        "skills",
        "pipelines",
        "pipelines/stages",
        "policies",
        "verifiers",
        "knowledge",
    ] {
        let dir = root.join(kind.replace('/', std::path::MAIN_SEPARATOR_STR));
        fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    for (relative, content) in files {
        let path = root.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        fs::write(&path, content).with_context(|| format!("cannot write {}", path.display()))?;
    }
    Ok(())
}

#[derive(Debug, Serialize)]
struct CheckReport {
    pack: String,
    version: String,
    schema: Option<String>,
    requires_base: Option<String>,
    dependencies: usize,
    checksum: Option<String>,
    root: String,
    files: usize,
    rules: usize,
    agents: usize,
    skills: usize,
    stages: usize,
    pipelines: usize,
    policies: usize,
    verifiers: usize,
    knowledge: usize,
    capabilities: PackCapabilities,
    signature: PackSignatureStatus,
}

fn check(path: &Path, public_keys: &[String], require_signed: bool, json: bool) -> Result<()> {
    let manifest = pack::read_manifest(path)?;
    pack::ensure_runtime_compatible(&manifest)?;
    let files = pack::collect_files(path)?;
    let canon = Canon::load_pack_dir(path, &manifest.id)
        .with_context(|| format!("pack `{}` has invalid canonical content", manifest.id))?;
    let observed = pack::observe_capabilities(&canon);
    pack::validate_capabilities(&manifest, &observed)?;

    let actual_checksum = pack::tree_checksum(path)?;
    if let Some(expected) = &manifest.checksum {
        if *expected != actual_checksum {
            bail!(
                "pack `{}` checksum mismatch: manifest has {expected}, tree is {actual_checksum}; run `base pack seal {}` if the change is intended",
                manifest.id,
                path.display()
            );
        }
    } else if manifest.schema.is_some() {
        bail!(
            "pack `{}` is schema v2 without a checksum; run `base pack seal {}`",
            manifest.id,
            path.display()
        );
    }

    let trusted = load_public_keys(public_keys)?;
    let signature = pack::verify_pack_signature(path, &trusted)?;
    if require_signed {
        match &signature {
            PackSignatureStatus::Verified { .. } => {}
            PackSignatureStatus::Unsigned => {
                bail!(
                    "pack `{}` is unsigned (missing `pack.dsse.json`, --require-signed is active)",
                    manifest.id
                );
            }
            PackSignatureStatus::UnverifiedNoKey { key_id } => {
                bail!(
                    "pack `{}` is signed by `{key_id}` but no `--public-key` was provided to verify it",
                    manifest.id
                );
            }
        }
    }

    let report = CheckReport {
        pack: manifest.id.clone(),
        version: manifest.version.clone(),
        schema: manifest.schema.clone(),
        requires_base: manifest.requires_base.clone(),
        dependencies: manifest.dependencies.len(),
        checksum: manifest.checksum.clone(),
        root: path.display().to_string().replace('\\', "/"),
        files: files.len(),
        rules: canon.rules.len(),
        agents: canon.agents.len(),
        skills: canon.skills.len(),
        stages: canon.stages.len(),
        pipelines: canon.pipelines.len(),
        policies: canon.policies.len(),
        verifiers: canon.verifiers.len(),
        knowledge: canon.knowledge.len(),
        capabilities: observed,
        signature,
    };
    if json {
        print_json(&report)
    } else {
        println!(
            "pack `{}` version {} is valid ({} files)",
            report.pack, report.version, report.files
        );
        println!(
            "  rules {}, agents {}, skills {}, stages {}, pipelines {}, policies {}, verifiers {}, knowledge {}",
            report.rules,
            report.agents,
            report.skills,
            report.stages,
            report.pipelines,
            report.policies,
            report.verifiers,
            report.knowledge,
        );
        println!(
            "  capabilities: hooks={}, verifiers={}, commands=[{}]",
            report.capabilities.hooks,
            report.capabilities.verifiers,
            report.capabilities.commands.join(", ")
        );
        println!(
            "  schema: {}, requires-base: {}, dependencies: {}, checksum: {}",
            report.schema.as_deref().unwrap_or("v1 (legacy)"),
            report.requires_base.as_deref().unwrap_or("-"),
            report.dependencies,
            report.checksum.as_deref().unwrap_or("-")
        );
        match &report.signature {
            PackSignatureStatus::Unsigned => println!("  signature: unsigned"),
            PackSignatureStatus::UnverifiedNoKey { key_id } => {
                println!("  signature: signed by {key_id} (unverified — pass --public-key)")
            }
            PackSignatureStatus::Verified { key_id, .. } => {
                println!("  signature: verified ({key_id})")
            }
        }
        Ok(())
    }
}

fn sign(path: &Path, key_file: Option<&Path>, json: bool) -> Result<()> {
    let signing_key = load_secret_key(key_file)?;
    let info = pack::sign_pack(path, &signing_key)?;
    if json {
        print_json(&info)
    } else {
        println!(
            "signed pack `{}@{}` ({} files) with {} -> {}",
            info.pack, info.version, info.files_signed, info.key_id, info.signature_path
        );
        Ok(())
    }
}
