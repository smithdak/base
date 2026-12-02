use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chrono::{DateTime, Duration, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::integrity::{is_link_or_reparse_point, read_to_string_no_link};

pub const SECRET_KEY_PREFIX: &str = "base-ed25519-secret-v1:";
pub const PUBLIC_KEY_PREFIX: &str = "base-ed25519-public-v1:";
pub const IN_TOTO_STATEMENT_TYPE: &str = "https://in-toto.io/Statement/v1";
pub const AGENT_CHANGE_PREDICATE_TYPE: &str = "https://base.dev/attestation/agent-change/v1";
pub const VERIFIER_PREDICATE_TYPE: &str = "https://base.dev/attestation/verifier/v2";
pub const APPROVAL_PREDICATE_TYPE: &str = "https://base.dev/attestation/approval/v2";
pub const PACK_PREDICATE_TYPE: &str = "https://base.dev/attestation/pack/v2";
pub const DSSE_PAYLOAD_TYPE: &str = "application/vnd.in-toto+json";
pub const SCHEMA_VERSION: &str = "base.agent-change/v1";
pub const EMPTY_GIT_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReceiptTier {
    SelfAsserted,
    LocalSigned,
    CiIssued,
}

impl ReceiptTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SelfAsserted => "self-asserted",
            Self::LocalSigned => "local-signed",
            Self::CiIssued => "ci-issued",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::SelfAsserted => 0,
            Self::LocalSigned => 1,
            Self::CiIssued => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustClass {
    SelfAsserted,
    IssuerObserved,
    ScmAttested,
    VendorAttested,
    TeeAttested,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AxisLevel {
    None,
    Affirming,
    Warning,
    Contraindicated,
}

impl AxisLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Affirming => "affirming",
            Self::Warning => "warning",
            Self::Contraindicated => "contraindicated",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedKeypair {
    pub key_id: String,
    pub label: Option<String>,
    pub public_key: String,
    pub secret_key: String,
}

#[derive(Debug, Clone)]
pub struct TrustedKey {
    pub key_id: String,
    pub label: Option<String>,
    pub verifying_key: VerifyingKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DsseSignature {
    pub keyid: String,
    pub sig: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DsseEnvelope {
    pub payload_type: String,
    pub payload: String,
    pub signatures: Vec<DsseSignature>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubjectDigest {
    pub git_tree: String,
    pub diff_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatementSubject {
    pub name: String,
    pub digest: SubjectDigest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoInfo {
    pub host: String,
    pub name: String,
    pub default_branch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffSummary {
    pub sha256: String,
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeDetails {
    pub base_tree: String,
    pub head_tree: String,
    pub diff: DiffSummary,
    pub derivation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_strategy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeBlock {
    pub included: Vec<String>,
    pub excluded: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelClaim {
    pub id: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservedCheck {
    pub id: String,
    pub verdict: String,
    #[serde(default)]
    pub exit: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelClaim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exhibit_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<ObservedCheck>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalActor {
    pub human: String,
    pub credential: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRecord {
    pub gate: String,
    pub verdict: String,
    pub by: ApprovalActor,
    pub at: String,
    pub subject_diff_sha256: String,
    pub single_use: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignerInfo {
    pub key_id: String,
    pub principal: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WitnessInfo {
    #[serde(rename = "type")]
    pub witness_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustBlock {
    pub tier: ReceiptTier,
    pub signed_at: String,
    pub signer: SignerInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witness: Option<WitnessInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentChangePredicate {
    pub schema: String,
    pub repo: RepoInfo,
    pub change: ChangeDetails,
    pub scope: ScopeBlock,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<RunRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approvals: Vec<ApprovalRecord>,
    pub trust_classes: BTreeMap<String, TrustClass>,
    pub trust: TrustBlock,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InTotoStatement {
    #[serde(rename = "_type")]
    pub statement_type: String,
    pub subject: Vec<StatementSubject>,
    pub predicate_type: String,
    pub predicate: AgentChangePredicate,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttestationAxes {
    pub signature: AxisLevel,
    pub subject_binding: AxisLevel,
    pub approvals: AxisLevel,
    pub verification: AxisLevel,
    pub model_identity: AxisLevel,
    pub population_completeness: AxisLevel,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub passed: bool,
    pub tier: ReceiptTier,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signer_key_id: Option<String>,
    pub subject_git_tree: String,
    pub subject_diff_sha256: String,
    pub attestation_result: AttestationAxes,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct VerifyOptions<'a> {
    pub trusted_keys: &'a [TrustedKey],
    pub require_tier: Option<ReceiptTier>,
    pub expected_tree: Option<&'a str>,
    pub expected_diff: Option<&'a str>,
    pub expected_merge_group: Option<&'a str>,
    pub require_approval: bool,
    pub require_passkey: bool,
    pub require_model_attested: bool,
    pub max_age_hours: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalDiffVector {
    pub name: &'static str,
    pub description: &'static str,
    pub patch_base64: String,
    pub expected_sha256: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitChangeFacts {
    pub repo_host: String,
    pub repo_name: String,
    pub default_branch: String,
    pub base_tree: String,
    pub head_tree: String,
    pub diff_sha256: String,
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScmSnapshot {
    pub repo: String,
    pub default_branch: String,
    pub window_days: u32,
    pub generated_at: String,
    pub protection: BranchProtectionPosture,
    pub merged_prs: Vec<MergedPrRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchProtectionPosture {
    pub source: String,
    pub protection_active: bool,
    pub bypass_allowed: bool,
    #[serde(default)]
    pub bypass_actors: Vec<String>,
    pub required_approving_review_count: u64,
    pub dismiss_stale_reviews: bool,
    pub require_code_owner_reviews: bool,
    #[serde(default)]
    pub required_status_checks: Vec<String>,
    #[serde(default)]
    pub ruleset_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MergedPrRecord {
    pub number: u64,
    pub title: String,
    pub merged_at: String,
    #[serde(default)]
    pub merge_commit_sha: Option<String>,
    #[serde(default)]
    pub head_sha: Option<String>,
    #[serde(default)]
    pub head_tree_sha: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub approvals: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrReconciliationRow {
    pub number: u64,
    pub title: String,
    pub merged_at: String,
    pub merge_commit_sha: Option<String>,
    pub head_tree_sha: Option<String>,
    pub author: Option<String>,
    pub status: String,
    pub receipt_file: Option<String>,
    pub tier: Option<String>,
    pub harness: Option<String>,
    pub model_claim: Option<String>,
    pub model_trust_class: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Soc2ControlMapping {
    pub criterion: String,
    pub domain: String,
    pub status: String,
    pub evidence: String,
    pub gap: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconciliationReport {
    pub generated_at: String,
    pub repo: String,
    pub default_branch: String,
    pub window_days: u32,
    pub population_completeness: AxisLevel,
    pub total_merges: usize,
    pub matched_verified: usize,
    pub matched_unverified_sig: usize,
    pub unmatched_merges: usize,
    pub coverage_pct: f64,
    pub protection: BranchProtectionPosture,
    pub protection_findings: Vec<String>,
    pub scope_excluded: Vec<String>,
    pub controls: Vec<Soc2ControlMapping>,
    pub rows: Vec<PrReconciliationRow>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn normalize_patch_crlf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            out.push(b'\n');
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

pub fn canonical_diff_digest(patch_bytes: &[u8]) -> String {
    let normalized = normalize_patch_crlf(patch_bytes);
    let mut hasher = Sha256::new();
    hasher.update(b"base-diff-v1\n");
    hasher.update(&normalized);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn canonical_diff_test_vectors() -> Vec<CanonicalDiffVector> {
    let empty_bytes: &[u8] = b"";
    let rename_bytes: &[u8] =
        b"diff --git a/old.txt b/new.txt\nsimilarity index 100%\nrename from old.txt\nrename to new.txt\n";
    let binary_bytes: &[u8] =
        b"diff --git a/logo.png b/logo.png\nindex e69de29..d00491f 100644\nGIT binary patch\nliteral 4\nLcmZQzU|<0R00031\n\n";
    let crlf_bytes: &[u8] =
        b"diff --git a/hello.txt b/hello.txt\r\nindex 3b18e51..ce01362 100644\r\n--- a/hello.txt\r\n+++ b/hello.txt\r\n@@ -1 +1 @@\r\n-hello world\r\n+hello\r\n";
    let non_utf8_bytes: &[u8] =
        b"diff --git \"a/caf\\351.txt\" \"b/caf\\351.txt\"\nindex e69de29..ce01362 100644\n--- \"a/caf\\351.txt\"\n+++ \"b/caf\\351.txt\"\n@@ -0,0 +1 @@\n+hello\n";

    vec![
        CanonicalDiffVector {
            name: "empty-diff",
            description: "Zero-byte patch after domain separation",
            patch_base64: B64.encode(empty_bytes),
            expected_sha256: "dc5b30469a7655cc50b8912c7ca48e012fd8200ba2c2fab714a4a68960b3fb84",
        },
        CanonicalDiffVector {
            name: "rename",
            description: "Pure git rename diff header",
            patch_base64: B64.encode(rename_bytes),
            expected_sha256: "cc46c947eafe0e205c1313332829c580189b9a53a33d8f4cecb7a19a968e5c73",
        },
        CanonicalDiffVector {
            name: "binary",
            description: "Git binary patch payload",
            patch_base64: B64.encode(binary_bytes),
            expected_sha256: "453f427133b1682e6c26810368b472faac6bb2c7403127807ebe09dcfea038f3",
        },
        CanonicalDiffVector {
            name: "crlf",
            description: "CRLF patch line endings normalized to LF",
            patch_base64: B64.encode(crlf_bytes),
            expected_sha256: "eb677f02afb9dad9ab0ae9b52b2d1966da3898f00f3cdac9f9d4c10afe4f29bb",
        },
        CanonicalDiffVector {
            name: "non-utf8-path",
            description: "Git-quoted non-UTF-8 file path",
            patch_base64: B64.encode(non_utf8_bytes),
            expected_sha256: "71f3447a9db697fbed4be0ada9dc69b6af1b7c412f2b6bc54985441f8a1ee60e",
        },
    ]
}

pub fn verify_canonical_diff_vectors() -> Result<Vec<CanonicalDiffVector>> {
    let vectors = canonical_diff_test_vectors();
    for vec in &vectors {
        let raw = B64
            .decode(&vec.patch_base64)
            .with_context(|| format!("invalid base64 in vector {}", vec.name))?;
        let actual = canonical_diff_digest(&raw);
        if actual != vec.expected_sha256 {
            bail!(
                "canonical diff vector `{}` mismatch: expected {}, got {}",
                vec.name,
                vec.expected_sha256,
                actual
            );
        }
    }
    Ok(vectors)
}

pub fn key_id_for_verifying_key(verifying_key: &VerifyingKey) -> String {
    let digest = sha256_hex(verifying_key.as_bytes());
    format!("ed25519:{}", &digest[..16])
}

pub fn generate_keypair(label: Option<String>) -> GeneratedKeypair {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("OS CSPRNG unavailable");
    let signing_key = SigningKey::from_bytes(&seed);
    let verifying_key = signing_key.verifying_key();
    let key_id = key_id_for_verifying_key(&verifying_key);
    GeneratedKeypair {
        key_id,
        label,
        public_key: format!(
            "{PUBLIC_KEY_PREFIX}{}",
            B64.encode(verifying_key.as_bytes())
        ),
        secret_key: format!("{SECRET_KEY_PREFIX}{}", B64.encode(signing_key.to_bytes())),
    }
}

pub fn parse_secret_key(raw: &str) -> Result<SigningKey> {
    let trimmed = raw.trim();
    let encoded = if trimmed.starts_with('{') {
        let parsed: serde_json::Value =
            serde_json::from_str(trimmed).context("invalid JSON secret key")?;
        parsed
            .get("secret_key")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .context("JSON secret key missing `secret_key` field")?
    } else {
        trimmed.to_owned()
    };
    let rest = encoded
        .strip_prefix(SECRET_KEY_PREFIX)
        .with_context(|| format!("secret key must begin with `{SECRET_KEY_PREFIX}`"))?;
    let bytes = B64
        .decode(rest.trim())
        .context("invalid secret key base64")?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("Ed25519 secret key must be exactly 32 bytes"))?;
    Ok(SigningKey::from_bytes(&arr))
}

pub fn parse_public_key(raw: &str) -> Result<TrustedKey> {
    let trimmed = raw.trim();
    let (encoded, label) = if trimmed.starts_with('{') {
        let parsed: serde_json::Value =
            serde_json::from_str(trimmed).context("invalid JSON public key")?;
        let key = parsed
            .get("public_key")
            .and_then(serde_json::Value::as_str)
            .context("JSON public key missing `public_key` field")?
            .to_owned();
        let label = parsed
            .get("label")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        (key, label)
    } else {
        (trimmed.to_owned(), None)
    };
    let rest = encoded
        .strip_prefix(PUBLIC_KEY_PREFIX)
        .with_context(|| format!("public key must begin with `{PUBLIC_KEY_PREFIX}`"))?;
    let bytes = B64
        .decode(rest.trim())
        .context("invalid public key base64")?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("Ed25519 public key must be exactly 32 bytes"))?;
    let verifying_key =
        VerifyingKey::from_bytes(&arr).context("invalid Ed25519 public key point")?;
    let key_id = key_id_for_verifying_key(&verifying_key);
    Ok(TrustedKey {
        key_id,
        label,
        verifying_key,
    })
}

pub fn load_secret_key(key_file: Option<&Path>) -> Result<SigningKey> {
    match key_file {
        Some(path) => {
            let content = read_to_string_no_link(path)?;
            parse_secret_key(&content)
        }
        None => match std::env::var("BASE_ATTEST_KEY") {
            Ok(val) if !val.trim().is_empty() => parse_secret_key(&val),
            _ => bail!("no signing key supplied (pass --key-file or set BASE_ATTEST_KEY)"),
        },
    }
}

pub fn load_public_keys(inputs: &[String]) -> Result<Vec<TrustedKey>> {
    let mut keys = Vec::new();
    for item in inputs {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with(PUBLIC_KEY_PREFIX) || trimmed.starts_with('{') {
            keys.push(parse_public_key(trimmed)?);
        } else {
            let content = read_to_string_no_link(Path::new(trimmed))?;
            for line in content.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if line.starts_with('{') {
                    keys.push(parse_public_key(&content)?);
                    break;
                }
                keys.push(parse_public_key(line)?);
            }
        }
    }
    Ok(keys)
}

pub fn write_key_files(
    out_secret: &Path,
    force: bool,
    kp: &GeneratedKeypair,
) -> Result<(PathBuf, PathBuf)> {
    let out_pub = PathBuf::from(format!("{}.pub", out_secret.display()));
    for path in [out_secret, out_pub.as_path()] {
        if let Ok(meta) = fs::symlink_metadata(path)
            && is_link_or_reparse_point(&meta)
        {
            bail!(
                "refusing to write through symlink/reparse point {}",
                path.display()
            );
        }
        if !force && path.exists() {
            bail!(
                "key file already exists at {} (pass --force to overwrite)",
                path.display()
            );
        }
    }
    if let Some(parent) = out_secret
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }

    write_key_single(out_secret, &format!("{}\n", kp.secret_key), force, true)?;
    write_key_single(&out_pub, &format!("{}\n", kp.public_key), force, false)?;
    Ok((out_secret.to_path_buf(), out_pub))
}

fn write_key_single(path: &Path, content: &str, force: bool, secret: bool) -> Result<()> {
    let mut opts = OpenOptions::new();
    opts.write(true);
    if force {
        opts.create(true).truncate(true);
    } else {
        opts.create_new(true);
    }
    #[cfg(unix)]
    if secret {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let _ = secret;
    let mut file = opts
        .open(path)
        .with_context(|| format!("cannot open {} for writing", path.display()))?;
    file.write_all(content.as_bytes())
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

pub fn dsse_pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "DSSEv1 {} {} {} ",
        payload_type.len(),
        payload_type,
        payload.len()
    )
    .into_bytes();
    out.extend_from_slice(payload);
    out
}

pub fn sign_statement(
    signing_key: &SigningKey,
    statement: &InTotoStatement,
) -> Result<DsseEnvelope> {
    sign_dsse_json(signing_key, DSSE_PAYLOAD_TYPE, statement)
}

pub fn sign_dsse_json(
    signing_key: &SigningKey,
    payload_type: &str,
    value: &impl Serialize,
) -> Result<DsseEnvelope> {
    let payload_bytes = serde_json::to_vec(value)?;
    let pae = dsse_pae(payload_type, &payload_bytes);
    let sig = signing_key.sign(&pae);
    let key_id = key_id_for_verifying_key(&signing_key.verifying_key());
    Ok(DsseEnvelope {
        payload_type: payload_type.to_owned(),
        payload: B64.encode(&payload_bytes),
        signatures: vec![DsseSignature {
            keyid: key_id,
            sig: B64.encode(sig.to_bytes()),
        }],
    })
}

pub fn verify_dsse_envelope(
    envelope: &DsseEnvelope,
    trusted_keys: &[TrustedKey],
) -> Result<(String, Vec<u8>)> {
    let payload_bytes = B64
        .decode(envelope.payload.trim())
        .context("invalid base64 DSSE payload")?;
    let pae = dsse_pae(&envelope.payload_type, &payload_bytes);
    if envelope.signatures.is_empty() {
        bail!("DSSE envelope contains no signatures");
    }
    if trusted_keys.is_empty() {
        bail!("no trusted Ed25519 public keys supplied for DSSE verification");
    }
    for sig_entry in &envelope.signatures {
        let Ok(sig_bytes) = B64.decode(sig_entry.sig.trim()) else {
            continue;
        };
        let Ok(sig_arr): Result<[u8; 64], _> = sig_bytes.try_into() else {
            continue;
        };
        let sig = Signature::from_bytes(&sig_arr);
        for tk in trusted_keys {
            if (!sig_entry.keyid.is_empty() && sig_entry.keyid != tk.key_id)
                || tk.verifying_key.verify(&pae, &sig).is_err()
            {
                continue;
            }
            return Ok((tk.key_id.clone(), payload_bytes));
        }
    }
    bail!("DSSE signature verification failed against all provided trusted public keys")
}

/// Detect whether the provided `--key-file` or `BASE_ATTEST_KEY` holds an Ed25519 signing key.
/// Returns `Ok(None)` when the key file holds a symmetric HMAC secret or no Ed25519 key is set.
pub fn try_load_ed25519_secret_key(key_file: Option<&Path>) -> Result<Option<SigningKey>> {
    match key_file {
        Some(path) => {
            let content = read_to_string_no_link(path)?;
            let trimmed = content.trim();
            let looks_ed25519 = trimmed.starts_with(SECRET_KEY_PREFIX)
                || (trimmed.starts_with('{') && trimmed.contains(SECRET_KEY_PREFIX));
            if looks_ed25519 {
                Ok(Some(parse_secret_key(trimmed)?))
            } else {
                Ok(None)
            }
        }
        None => match std::env::var("BASE_ATTEST_KEY") {
            Ok(val) if !val.trim().is_empty() => Ok(Some(parse_secret_key(&val)?)),
            _ => Ok(None),
        },
    }
}

pub fn sign_ed25519_bytes(signing_key: &SigningKey, payload: &[u8]) -> (String, String) {
    let sig = signing_key.sign(payload);
    let key_id = key_id_for_verifying_key(&signing_key.verifying_key());
    (key_id, B64.encode(sig.to_bytes()))
}

pub fn verify_ed25519_bytes(
    payload: &[u8],
    sig_b64: &str,
    signer_key_id: Option<&str>,
    trusted_keys: &[TrustedKey],
) -> std::result::Result<String, String> {
    let sig_bytes = B64
        .decode(sig_b64.trim())
        .map_err(|_| "invalid base64 Ed25519 signature".to_owned())?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| "Ed25519 signature must be exactly 64 bytes".to_owned())?;
    let sig = Signature::from_bytes(&sig_arr);
    for tk in trusted_keys {
        if signer_key_id.is_some_and(|kid| !kid.is_empty() && kid != tk.key_id) {
            continue;
        }
        if tk.verifying_key.verify(payload, &sig).is_ok() {
            return Ok(tk.key_id.clone());
        }
    }
    Err("Ed25519 signature did not verify against any trusted public key".to_owned())
}

/// Merge repo-configured `[trust]` public keys (resolving relative paths under `project_root`)
/// with explicit CLI `--public-key` inputs.
pub fn load_project_trusted_keys(
    project_root: &Path,
    configured: &[String],
    cli_keys: &[String],
) -> Result<Vec<TrustedKey>> {
    let mut resolved = Vec::new();
    for item in configured.iter().chain(cli_keys.iter()) {
        let trimmed = item.trim();
        if trimmed.is_empty() || trimmed.starts_with("sha256:") {
            continue;
        }
        if trimmed.starts_with(PUBLIC_KEY_PREFIX) || trimmed.starts_with('{') {
            resolved.push(trimmed.to_owned());
        } else {
            let p = Path::new(trimmed);
            if p.is_relative() {
                resolved.push(project_root.join(p).to_string_lossy().into_owned());
            } else {
                resolved.push(trimmed.to_owned());
            }
        }
    }
    load_public_keys(&resolved)
}

pub fn unsigned_envelope(statement: &InTotoStatement) -> Result<DsseEnvelope> {
    let payload_bytes = serde_json::to_vec(statement)?;
    Ok(DsseEnvelope {
        payload_type: DSSE_PAYLOAD_TYPE.to_owned(),
        payload: B64.encode(&payload_bytes),
        signatures: Vec::new(),
    })
}

pub fn decode_envelope(envelope: &DsseEnvelope) -> Result<(Vec<u8>, InTotoStatement)> {
    if envelope.payload_type != DSSE_PAYLOAD_TYPE {
        bail!(
            "unsupported DSSE payloadType `{}` (expected `{DSSE_PAYLOAD_TYPE}`)",
            envelope.payload_type
        );
    }
    let payload_bytes = B64
        .decode(envelope.payload.trim())
        .context("invalid base64 DSSE payload")?;
    let statement: InTotoStatement =
        serde_json::from_slice(&payload_bytes).context("invalid in-toto Statement JSON")?;
    if statement.statement_type != IN_TOTO_STATEMENT_TYPE {
        bail!(
            "unsupported statement _type `{}` (expected `{IN_TOTO_STATEMENT_TYPE}`)",
            statement.statement_type
        );
    }
    if statement.predicate_type != AGENT_CHANGE_PREDICATE_TYPE {
        bail!(
            "unsupported predicateType `{}` (expected `{AGENT_CHANGE_PREDICATE_TYPE}`)",
            statement.predicate_type
        );
    }
    if statement.predicate.schema != SCHEMA_VERSION {
        bail!(
            "unsupported predicate schema `{}` (expected `{SCHEMA_VERSION}`)",
            statement.predicate.schema
        );
    }
    if statement.subject.is_empty() {
        bail!("in-toto statement must contain at least one subject");
    }
    Ok((payload_bytes, statement))
}

fn verify_signature_against_keys(
    envelope: &DsseEnvelope,
    payload_bytes: &[u8],
    trusted_keys: &[TrustedKey],
) -> Result<Option<String>> {
    if envelope.signatures.is_empty() {
        return Ok(None);
    }
    if trusted_keys.is_empty() {
        bail!("receipt carries signature(s) but no trusted --public-key was supplied");
    }
    let pae = dsse_pae(&envelope.payload_type, payload_bytes);
    for sig_entry in &envelope.signatures {
        let sig_bytes = B64
            .decode(sig_entry.sig.trim())
            .context("invalid DSSE signature base64")?;
        let sig_arr: [u8; 64] = sig_bytes
            .try_into()
            .map_err(|_| anyhow::anyhow!("Ed25519 signature must be 64 bytes"))?;
        let sig = Signature::from_bytes(&sig_arr);
        for key in trusted_keys {
            if !sig_entry.keyid.is_empty() && sig_entry.keyid != key.key_id {
                continue;
            }
            if key.verifying_key.verify(&pae, &sig).is_ok() {
                return Ok(Some(key.key_id.clone()));
            }
        }
    }
    bail!("DSSE Ed25519 signature did not verify against any supplied trusted public key")
}

pub fn default_scope_excluded() -> Vec<String> {
    vec![
        "out-of-repo effects (cloud APIs, other repos, databases)".to_owned(),
        "MCP servers not instrumented by the harness".to_owned(),
        "human edits made outside an instrumented session".to_owned(),
        "merges not routed through the required check".to_owned(),
        "model identity (claimed, not attested)".to_owned(),
    ]
}

fn parse_github_remote(url: &str) -> Option<(String, String)> {
    let trimmed = url.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        return Some((host.to_owned(), path.trim_end_matches(".git").to_owned()));
    }
    if let Some(after_scheme) = trimmed.split_once("://").map(|(_, rest)| rest) {
        let mut parts = after_scheme.splitn(2, '/');
        let host = parts.next()?.split('@').next_back()?;
        let path = parts.next()?.trim_end_matches(".git");
        if !host.is_empty() && !path.is_empty() {
            return Some((host.to_owned(), path.to_owned()));
        }
    }
    None
}

fn run_git(repo_dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(args)
        .output()
        .with_context(|| format!("failed to run git {args:?}"))?;
    if !out.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out.stdout)
}

fn resolve_tree_oid(repo_dir: &Path, reference: &str) -> Result<String> {
    if reference == EMPTY_GIT_TREE || reference == "--empty" {
        return Ok(EMPTY_GIT_TREE.to_owned());
    }
    let spec = format!("{reference}^{{tree}}");
    let out = run_git(repo_dir, &["rev-parse", "--verify", &spec])?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

pub fn compute_git_change(
    repo_dir: &Path,
    base_ref: &str,
    head_ref: &str,
) -> Result<GitChangeFacts> {
    let head_tree = resolve_tree_oid(repo_dir, head_ref)?;
    let base_tree = match resolve_tree_oid(repo_dir, base_ref) {
        Ok(oid) => oid,
        Err(_) if base_ref == "HEAD~1" => EMPTY_GIT_TREE.to_owned(),
        Err(err) => return Err(err),
    };

    let patch_bytes = run_git(
        repo_dir,
        &[
            "-c",
            "core.quotepath=false",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &base_tree,
            &head_tree,
        ],
    )?;
    let diff_sha256 = canonical_diff_digest(&patch_bytes);

    let numstat = run_git(
        repo_dir,
        &[
            "-c",
            "core.quotepath=false",
            "diff",
            "--numstat",
            &base_tree,
            &head_tree,
        ],
    )?;
    let numstat_str = String::from_utf8_lossy(&numstat);
    let mut files = 0usize;
    let mut additions = 0usize;
    let mut deletions = 0usize;
    for line in numstat_str.lines() {
        if line.trim().is_empty() {
            continue;
        }
        files += 1;
        let mut cols = line.split('\t');
        if let (Some(add), Some(del)) = (cols.next(), cols.next()) {
            additions += add.parse::<usize>().unwrap_or(0);
            deletions += del.parse::<usize>().unwrap_or(0);
        }
    }

    let (repo_host, repo_name) = Command::new("git")
        .arg("-C")
        .arg(repo_dir)
        .args(["config", "--get", "remote.origin.url"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_github_remote(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_else(|| {
            let name = repo_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "local-repo".to_owned());
            ("local".to_owned(), name)
        });

    let default_branch = crate::commands::start::detect_default_branch(repo_dir)
        .unwrap_or_else(|| "main".to_owned());

    Ok(GitChangeFacts {
        repo_host,
        repo_name,
        default_branch,
        base_tree,
        head_tree,
        diff_sha256,
        files,
        additions,
        deletions,
    })
}

pub fn verify_receipt(envelope: &DsseEnvelope, opts: &VerifyOptions<'_>) -> VerifyReport {
    let (payload_bytes, statement) = match decode_envelope(envelope) {
        Ok(decoded) => decoded,
        Err(err) => {
            return VerifyReport {
                passed: false,
                tier: ReceiptTier::SelfAsserted,
                signer_key_id: None,
                subject_git_tree: String::new(),
                subject_diff_sha256: String::new(),
                attestation_result: AttestationAxes {
                    signature: AxisLevel::Contraindicated,
                    subject_binding: AxisLevel::Contraindicated,
                    approvals: AxisLevel::None,
                    verification: AxisLevel::None,
                    model_identity: AxisLevel::None,
                    population_completeness: AxisLevel::None,
                },
                reasons: vec![format!("envelope error: {err}")],
            };
        }
    };

    let mut reasons = Vec::new();
    let pred = &statement.predicate;
    let subject = &statement.subject[0];
    let tier = pred.trust.tier;

    // 1. Signature + tier + timestamp checks.
    let mut signer_key_id = None;
    let mut signature_axis = match tier {
        ReceiptTier::SelfAsserted => {
            reasons.push("receipt tier is `self-asserted` (unsigned or harness-local)".to_owned());
            if opts
                .require_tier
                .is_some_and(|req| req.rank() > tier.rank())
            {
                reasons.push(format!(
                    "tier `{}` fails required tier `{}`",
                    tier.as_str(),
                    opts.require_tier.unwrap().as_str()
                ));
                AxisLevel::Contraindicated
            } else {
                AxisLevel::Warning
            }
        }
        ReceiptTier::LocalSigned | ReceiptTier::CiIssued => {
            if envelope.signatures.is_empty() {
                reasons.push("signed tier declares zero DSSE signatures".to_owned());
                AxisLevel::Contraindicated
            } else {
                match verify_signature_against_keys(envelope, &payload_bytes, opts.trusted_keys) {
                    Ok(Some(kid)) => {
                        signer_key_id = Some(kid);
                        if opts
                            .require_tier
                            .is_some_and(|req| tier.rank() < req.rank())
                        {
                            reasons.push(format!(
                                "tier `{}` is weaker than required tier `{}`",
                                tier.as_str(),
                                opts.require_tier.unwrap().as_str()
                            ));
                            AxisLevel::Contraindicated
                        } else {
                            AxisLevel::Affirming
                        }
                    }
                    Ok(None) => {
                        reasons.push("receipt is missing DSSE signature".to_owned());
                        AxisLevel::Contraindicated
                    }
                    Err(err) => {
                        reasons.push(format!("signature verification failed: {err}"));
                        AxisLevel::Contraindicated
                    }
                }
            }
        }
    };

    match DateTime::parse_from_rfc3339(&pred.trust.signed_at) {
        Ok(dt) => {
            let signed_utc = dt.with_timezone(&Utc);
            let now = Utc::now();
            if signed_utc > now + Duration::minutes(5) {
                reasons.push(format!(
                    "future signedAt `{}` rejected",
                    pred.trust.signed_at
                ));
                signature_axis = AxisLevel::Contraindicated;
            } else if let Some(max_age) = opts.max_age_hours
                && signed_utc < now - Duration::hours(max_age as i64)
            {
                reasons.push(format!(
                    "signedAt `{}` exceeds max age ({max_age}h)",
                    pred.trust.signed_at
                ));
                signature_axis = AxisLevel::Contraindicated;
            }
        }
        Err(err) => {
            reasons.push(format!("invalid trust.signedAt timestamp: {err}"));
            signature_axis = AxisLevel::Contraindicated;
        }
    }

    // 2. Subject binding (survives squash/rebase when gitTree + canonical diffSha256 match).
    let mut subject_axis = if subject.digest.git_tree != pred.change.head_tree
        || subject.digest.diff_sha256 != pred.change.diff.sha256
    {
        reasons.push("subject digest mismatches predicate change tree/diff".to_owned());
        AxisLevel::Contraindicated
    } else {
        AxisLevel::Affirming
    };

    if let Some(expected_tree) = opts.expected_tree
        && subject.digest.git_tree != expected_tree
    {
        reasons.push(format!(
            "gitTree mismatch: expected {expected_tree}, receipt has {}",
            subject.digest.git_tree
        ));
        subject_axis = AxisLevel::Contraindicated;
    }
    if let Some(expected_diff) = opts.expected_diff
        && subject.digest.diff_sha256 != expected_diff
    {
        reasons.push(format!(
            "diffSha256 mismatch: expected {expected_diff}, receipt has {}",
            subject.digest.diff_sha256
        ));
        subject_axis = AxisLevel::Contraindicated;
    }
    if let Some(expected_mg) = opts.expected_merge_group
        && subject.digest.merge_group.as_deref() != Some(expected_mg)
    {
        reasons.push(format!(
            "mergeGroup mismatch: expected {expected_mg}, receipt has {:?}",
            subject.digest.merge_group
        ));
        subject_axis = AxisLevel::Contraindicated;
    }

    // 3. Approvals (defaults to scm-pr or passkey; passkey required only when explicitly demanded).
    let now = Utc::now();
    let mut valid_approvals = 0usize;
    let mut valid_passkey_approvals = 0usize;
    let mut approval_bad = false;
    for app in &pred.approvals {
        if app.by.human.trim().is_empty() {
            reasons.push(format!("approval `{}` has empty actor", app.gate));
            approval_bad = true;
            continue;
        }
        if app.subject_diff_sha256 != subject.digest.diff_sha256 {
            reasons.push(format!(
                "approval `{}` is bound to wrong diffSha256",
                app.gate
            ));
            approval_bad = true;
            continue;
        }
        if let Some(exp) = &app.expires_at {
            match DateTime::parse_from_rfc3339(exp) {
                Ok(exp_dt) if exp_dt.with_timezone(&Utc) < now => {
                    reasons.push(format!("approval `{}` expired at {exp}", app.gate));
                    approval_bad = true;
                    continue;
                }
                Err(err) => {
                    reasons.push(format!(
                        "approval `{}` has invalid expiresAt: {err}",
                        app.gate
                    ));
                    approval_bad = true;
                    continue;
                }
                Ok(_) => {}
            }
        }
        if app.verdict == "denied" {
            reasons.push(format!("approval `{}` recorded denial", app.gate));
            approval_bad = true;
            continue;
        }
        if app.verdict != "approved" {
            reasons.push(format!(
                "approval `{}` has unrecognized verdict `{}`",
                app.gate, app.verdict
            ));
            approval_bad = true;
            continue;
        }
        valid_approvals += 1;
        if app.by.credential == "passkey" {
            valid_passkey_approvals += 1;
        }
    }

    let approvals_axis = if approval_bad {
        AxisLevel::Contraindicated
    } else if opts.require_passkey && valid_passkey_approvals == 0 {
        reasons.push("policy requires a passkey-bound approval (`--require-passkey`)".to_owned());
        AxisLevel::Contraindicated
    } else if opts.require_approval && valid_approvals == 0 {
        reasons.push("policy requires at least one valid human approval".to_owned());
        AxisLevel::Contraindicated
    } else if valid_approvals > 0 {
        AxisLevel::Affirming
    } else {
        AxisLevel::None
    };

    // 4. Verification checks across runs.
    let mut check_count = 0usize;
    let mut check_failed = false;
    for run in &pred.runs {
        for chk in &run.checks {
            check_count += 1;
            if chk.exit != 0 || chk.verdict != "pass" {
                check_failed = true;
                reasons.push(format!(
                    "check `{}` in run `{}` did not pass (verdict={}, exit={})",
                    chk.id, run.id, chk.verdict, chk.exit
                ));
            }
        }
    }
    let verification_axis = if check_failed {
        AxisLevel::Contraindicated
    } else if check_count > 0 {
        AxisLevel::Affirming
    } else {
        AxisLevel::None
    };

    // 5. Model identity is caller-asserted for all 6 harnesses and NEVER verified.
    let falsely_elevated_model = pred
        .trust_classes
        .iter()
        .any(|(k, v)| k.contains("model") && !matches!(v, TrustClass::SelfAsserted));
    let model_axis = if falsely_elevated_model {
        reasons.push(
            "invalid trustClass for model identity: harness model IDs cannot exceed self_asserted"
                .to_owned(),
        );
        AxisLevel::Contraindicated
    } else if opts.require_model_attested {
        reasons.push("model identity is `self_asserted`; cryptographic vendor/TEE model attestation is unavailable".to_owned());
        AxisLevel::Contraindicated
    } else {
        AxisLevel::None
    };

    let passed = signature_axis != AxisLevel::Contraindicated
        && subject_axis != AxisLevel::Contraindicated
        && approvals_axis != AxisLevel::Contraindicated
        && verification_axis != AxisLevel::Contraindicated
        && model_axis != AxisLevel::Contraindicated;

    VerifyReport {
        passed,
        tier,
        signer_key_id,
        subject_git_tree: subject.digest.git_tree.clone(),
        subject_diff_sha256: subject.digest.diff_sha256.clone(),
        attestation_result: AttestationAxes {
            signature: signature_axis,
            subject_binding: subject_axis,
            approvals: approvals_axis,
            verification: verification_axis,
            model_identity: model_axis,
            population_completeness: AxisLevel::None,
        },
        reasons,
    }
}

pub fn fetch_github_snapshot(
    repo: &str,
    branch_override: Option<&str>,
    days: u32,
) -> Result<ScmSnapshot> {
    let repo_json = run_gh_api_json(&format!("repos/{repo}"))?;
    let default_branch = branch_override
        .map(str::to_owned)
        .or_else(|| {
            repo_json
                .get("default_branch")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "main".to_owned());

    let protection = fetch_github_protection(repo, &default_branch)?;

    let cutoff = Utc::now() - Duration::days(i64::from(days));
    let mut merged_prs = Vec::new();
    for page in 1..=5u32 {
        let endpoint = format!(
            "repos/{repo}/pulls?state=closed&base={default_branch}&sort=updated&direction=desc&per_page=100&page={page}"
        );
        let page_val = run_gh_api_json(&endpoint)?;
        let Some(items) = page_val.as_array() else {
            break;
        };
        if items.is_empty() {
            break;
        }
        let mut hit_older = false;
        for item in items {
            let Some(merged_at_str) = item.get("merged_at").and_then(serde_json::Value::as_str)
            else {
                continue;
            };
            if let Ok(merged_dt) = DateTime::parse_from_rfc3339(merged_at_str)
                && merged_dt.with_timezone(&Utc) < cutoff
            {
                hit_older = true;
                continue;
            }
            let Some(number) = item.get("number").and_then(serde_json::Value::as_u64) else {
                continue;
            };
            let title = item
                .get("title")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let merge_commit_sha = item
                .get("merge_commit_sha")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let head_sha = item
                .pointer("/head/sha")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let author = item
                .pointer("/user/login")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            merged_prs.push(MergedPrRecord {
                number,
                title,
                merged_at: merged_at_str.to_owned(),
                merge_commit_sha,
                head_sha,
                head_tree_sha: None,
                author,
                approvals: Vec::new(),
            });
        }
        if hit_older || items.len() < 100 {
            break;
        }
    }

    // Batch-resolve merge commit -> tree SHA using branch commit history (1 API call per 100 commits).
    let mut tree_by_commit: BTreeMap<String, String> = BTreeMap::new();
    for page in 1..=3u32 {
        if merged_prs.iter().all(|p| {
            p.merge_commit_sha
                .as_ref()
                .is_none_or(|s| tree_by_commit.contains_key(s))
        }) {
            break;
        }
        let commits_ep =
            format!("repos/{repo}/commits?sha={default_branch}&per_page=100&page={page}");
        let Ok(commits_val) = run_gh_api_json(&commits_ep) else {
            break;
        };
        let Some(arr) = commits_val.as_array() else {
            break;
        };
        if arr.is_empty() {
            break;
        }
        for c in arr {
            if let (Some(sha), Some(tree)) = (
                c.get("sha").and_then(serde_json::Value::as_str),
                c.pointer("/commit/tree/sha")
                    .and_then(serde_json::Value::as_str),
            ) {
                tree_by_commit.insert(sha.to_owned(), tree.to_owned());
            }
        }
        if arr.len() < 100 {
            break;
        }
    }
    for pr in &mut merged_prs {
        if let Some(mc) = &pr.merge_commit_sha {
            pr.head_tree_sha = tree_by_commit.get(mc).cloned();
        }
    }

    Ok(ScmSnapshot {
        repo: repo.to_owned(),
        default_branch,
        window_days: days,
        generated_at: Utc::now().to_rfc3339(),
        protection,
        merged_prs,
    })
}

fn fetch_github_protection(repo: &str, branch: &str) -> Result<BranchProtectionPosture> {
    let mut posture = BranchProtectionPosture {
        source: "none".to_owned(),
        protection_active: false,
        bypass_allowed: true,
        bypass_actors: Vec::new(),
        required_approving_review_count: 0,
        dismiss_stale_reviews: false,
        require_code_owner_reviews: false,
        required_status_checks: Vec::new(),
        ruleset_names: Vec::new(),
    };

    if let Ok(rulesets_val) = run_gh_api_json(&format!("repos/{repo}/rulesets"))
        && let Some(arr) = rulesets_val.as_array()
    {
        for summary in arr {
            let active = summary
                .get("enforcement")
                .and_then(serde_json::Value::as_str)
                == Some("active");
            let target_branch =
                summary.get("target").and_then(serde_json::Value::as_str) == Some("branch");
            let Some(id) = summary.get("id").and_then(serde_json::Value::as_u64) else {
                continue;
            };
            if !active || !target_branch {
                continue;
            }
            let Ok(detail) = run_gh_api_json(&format!("repos/{repo}/rulesets/{id}")) else {
                continue;
            };
            let includes = detail
                .pointer("/conditions/ref_name/include")
                .and_then(serde_json::Value::as_array);
            let branch_ref = format!("refs/heads/{branch}");
            let applies = includes.is_some_and(|inc| {
                inc.iter().filter_map(serde_json::Value::as_str).any(|pat| {
                    pat == "~DEFAULT_BRANCH" || pat == "~ALL" || pat == branch || pat == branch_ref
                })
            });
            if !applies {
                continue;
            }

            posture.protection_active = true;
            posture.source = if posture.source == "none" {
                "github-ruleset".to_owned()
            } else {
                posture.source
            };
            if let Some(name) = detail.get("name").and_then(serde_json::Value::as_str) {
                posture.ruleset_names.push(name.to_owned());
            }
            let bypass_arr = detail
                .get("bypass_actors")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();
            if bypass_arr.is_empty() {
                posture.bypass_allowed = false;
            } else {
                posture.bypass_allowed = true;
                for actor in &bypass_arr {
                    let role = actor
                        .get("actor_type")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("actor");
                    let mode = actor
                        .get("bypass_mode")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("always");
                    posture.bypass_actors.push(format!("{role}:{mode}"));
                }
            }
            if let Some(rules) = detail.get("rules").and_then(serde_json::Value::as_array) {
                for rule in rules {
                    match rule.get("type").and_then(serde_json::Value::as_str) {
                        Some("pull_request") => {
                            if let Some(p) = rule.get("parameters") {
                                let count = p
                                    .get("required_approving_review_count")
                                    .and_then(serde_json::Value::as_u64)
                                    .unwrap_or(0);
                                posture.required_approving_review_count =
                                    posture.required_approving_review_count.max(count);
                                if p.get("dismiss_stale_reviews_on_push")
                                    .and_then(serde_json::Value::as_bool)
                                    == Some(true)
                                {
                                    posture.dismiss_stale_reviews = true;
                                }
                                if p.get("require_code_owner_review")
                                    .and_then(serde_json::Value::as_bool)
                                    == Some(true)
                                {
                                    posture.require_code_owner_reviews = true;
                                }
                            }
                        }
                        Some("required_status_checks") => {
                            if let Some(checks) = rule
                                .pointer("/parameters/required_status_checks")
                                .and_then(serde_json::Value::as_array)
                            {
                                for chk in checks {
                                    if let Some(ctx) =
                                        chk.get("context").and_then(serde_json::Value::as_str)
                                    {
                                        posture.required_status_checks.push(ctx.to_owned());
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    if !posture.protection_active
        && let Ok(legacy) = run_gh_api_json(&format!("repos/{repo}/branches/{branch}/protection"))
    {
        posture.protection_active = true;
        posture.source = "legacy-branch-protection".to_owned();
        let enforce_admins = legacy
            .pointer("/enforce_admins/enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        posture.bypass_allowed = !enforce_admins;
        if let Some(reviews) = legacy.get("required_pull_request_reviews") {
            posture.required_approving_review_count = reviews
                .get("required_approving_review_count")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            posture.dismiss_stale_reviews = reviews
                .get("dismiss_stale_reviews")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            posture.require_code_owner_reviews = reviews
                .get("require_code_owner_reviews")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
        }
        if let Some(ctxs) = legacy
            .pointer("/required_status_checks/contexts")
            .and_then(serde_json::Value::as_array)
        {
            for ctx in ctxs {
                if let Some(s) = ctx.as_str() {
                    posture.required_status_checks.push(s.to_owned());
                }
            }
        }
    }

    Ok(posture)
}

fn run_gh_api_json(endpoint: &str) -> Result<serde_json::Value> {
    let out = Command::new("gh")
        .args(["api", endpoint])
        .output()
        .with_context(|| format!("failed to invoke `gh api {endpoint}`"))?;
    if !out.status.success() {
        bail!(
            "gh api {endpoint} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    serde_json::from_slice(&out.stdout)
        .with_context(|| format!("invalid JSON returned by `gh api {endpoint}`"))
}

struct LoadedReceipt {
    filename: String,
    statement: InTotoStatement,
    verify: VerifyReport,
}

fn load_receipts_dir(dir: &Path, trusted_keys: &[TrustedKey]) -> Result<Vec<LoadedReceipt>> {
    let meta = fs::symlink_metadata(dir)
        .with_context(|| format!("cannot stat receipts directory {}", dir.display()))?;
    if is_link_or_reparse_point(&meta) || !meta.is_dir() {
        bail!(
            "receipts path `{}` is not a regular directory",
            dir.display()
        );
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            files.push(path);
        }
    }
    files.sort();
    let mut loaded = Vec::new();
    for path in files {
        let content = read_to_string_no_link(&path)?;
        let Ok(envelope) = serde_json::from_str::<DsseEnvelope>(&content) else {
            continue;
        };
        let Ok((_, statement)) = decode_envelope(&envelope) else {
            continue;
        };
        let verify = verify_receipt(
            &envelope,
            &VerifyOptions {
                trusted_keys,
                require_tier: None,
                expected_tree: None,
                expected_diff: None,
                expected_merge_group: None,
                require_approval: false,
                require_passkey: false,
                require_model_attested: false,
                max_age_hours: None,
            },
        );
        let filename = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        loaded.push(LoadedReceipt {
            filename,
            statement,
            verify,
        });
    }
    Ok(loaded)
}

pub fn reconcile_population(
    snapshot: &ScmSnapshot,
    receipts_dir: Option<&Path>,
    trusted_keys: &[TrustedKey],
) -> Result<ReconciliationReport> {
    let loaded = match receipts_dir {
        Some(dir) => load_receipts_dir(dir, trusted_keys)?,
        None => Vec::new(),
    };

    let mut matched_verified = 0usize;
    let mut matched_unverified_sig = 0usize;
    let mut unmatched_merges = 0usize;
    let mut rows = Vec::with_capacity(snapshot.merged_prs.len());

    for pr in &snapshot.merged_prs {
        let candidate = loaded.iter().find(|r| {
            let subj = &r.statement.subject[0];
            let pred = &r.statement.predicate;
            let by_merge_group = pr
                .merge_commit_sha
                .as_deref()
                .is_some_and(|mc| subj.digest.merge_group.as_deref() == Some(mc));
            let by_tree = pr
                .head_tree_sha
                .as_deref()
                .is_some_and(|tree| subj.digest.git_tree == tree);
            let by_pr = pred.change.pr_number == Some(pr.number);
            if by_merge_group || by_tree {
                true
            } else if by_pr {
                // Prevent PR-number spoofing across unrelated trees when tree is known.
                pr.head_tree_sha
                    .as_deref()
                    .is_none_or(|tree| subj.digest.git_tree == tree)
            } else {
                false
            }
        });

        match candidate {
            Some(rec) => {
                let first_run = rec.statement.predicate.runs.first();
                let harness = first_run.and_then(|r| r.harness.clone());
                let model_claim = first_run
                    .and_then(|r| r.model.as_ref())
                    .map(|m| m.id.clone());
                let model_trust = model_claim.as_ref().map(|_| "self_asserted".to_owned());

                let sig_verified = rec.verify.passed
                    && rec.verify.attestation_result.signature == AxisLevel::Affirming;
                let status = if sig_verified {
                    matched_verified += 1;
                    "verified-receipt"
                } else {
                    matched_unverified_sig += 1;
                    "unverified-receipt"
                };
                let note = if sig_verified {
                    format!(
                        "Matched via signed receipt (signer {}, tree {}..)",
                        rec.verify.signer_key_id.as_deref().unwrap_or("unknown"),
                        &rec.verify.subject_git_tree[..rec.verify.subject_git_tree.len().min(8)]
                    )
                } else if rec.verify.reasons.is_empty() {
                    "Matched change digest, but signature is unverified".to_owned()
                } else {
                    rec.verify.reasons.join("; ")
                };

                rows.push(PrReconciliationRow {
                    number: pr.number,
                    title: pr.title.clone(),
                    merged_at: pr.merged_at.clone(),
                    merge_commit_sha: pr.merge_commit_sha.clone(),
                    head_tree_sha: pr.head_tree_sha.clone(),
                    author: pr.author.clone(),
                    status: status.to_owned(),
                    receipt_file: Some(rec.filename.clone()),
                    tier: Some(rec.verify.tier.as_str().to_owned()),
                    harness,
                    model_claim,
                    model_trust_class: model_trust,
                    note,
                });
            }
            None => {
                unmatched_merges += 1;
                rows.push(PrReconciliationRow {
                    number: pr.number,
                    title: pr.title.clone(),
                    merged_at: pr.merged_at.clone(),
                    merge_commit_sha: pr.merge_commit_sha.clone(),
                    head_tree_sha: pr.head_tree_sha.clone(),
                    author: pr.author.clone(),
                    status: "unmatched-merge".to_owned(),
                    receipt_file: None,
                    tier: None,
                    harness: None,
                    model_claim: None,
                    model_trust_class: None,
                    note: "No signed change receipt found for this merge".to_owned(),
                });
            }
        }
    }

    let mut protection_findings = Vec::new();
    let prot = &snapshot.protection;
    if !prot.protection_active {
        protection_findings.push(format!(
            "No active branch protection or ruleset found on `{}`",
            snapshot.default_branch
        ));
    }
    if prot.bypass_allowed {
        let actors = if prot.bypass_actors.is_empty() {
            "admin/actor bypass enabled".to_owned()
        } else {
            prot.bypass_actors.join(", ")
        };
        protection_findings.push(format!("Branch protection bypass permitted ({actors})"));
    }
    if prot.required_approving_review_count == 0 {
        protection_findings
            .push("Required approving review count is 0 on protected default branch".to_owned());
    }
    if !prot.dismiss_stale_reviews {
        protection_findings
            .push("Stale PR approvals are not dismissed when new commits are pushed".to_owned());
    }
    if prot.required_status_checks.is_empty() {
        protection_findings.push(
            "No required CI status checks enforce receipt or test verification before merge"
                .to_owned(),
        );
    }

    let total_merges = snapshot.merged_prs.len();
    let coverage_pct = if total_merges == 0 {
        0.0
    } else {
        ((matched_verified as f64) / (total_merges as f64)) * 100.0
    };

    let population_completeness = if total_merges == 0 {
        AxisLevel::Warning
    } else if unmatched_merges == 0
        && matched_unverified_sig == 0
        && prot.protection_active
        && !prot.bypass_allowed
    {
        AxisLevel::Affirming
    } else {
        AxisLevel::Contraindicated
    };

    let cc8_status = if unmatched_merges == 0 && prot.required_approving_review_count > 0 {
        "Satisfied"
    } else if matched_verified > 0 {
        "Partial — gaps listed"
    } else {
        "Unreconciled — baseline gap"
    };
    let cc4_status = if population_completeness == AxisLevel::Affirming {
        "Complete"
    } else {
        "Contraindicated — gaps detected"
    };

    let controls = vec![
        Soc2ControlMapping {
            criterion: "CC8.1".to_owned(),
            domain: "Change Management".to_owned(),
            status: cc8_status.to_owned(),
            evidence: format!(
                "{matched_verified}/{total_merges} merged PRs carry verified tree+diff DSSE receipts; active ruleset checks: {}",
                if prot.required_status_checks.is_empty() {
                    "none".to_owned()
                } else {
                    prot.required_status_checks.join(", ")
                }
            ),
            gap: format!(
                "{unmatched_merges} unmatched merge(s); required PR approvals = {}",
                prot.required_approving_review_count
            ),
        },
        Soc2ControlMapping {
            criterion: "CC6.1".to_owned(),
            domain: "Logical Access & Policy".to_owned(),
            status: if !prot.bypass_allowed {
                "Enforced"
            } else {
                "Bypass open"
            }
            .to_owned(),
            evidence: format!(
                "Protection source: {} ({})",
                prot.source,
                if prot.ruleset_names.is_empty() {
                    "default branch".to_owned()
                } else {
                    prot.ruleset_names.join(", ")
                }
            ),
            gap: if prot.bypass_allowed {
                "Admin or actor bypass enabled on target branch".to_owned()
            } else {
                "None detected in branch rulesets".to_owned()
            },
        },
        Soc2ControlMapping {
            criterion: "CC6.2 / CC6.3".to_owned(),
            domain: "Key & Approver Registration".to_owned(),
            status: if trusted_keys.is_empty() {
                "No verifying keys configured"
            } else {
                "Key inventory active"
            }
            .to_owned(),
            evidence: format!(
                "{} trusted Ed25519 verifying key(s) supplied for offline validation",
                trusted_keys.len()
            ),
            gap: if trusted_keys.is_empty() {
                "Supply --public-key keys to bind receipts to organizational signers".to_owned()
            } else {
                "None".to_owned()
            },
        },
        Soc2ControlMapping {
            criterion: "CC7.2".to_owned(),
            domain: "Anomaly & Exception Monitoring".to_owned(),
            status: "Observed".to_owned(),
            evidence: format!(
                "Exceptions surfaced: {unmatched_merges} unmatched merge(s), {matched_unverified_sig} unverified signature(s), {} ruleset finding(s)",
                protection_findings.len()
            ),
            gap: if protection_findings.is_empty() && unmatched_merges == 0 {
                "None".to_owned()
            } else {
                protection_findings.join("; ")
            },
        },
        Soc2ControlMapping {
            criterion: "CC7.3 / CC7.4".to_owned(),
            domain: "Incident Reconstruction & Retention".to_owned(),
            status: "Offline-verifiable DSSE".to_owned(),
            evidence: "Each matched receipt carries immutable gitTree, canonical diffSha256, mergeGroup, scope exclusions, and trustClasses".to_owned(),
            gap: "Retain receipts & SCM ruleset snapshots >= 6 months for Type II audit window".to_owned(),
        },
        Soc2ControlMapping {
            criterion: "CC4.1 / CC4.2".to_owned(),
            domain: "Population Completeness & Deficiencies".to_owned(),
            status: cc4_status.to_owned(),
            evidence: format!(
                "100% of {total_merges} merged PRs in last {}d reconciled against receipts + SCM rulesets ({coverage_pct:.1}% verified)",
                snapshot.window_days
            ),
            gap: format!(
                "{unmatched_merges} unmatched merge(s) outside receipt coverage"
            ),
        },
        Soc2ControlMapping {
            criterion: "PI1.1".to_owned(),
            domain: "Processing Integrity (Optional)".to_owned(),
            status: "Canonical diff bound".to_owned(),
            evidence: "Patch canonicalization (`base-diff-v1`) survives squash and rebase merges without commit-SHA drift".to_owned(),
            gap: "Model identity remains `self_asserted` until labs issue signed session transcripts".to_owned(),
        },
    ];

    Ok(ReconciliationReport {
        generated_at: Utc::now().to_rfc3339(),
        repo: snapshot.repo.clone(),
        default_branch: snapshot.default_branch.clone(),
        window_days: snapshot.window_days,
        population_completeness,
        total_merges,
        matched_verified,
        matched_unverified_sig,
        unmatched_merges,
        coverage_pct,
        protection: snapshot.protection.clone(),
        protection_findings,
        scope_excluded: default_scope_excluded(),
        controls,
        rows,
    })
}

pub fn render_reconciliation_markdown(report: &ReconciliationReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# Agent Change Reconciliation & SOC 2 Evidence Packet — {}\n\n",
        report.repo
    ));
    out.push_str(&format!(
        "- **Generated:** {}\n- **Branch:** `{}`\n- **Window:** last {} days\n- **Population completeness (`CC4.1`):** `{}` ({}/{} verified merges, {:.1}%)\n- **Bypass allowed:** `{}` (`{}`)\n\n",
        report.generated_at,
        report.default_branch,
        report.window_days,
        report.population_completeness.as_str(),
        report.matched_verified,
        report.total_merges,
        report.coverage_pct,
        report.protection.bypass_allowed,
        report.protection.source,
    ));
    out.push_str("## SOC 2 Trust Services Criteria Mapping\n\n| Criterion | Domain | Status | Observed Evidence | Gap / Action |\n|---|---|---|---|---|\n");
    for c in &report.controls {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            c.criterion, c.domain, c.status, c.evidence, c.gap
        ));
    }
    if !report.protection_findings.is_empty() {
        out.push_str("\n## Branch Ruleset & Control Findings\n\n");
        for f in &report.protection_findings {
            out.push_str(&format!("- {f}\n"));
        }
    }
    out.push_str("\n## Merge Population Reconciliation\n\n| PR | Title | Merged | Merge SHA | Status | Receipt | Harness / Model (Trust) |\n|---|---|---|---|---|---|---|\n");
    for r in &report.rows {
        let model_info = match (&r.harness, &r.model_claim, &r.model_trust_class) {
            (Some(h), Some(m), Some(tc)) => format!("{h} / {m} (`{tc}`)"),
            (Some(h), None, _) => h.clone(),
            _ => "—".to_owned(),
        };
        let sha_short = r
            .merge_commit_sha
            .as_deref()
            .map(|s| &s[..s.len().min(7)])
            .unwrap_or("—");
        out.push_str(&format!(
            "| #{} | {} | {} | `{}` | `{}` | {} | {} |\n",
            r.number,
            r.title.replace('|', "\\|"),
            r.merged_at,
            sha_short,
            r.status,
            r.receipt_file.as_deref().unwrap_or("—"),
            model_info
        ));
    }
    out.push_str("\n## Scope Exclusions\n\n");
    for item in &report.scope_excluded {
        out.push_str(&format!("- {item}\n"));
    }
    out
}

pub fn render_reconciliation_html(report: &ReconciliationReport) -> String {
    use crate::commands::escape_html;

    let status_pill = match report.population_completeness {
        AxisLevel::Affirming => ("AFFIRMING", "#166534", "#dcfce7"),
        AxisLevel::Warning => ("WARNING", "#92400e", "#fef3c7"),
        AxisLevel::Contraindicated | AxisLevel::None => {
            ("CONTRADICTED / GAPS", "#991b1b", "#fee2e2")
        }
    };

    let mut controls_rows = String::new();
    for c in &report.controls {
        controls_rows.push_str(&format!(
            "<tr><td><strong>{}</strong></td><td>{}</td><td><span class=\"pill\">{}</span ></td><td>{}</td><td>{}</td></tr>",
            escape_html(&c.criterion),
            escape_html(&c.domain),
            escape_html(&c.status),
            escape_html(&c.evidence),
            escape_html(&c.gap),
        ));
    }

    let mut findings_html = String::new();
    if report.protection_findings.is_empty() {
        findings_html
            .push_str("<li class=\"ok\">No ruleset or branch protection gaps detected.</li>");
    } else {
        for f in &report.protection_findings {
            findings_html.push_str(&format!("<li>{}</li>", escape_html(f)));
        }
    }

    let mut excluded_html = String::new();
    for e in &report.scope_excluded {
        excluded_html.push_str(&format!("<li>{}</li>", escape_html(e)));
    }

    let mut merge_rows = String::new();
    for r in &report.rows {
        let badge = match r.status.as_str() {
            "verified-receipt" => "<span class=\"badge ok\">verified-receipt</span>",
            "unverified-receipt" => "<span class=\"badge warn\">unverified-receipt</span>",
            _ => "<span class=\"badge gap\">unmatched-merge</span>",
        };
        let sha_short = r
            .merge_commit_sha
            .as_deref()
            .map(|s| &s[..s.len().min(7)])
            .unwrap_or("—");
        let tree_short = r
            .head_tree_sha
            .as_deref()
            .map(|s| &s[..s.len().min(7)])
            .unwrap_or("—");
        let agent_cell = match (&r.harness, &r.model_claim) {
            (Some(h), Some(m)) => format!(
                "{} / {} <span class=\"trust-tag\">self_asserted</span>",
                escape_html(h),
                escape_html(m)
            ),
            (Some(h), None) => escape_html(h),
            _ => "<span class=\"muted\">none recorded</span>".to_owned(),
        };
        merge_rows.push_str(&format!(
            "<tr><td>#{}</td><td>{}</td><td><code>{}</code></td><td><code>{}</code></td><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            r.number,
            escape_html(&r.title),
            escape_html(r.merged_at.get(..10).unwrap_or(&r.merged_at)),
            escape_html(sha_short),
            escape_html(tree_short),
            badge,
            escape_html(r.receipt_file.as_deref().unwrap_or("—")),
            agent_cell,
            escape_html(&r.note),
        ));
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Base Auditor Evidence Packet — {repo}</title>
<style>
  :root {{ --fg:#0f172a; --muted:#475569; --border:#cbd5e1; --bg:#ffffff; --panel:#f8fafc; }}
  * {{ box-sizing:border-box; }}
  body {{ font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif; color:var(--fg); background:var(--bg); margin:0; padding:32px; line-height:1.45; }}
  .container {{ max-width:1160px; margin:0 auto; }}
  header {{ display:flex; justify-content:space-between; align-items:flex-start; gap:16px; border-bottom:2px solid var(--fg); padding-bottom:16px; margin-bottom:24px; }}
  h1 {{ margin:0 0 6px; font-size:22px; }}
  .sub {{ color:var(--muted); font-size:13px; }}
  .status {{ padding:6px 12px; border-radius:6px; font-weight:700; font-size:12px; color:{st_fg}; background:{st_bg}; white-space:nowrap; }}
  .kpis {{ display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); gap:12px; margin-bottom:24px; }}
  .kpi {{ background:var(--panel); border:1px solid var(--border); border-radius:8px; padding:14px; }}
  .kpi .label {{ font-size:11px; text-transform:uppercase; letter-spacing:.05em; color:var(--muted); }}
  .kpi .val {{ font-size:24px; font-weight:700; margin-top:4px; }}
  section {{ margin-bottom:26px; }}
  h2 {{ font-size:15px; text-transform:uppercase; letter-spacing:.04em; border-bottom:1px solid var(--border); padding-bottom:6px; margin:0 0 12px; }}
  table {{ width:100%; border-collapse:collapse; font-size:12.5px; }}
  th, td {{ border:1px solid var(--border); padding:8px 10px; text-align:left; vertical-align:top; }}
  th {{ background:var(--panel); font-weight:600; }}
  .badge, .pill, .trust-tag {{ display:inline-block; padding:2px 7px; border-radius:4px; font-size:11px; font-weight:600; }}
  .badge.ok {{ background:#dcfce7; color:#166534; }}
  .badge.warn {{ background:#fef3c7; color:#92400e; }}
  .badge.gap {{ background:#fee2e2; color:#991b1b; }}
  .pill {{ background:#e2e8f0; color:#1e293b; }}
  .trust-tag {{ background:#fef3c7; color:#92400e; border:1px solid #f59e0b; }}
  .muted {{ color:var(--muted); }}
  .grid2 {{ display:grid; grid-template-columns:1fr 1fr; gap:16px; }}
  .box {{ background:var(--panel); border:1px solid var(--border); border-radius:8px; padding:14px; font-size:13px; }}
  ul {{ margin:6px 0 0 18px; padding:0; }}
  @media print {{ body {{ padding:12px; }} .container {{ max-width:none; }} }}
</style>
</head>
<body>
<div class="container">
  <header>
    <div>
      <h1>Agent Change Evidence &amp; SCM Population Reconciliation Packet</h1>
      <div class="sub">Repository: <strong>{repo}</strong> · Default branch: <code>{branch}</code> · Window: last {days} days · Generated: {generated}</div>
    </div>
    <div class="status">populationCompleteness: {st_label}</div>
  </header>

  <div class="kpis">
    <div class="kpi"><div class="label">Merged PRs in Window</div><div class="val">{total}</div></div>
    <div class="kpi"><div class="label">Verified DSSE Receipts</div><div class="val">{verified} ({cov:.1}%)</div></div>
    <div class="kpi"><div class="label">Unmatched Merges (Gaps)</div><div class="val">{unmatched}</div></div>
    <div class="kpi"><div class="label">Bypass Allowed</div><div class="val">{bypass}</div></div>
  </div>

  <section>
    <h2>SOC 2 Trust Services Criteria (AICPA TSC Mapping)</h2>
    <table>
      <thead><tr><th>Criterion</th><th>Control Domain</th><th>Posture</th><th>Observed Control Evidence</th><th>Open Gap / Audit Action</th></tr></thead>
      <tbody>{controls_rows}</tbody>
    </table>
  </section>

  <section class="grid2">
    <div class="box">
      <strong>SCM Protection &amp; Bypass Posture ({prot_source})</strong>
      <ul>{findings_html}</ul>
    </div>
    <div class="box">
      <strong>Explicit Scope Exclusions (Honest Boundaries)</strong>
      <ul>{excluded_html}</ul>
    </div>
  </section>

  <section>
    <h2>Merged Pull Request Population Sample ({total} PRs)</h2>
    <table>
      <thead><tr><th>PR</th><th>Title</th><th>Merged</th><th>Merge SHA</th><th>Tree</th><th>Reconciliation</th><th>Receipt</th><th>Harness / Model</th><th>Verification Notes</th></tr></thead>
      <tbody>{merge_rows}</tbody>
    </table>
  </section>
</div>
</body>
</html>
"#,
        repo = escape_html(&report.repo),
        branch = escape_html(&report.default_branch),
        days = report.window_days,
        generated = escape_html(&report.generated_at),
        st_label = st_label_for(report.population_completeness),
        st_fg = status_pill.1,
        st_bg = status_pill.2,
        total = report.total_merges,
        verified = report.matched_verified,
        cov = report.coverage_pct,
        unmatched = report.unmatched_merges,
        bypass = if report.protection.bypass_allowed {
            "Yes (gap)"
        } else {
            "No"
        },
        controls_rows = controls_rows,
        prot_source = escape_html(&report.protection.source),
        findings_html = findings_html,
        excluded_html = excluded_html,
        merge_rows = merge_rows,
    )
}

fn st_label_for(level: AxisLevel) -> &'static str {
    level.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsse_sign_verify_and_tamper_detection() {
        let kp = generate_keypair(Some("test-ci".to_owned()));
        let sk = parse_secret_key(&kp.secret_key).unwrap();
        let pk = parse_public_key(&kp.public_key).unwrap();
        assert_eq!(pk.key_id, kp.key_id);

        let stmt = InTotoStatement {
            statement_type: IN_TOTO_STATEMENT_TYPE.to_owned(),
            subject: vec![StatementSubject {
                name: "github.com/smithdak/base".to_owned(),
                digest: SubjectDigest {
                    git_tree: "a".repeat(40),
                    diff_sha256: "b".repeat(64),
                    merge_group: None,
                },
            }],
            predicate_type: AGENT_CHANGE_PREDICATE_TYPE.to_owned(),
            predicate: AgentChangePredicate {
                schema: SCHEMA_VERSION.to_owned(),
                repo: RepoInfo {
                    host: "github.com".to_owned(),
                    name: "smithdak/base".to_owned(),
                    default_branch: "main".to_owned(),
                },
                change: ChangeDetails {
                    base_tree: "0".repeat(40),
                    head_tree: "a".repeat(40),
                    diff: DiffSummary {
                        sha256: "b".repeat(64),
                        files: 1,
                        additions: 2,
                        deletions: 0,
                    },
                    derivation: "git-diff".to_owned(),
                    merge_strategy: None,
                    pr_number: None,
                },
                scope: ScopeBlock {
                    included: vec!["repo-diff".to_owned()],
                    excluded: default_scope_excluded(),
                },
                runs: Vec::new(),
                approvals: Vec::new(),
                trust_classes: BTreeMap::from([(
                    "change.diff.sha256".to_owned(),
                    TrustClass::IssuerObserved,
                )]),
                trust: TrustBlock {
                    tier: ReceiptTier::LocalSigned,
                    signed_at: Utc::now().to_rfc3339(),
                    signer: SignerInfo {
                        key_id: kp.key_id.clone(),
                        principal: "test-ci".to_owned(),
                    },
                    witness: None,
                },
            },
        };

        let env = sign_statement(&sk, &stmt).unwrap();
        let report = verify_receipt(
            &env,
            &VerifyOptions {
                trusted_keys: std::slice::from_ref(&pk),
                require_tier: Some(ReceiptTier::LocalSigned),
                expected_tree: Some(&"a".repeat(40)),
                expected_diff: Some(&"b".repeat(64)),
                expected_merge_group: None,
                require_approval: false,
                require_passkey: false,
                require_model_attested: false,
                max_age_hours: Some(24),
            },
        );
        assert!(report.passed);
        assert_eq!(report.attestation_result.signature, AxisLevel::Affirming);
        assert_eq!(
            report.attestation_result.subject_binding,
            AxisLevel::Affirming
        );
        assert_eq!(report.attestation_result.model_identity, AxisLevel::None);

        let mut tampered = env.clone();
        let mut raw = B64.decode(&tampered.payload).unwrap();
        raw[0] = b' ';
        tampered.payload = B64.encode(&raw);
        let bad = verify_receipt(
            &tampered,
            &VerifyOptions {
                trusted_keys: &[pk],
                require_tier: None,
                expected_tree: None,
                expected_diff: None,
                expected_merge_group: None,
                require_approval: false,
                require_passkey: false,
                require_model_attested: false,
                max_age_hours: None,
            },
        );
        assert!(!bad.passed);
        assert_eq!(bad.attestation_result.signature, AxisLevel::Contraindicated);
    }

    #[test]
    fn canonical_diff_vectors_are_pinned_and_crlf_normalized() {
        let vectors = verify_canonical_diff_vectors().unwrap();
        assert_eq!(vectors.len(), 5);
        let lf = b"diff --git a/hello.txt b/hello.txt\nindex 3b18e51..ce01362 100644\n--- a/hello.txt\n+++ b/hello.txt\n@@ -1 +1 @@\n-hello world\n+hello\n";
        assert_eq!(canonical_diff_digest(lf), vectors[3].expected_sha256);
    }
}
