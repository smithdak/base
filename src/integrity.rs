use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

#[cfg(windows)]
pub(crate) fn is_link_or_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub(crate) fn is_link_or_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

pub(crate) fn read_regular_no_link(path: &Path) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(|| format!("cannot stat {}", path.display())),
    };
    if is_link_or_reparse_point(&meta) || !meta.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(Some(bytes))
}

pub(crate) enum RelativePathState {
    Missing,
    RegularFile,
    RegularDir,
    LinkOrReparse(String),
    Other,
}

pub(crate) fn probe_relative_path(root: &Path, relative: &str) -> Result<RelativePathState> {
    if validate_relative_path(relative, "relative path").is_err() {
        return Ok(RelativePathState::Other);
    }
    let mut current = root.to_path_buf();
    let mut traversed = Vec::new();
    let components: Vec<&str> = relative.split('/').collect();
    for (idx, component) in components.iter().enumerate() {
        current.push(component);
        traversed.push(*component);
        let meta = match fs::symlink_metadata(&current) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(RelativePathState::Missing);
            }
            Err(err) => {
                return Err(err).with_context(|| format!("cannot stat {}", current.display()));
            }
        };
        if is_link_or_reparse_point(&meta) {
            return Ok(RelativePathState::LinkOrReparse(traversed.join("/")));
        }
        if idx + 1 == components.len() {
            return Ok(if meta.is_file() {
                RelativePathState::RegularFile
            } else if meta.is_dir() {
                RelativePathState::RegularDir
            } else {
                RelativePathState::Other
            });
        }
        if !meta.is_dir() {
            return Ok(RelativePathState::Other);
        }
    }
    Ok(RelativePathState::Missing)
}

pub(crate) fn read_safe_relative_file(root: &Path, relative: &str) -> Result<Option<Vec<u8>>> {
    if !matches!(
        probe_relative_path(root, relative)?,
        RelativePathState::RegularFile
    ) {
        return Ok(None);
    }
    let current = relative
        .split('/')
        .fold(root.to_path_buf(), |acc, part| acc.join(part));
    let bytes = fs::read(&current).with_context(|| format!("cannot read {}", current.display()))?;
    Ok(Some(bytes))
}

pub(crate) fn read_to_string_no_link(path: &Path) -> Result<String> {
    let meta =
        fs::symlink_metadata(path).with_context(|| format!("cannot stat {}", path.display()))?;
    if is_link_or_reparse_point(&meta) {
        bail!(
            "refusing to follow symlink or reparse point {}",
            path.display()
        );
    }
    fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
}

pub fn digest(content: &[u8]) -> String {
    let bytes = Sha256::digest(content);
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut output, "{byte:02x}").expect("write to string");
    }
    output
}

pub(crate) fn generated_digest(content: &[u8]) -> String {
    let Ok(text) = std::str::from_utf8(content) else {
        return digest(content);
    };
    if !text.contains("\r\n") {
        return digest(content);
    }
    digest(text.replace("\r\n", "\n").as_bytes())
}

/// Compute lowercase hex RFC 2104 HMAC-SHA256 for `message` under `key`.
pub fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let mut k_prime = [0_u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        k_prime[..hashed.len()].copy_from_slice(&hashed);
    } else {
        k_prime[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0_u8; BLOCK_SIZE];
    let mut opad = [0_u8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] = k_prime[i] ^ 0x36;
        opad[i] = k_prime[i] ^ 0x5c;
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let mac = outer.finalize();

    let mut output = String::with_capacity(mac.len() * 2);
    for byte in mac {
        write!(&mut output, "{byte:02x}").expect("write to string");
    }
    output
}

/// Constant-time comparison for equal-length digests/tokens.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

pub const MIN_SIGNING_KEY_BYTES: usize = 16;
const MAX_SIGNING_KEY_BYTES: usize = 64 * 1024;

/// Load a symmetric HMAC signing key from `--key-file` or `BASE_SIGNING_KEY`.
pub fn load_signing_key(key_file: Option<&Path>) -> Result<Option<Vec<u8>>> {
    if let Some(path) = key_file {
        let link_meta = fs::symlink_metadata(path)
            .with_context(|| format!("cannot stat signing key {}", path.display()))?;
        if is_link_or_reparse_point(&link_meta) {
            bail!(
                "refusing to follow symlink or reparse point signing key {}",
                path.display()
            );
        }
        if !link_meta.is_file() {
            bail!(
                "signing key path `{}` is not a regular file",
                path.display()
            );
        }
        let mut file = fs::File::open(path)
            .with_context(|| format!("cannot open signing key {}", path.display()))?;
        let file_meta = file
            .metadata()
            .with_context(|| format!("cannot inspect opened signing key {}", path.display()))?;
        if !file_meta.is_file() {
            bail!(
                "signing key path `{}` is not a regular file",
                path.display()
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if link_meta.dev() != file_meta.dev() || link_meta.ino() != file_meta.ino() {
                bail!(
                    "signing key path `{}` changed concurrently during open",
                    path.display()
                );
            }
        }
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(&mut file, (MAX_SIGNING_KEY_BYTES + 1) as u64),
            &mut bytes,
        )
        .with_context(|| format!("cannot read signing key {}", path.display()))?;
        if bytes.len() > MAX_SIGNING_KEY_BYTES {
            bail!(
                "signing key `{}` exceeds maximum {} bytes",
                path.display(),
                MAX_SIGNING_KEY_BYTES
            );
        }
        while bytes.last().is_some_and(|b| matches!(b, b'\n' | b'\r')) {
            bytes.pop();
        }
        if bytes.is_empty() || bytes.iter().all(|b| b.is_ascii_whitespace()) {
            bail!("signing key file `{}` is empty", path.display());
        }
        if bytes.len() < MIN_SIGNING_KEY_BYTES {
            bail!(
                "signing key in `{}` must be at least {MIN_SIGNING_KEY_BYTES} bytes (got {} bytes)",
                path.display(),
                bytes.len()
            );
        }
        return Ok(Some(bytes));
    }

    match std::env::var("BASE_SIGNING_KEY") {
        Ok(value) => {
            let trimmed = value.trim_end_matches(['\r', '\n']);
            if trimmed.trim().is_empty() {
                bail!("BASE_SIGNING_KEY is set but empty");
            }
            let bytes = trimmed.as_bytes().to_vec();
            if bytes.len() < MIN_SIGNING_KEY_BYTES {
                bail!(
                    "BASE_SIGNING_KEY must be at least {MIN_SIGNING_KEY_BYTES} bytes (got {} bytes)",
                    bytes.len()
                );
            }
            Ok(Some(bytes))
        }
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            bail!("BASE_SIGNING_KEY is not valid UTF-8; pass --key-file instead")
        }
    }
}

pub(crate) struct ApprovalSigningFields<'a> {
    pub run: &'a str,
    pub gate: &'a str,
    pub verdict: &'a str,
    pub by: &'a str,
    pub at: &'a str,
    pub note: Option<&'a str>,
    pub request_sha256: &'a str,
    pub required_verifier: Option<&'a str>,
    pub evidence_path: Option<&'a str>,
    pub evidence_sha256: Option<&'a str>,
    pub git_head: Option<&'a str>,
}

/// Deterministic, newline-delimited canonical payload signed/verified by HMAC-SHA256.
pub(crate) fn canonical_approval_signing_payload(fields: &ApprovalSigningFields<'_>) -> Vec<u8> {
    format!(
        "base-approval-v1\nrun={}\ngate={}\nverdict={}\nby={}\nat={}\nnote={}\nrequest-sha256={}\nrequired-verifier={}\nevidence-path={}\nevidence-sha256={}\ngit-head={}\n",
        fields.run,
        fields.gate,
        fields.verdict,
        fields.by,
        fields.at,
        fields.note.unwrap_or(""),
        fields.request_sha256,
        fields.required_verifier.unwrap_or(""),
        fields.evidence_path.unwrap_or(""),
        fields.evidence_sha256.unwrap_or(""),
        fields.git_head.unwrap_or(""),
    )
    .into_bytes()
}

pub(crate) struct VerifierCheckSigningFields<'a> {
    pub id: &'a str,
    pub verdict: &'a str,
    pub exit_code: Option<i32>,
    pub stdout_sha256: &'a str,
    pub stderr_sha256: &'a str,
    pub output_truncated: bool,
}

pub(crate) struct VerifierSigningFields<'a> {
    pub suite: &'a str,
    pub verdict: &'a str,
    pub started_at: &'a str,
    pub finished_at: &'a str,
    pub evidence_path: Option<&'a str>,
    pub sequence: Option<u64>,
    pub git_head: Option<&'a str>,
    pub suite_sha256: Option<&'a str>,
    pub checks: &'a [VerifierCheckSigningFields<'a>],
}

/// Deterministic canonical payload for signing verifier evidence receipts (`base-verifier-v1`).
pub(crate) fn canonical_verifier_signing_payload(fields: &VerifierSigningFields<'_>) -> Vec<u8> {
    let mut out = format!(
        "base-verifier-v1\nsuite={}\nverdict={}\nstarted-at={}\nfinished-at={}\nevidence-path={}\nsequence={}\ngit-head={}\nsuite-sha256={}\ncheck-count={}\n",
        fields.suite,
        fields.verdict,
        fields.started_at,
        fields.finished_at,
        fields.evidence_path.unwrap_or(""),
        fields.sequence.map(|n| n.to_string()).unwrap_or_default(),
        fields.git_head.unwrap_or(""),
        fields.suite_sha256.unwrap_or(""),
        fields.checks.len(),
    );
    for check in fields.checks {
        let exit = check
            .exit_code
            .map(|c| c.to_string())
            .unwrap_or_else(|| "none".to_owned());
        let _ = writeln!(
            out,
            "check={}|{}|{}|{}|{}|{}",
            check.id,
            check.verdict,
            exit,
            check.stdout_sha256,
            check.stderr_sha256,
            check.output_truncated
        );
    }
    out.into_bytes()
}

pub fn validate_relative_path(value: &str, kind: &str) -> Result<()> {
    let path = Path::new(value);
    if value.trim().is_empty()
        || value != value.trim()
        || path.has_root()
        || value.contains(':')
        || value.contains('\\')
        || value.chars().any(char::is_control)
        || value.split('/').any(|component| {
            component.is_empty()
                || matches!(component, "." | "..")
                || !portable_component(component)
        })
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        bail!("{kind} must be a clean relative path, got `{value}`");
    }
    Ok(())
}

pub fn portable_component(component: &str) -> bool {
    if component.is_empty()
        || component.ends_with(['.', ' '])
        || component
            .chars()
            .any(|character| character.is_control() || "<>\"|?*:".contains(character))
    {
        return false;
    }
    let stem = component
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
}

pub fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Linear-time, ReDoS-free wildcard match (`*` = zero or more chars, `?` = one char).
fn wildcard_match(pattern: &str, text: &str, case_insensitive: bool) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;

    while ti < txt.len() {
        if pi < pat.len()
            && (pat[pi] == '?'
                || (if case_insensitive {
                    pat[pi].eq_ignore_ascii_case(&txt[ti])
                } else {
                    pat[pi] == txt[ti]
                }))
        {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            star_ti += 1;
            ti = star_ti;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == '*' {
        pi += 1;
    }
    pi == pat.len()
}

/// Match a canonical tool-name glob (`*`, `?`, case-insensitive).
pub fn tool_glob_match(pattern: &str, candidate: &str) -> bool {
    wildcard_match(pattern, candidate, true)
}

fn strip_ads_suffix(part: &str) -> &str {
    // Strip NTFS Alternate Data Stream suffixes (`file:stream` / `file::$DATA`).
    match part.find(':') {
        Some(idx) if idx > 0 => &part[..idx],
        _ => part,
    }
}

fn clean_candidate_segment(part: &str, trim_win_dots: bool) -> &str {
    if part == ".." || part == "." {
        return part;
    }
    let no_ads = strip_ads_suffix(part);
    if trim_win_dots && cfg!(windows) {
        no_ads.trim_end_matches(['.', ' '])
    } else {
        no_ads
    }
}

/// Linear-time path-segment glob matcher (`*` within a segment, `**` across 0+ segments, `?` one non-`/` char).
pub fn glob_match(pattern: &str, candidate: &str) -> bool {
    let normalize_segments = |raw: &str, is_candidate: bool| -> Vec<String> {
        let unified = raw.trim().replace('\\', "/");
        unified
            .split('/')
            .enumerate()
            .filter_map(|(idx, part)| {
                if part.is_empty() || part == "." {
                    return None;
                }
                let preserve_drive = idx == 0
                    && part.len() == 2
                    && part.as_bytes()[0].is_ascii_alphabetic()
                    && part.as_bytes()[1] == b':';
                let cleaned = if !is_candidate || preserve_drive {
                    part
                } else {
                    clean_candidate_segment(part, true)
                };
                if cleaned.is_empty() {
                    None
                } else {
                    Some(cleaned.to_owned())
                }
            })
            .collect()
    };
    let pat = normalize_segments(pattern, false);
    let cand = normalize_segments(candidate, true);
    let case_insensitive = cfg!(any(windows, target_os = "macos"));

    let (mut pi, mut ci) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ci: usize = 0;

    while ci < cand.len() {
        if pi < pat.len() && pat[pi] == "**" {
            star_pi = Some(pi);
            star_ci = ci;
            pi += 1;
        } else if pi < pat.len() && wildcard_match(&pat[pi], &cand[ci], case_insensitive) {
            pi += 1;
            ci += 1;
        } else if let Some(sp) = star_pi {
            star_ci += 1;
            ci = star_ci;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == "**" {
        pi += 1;
    }
    pi == pat.len()
}

fn strip_extended_prefix(path: &str) -> String {
    if path
        .as_bytes()
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"//?/UNC/"))
    {
        return format!("//{}", &path[8..]);
    }
    path.strip_prefix("//?/")
        .or_else(|| path.strip_prefix("//./"))
        .unwrap_or(path)
        .to_owned()
}

fn is_abs_slash_path(path: &str) -> bool {
    path.starts_with('/') || path.as_bytes().get(1).is_some_and(|byte| *byte == b':')
}

fn lexical_clean_abs(path: &str) -> String {
    let cleaned = strip_extended_prefix(path);
    let (prefix, rest) = if let Some(unc) = cleaned.strip_prefix("//") {
        let mut parts = unc.splitn(3, '/');
        match (parts.next(), parts.next()) {
            (Some(server), Some(share)) => {
                (format!("//{server}/{share}"), parts.next().unwrap_or(""))
            }
            _ => ("//".to_owned(), unc),
        }
    } else if cleaned.as_bytes().get(1).is_some_and(|b| *b == b':') {
        let drive = &cleaned[..2];
        let rest = cleaned[2..].trim_start_matches('/');
        (format!("{drive}/"), rest)
    } else {
        ("/".to_owned(), cleaned.trim_start_matches('/'))
    };

    let mut stack: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        let part = clean_candidate_segment(part, true);
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    if prefix.ends_with('/') {
        format!("{prefix}{}", stack.join("/"))
    } else if stack.is_empty() {
        prefix
    } else {
        format!("{prefix}/{}", stack.join("/"))
    }
}

fn strip_root_prefix<'a>(candidate: &'a str, root: &str) -> Option<&'a str> {
    if root.is_empty() {
        return None;
    }
    let root = root.trim_end_matches('/');
    let effective_root = if root.is_empty() { "/" } else { root };
    if effective_root == "/" {
        return candidate.strip_prefix('/');
    }
    let matches_prefix = if cfg!(any(windows, target_os = "macos")) {
        candidate
            .get(..effective_root.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(effective_root))
    } else {
        candidate.starts_with(effective_root)
    };
    if !matches_prefix {
        return None;
    }
    let rest = &candidate[effective_root.len()..];
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix('/')
    }
}

fn canonicalize_abs_with_existing_ancestor(clean_abs: &str) -> Option<String> {
    let mut cur = Path::new(clean_abs);
    let mut suffix_rev: Vec<&std::ffi::OsStr> = Vec::new();
    loop {
        if let Ok(canon) = cur.canonicalize() {
            let mut full = canon;
            for part in suffix_rev.into_iter().rev() {
                full.push(part);
            }
            let raw = strip_extended_prefix(&full.to_string_lossy().replace('\\', "/"));
            return Some(lexical_clean_abs(&raw));
        }
        let name = cur.file_name()?;
        suffix_rev.push(name);
        cur = cur.parent()?;
    }
}

/// Normalize a raw path from tool inputs into a clean repo-relative POSIX path,
/// resolving relative paths against `cwd` (or `project_root`) before bounds checking.
pub fn normalize_repo_path_from_cwd(
    raw: &str,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let slash_raw = strip_extended_prefix(&trimmed.replace('\\', "/"));
    if let Some(root) = project_root {
        let combined_abs = if is_abs_slash_path(&slash_raw) {
            slash_raw
        } else {
            let base = cwd.unwrap_or(root);
            let base_str = strip_extended_prefix(&base.to_string_lossy().replace('\\', "/"));
            format!("{}/{}", base_str.trim_end_matches('/'), slash_raw)
        };
        let clean_cand = lexical_clean_abs(&combined_abs);
        let root_str = strip_extended_prefix(&root.to_string_lossy().replace('\\', "/"));
        let clean_root = lexical_clean_abs(&root_str);
        if let Some(rel) = strip_root_prefix(&clean_cand, &clean_root) {
            return Some(rel.to_owned());
        }
        let canon_root_opt = root.canonicalize().ok().map(|canon_root| {
            let canon_str = strip_extended_prefix(&canon_root.to_string_lossy().replace('\\', "/"));
            lexical_clean_abs(&canon_str)
        });
        if let Some(clean_canon) = canon_root_opt.as_deref()
            && let Some(rel) = strip_root_prefix(&clean_cand, clean_canon)
        {
            return Some(rel.to_owned());
        }
        if let Some(canon_cand) = canonicalize_abs_with_existing_ancestor(&clean_cand) {
            if let Some(rel) = strip_root_prefix(&canon_cand, &clean_root) {
                return Some(rel.to_owned());
            }
            if let Some(clean_canon) = canon_root_opt.as_deref()
                && let Some(rel) = strip_root_prefix(&canon_cand, clean_canon)
            {
                return Some(rel.to_owned());
            }
        }
        return None;
    }

    if is_abs_slash_path(&slash_raw) {
        return None;
    }
    let mut stack = Vec::new();
    for part in slash_raw.split('/') {
        let part = clean_candidate_segment(part, true);
        match part {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    Some(stack.join("/"))
}

/// Normalize a raw path from tool inputs into a clean repo-relative POSIX path.
/// Returns `None` for empty paths, absolute paths outside `project_root`, or `..` escapes above root.
pub fn normalize_repo_path(raw: &str, project_root: Option<&Path>) -> Option<String> {
    normalize_repo_path_from_cwd(raw, project_root, project_root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_paths_use_portable_slash_separators() {
        assert!(validate_relative_path("checks/api", "path").is_ok());
        for invalid in ["checks\\api", "checks//api", "./checks", "checks/../api"] {
            assert!(
                validate_relative_path(invalid, "path").is_err(),
                "{invalid}"
            );
        }
        for invalid in ["con", "docs/NUL.md", "tools/name.", "tools/a<b"] {
            assert!(
                validate_relative_path(invalid, "path").is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn glob_and_repo_path_normalization_handle_tricky_inputs() {
        assert!(glob_match(".env*", ".env"));
        assert!(glob_match(".env*", ".env.local"));
        assert!(!glob_match(".env*", "sub/.env"));
        assert!(glob_match("**/.env*", "sub/deep/.env.prod"));
        assert!(glob_match("**/*.pem", "cert.pem"));
        assert!(glob_match("**/*.pem", "infra/tls/server.pem"));
        assert!(glob_match(
            ".github/workflows/**",
            ".github/workflows/ci.yml"
        ));
        assert!(glob_match("src/?.rs", "src/a.rs"));
        assert!(!glob_match("src/?.rs", "src/ab.rs"));
        assert!(tool_glob_match("Read_*", "read_file"));
        assert!(!wildcard_match(
            "a*a*a*a*a*a*a*b",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            false
        ));

        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            normalize_repo_path("./safe/../.env", Some(root.path())).as_deref(),
            Some(".env")
        );
        assert_eq!(
            normalize_repo_path("infra\\prod\\main.tf", Some(root.path())).as_deref(),
            Some("infra/prod/main.tf")
        );
        assert_eq!(
            normalize_repo_path("../outside/.env", Some(root.path())),
            None
        );
        let abs = root.path().join("secrets/id_rsa");
        assert_eq!(
            normalize_repo_path(&abs.display().to_string(), Some(root.path())).as_deref(),
            Some("secrets/id_rsa")
        );
        let outside = root.path().with_file_name("other-repo/.env");
        assert_eq!(
            normalize_repo_path(&outside.display().to_string(), Some(root.path())),
            None
        );

        let root_name = root.path().file_name().unwrap().to_string_lossy();
        let reentry = format!("../{root_name}/.env");
        assert_eq!(
            normalize_repo_path(&reentry, Some(root.path())).as_deref(),
            Some(".env")
        );
        let abs_reentry = format!(
            "{}/../{root_name}/.env",
            root.path().to_string_lossy().replace('\\', "/")
        );
        assert_eq!(
            normalize_repo_path(&abs_reentry, Some(root.path())).as_deref(),
            Some(".env")
        );
        let sub_cwd = root.path().join("infra/prod");
        assert_eq!(
            normalize_repo_path_from_cwd("main.tf", Some(root.path()), Some(&sub_cwd)).as_deref(),
            Some("infra/prod/main.tf")
        );
        assert_eq!(
            normalize_repo_path_from_cwd("../../.env", Some(root.path()), Some(&sub_cwd))
                .as_deref(),
            Some(".env")
        );
        assert_eq!(
            strip_extended_prefix("//?/UNC/srv/share/.env"),
            "//srv/share/.env"
        );
        assert_eq!(strip_extended_prefix("//./D:/repo/.env"), "D:/repo/.env");
        if cfg!(windows) {
            assert!(glob_match(".env", ".env."));
        }
        let canon_root = root.path().canonicalize().unwrap();
        assert_eq!(
            normalize_repo_path_from_cwd("./sub/../.env", Some(&canon_root), Some(root.path()))
                .as_deref(),
            Some(".env")
        );
        #[cfg(unix)]
        {
            let link_parent = tempfile::tempdir().unwrap();
            let link_dir = link_parent.path().join("alias-root");
            std::os::unix::fs::symlink(&canon_root, &link_dir).unwrap();
            assert_eq!(
                normalize_repo_path_from_cwd("./sub/../.env", Some(&canon_root), Some(&link_dir))
                    .as_deref(),
                Some(".env")
            );
        }
    }

    #[test]
    fn hmac_sha256_matches_rfc_4231_vectors_and_constant_time_eq() {
        // RFC 4231 Test Case 1
        assert_eq!(
            hmac_sha256_hex(&[0x0b_u8; 20], b"Hi There"),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // RFC 4231 Test Case 2
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // RFC 4231 Test Case 3
        assert_eq!(
            hmac_sha256_hex(&[0xaa_u8; 20], &[0xdd_u8; 50]),
            "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
        );
        // RFC 4231 Test Case 6 (key > 64-byte block size)
        assert_eq!(
            hmac_sha256_hex(
                &[0xaa_u8; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            ),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );

        assert!(constant_time_eq(b"abcdef", b"abcdef"));
        assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[test]
    fn load_signing_key_reads_regular_file_and_rejects_short_keys() {
        let dir = tempfile::tempdir().unwrap();
        let short = dir.path().join("short.key");
        fs::write(&short, "too-short\n").unwrap();
        assert!(load_signing_key(Some(&short)).is_err());

        let valid = dir.path().join("valid.key");
        fs::write(&valid, "0123456789abcdef\n").unwrap();
        assert_eq!(
            load_signing_key(Some(&valid)).unwrap().as_deref(),
            Some(b"0123456789abcdef".as_slice())
        );

        #[cfg(unix)]
        {
            let link = dir.path().join("link.key");
            std::os::unix::fs::symlink(&valid, &link).unwrap();
            assert!(load_signing_key(Some(&link)).is_err());
        }
    }

    #[test]
    fn strip_extended_prefix_handles_multibyte_paths_without_panicking() {
        assert_eq!(strip_extended_prefix("/tmp/éé/foo"), "/tmp/éé/foo");
        assert_eq!(strip_extended_prefix("//?/C:/éé/foo"), "C:/éé/foo");
        assert_eq!(
            strip_extended_prefix("//?/unc/server/share/é"),
            "//server/share/é"
        );
    }

    #[test]
    fn glob_and_normalization_strip_windows_ads_streams() {
        let root = tempfile::tempdir().unwrap();
        assert!(glob_match(".env", ".env::$DATA"));
        assert!(glob_match(".env", ".env:secret"));
        assert_eq!(
            normalize_repo_path_from_cwd(".env::$DATA", Some(root.path()), Some(root.path()))
                .as_deref(),
            Some(".env")
        );
        assert_eq!(
            normalize_repo_path_from_cwd("./sub/../.env.", Some(root.path()), Some(root.path()))
                .as_deref(),
            Some(if cfg!(windows) { ".env" } else { ".env." })
        );
    }

    #[test]
    fn golden_hmac_vectors_pin_approval_and_verifier_signing_payloads() {
        let key = b"0123456789abcdef";
        let app_payload = canonical_approval_signing_payload(&ApprovalSigningFields {
            run: "2026-11-29-release",
            gate: "plan-approval",
            verdict: "approved",
            by: "alice",
            at: "2026-11-29T12:00:00Z",
            note: Some("looks good"),
            request_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            required_verifier: Some("ci"),
            evidence_path: Some("evidence/verifications/ci-20261129T120000.000Z-p1.json"),
            evidence_sha256: Some(
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            ),
            git_head: Some("1111111111111111111111111111111111111111"),
        });
        assert_eq!(
            hmac_sha256_hex(key, &app_payload),
            hmac_sha256_hex(
                key,
                b"base-approval-v1\nrun=2026-11-29-release\ngate=plan-approval\nverdict=approved\nby=alice\nat=2026-11-29T12:00:00Z\nnote=looks good\nrequest-sha256=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nrequired-verifier=ci\nevidence-path=evidence/verifications/ci-20261129T120000.000Z-p1.json\nevidence-sha256=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\ngit-head=1111111111111111111111111111111111111111\n"
            )
        );
        // Pinned digest ensures any silent format change fails unit tests immediately.
        assert_eq!(
            hmac_sha256_hex(key, &app_payload),
            "f751e8d246545ecf450b93dc40466456cd04eda9efa9a2a33d9b96364639a133"
        );

        let check = VerifierCheckSigningFields {
            id: "unit",
            verdict: "pass",
            exit_code: Some(0),
            stdout_sha256: "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
            stderr_sha256: "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
            output_truncated: false,
        };
        let ver_payload = canonical_verifier_signing_payload(&VerifierSigningFields {
            suite: "ci",
            verdict: "pass",
            started_at: "2026-11-29T11:59:00.000Z",
            finished_at: "2026-11-29T12:00:00.000Z",
            evidence_path: Some("evidence/verifications/ci-20261129T120000.000Z-s1.json"),
            sequence: Some(1),
            git_head: Some("1111111111111111111111111111111111111111"),
            suite_sha256: Some("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"),
            checks: &[check],
        });
        assert_eq!(
            hmac_sha256_hex(key, &ver_payload),
            hmac_sha256_hex(
                key,
                b"base-verifier-v1\nsuite=ci\nverdict=pass\nstarted-at=2026-11-29T11:59:00.000Z\nfinished-at=2026-11-29T12:00:00.000Z\nevidence-path=evidence/verifications/ci-20261129T120000.000Z-s1.json\nsequence=1\ngit-head=1111111111111111111111111111111111111111\nsuite-sha256=eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee\ncheck-count=1\ncheck=unit|pass|0|cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc|dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd|false\n"
            )
        );
    }
}
