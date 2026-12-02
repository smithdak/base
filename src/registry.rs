//! Git-backed registry index and offline verification (W-0071, CONTRACT §5.2).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::attest::{
    DsseEnvelope, DsseSignature, dsse_pae, key_id_for_verifying_key, load_public_keys,
    verify_dsse_envelope,
};
use crate::integrity::digest;

pub const INDEX_SCHEMA: &str = "base.registry/v1";
pub const INDEX_PAYLOAD_TYPE: &str = "application/vnd.base.registry.index.v1+json";
pub const VERIFY_SCHEMA: &str = "base.registry.verify/v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryIndex {
    pub schema: String,
    pub index_version: u64,
    pub updated_at: String,
    pub packs: Vec<IndexPack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexPack {
    pub id: String,
    pub versions: Vec<IndexVersion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexVersion {
    pub version: String,
    pub path: String,
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_base: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexLock {
    pub index_version: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub index_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum IndexSignature {
    Unsigned,
    UnverifiedNoKey { key_id: String },
    Verified { key_id: String },
}

#[derive(Debug, Serialize)]
pub struct VerifyReport {
    pub schema: &'static str,
    pub index_version: u64,
    pub index_sha256: String,
    pub packs: usize,
    pub versions: usize,
    pub signature: IndexSignature,
    pub lock_written: bool,
}

#[derive(Debug, Serialize)]
pub struct VendorReport {
    pub source: String,
    pub commit: Option<String>,
    pub index_sha256: String,
    pub packs: usize,
}

fn index_root(directory: &Path) -> PathBuf {
    directory.join(".base/registry/index")
}

/// Refuse a repo-controlled control-plane path that is a symlink or reparse point.
fn reject_reparse(root: &Path, relative: &str) -> Result<()> {
    if let crate::integrity::RelativePathState::LinkOrReparse(path) =
        crate::integrity::probe_relative_path(root, relative)?
    {
        bail!("refusing to use a symlink/reparse point at {path}");
    }
    Ok(())
}

fn lock_path(directory: &Path) -> PathBuf {
    directory.join(".base/registry/index.lock")
}

pub fn vendor(source: &Path, directory: &Path) -> Result<VendorReport> {
    reject_reparse(directory, ".base/registry")?;
    reject_reparse(directory, ".base/registry/index")?;
    if !source.is_dir() {
        bail!("registry source `{}` is not a directory", source.display());
    }
    let index = source.join("index.json");
    if !index.is_file() {
        bail!("registry source `{}` has no index.json", source.display());
    }
    // Validate the source before touching the previously vendored index: a bad source must not
    // destroy a good one.
    let bytes = fs::read(&index).context("cannot read source index.json")?;
    let parsed: RegistryIndex = serde_json::from_slice(&bytes).context("invalid index.json")?;
    validate_index(&parsed)?;

    let target = index_root(directory);
    if target.exists() {
        fs::remove_dir_all(&target)
            .with_context(|| format!("cannot clear {}", target.display()))?;
    }
    fs::create_dir_all(&target).with_context(|| format!("cannot create {}", target.display()))?;
    for name in ["index.json", "index.json.dsse"] {
        let from = source.join(name);
        if from.is_file() {
            fs::copy(&from, target.join(name))
                .with_context(|| format!("cannot copy {}", from.display()))?;
        }
    }
    let packs = source.join("packs");
    if packs.is_dir() {
        for entry in WalkDir::new(&packs) {
            let entry = entry?;
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = entry.path().strip_prefix(&packs)?;
            let destination = target.join("packs").join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &destination)
                .with_context(|| format!("cannot copy {}", entry.path().display()))?;
        }
    }
    let bytes = fs::read(&index).context("cannot read source index.json")?;
    Ok(VendorReport {
        source: source.display().to_string().replace('\\', "/"),
        commit: git_head(source),
        index_sha256: digest(&bytes),
        packs: parsed.packs.len(),
    })
}

fn git_head(source: &Path) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(source)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn validate_index(index: &RegistryIndex) -> Result<()> {
    if index.schema != INDEX_SCHEMA {
        bail!(
            "index schema must be `{INDEX_SCHEMA}`, got `{}`",
            index.schema
        );
    }
    if index.index_version == 0 {
        bail!("index_version must be at least 1");
    }
    for pack in &index.packs {
        if pack.id.trim().is_empty() || pack.versions.is_empty() {
            bail!("index pack `{}` must declare at least one version", pack.id);
        }
        for version in &pack.versions {
            semver::Version::parse(&version.version).with_context(|| {
                format!(
                    "pack `{}` version `{}` is not semver",
                    pack.id, version.version
                )
            })?;
            if version.path.trim().is_empty() || version.path.starts_with('/') {
                bail!(
                    "pack `{}` version `{}` has an invalid path",
                    pack.id,
                    version.version
                );
            }
            let expected = format!("packs/{}/{}", pack.id, version.version);
            if version.path != expected {
                bail!(
                    "pack `{}` version `{}` path must be `{expected}`, got `{}`",
                    pack.id,
                    version.version,
                    version.path
                );
            }
            let hex = version.digest.strip_prefix("sha256:").unwrap_or_default();
            if hex.len() != 64 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
                bail!(
                    "pack `{}` version `{}` digest must be sha256:<64 hex>",
                    pack.id,
                    version.version
                );
            }
        }
    }
    Ok(())
}

pub fn verify(directory: &Path, public_keys: &[String]) -> Result<VerifyReport> {
    for relative in [
        ".base/registry",
        ".base/registry/index",
        ".base/registry/index.json",
        ".base/registry/index.lock",
    ] {
        reject_reparse(directory, relative)?;
    }
    let root = index_root(directory);
    let index_path = root.join("index.json");
    let bytes = fs::read(&index_path).with_context(|| {
        format!(
            "no vendored index at {}; run `base registry index --from <path>` first",
            index_path.display()
        )
    })?;
    let index: RegistryIndex = serde_json::from_slice(&bytes).context("invalid index.json")?;
    validate_index(&index)?;
    let index_sha256 = digest(&bytes);

    let previous_lock = read_lock(directory)?;
    let mut issues = Vec::new();
    if let Some(lock) = &previous_lock {
        if index.index_version < lock.index_version {
            issues.push(format!(
                "rollback rejected: index_version {} is below the lock's {}",
                index.index_version, lock.index_version
            ));
        } else if index.index_version == lock.index_version && index_sha256 != lock.index_sha256 {
            issues.push(
                "same index_version with different bytes; the index was mutated without a version bump"
                    .to_owned(),
            );
        }
    }

    let current =
        semver::Version::parse(env!("CARGO_PKG_VERSION")).context("base version is not semver")?;
    let mut versions = 0usize;
    for pack in &index.packs {
        for version in &pack.versions {
            versions += 1;
            let dir = root.join(&version.path);
            match crate::pack::tree_checksum(&dir) {
                Ok(actual) if actual == version.digest => {}
                Ok(actual) => issues.push(format!(
                    "pack `{}@{}` digest mismatch: index has {}, tree is {actual}",
                    pack.id, version.version, version.digest
                )),
                Err(error) => issues.push(format!(
                    "pack `{}@{}` cannot be read at {}: {error}",
                    pack.id,
                    version.version,
                    dir.display()
                )),
            }
            // Trust the pack's own manifest, not only the index's copy of the requirement.
            if let Ok(manifest) = crate::pack::read_manifest(&dir)
                && let Some(requirement) = &manifest.requires_base
            {
                match semver::VersionReq::parse(requirement) {
                    Ok(parsed) if parsed.matches(&current) => {}
                    Ok(_) => issues.push(format!(
                        "pack `{}@{}` manifest requires base `{requirement}`, current is {current}",
                        pack.id, version.version
                    )),
                    Err(_) => issues.push(format!(
                        "pack `{}@{}` manifest has invalid requires-base `{requirement}`",
                        pack.id, version.version
                    )),
                }
            }
            if let Some(requirement) = &version.requires_base {
                match semver::VersionReq::parse(requirement) {
                    Ok(parsed) if parsed.matches(&current) => {}
                    Ok(_) => issues.push(format!(
                        "pack `{}@{}` requires base `{requirement}`, current is {current}",
                        pack.id, version.version
                    )),
                    Err(_) => issues.push(format!(
                        "pack `{}@{}` has invalid requires_base `{requirement}`",
                        pack.id, version.version
                    )),
                }
            }
        }
    }

    let signature = verify_signature(&root, &bytes, public_keys)?;
    if !issues.is_empty() {
        bail!(
            "registry verification failed:\n  - {}",
            issues.join("\n  - ")
        );
    }

    let lock = IndexLock {
        index_version: index.index_version,
        previous_sha256: previous_lock.as_ref().map(|lock| lock.index_sha256.clone()),
        commit: None,
        index_sha256: index_sha256.clone(),
        keyid: match &signature {
            IndexSignature::Verified { key_id } | IndexSignature::UnverifiedNoKey { key_id } => {
                Some(key_id.clone())
            }
            IndexSignature::Unsigned => None,
        },
        signature: None,
    };
    write_lock(directory, &lock)?;

    Ok(VerifyReport {
        schema: VERIFY_SCHEMA,
        index_version: index.index_version,
        index_sha256,
        packs: index.packs.len(),
        versions,
        signature,
        lock_written: true,
    })
}

fn verify_signature(
    root: &Path,
    index_bytes: &[u8],
    public_keys: &[String],
) -> Result<IndexSignature> {
    let path = root.join("index.json.dsse");
    if !path.is_file() {
        return Ok(IndexSignature::Unsigned);
    }
    let text = fs::read_to_string(&path).context("cannot read index.json.dsse")?;
    let envelope: DsseEnvelope =
        serde_json::from_str(&text).context("invalid index.json.dsse envelope")?;
    if envelope.payload_type != INDEX_PAYLOAD_TYPE {
        bail!(
            "index signature payload type must be `{INDEX_PAYLOAD_TYPE}`, got `{}`",
            envelope.payload_type
        );
    }
    let key_id = envelope
        .signatures
        .first()
        .map(|signature| signature.keyid.clone())
        .unwrap_or_default();
    let trusted = load_public_keys(public_keys)?;
    if trusted.is_empty() {
        return Ok(IndexSignature::UnverifiedNoKey { key_id });
    }
    let (verified_key, payload) = verify_dsse_envelope(&envelope, &trusted)?;
    if payload != index_bytes {
        bail!("index signature does not cover the vendored index bytes");
    }
    Ok(IndexSignature::Verified {
        key_id: verified_key,
    })
}

fn read_lock(directory: &Path) -> Result<Option<IndexLock>> {
    let path = lock_path(directory);
    if !path.is_file() {
        return Ok(None);
    }
    let text =
        fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&text)
        .with_context(|| {
            format!(
                "invalid index lock {}; restore it from git or delete it deliberately (deleting resets the anti-rollback high-water mark)",
                path.display()
            )
        })
        .map(Some)
}

fn write_lock(directory: &Path, lock: &IndexLock) -> Result<()> {
    reject_reparse(directory, ".base/registry")?;
    reject_reparse(directory, ".base/registry/index.lock")?;
    let path = lock_path(directory);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(lock).context("cannot encode index lock")?;
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct PublishReport {
    pub schema: &'static str,
    pub pack: String,
    pub version: String,
    pub digest: String,
    pub index_version: u64,
    pub key_id: String,
    pub dry_run: bool,
    pub pack_path: String,
}

pub const PUBLISH_SCHEMA: &str = "base.registry.publish/v1";

pub fn publish(
    pack_root: &Path,
    index_dir: &Path,
    key: &SigningKey,
    dry_run: bool,
) -> Result<PublishReport> {
    let manifest = crate::pack::read_manifest(pack_root)?;
    if manifest.schema.as_deref() != Some(crate::pack::PACK_SCHEMA_V2) {
        bail!(
            "pack `{}` must use `{}` before publishing",
            manifest.id,
            crate::pack::PACK_SCHEMA_V2
        );
    }
    let digest = crate::pack::tree_checksum(pack_root)?;
    match &manifest.checksum {
        Some(checksum) if *checksum == digest => {}
        Some(_) => bail!(
            "pack `{}` checksum does not match its tree; run `base pack seal`",
            manifest.id
        ),
        None => bail!("pack `{}` is not sealed; run `base pack seal`", manifest.id),
    }

    let index_path = index_dir.join("index.json");
    let mut index: RegistryIndex = if index_path.is_file() {
        let bytes = fs::read(&index_path)
            .with_context(|| format!("cannot read {}", index_path.display()))?;
        let parsed: RegistryIndex =
            serde_json::from_slice(&bytes).context("invalid existing index.json")?;
        validate_index(&parsed)?;
        parsed
    } else {
        RegistryIndex {
            schema: INDEX_SCHEMA.to_owned(),
            index_version: 0,
            updated_at: String::new(),
            packs: Vec::new(),
        }
    };

    let pack_path = format!("packs/{}/{}", manifest.id, manifest.version);
    let entry = IndexVersion {
        version: manifest.version.clone(),
        path: pack_path.clone(),
        digest: digest.clone(),
        requires_base: manifest.requires_base.clone(),
    };
    match index.packs.iter_mut().find(|pack| pack.id == manifest.id) {
        Some(pack) => match pack
            .versions
            .iter_mut()
            .find(|version| version.version == manifest.version)
        {
            Some(existing) => *existing = entry,
            None => pack.versions.push(entry),
        },
        None => index.packs.push(IndexPack {
            id: manifest.id.clone(),
            versions: vec![entry],
        }),
    }
    index.packs.sort_by(|left, right| left.id.cmp(&right.id));
    index.index_version += 1;
    index.updated_at = chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string();

    let bytes = serde_json::to_vec_pretty(&index).context("cannot encode index")?;
    let envelope = sign_index(&bytes, key)?;

    if !dry_run {
        let target = index_dir.join(&pack_path);
        if target.exists() {
            fs::remove_dir_all(&target)
                .with_context(|| format!("cannot replace {}", target.display()))?;
        }
        copy_tree(pack_root, &target)?;
        fs::create_dir_all(index_dir)?;
        fs::write(&index_path, &bytes)
            .with_context(|| format!("cannot write {}", index_path.display()))?;
        let signature_path = index_dir.join("index.json.dsse");
        let signature = serde_json::to_vec_pretty(&envelope).context("cannot encode signature")?;
        fs::write(&signature_path, signature)
            .with_context(|| format!("cannot write {}", signature_path.display()))?;
    }

    Ok(PublishReport {
        schema: PUBLISH_SCHEMA,
        pack: manifest.id,
        version: manifest.version,
        digest,
        index_version: index.index_version,
        key_id: key_id_for_verifying_key(&key.verifying_key()),
        dry_run,
        pack_path,
    })
}

fn sign_index(bytes: &[u8], key: &SigningKey) -> Result<DsseEnvelope> {
    let pae = dsse_pae(INDEX_PAYLOAD_TYPE, bytes);
    let signature = key.sign(&pae);
    Ok(DsseEnvelope {
        payload_type: INDEX_PAYLOAD_TYPE.to_owned(),
        payload: B64.encode(bytes),
        signatures: vec![DsseSignature {
            keyid: key_id_for_verifying_key(&key.verifying_key()),
            sig: B64.encode(signature.to_bytes()),
        }],
    })
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    for entry in WalkDir::new(from) {
        let entry = entry?;
        let relative = entry.path().strip_prefix(from)?;
        let destination = to.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&destination)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &destination)
                .with_context(|| format!("cannot copy {}", entry.path().display()))?;
        }
    }
    Ok(())
}
