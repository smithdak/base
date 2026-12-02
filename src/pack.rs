use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::attest::{
    DSSE_PAYLOAD_TYPE, DsseEnvelope, IN_TOTO_STATEMENT_TYPE, PACK_PREDICATE_TYPE, TrustedKey,
    key_id_for_verifying_key, sign_dsse_json, verify_dsse_envelope,
};
use crate::canon::{Canon, split_frontmatter};
use crate::config::{PackRecord, validate_id};
use crate::integrity::digest;

const CANON_ROOTS: &[&str] = &[
    "agents",
    "knowledge",
    "pipelines",
    "policies",
    "rules",
    "skills",
    "verifiers",
];

pub const PACK_SIGNATURE_FILE: &str = "pack.dsse.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct PackCapabilities {
    #[serde(default)]
    pub hooks: bool,
    #[serde(default)]
    pub verifiers: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    #[serde(default)]
    pub network: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    pub id: String,
    pub version: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<PackCapabilities>,
    /// `base.pack/v2` when present; absent means a legacy v1 manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(
        rename = "requires-base",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub requires_base: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<PackDependency>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<PackProvenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackDependency {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackProvenance {
    pub source: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub commit: String,
}

pub const PACK_SCHEMA_V2: &str = "base.pack/v2";

#[derive(Debug, Clone, Serialize)]
pub struct SignedPackInfo {
    pub pack: String,
    pub version: String,
    pub key_id: String,
    pub signature_path: String,
    pub tree_digest: String,
    pub files_signed: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum PackSignatureStatus {
    Unsigned,
    UnverifiedNoKey {
        key_id: String,
    },
    Verified {
        key_id: String,
        envelope_sha256: String,
    },
}

pub fn installed_root(project_root: &Path, id: &str) -> PathBuf {
    project_root.join(".base").join("packs").join(id)
}

pub fn library_root(base_home: &Path, id: &str) -> PathBuf {
    base_home.join("canon").join("packs").join(id)
}

pub fn read_manifest(root: &Path) -> Result<PackManifest> {
    let path = root.join("pack.md");
    let source = crate::integrity::read_to_string_no_link(&path)
        .with_context(|| format!("cannot read pack manifest {}", path.display()))?;
    let (frontmatter, _) = split_frontmatter(&source)
        .with_context(|| format!("invalid pack manifest {}", path.display()))?;
    let manifest: PackManifest = serde_yaml::from_str(frontmatter)
        .with_context(|| format!("invalid pack manifest YAML in {}", path.display()))?;
    validate_id(&manifest.id, "pack")?;
    semver::Version::parse(&manifest.version)
        .with_context(|| format!("pack `{}` has invalid semantic version", manifest.id))?;
    if manifest.description.trim().is_empty() {
        bail!("pack `{}` description cannot be empty", manifest.id);
    }
    if let Some(schema) = &manifest.schema
        && schema != PACK_SCHEMA_V2
    {
        bail!(
            "pack `{}` schema must be `{PACK_SCHEMA_V2}`, got `{schema}`",
            manifest.id
        );
    }
    if let Some(requirement) = &manifest.requires_base {
        semver::VersionReq::parse(requirement).with_context(|| {
            format!(
                "pack `{}` has invalid requires-base requirement `{requirement}`",
                manifest.id
            )
        })?;
    }
    for dependency in &manifest.dependencies {
        validate_id(&dependency.id, "pack dependency")?;
        semver::VersionReq::parse(&dependency.version).with_context(|| {
            format!(
                "pack `{}` dependency `{}` has invalid version requirement `{}`",
                manifest.id, dependency.id, dependency.version
            )
        })?;
    }
    if let Some(provenance) = &manifest.provenance {
        for (field, value) in [
            ("source", &provenance.source),
            ("ref", &provenance.reference),
            ("commit", &provenance.commit),
        ] {
            if value.trim().is_empty() {
                bail!("pack `{}` provenance.{field} cannot be empty", manifest.id);
            }
        }
    }
    if let Some(checksum) = &manifest.checksum {
        let hex = checksum.strip_prefix("sha256:").unwrap_or_default();
        if hex.len() != 64 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            bail!(
                "pack `{}` checksum must be `sha256:<64 hex>`, got `{checksum}`",
                manifest.id
            );
        }
    }
    Ok(manifest)
}

/// Fail when a pack's declared `requires-base` excludes the running binary.
pub fn ensure_runtime_compatible(manifest: &PackManifest) -> Result<()> {
    let Some(requirement) = &manifest.requires_base else {
        return Ok(());
    };
    let requirement = semver::VersionReq::parse(requirement)
        .with_context(|| format!("pack `{}` has invalid requires-base", manifest.id))?;
    let runtime = semver::Version::parse(env!("CARGO_PKG_VERSION"))
        .expect("Cargo package version is valid semver");
    if !requirement.matches(&runtime) {
        bail!(
            "pack `{}` requires Base `{requirement}`, but this runtime is {runtime}; upgrade Base or use a compatible pack version",
            manifest.id
        );
    }
    Ok(())
}

/// Canonical checksum over the pack tree: sorted repo-relative paths and file digests. The
/// manifest's own `checksum:` line and the detached signature are excluded.
pub fn tree_checksum(root: &Path) -> Result<String> {
    let files = collect_files(root)?;
    let mut listing = String::new();
    for (relative, bytes) in &files {
        if relative == PACK_SIGNATURE_FILE {
            continue;
        }
        let content = if relative == "pack.md" {
            strip_checksum_line(bytes)?
        } else {
            bytes.clone()
        };
        listing.push_str(relative);
        listing.push('\0');
        listing.push_str(&digest(&content));
        listing.push('\n');
    }
    Ok(format!("sha256:{}", digest(listing.as_bytes())))
}

fn strip_checksum_line(bytes: &[u8]) -> Result<Vec<u8>> {
    let text = std::str::from_utf8(bytes).context("pack.md is not UTF-8")?;
    let mut output = String::with_capacity(text.len());
    for line in text.lines() {
        if line.starts_with("checksum:") {
            continue;
        }
        output.push_str(line);
        output.push('\n');
    }
    Ok(output.into_bytes())
}

/// Upgrade a legacy manifest to `base.pack/v2` (adding missing fields), then seal it. Idempotent.
pub fn upgrade_manifest_v2(root: &Path) -> Result<String> {
    let path = root.join("pack.md");
    let source = crate::integrity::read_to_string_no_link(&path)
        .with_context(|| format!("cannot read pack manifest {}", path.display()))?;
    let (frontmatter, body) = split_frontmatter(&source)
        .with_context(|| format!("invalid pack manifest {}", path.display()))?;
    let mut lines: Vec<String> = frontmatter.lines().map(str::to_owned).collect();
    let present = |prefix: &str| {
        lines
            .iter()
            .any(|line| line.trim_start().starts_with(prefix))
    };
    let mut additions = Vec::new();
    if !present("schema:") {
        additions.push(format!("schema: {PACK_SCHEMA_V2}"));
    }
    if !present("requires-base:") {
        additions.push("requires-base: \">=3.0.0, <4.0.0\"".to_owned());
    }
    if !present("dependencies:") {
        additions.push("dependencies: []".to_owned());
    }
    if !additions.is_empty() {
        additions.extend(lines);
        lines = additions;
    }
    let rewritten = format!("---\n{}\n---\n{}", lines.join("\n"), body);
    fs::write(&path, rewritten).with_context(|| format!("cannot write {}", path.display()))?;
    seal_manifest(root)
}

/// Write (or replace) the `checksum:` line in `pack.md` and return the sealed value.
pub fn seal_manifest(root: &Path) -> Result<String> {
    let path = root.join("pack.md");
    // Validate the whole tree first: a path error after the checksum-stripping write would leave a
    // previously sealed pack unsealed.
    collect_files(root)?;
    let source = crate::integrity::read_to_string_no_link(&path)
        .with_context(|| format!("cannot read pack manifest {}", path.display()))?;
    let (frontmatter, body) = split_frontmatter(&source)
        .with_context(|| format!("invalid pack manifest {}", path.display()))?;
    let lines: Vec<&str> = frontmatter
        .lines()
        .filter(|line| !line.starts_with("checksum:"))
        .collect();

    // Normalize first, then hash the normalized bytes, then append the checksum. Hashing before the
    // rewrite would seal a document that no longer exists on disk.
    let unsealed = format!("---\n{}\n---\n{}", lines.join("\n"), body);
    fs::write(&path, &unsealed).with_context(|| format!("cannot write {}", path.display()))?;
    let checksum = tree_checksum(root)?;

    let sealed = format!(
        "---\n{}\nchecksum: {checksum}\n---\n{}",
        lines.join("\n"),
        body
    );
    fs::write(&path, sealed).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(checksum)
}

/// Inspect a pack's parsed canon to derive the commands, hooks, and verifiers it actually requests.
pub fn observe_capabilities(canon: &Canon) -> PackCapabilities {
    let mut commands = BTreeSet::new();
    for policy in canon.policies.values() {
        if let Some(cmd) = policy.meta.command.first() {
            commands.insert(cmd.clone());
        }
    }
    for verifier in canon.verifiers.values() {
        for check in &verifier.meta.checks {
            if let Some(cmd) = check.run.first() {
                commands.insert(cmd.clone());
            }
        }
    }
    PackCapabilities {
        hooks: !canon.policies.is_empty(),
        verifiers: !canon.verifiers.is_empty(),
        commands: commands.into_iter().collect(),
        network: false,
    }
}

/// Verify that if `pack.md` declares a `capabilities` manifest, every observed hook, verifier,
/// and executable command is explicitly accounted for.
pub fn validate_capabilities(manifest: &PackManifest, observed: &PackCapabilities) -> Result<()> {
    let Some(declared) = &manifest.capabilities else {
        return Ok(());
    };
    if observed.hooks && !declared.hooks {
        bail!(
            "pack `{}` declares `capabilities.hooks: false` but contains lifecycle policies",
            manifest.id
        );
    }
    if observed.verifiers && !declared.verifiers {
        bail!(
            "pack `{}` declares `capabilities.verifiers: false` but contains verifier suites",
            manifest.id
        );
    }
    for cmd in &observed.commands {
        if !declared.commands.iter().any(|c| c == cmd) {
            bail!(
                "pack `{}` invokes undeclared executable `{cmd}`; add `{cmd}` to `capabilities.commands` in `pack.md`",
                manifest.id
            );
        }
    }
    Ok(())
}

pub fn pack_tree_digest(files: &BTreeMap<String, String>) -> String {
    let mut canonical = String::from("base-pack-v2\n");
    for (path, hash) in files {
        canonical.push_str(path);
        canonical.push('\t');
        canonical.push_str(hash);
        canonical.push('\n');
    }
    digest(canonical.as_bytes())
}

pub fn sign_pack(root: &Path, signing_key: &SigningKey) -> Result<SignedPackInfo> {
    let manifest = read_manifest(root)?;
    let canon = Canon::load_pack_dir(root, &manifest.id).with_context(|| {
        format!(
            "pack `{}` failed canonical validation before signing",
            manifest.id
        )
    })?;
    let observed = observe_capabilities(&canon);
    validate_capabilities(&manifest, &observed)?;
    let files = collect_hashes(root)?;
    let tree_digest = pack_tree_digest(&files);
    let statement = serde_json::json!({
        "_type": IN_TOTO_STATEMENT_TYPE,
        "subject": [{
            "name": format!("pack/{}@{}", manifest.id, manifest.version),
            "digest": { "sha256": tree_digest }
        }],
        "predicateType": PACK_PREDICATE_TYPE,
        "predicate": {
            "id": manifest.id,
            "version": manifest.version,
            "description": manifest.description,
            "capabilities": observed,
            "files": files
        }
    });
    let envelope = sign_dsse_json(signing_key, DSSE_PAYLOAD_TYPE, &statement)?;
    let sig_path = root.join(PACK_SIGNATURE_FILE);
    if let Ok(meta) = fs::symlink_metadata(&sig_path)
        && crate::integrity::is_link_or_reparse_point(&meta)
    {
        bail!(
            "refusing to overwrite symlink/reparse point {}",
            sig_path.display()
        );
    }
    let mut encoded = serde_json::to_string_pretty(&envelope)?;
    encoded.push('\n');
    fs::write(&sig_path, encoded.as_bytes())
        .with_context(|| format!("cannot write {}", sig_path.display()))?;
    let key_id = key_id_for_verifying_key(&signing_key.verifying_key());
    Ok(SignedPackInfo {
        pack: manifest.id,
        version: manifest.version,
        key_id,
        signature_path: sig_path.display().to_string().replace('\\', "/"),
        tree_digest,
        files_signed: files.len(),
    })
}

pub fn verify_pack_signature(
    root: &Path,
    trusted_keys: &[TrustedKey],
) -> Result<PackSignatureStatus> {
    let sig_path = root.join(PACK_SIGNATURE_FILE);
    match fs::symlink_metadata(&sig_path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(PackSignatureStatus::Unsigned);
        }
        Err(err) => {
            return Err(err).with_context(|| format!("cannot stat {}", sig_path.display()));
        }
        Ok(meta) => {
            if crate::integrity::is_link_or_reparse_point(&meta) {
                bail!(
                    "pack signature {} traverses a symlink or reparse point",
                    sig_path.display()
                );
            }
            if !meta.is_file() {
                bail!(
                    "pack signature {} is not a regular file",
                    sig_path.display()
                );
            }
        }
    }

    let raw = crate::integrity::read_to_string_no_link(&sig_path)?;
    let envelope_sha256 = digest(raw.as_bytes());
    let envelope: DsseEnvelope = serde_json::from_str(&raw)
        .with_context(|| format!("invalid DSSE JSON in {}", sig_path.display()))?;

    let manifest = read_manifest(root)?;
    let actual_files = collect_hashes(root)?;
    let actual_tree = pack_tree_digest(&actual_files);

    let (verified_key_id, payload_bytes) = if trusted_keys.is_empty() {
        let first_sig = envelope.signatures.first().ok_or_else(|| {
            anyhow::anyhow!(
                "pack.dsse.json for `{}` contains no signatures",
                manifest.id
            )
        })?;
        if first_sig.sig.trim().is_empty() || first_sig.keyid.trim().is_empty() {
            bail!(
                "pack.dsse.json for `{}` contains malformed signature metadata (empty keyid or sig)",
                manifest.id
            );
        }
        let bytes = B64
            .decode(envelope.payload.trim())
            .context("invalid base64 payload in pack.dsse.json")?;
        (first_sig.keyid.trim().to_owned(), bytes)
    } else {
        verify_dsse_envelope(&envelope, trusted_keys)
            .with_context(|| format!("pack `{}` DSSE signature verification failed", manifest.id))?
    };

    let stmt: serde_json::Value = serde_json::from_slice(&payload_bytes)
        .context("invalid in-toto Statement JSON inside pack.dsse.json")?;
    if stmt
        .get("predicateType")
        .and_then(serde_json::Value::as_str)
        != Some(PACK_PREDICATE_TYPE)
    {
        bail!("pack.dsse.json has unexpected predicateType");
    }
    let pred = stmt
        .get("predicate")
        .context("pack.dsse.json missing predicate")?;
    if pred.get("id").and_then(serde_json::Value::as_str) != Some(manifest.id.as_str())
        || pred.get("version").and_then(serde_json::Value::as_str)
            != Some(manifest.version.as_str())
    {
        bail!(
            "pack.dsse.json manifest identity does not match `{}@{}`",
            manifest.id,
            manifest.version
        );
    }
    let signed_files: BTreeMap<String, String> = serde_json::from_value(
        pred.get("files")
            .cloned()
            .context("pack.dsse.json missing predicate.files")?,
    )
    .context("invalid predicate.files in pack.dsse.json")?;
    if signed_files != actual_files {
        bail!(
            "pack `{}` files do not match signed manifest in pack.dsse.json (pack was modified after signing)",
            manifest.id
        );
    }
    let signed_tree = stmt
        .get("subject")
        .and_then(serde_json::Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|s| s.get("digest"))
        .and_then(|d| d.get("sha256"))
        .and_then(serde_json::Value::as_str);
    if signed_tree != Some(actual_tree.as_str()) {
        bail!(
            "pack `{}` tree digest mismatch in pack.dsse.json",
            manifest.id
        );
    }

    let key_id = verified_key_id;
    if trusted_keys.is_empty() {
        Ok(PackSignatureStatus::UnverifiedNoKey { key_id })
    } else {
        Ok(PackSignatureStatus::Verified {
            key_id,
            envelope_sha256,
        })
    }
}

pub fn build_record(root: &Path) -> Result<PackRecord> {
    let manifest = read_manifest(root)?;
    let files = collect_hashes(root)?;
    Ok(PackRecord {
        id: manifest.id,
        version: manifest.version,
        description: manifest.description,
        source: None,
        git_ref: None,
        signer_key_id: None,
        signature: None,
        files,
    })
}

pub fn collect_files(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let root_meta = fs::symlink_metadata(root)
        .with_context(|| format!("pack directory does not exist: {}", root.display()))?;
    if crate::integrity::is_link_or_reparse_point(&root_meta) {
        bail!(
            "pack directory traverses a symlink or reparse point: {}",
            root.display()
        );
    }
    if !root_meta.is_dir() {
        bail!("pack directory does not exist: {}", root.display());
    }
    let mut files = BTreeMap::new();
    let mut portable_paths = BTreeMap::<String, String>::new();
    for entry in WalkDir::new(root).follow_links(false).min_depth(1) {
        let entry = entry.with_context(|| format!("cannot walk pack {}", root.display()))?;
        let entry_meta = fs::symlink_metadata(entry.path())
            .with_context(|| format!("cannot stat pack entry {}", entry.path().display()))?;
        if crate::integrity::is_link_or_reparse_point(&entry_meta) {
            bail!(
                "pack contains symlink or reparse point {}",
                entry.path().display()
            );
        }
        if !entry_meta.is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .expect("pack entry is below root")
            .to_string_lossy()
            .replace('\\', "/");
        if relative == PACK_SIGNATURE_FILE {
            continue;
        }
        validate_pack_path(&relative)?;
        let normalized = relative.to_ascii_lowercase();
        if let Some(existing) = portable_paths.insert(normalized, relative.clone()) {
            bail!(
                "pack contains case-colliding paths `{existing}` and `{relative}`; paths must be portable to case-insensitive filesystems"
            );
        }
        let content = fs::read(entry.path())
            .with_context(|| format!("cannot read pack file {}", entry.path().display()))?;
        files.insert(relative, content);
    }
    if !files.contains_key("pack.md") {
        bail!("pack at {} has no pack.md manifest", root.display());
    }
    if files.len() == 1 {
        bail!("pack at {} has no canonical content", root.display());
    }
    Ok(files)
}

pub fn collect_hashes(root: &Path) -> Result<BTreeMap<String, String>> {
    Ok(collect_files(root)?
        .into_iter()
        .map(|(path, content)| (path, digest(&content)))
        .collect())
}

pub fn verify_installed(project_root: &Path, record: &PackRecord) -> Result<()> {
    let pack_rel = format!(".base/packs/{}", record.id);
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, &pack_rel)?
    {
        bail!("installed pack path `{at}` traverses a symlink or reparse point");
    }
    let root = installed_root(project_root, &record.id);
    let manifest = read_manifest(&root)?;
    if manifest.id != record.id || manifest.version != record.version {
        bail!(
            "adopted pack `{}` manifest differs from recorded pack metadata (manifest {} {}, recorded {} {}); re-adopt or restore the recorded files",
            record.id,
            manifest.id,
            manifest.version,
            record.id,
            record.version
        );
    }
    let actual = collect_hashes(&root)?;
    if actual == record.files {
        return Ok(());
    }
    let mut drift = Vec::new();
    for (path, expected) in &record.files {
        match actual.get(path) {
            None => drift.push(format!("missing {path}")),
            Some(found) if found != expected => drift.push(format!("changed {path}")),
            Some(_) => {}
        }
    }
    for path in actual.keys() {
        if !record.files.contains_key(path) {
            drift.push(format!("untracked {path}"));
        }
    }
    bail!(
        "adopted pack `{}` was modified locally: {}; put project changes in .base/canon/ overrides or restore the pack",
        record.id,
        drift.join(", ")
    )
}

fn validate_pack_path(relative: &str) -> Result<()> {
    crate::integrity::validate_relative_path(relative, "pack file path")?;
    if relative.split('/').any(|component| {
        component.eq_ignore_ascii_case(".git") || component.eq_ignore_ascii_case("git~1")
    }) {
        bail!("pack file path `{relative}` cannot contain reserved `.git` metadata directories");
    }
    if relative == "pack.md" {
        return Ok(());
    }
    let top = relative.split('/').next().unwrap_or_default();
    if !CANON_ROOTS.contains(&top) {
        bail!(
            "unsupported pack path `{relative}`; top-level content must be pack.md or one of {}",
            CANON_ROOTS.join(", ")
        );
    }
    let extension = Path::new(relative)
        .extension()
        .and_then(|value| value.to_str());
    if top != "skills" && extension != Some("md") {
        bail!("pack canonical file `{relative}` must be Markdown");
    }
    Ok(())
}
