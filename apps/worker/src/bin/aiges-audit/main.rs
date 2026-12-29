//! A-12 zero-dependency secret scanner and packaging dry-run auditor (NFR-01, NFR-02, TP-06).
//!
//! Strictly NEVER prints any matched secret value — outputs only rule ID, location
//! (`path:line` or `git:<commit>:<path>:<line>`), and category.

mod roadmap;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[derive(Debug, Clone, PartialEq, Eq)]
struct AllowlistEntry {
    rule_id: &'static str,
    path_contains: &'static str,
    line_contains: &'static str,
    reason: &'static str,
}

/// Explicit false-positive allowlist; every entry MUST carry a non-empty reason (checked by test).
const ALLOWLIST: &[AllowlistEntry] = &[
    AllowlistEntry {
        rule_id: "exness_api_key_token",
        path_contains: "crates/data/src/providers/exness/client.rs",
        line_contains: "exnsk-test-local",
        reason: "Hardcoded dummy test fixture API key identifier in offline TcpListener unit test",
    },
    AllowlistEntry {
        rule_id: "exness_api_key_token",
        path_contains: "crates/data/src/providers/exness/credentials.rs",
        line_contains: "exnsk-test",
        reason: "Hardcoded dummy test fixture API key identifier in offline credential redaction unit test",
    },
    AllowlistEntry {
        rule_id: "exness_api_key_token",
        path_contains: "crates/data/src/providers/exness/credentials.rs",
        line_contains: "exnsk-super-secret-value",
        reason: "Hardcoded synthetic dummy API key literal in offline Debug-redaction unit test",
    },
    AllowlistEntry {
        rule_id: "exness_api_key_token",
        path_contains: "research/poc/exness-api/src/credentials.rs",
        line_contains: "exnsk-super-secret-value",
        reason: "Hardcoded synthetic dummy API key literal in offline PoC-05 Debug-redaction unit test",
    },
    AllowlistEntry {
        rule_id: "exness_api_key_token",
        path_contains: "crates/data/src/providers/exness/signing.rs",
        line_contains: "exnsk-test",
        reason: "Hardcoded dummy test fixture API key identifier in offline Ed25519 signing unit test",
    },
    AllowlistEntry {
        rule_id: "exness_api_key_token",
        path_contains: "research/poc/exness-api/src/",
        line_contains: "exnsk-test",
        reason: "Hardcoded dummy test fixture API key identifier in offline PoC-05 unit test",
    },
    AllowlistEntry {
        rule_id: "base64_near_keyword",
        path_contains: "crates/data/src/providers/exness/signing.rs",
        line_contains: "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU",
        reason: "Public constant SHA-256 base64url hash of empty string (not a secret)",
    },
    AllowlistEntry {
        rule_id: "base64_near_keyword",
        path_contains: "research/poc/exness-api/src/signing.rs",
        line_contains: "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU",
        reason: "Public constant SHA-256 base64url hash of empty string (not a secret)",
    },
    AllowlistEntry {
        rule_id: "pem_private_key",
        path_contains: "apps/worker/src/bin/aiges-audit",
        line_contains: "BEGIN ",
        reason: "Scanner rule definition and unit test dummy pattern inside aiges-audit.rs itself",
    },
    AllowlistEntry {
        rule_id: "ed25519_hex_128_key",
        path_contains: "apps/worker/src/bin/aiges-audit",
        line_contains: "dummy_hex_128",
        reason: "Scanner unit test synthetic 128-hex dummy pattern inside aiges-audit.rs itself",
    },
    AllowlistEntry {
        rule_id: "exness_api_key_token",
        path_contains: "apps/worker/src/bin/aiges-audit",
        line_contains: "exnsk-",
        reason: "Scanner rule definition, allowlist table, and unit test dummy pattern inside aiges-audit.rs itself",
    },
    AllowlistEntry {
        rule_id: "credential_assignment",
        path_contains: "apps/worker/src/bin/aiges-audit",
        line_contains: "SuperSecret99",
        reason: "Scanner unit test dummy password assignment inside aiges-audit.rs itself",
    },
    AllowlistEntry {
        rule_id: "base64_near_keyword",
        path_contains: "apps/worker/src/bin/aiges-audit",
        line_contains: "AbCdEfGhIjKlMnOpQrStUvWxYz",
        reason: "Scanner unit test dummy base64 string inside aiges-audit.rs itself",
    },
    AllowlistEntry {
        rule_id: "unmasked_exness_account_id",
        path_contains: "apps/worker/src/bin/aiges-audit",
        line_contains: "31000999888",
        reason: "Scanner unit test dummy account number inside aiges-audit.rs itself",
    },
    AllowlistEntry {
        rule_id: "unmasked_exness_account_id",
        path_contains: "apps/worker/src/bin/aiges-audit",
        line_contains: "31000000001",
        reason: "Previous synthetic dummy account number in aiges-audit.rs allowlist history",
    },
    AllowlistEntry {
        rule_id: "unmasked_exness_account_id",
        path_contains: "crates/data/src/providers/exness/credentials.rs",
        line_contains: "31000000001",
        reason: "Offline unit test synthetic account ID in credential masking test",
    },
    AllowlistEntry {
        rule_id: "unmasked_exness_account_id",
        path_contains: "research/poc/exness-api/src/credentials.rs",
        line_contains: "31000000001",
        reason: "Offline unit test synthetic account ID in PoC-05 credential masking test",
    },
    AllowlistEntry {
        rule_id: "unmasked_exness_account_id",
        path_contains: "crates/data/src/providers/exness/client.rs",
        line_contains: "\"31000000001\"",
        reason: "Synthetic dummy account id in offline TcpListener client test fixture (F-60)",
    },
    AllowlistEntry {
        rule_id: "credential_assignment",
        path_contains: "crates/data/src/providers/exness/credentials.rs",
        line_contains: "EXN_APIKEY",
        reason: "Unit test fixture for credential redaction (no real key)",
    },
    AllowlistEntry {
        rule_id: "credential_assignment",
        path_contains: "research/poc/exness-api/src/credentials.rs",
        line_contains: "EXN_APIKEY",
        reason: "Unit test fixture for PoC-05 credential redaction (no real key)",
    },
    AllowlistEntry {
        rule_id: "credential_assignment",
        path_contains: "apps/worker/src/bin/aiges-audit",
        line_contains: "EXN_APIKEY=exnsk-AbCdEf1234567890",
        reason: "Scanner unit test dummy API key assignment inside aiges-audit itself",
    },
    AllowlistEntry {
        rule_id: "credential_assignment",
        path_contains: "docs/reports/phase-audit/P0/WORKER.md",
        line_contains: "exnsk-test-local",
        reason: "Dummy fixture key quoted in the P0 worker audit report's reproduction diff",
    },
    AllowlistEntry {
        rule_id: "unmasked_exness_account_id",
        path_contains: ":<message>",
        line_contains: "31000000001",
        reason: "Commit messages of #56 and #57 name the synthetic dummy account id",
    },
    AllowlistEntry {
        rule_id: "hex_64_key_material",
        path_contains: "git:72b5cc608688:<message>",
        line_contains: "746f0fd104e0ce166dcf7a4c",
        reason: "Squash message of #136 names the audited head commit (a SHA-256 git object id)",
    },
    AllowlistEntry {
        rule_id: "credential_assignment",
        path_contains: "docs/dev-notes/2026-12-18-project-audit.md",
        line_contains: "",
        reason: "Untracked owner audit file (out of scope per task constraint)",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct SecretFinding {
    rule_id: &'static str,
    location: String,
    kind: &'static str,
}

fn is_allowlisted(rule_id: &str, path: &str, line: &str) -> bool {
    let norm_path = path.replace('\\', "/");
    ALLOWLIST.iter().any(|entry| {
        entry.rule_id == rule_id
            && norm_path.contains(entry.path_contains)
            && (entry.line_contains.is_empty() || line.contains(entry.line_contains))
    })
}

fn has_pem_private_key(line: &str) -> bool {
    let upper = line.to_ascii_uppercase();
    upper.contains("-----BEGIN ") && upper.contains("PRIVATE KEY-----")
}

fn has_ed25519_hex_128(line: &str) -> bool {
    let mut run = 0usize;
    let mut prev_alnum = false;
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        let is_hex = b.is_ascii_hexdigit();
        let is_alnum = b.is_ascii_alphanumeric();
        if is_hex {
            if run == 0 && prev_alnum {
                continue;
            }
            run += 1;
            let next_is_alnum = bytes
                .get(i + 1)
                .map(|c| c.is_ascii_alphanumeric())
                .unwrap_or(false);
            if run == 128 && !next_is_alnum {
                return true;
            }
        } else {
            run = 0;
        }
        prev_alnum = is_alnum;
    }
    false
}

fn has_exness_api_key_token(line: &str) -> bool {
    let bytes = line.as_bytes();
    let needle = b"exnsk-";
    let mut i = 0;
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let mut len = 0usize;
            let mut j = i + needle.len();
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-' || bytes[j] == b'_')
            {
                len += 1;
                j += 1;
            }
            if len >= 12 {
                return true;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    false
}

/// Marks a value as a documented placeholder, for quoted and unquoted values alike.
fn is_placeholder_value(val: &str) -> bool {
    if val.len() < 8 {
        return true;
    }
    let lower = val.to_ascii_lowercase();
    lower.contains("redacted")
        || lower.contains("placeholder")
        || lower.contains("example")
        || lower.contains("changeme")
        || lower.contains("your_")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with('$')
        || lower.starts_with('<')
        || lower.contains("***")
        || (val.contains('{') && val.contains('}'))
        // Pure snake_case identifiers (like Rust field/variable names)
        || (val.contains('_')
            && val
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit()))
}

/// Whether the right-hand side of a credential assignment holds a literal secret. `env_line` marks
/// a shell/dotenv assignment, where the value is always literal text and never an expression.
fn is_secret_literal(rhs: &str, env_line: bool) -> bool {
    let rhs = rhs.trim_start_matches('\\');
    if let Some(quote) = rhs.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let body = &rhs[1..];
        let body = body.split(quote).next().unwrap_or("");
        let token = body.split_whitespace().next().unwrap_or("");
        // `"password=".to_string()`: the quote closes a string, and a method call follows.
        if token.starts_with('.') && token.contains("()") {
            return false;
        }
        return !is_placeholder_value(token.trim_end_matches(['\\', ',']));
    }
    // Unquoted (YAML, dotenv, shell): only values that cannot be a type, path, or expression.
    let val = rhs
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_end_matches([',', ';', '`', '"', '\'']);
    if env_line {
        return !is_placeholder_value(val);
    }
    !is_placeholder_value(val)
        && val.bytes().any(|b| b.is_ascii_digit())
        && val.bytes().any(|b| b.is_ascii_alphabetic())
        && !val.contains("::")
        && !val.contains(['(', ')', '[', ']', '<', '>', '&', '|', '.', '`'])
}

fn has_credential_assignment(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    // `NAME=value` at the start of a line, optionally commented out or exported.
    let env_name = line
        .trim_start_matches(['#', ' ', '\t'])
        .trim_start_matches("export ")
        .split_once('=')
        .map_or("", |(name, _)| name);
    let env_line = !env_name.is_empty()
        && env_name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b == b'_' || b.is_ascii_digit());
    let keywords = [
        "api_key",
        "apikey",
        "exn_pub_key",
        "exn_trading_passwd",
        "private_key",
        "privatekey",
        "secret_key",
        "secretkey",
        "api_secret",
        "apisecret",
        "client_secret",
        "access_token",
        "refresh_token",
        "password",
        "passwd",
    ];
    keywords.iter().any(|kw| {
        lower.match_indices(kw).any(|(idx, _)| {
            let after = line[idx + kw.len()..].trim_start_matches(['"', '\'', '\\', ' ']);
            after
                .strip_prefix('=')
                .or_else(|| after.strip_prefix(':'))
                .is_some_and(|rest| is_secret_literal(rest.trim(), env_line))
        })
    })
}

/// A 32-byte hex value (Ed25519 seed). Plain SHA-256 digests have the same shape, so the value
/// must either follow a key-material word closely or be assigned to an identifier that does not
/// name a digest (`"path.csv": "<sha256>"` maps are not identifiers).
fn has_hex_64_key_material(line: &str) -> bool {
    const KEY_WORDS: &[&str] = &["seed", "private", "secret", "signing_key", "exn_pub_key"];
    const DIGEST_WORDS: &[&str] = &[
        "sha",
        "hash",
        "digest",
        "checksum",
        "fingerprint",
        "commit",
        "revision",
        "version",
    ];
    let lower = line.to_ascii_lowercase();
    let mut start = 0;
    for tok in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        let before = &lower.as_bytes()[..start];
        start += tok.len();
        // Every separator is one char; step over its full UTF-8 width.
        start += lower[start..].chars().next().map_or(0, char::len_utf8);
        if tok.len() != 64 || !tok.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let near = String::from_utf8_lossy(&before[before.len().saturating_sub(40)..]);
        if KEY_WORDS.iter().any(|kw| near.contains(kw)) {
            return true;
        }
        let near = near.trim_end_matches(['"', '\'', '\\', ' ']);
        let Some(lhs) = near.strip_suffix('=').or_else(|| near.strip_suffix(':')) else {
            continue;
        };
        let name = lhs
            .trim_end_matches(['"', '\'', '\\', ' '])
            .rsplit(['"', '\'', ' ', '{', ',', '$'])
            .next()
            .unwrap_or("");
        if !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            && !DIGEST_WORDS.iter().any(|w| name.contains(w))
        {
            return true;
        }
    }
    false
}

fn has_base64_near_keyword(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let keywords = [
        "key",
        "secret",
        "token",
        "password",
        "passwd",
        "auth",
        "credential",
        "private",
    ];
    if !keywords.iter().any(|kw| lower.contains(kw)) {
        return false;
    }
    let mut run = 0usize;
    let mut has_upper = false;
    let mut has_lower = false;
    let mut has_digit = false;
    for b in line.bytes() {
        let is_b64 = b.is_ascii_alphanumeric()
            || b == b'+'
            || b == b'/'
            || b == b'='
            || b == b'-'
            || b == b'_';
        if is_b64 {
            run += 1;
            has_upper |= b.is_ascii_uppercase();
            has_lower |= b.is_ascii_lowercase();
            has_digit |= b.is_ascii_digit();
        } else {
            if run >= 40 && has_upper && has_lower && has_digit {
                return true;
            }
            run = 0;
            has_upper = false;
            has_lower = false;
            has_digit = false;
        }
    }
    run >= 40 && has_upper && has_lower && has_digit
}

fn has_unmasked_exness_account_id(line: &str) -> bool {
    let bytes = line.as_bytes();
    let prefix = b"31000";
    let mut i = 0;
    while i + prefix.len() < bytes.len() {
        if &bytes[i..i + prefix.len()] == prefix {
            let prev_digit = i > 0 && bytes[i - 1].is_ascii_digit();
            if !prev_digit {
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j - i >= 10 {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

type SecretRule = (&'static str, &'static str, fn(&str) -> bool);

fn scan_line(path: &str, line_no: usize, line: &str, out: &mut Vec<SecretFinding>) {
    let rules: &[SecretRule] = &[
        (
            "pem_private_key",
            "PEM private key header",
            has_pem_private_key,
        ),
        (
            "ed25519_hex_128_key",
            "128-hex Ed25519 private+public key",
            has_ed25519_hex_128,
        ),
        (
            "hex_64_key_material",
            "64-hex value assigned as key material",
            has_hex_64_key_material,
        ),
        (
            "exness_api_key_token",
            "Exness API key token (exnsk-...)",
            has_exness_api_key_token,
        ),
        (
            "credential_assignment",
            "Credential/secret literal assignment",
            has_credential_assignment,
        ),
        (
            "base64_near_keyword",
            "Base64 >=40 chars near secret keyword",
            has_base64_near_keyword,
        ),
        (
            "unmasked_exness_account_id",
            "Unmasked Exness account ID (31000...)",
            has_unmasked_exness_account_id,
        ),
    ];
    for &(rule_id, kind, matcher) in rules {
        if matcher(line) && !is_allowlisted(rule_id, path, line) {
            out.push(SecretFinding {
                rule_id,
                location: format!("{path}:{line_no}"),
                kind,
            });
        }
    }
}

/// Scans one raw line. A line holding NUL bytes (UTF-16 text or binary content) is scanned twice
/// instead of being skipped: with the NULs removed (ASCII content of UTF-16, either byte order)
/// and split at the NULs (strings embedded in a binary file).
fn scan_raw_line(path: &str, line_no: usize, raw: &[u8], out: &mut Vec<SecretFinding>) {
    if !raw.contains(&0) {
        scan_line(path, line_no, &String::from_utf8_lossy(raw), out);
        return;
    }
    let mut found = Vec::new();
    let without_nul: Vec<u8> = raw.iter().copied().filter(|&b| b != 0).collect();
    scan_line(
        path,
        line_no,
        &String::from_utf8_lossy(&without_nul),
        &mut found,
    );
    for part in raw.split(|&b| b == 0).filter(|p| !p.is_empty()) {
        scan_line(path, line_no, &String::from_utf8_lossy(part), &mut found);
    }
    for f in found {
        if !out.contains(&f) {
            out.push(f);
        }
    }
}

fn scan_file(path: &Path, display_path: &str, out: &mut Vec<SecretFinding>) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot scan '{display_path}': {e}"))?;
    for (idx, line) in bytes.split(|&b| b == b'\n').enumerate() {
        scan_raw_line(display_path, idx + 1, line, out);
    }
    Ok(())
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let list_err = |e: std::io::Error| format!("cannot list '{}': {e}", dir.display());
    for entry in fs::read_dir(dir).map_err(list_err)? {
        let p = entry.map_err(list_err)?.path();
        if p.is_dir() {
            collect_files_recursive(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

/// Runs git in `repo_root` and returns stdout; any failure is an error, never "no findings".
fn git_output(repo_root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo_root)
        .output()
        .map_err(|e| format!("failed to run git {}: {e}", args.join(" ")))?;
    if !out.status.success() {
        return Err(format!("git {} failed", args.join(" ")));
    }
    Ok(out.stdout)
}

/// Parses the `+start,count` side of a hunk header (`@@ -a,b +c,d @@`) into
/// `(old_lines, new_start, new_lines)`.
fn parse_hunk_header(line: &str) -> Option<(usize, usize, usize)> {
    let mut parts = line.strip_prefix("@@ -")?.split(' ');
    let range = |s: &str| -> Option<(usize, usize)> {
        match s.split_once(',') {
            Some((start, n)) => Some((start.parse().ok()?, n.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    };
    let (_, old_lines) = range(parts.next()?)?;
    let (new_start, new_lines) = range(parts.next()?.strip_prefix('+')?)?;
    Some((old_lines, new_start, new_lines))
}

/// Scans added lines and commit messages of `git log -p` output. Hunk line counts decide what is
/// content, so an added line that itself starts with `++` is never mistaken for a file header.
/// Returns the number of distinct commits.
fn scan_git_log(log: &[u8], out: &mut Vec<SecretFinding>) -> Result<usize, String> {
    let mut commits = BTreeSet::new();
    let mut commit = String::new();
    let mut file = String::new();
    let (mut old_left, mut new_left, mut new_line) = (0usize, 0usize, 0usize);
    for raw in log.split(|&b| b == b'\n') {
        if old_left > 0 || new_left > 0 {
            match raw.first() {
                Some(b'+') => {
                    scan_raw_line(&format!("git:{commit}:{file}"), new_line, &raw[1..], out);
                    new_line += 1;
                    new_left = new_left.saturating_sub(1);
                }
                Some(b'-') => old_left = old_left.saturating_sub(1),
                Some(b'\\') => {}
                Some(b' ') => {
                    new_line += 1;
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                }
                _ => return Err(format!("unexpected git log content in commit {commit}")),
            }
            continue;
        }
        let line = String::from_utf8_lossy(raw);
        if let Some(rest) = line.strip_prefix("commit ") {
            commit = rest.chars().take(12).collect();
            commits.insert(commit.clone());
            file.clear();
        } else if let Some(message) = line.strip_prefix("    ") {
            scan_line(&format!("git:{commit}:<message>"), 0, message, out);
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            let rest = rest.trim_end_matches('\t').trim_matches('"');
            file = rest.strip_prefix("b/").unwrap_or(rest).to_string();
        } else if line.starts_with("@@ ") {
            (old_left, new_line, new_left) = parse_hunk_header(&line)
                .ok_or_else(|| format!("unreadable hunk header in commit {commit}"))?;
        }
    }
    Ok(commits.len())
}

struct SecretScan {
    files_scanned: usize,
    commits_scanned: usize,
    findings: Vec<SecretFinding>,
}

fn collect_secret_findings(
    repo_root: &Path,
    scan_history: bool,
    history_ref: &str,
    include_local_reports: bool,
    extra_paths: &[PathBuf],
) -> Result<SecretScan, String> {
    let mut findings = Vec::new();
    let mut files_scanned = 0usize;
    let mut commits_scanned = 0usize;

    if extra_paths.is_empty() {
        // 1. Tracked files via `git ls-files` (`-z`: names are never quoted or escaped)
        let ls = git_output(repo_root, &["ls-files", "-z"])?;
        let ls = String::from_utf8(ls)
            .map_err(|_| "git ls-files returned a path that is not valid UTF-8".to_string())?;
        let unique_paths: BTreeSet<&str> = ls.split('\0').filter(|p| !p.is_empty()).collect();
        for rel in &unique_paths {
            scan_file(&repo_root.join(rel), rel, &mut findings)?;
            files_scanned += 1;
        }

        // 2. Local agent-reports/ if requested and present
        if include_local_reports {
            let reports_dir = repo_root.join("agent-reports");
            if reports_dir.is_dir() {
                let mut report_files = Vec::new();
                collect_files_recursive(&reports_dir, &mut report_files)?;
                for rf in report_files {
                    let rel = rf
                        .strip_prefix(repo_root)
                        .unwrap_or(&rf)
                        .to_string_lossy()
                        .replace('\\', "/");
                    scan_file(&rf, &rel, &mut findings)?;
                    files_scanned += 1;
                }
            }
        }

        // 3. Full git history (`git log -p --all` or `git log -p <ref>`)
        if scan_history {
            let shallow = git_output(repo_root, &["rev-parse", "--is-shallow-repository"])?;
            if shallow.starts_with(b"true") {
                return Err(
                    "shallow clone: git history is incomplete (fetch full history or pass --no-history)"
                        .to_string(),
                );
            }
            // Fixed options so user git config cannot change the format; `--text` keeps UTF-16
            // and binary content visible; merges are diffed against their first parent.
            let log = git_output(
                repo_root,
                &[
                    "-c",
                    "core.quotePath=false",
                    "-c",
                    "log.showRoot=true",
                    "-c",
                    "log.showSignature=false",
                    "-c",
                    "diff.suppressBlankEmpty=false",
                    "log",
                    "-p",
                    "--text",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--submodule=short",
                    "--no-color",
                    "--format=medium",
                    "--src-prefix=a/",
                    "--dst-prefix=b/",
                    "--diff-merges=first-parent",
                    history_ref,
                    "--",
                ],
            )?;
            commits_scanned = scan_git_log(&log, &mut findings)?;
        }
    } else {
        for p in extra_paths {
            if p.is_file() {
                let disp = p.to_string_lossy().replace('\\', "/");
                scan_file(p, &disp, &mut findings)?;
                files_scanned += 1;
            } else if p.is_dir() {
                let mut sub = Vec::new();
                collect_files_recursive(p, &mut sub)?;
                for f in sub {
                    let disp = f.to_string_lossy().replace('\\', "/");
                    scan_file(&f, &disp, &mut findings)?;
                    files_scanned += 1;
                }
            } else {
                return Err(format!("--scan-path '{}' does not exist", p.display()));
            }
        }
    }
    if files_scanned == 0 {
        return Err("no file was scanned; refusing to report a clean result".to_string());
    }
    Ok(SecretScan {
        files_scanned,
        commits_scanned,
        findings,
    })
}

fn run_secret_scan(
    repo_root: &Path,
    scan_history: bool,
    history_ref: &str,
    include_local_reports: bool,
    extra_paths: &[PathBuf],
) -> Result<ExitCode, String> {
    let SecretScan {
        files_scanned,
        commits_scanned,
        findings,
    } = collect_secret_findings(
        repo_root,
        scan_history,
        history_ref,
        include_local_reports,
        extra_paths,
    )?;

    println!(
        "SECRET_SCAN_SUMMARY files_scanned={files_scanned} commits_scanned={commits_scanned} findings={}",
        findings.len()
    );
    for f in &findings {
        println!(
            "FINDING rule={} kind=\"{}\" location={}",
            f.rule_id, f.kind, f.location
        );
    }

    if findings.is_empty() {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

#[derive(Debug, Default)]
struct PackagingReport {
    release_files: Vec<(String, u64)>,
    duplicate_builds: Vec<String>,
    forbidden_items: Vec<(String, &'static str)>,
}

fn classify_forbidden_packaging_path(rel_path: &str) -> Option<&'static str> {
    let norm = rel_path.replace('\\', "/");
    let lower = norm.to_ascii_lowercase();
    let file_name = norm
        .rsplit('/')
        .next()
        .unwrap_or(&norm)
        .to_ascii_lowercase();

    if file_name.ends_with(".pdb") {
        return Some("debug_symbols_pdb");
    }
    if file_name == ".env" || file_name.starts_with(".env.") {
        return Some("dotenv_secret_file");
    }
    if file_name.ends_with(".bak") {
        return Some("backup_file_bak");
    }
    if file_name.starts_with("token") || file_name.ends_with(".token") {
        return Some("token_file");
    }
    if file_name.ends_with(".log") {
        return Some("runtime_log_file");
    }
    if file_name.ends_with(".sqlite")
        || file_name.ends_with(".sqlite-wal")
        || file_name.ends_with(".sqlite-shm")
        || file_name.ends_with(".atks")
    {
        return Some("local_data_or_db_file");
    }
    if lower.starts_with("deps/")
        || lower.starts_with("build/")
        || lower.starts_with("incremental/")
        || lower.starts_with(".fingerprint/")
        || lower.starts_with("examples/")
        || file_name.ends_with(".d")
        || file_name.ends_with(".rlib")
        || file_name.ends_with(".rmeta")
        || file_name.ends_with(".exp")
        || file_name.ends_with(".lib")
        || file_name.starts_with(".cargo-")
    {
        return Some("cargo_intermediate_artifact");
    }
    None
}

fn audit_packaging_dirs(target_dir: &Path, release_dir: &Path) -> Result<PackagingReport, String> {
    let mut rep = PackagingReport::default();

    // Check duplicate builds inside target_dir (debug + release, or multi-arch triples)
    let has_debug = target_dir.join("debug").is_dir();
    let has_release = target_dir.join("release").is_dir();
    if has_debug && has_release {
        rep.duplicate_builds.push(
            "both target/debug and target/release exist (exclude debug from package)".to_string(),
        );
    }
    if let Ok(rd) = fs::read_dir(target_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if entry.path().is_dir()
                && (name.contains("android")
                    || name.contains("linux-gnu")
                    || name.contains("windows-msvc")
                    || name.contains("apple-darwin"))
            {
                rep.duplicate_builds.push(format!(
                    "multi-arch target directory present: target/{name}"
                ));
            }
        }
    }

    // Walk release_dir
    let mut files = Vec::new();
    collect_files_recursive(release_dir, &mut files)?;
    if files.is_empty() {
        return Err(format!(
            "release directory '{}' holds no files",
            release_dir.display()
        ));
    }
    files.sort();
    for f in files {
        let rel = f
            .strip_prefix(release_dir)
            .unwrap_or(&f)
            .to_string_lossy()
            .replace('\\', "/");
        let size = fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
        if let Some(reason) = classify_forbidden_packaging_path(&rel) {
            rep.forbidden_items.push((rel, reason));
        } else {
            rep.release_files.push((rel, size));
        }
    }

    Ok(rep)
}

fn run_packaging_audit(
    target_dir: &Path,
    release_dir: &Path,
    fail_on_forbidden: bool,
) -> Result<ExitCode, String> {
    let rep = audit_packaging_dirs(target_dir, release_dir)?;
    println!(
        "PACKAGING_AUDIT_SUMMARY release_dir={} allowed_files={} duplicate_build_warnings={} forbidden_items={}",
        release_dir.display(),
        rep.release_files.len(),
        rep.duplicate_builds.len(),
        rep.forbidden_items.len()
    );
    for (rel, sz) in &rep.release_files {
        println!("ALLOWED_FILE path={rel} bytes={sz}");
    }
    for dup in &rep.duplicate_builds {
        println!("DUPLICATE_BUILD warning=\"{dup}\"");
    }
    let mut by_cat = std::collections::BTreeMap::<&'static str, usize>::new();
    for (rel, cat) in &rep.forbidden_items {
        *by_cat.entry(*cat).or_insert(0) += 1;
        if *cat != "cargo_intermediate_artifact" {
            println!("FORBIDDEN_ITEM category={cat} path={rel}");
        }
    }
    for (cat, cnt) in by_cat {
        println!("FORBIDDEN_SUMMARY category={cat} count={cnt}");
    }

    if fail_on_forbidden && !rep.forbidden_items.is_empty() {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("Usage: aiges-audit <secret-scan|packaging-audit|roadmap-status> [options]");
        return ExitCode::from(2);
    };

    // An option without its value must not silently fall back to a default scope.
    if let Some(last) = args.last() {
        if matches!(
            last.as_str(),
            "--repo" | "--ref" | "--scan-path" | "--target-dir" | "--release-dir"
        ) {
            eprintln!("Missing value for {last}");
            return ExitCode::from(2);
        }
    }

    match cmd {
        "secret-scan" => {
            let mut repo_root = PathBuf::from(".");
            let mut scan_history = true;
            let mut history_ref = "--all".to_string();
            let mut include_local_reports = false;
            let mut extra_paths = Vec::new();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--repo" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            repo_root = PathBuf::from(v);
                        }
                    }
                    "--ref" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            history_ref = v.clone();
                        }
                    }
                    "--no-history" => scan_history = false,
                    "--include-local-reports" => include_local_reports = true,
                    "--scan-path" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            extra_paths.push(PathBuf::from(v));
                        }
                    }
                    other => {
                        eprintln!("Unknown option: {other}");
                        return ExitCode::from(2);
                    }
                }
                i += 1;
            }
            match run_secret_scan(
                &repo_root,
                scan_history,
                &history_ref,
                include_local_reports,
                &extra_paths,
            ) {
                Ok(code) => code,
                Err(err) => {
                    eprintln!("ERROR: {err}");
                    ExitCode::from(2)
                }
            }
        }
        "packaging-audit" => {
            let mut target_dir = PathBuf::from("target");
            let mut release_dir = PathBuf::from("target/release");
            let mut fail_on_forbidden = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--target-dir" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            target_dir = PathBuf::from(v);
                        }
                    }
                    "--release-dir" => {
                        i += 1;
                        if let Some(v) = args.get(i) {
                            release_dir = PathBuf::from(v);
                        }
                    }
                    "--strict" => fail_on_forbidden = true,
                    other => {
                        eprintln!("Unknown option: {other}");
                        return ExitCode::from(2);
                    }
                }
                i += 1;
            }
            match run_packaging_audit(&target_dir, &release_dir, fail_on_forbidden) {
                Ok(code) => code,
                Err(err) => {
                    eprintln!("ERROR: {err}");
                    ExitCode::from(2)
                }
            }
        }
        "roadmap-status" => {
            let repo_root = match args.get(1).map(String::as_str) {
                Some("--repo") => PathBuf::from(args.get(2).cloned().unwrap_or_else(|| ".".into())),
                Some(other) => {
                    eprintln!("Unknown option: {other}");
                    return ExitCode::from(2);
                }
                None => PathBuf::from("."),
            };
            match roadmap::run(&repo_root) {
                Ok(errs) if errs.is_empty() => {
                    println!("ROADMAP_STATUS_OK");
                    ExitCode::SUCCESS
                }
                Ok(errs) => {
                    for e in &errs {
                        eprintln!("ROADMAP_STATUS_ERROR {e}");
                    }
                    eprintln!("ROADMAP_STATUS_FAILED errors={}", errs.len());
                    ExitCode::from(1)
                }
                Err(err) => {
                    eprintln!("ERROR: {err}");
                    ExitCode::from(2)
                }
            }
        }
        other => {
            eprintln!("Unknown subcommand: {other}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_never_covers_a_non_dummy_account_id() {
        for path in [
            "crates/data/src/providers/exness/credentials.rs",
            "crates/data/src/providers/exness/client.rs",
            "research/poc/exness-api/src/credentials.rs",
        ] {
            let line = format!("let id = \"{}{}\";", "31000", "123456");
            assert!(has_unmasked_exness_account_id(&line));
            assert!(
                !is_allowlisted("unmasked_exness_account_id", path, &line),
                "allowlist must not hide a non-dummy account id in {path}"
            );
        }
    }

    /// The #136 squash message is excused by commit and value, never the rule as a whole.
    #[test]
    fn allowlisted_commit_message_covers_only_that_commit_and_value() {
        let at = |path: &str, hex: &str| {
            let mut out = Vec::new();
            scan_line(path, 0, &format!("Kepala: {hex}"), &mut out);
            out.len()
        };
        let known = format!("746f0fd104e0ce166dcf7a4c{}", "0".repeat(40));
        assert_eq!(at("git:72b5cc608688:<message>", &known), 0);
        assert_eq!(at("git:72b5cc608689:<message>", &known), 1);
        assert_eq!(at("git:72b5cc608688:<message>", &"a".repeat(64)), 1);
    }

    #[test]
    fn allowlist_entries_all_have_non_empty_reasons() {
        assert!(!ALLOWLIST.is_empty());
        for entry in ALLOWLIST {
            assert!(
                !entry.reason.trim().is_empty(),
                "allowlist entry for {} must document a reason",
                entry.rule_id
            );
        }
    }

    #[test]
    fn scanner_detects_all_required_secret_patterns_without_false_negatives() {
        let mut findings = Vec::new();
        scan_line(
            "tmp/fake.txt",
            1,
            "-----BEGIN PRIVATE KEY-----",
            &mut findings,
        );
        assert!(findings.iter().any(|f| f.rule_id == "pem_private_key"));

        // Ed25519 128-hex key (64 bytes seed+pub) — mutation test removes this rule
        findings.clear();
        let dummy_hex_128 = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
        scan_line(
            "tmp/fake.env",
            2,
            &format!("KEY={dummy_hex_128}"),
            &mut findings,
        );
        assert!(
            findings.iter().any(|f| f.rule_id == "ed25519_hex_128_key"),
            "128-hex Ed25519 key must be caught"
        );

        // Exness API key token
        findings.clear();
        scan_line(
            "tmp/fake.env",
            3,
            "EXN_APIKEY=exnsk-AbCdEf1234567890",
            &mut findings,
        );
        assert!(findings.iter().any(|f| f.rule_id == "exness_api_key_token"));

        // Credential literal assignment
        findings.clear();
        scan_line(
            "tmp/fake.toml",
            4,
            "password = \"SuperSecret99!\"",
            &mut findings,
        );
        assert!(findings
            .iter()
            .any(|f| f.rule_id == "credential_assignment"));

        // Base64 >= 40 chars near keyword
        findings.clear();
        scan_line(
            "tmp/fake.txt",
            5,
            "auth_token = AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AbCdEf==",
            &mut findings,
        );
        assert!(findings.iter().any(|f| f.rule_id == "base64_near_keyword"));

        // Unmasked Exness account ID
        findings.clear();
        scan_line("tmp/fake.log", 6, "account_id=31000999888", &mut findings);
        assert!(findings
            .iter()
            .any(|f| f.rule_id == "unmasked_exness_account_id"));
    }

    #[test]
    fn packaging_audit_flags_pdb_env_bak_token_log_and_duplicate_builds() {
        let root = std::env::temp_dir().join(format!(
            "aiges-pkg-audit-test-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let target = root.join("target");
        let debug = target.join("debug");
        let release = target.join("release");
        let android = target.join("aarch64-linux-android");
        fs::create_dir_all(&debug).unwrap();
        fs::create_dir_all(&release).unwrap();
        fs::create_dir_all(&android).unwrap();

        fs::write(release.join("aiges-worker.exe"), b"bin").unwrap();
        fs::write(release.join("aiges_worker.pdb"), b"pdb").unwrap();
        fs::write(release.join(".env"), b"x").unwrap();
        fs::write(release.join("config.bak"), b"bak").unwrap();
        fs::write(release.join("token.json"), b"tok").unwrap();
        fs::write(release.join("engine.log"), b"log").unwrap();

        let rep = audit_packaging_dirs(&target, &release).unwrap();
        assert_eq!(rep.release_files.len(), 1);
        assert_eq!(rep.release_files[0].0, "aiges-worker.exe");
        assert_eq!(rep.duplicate_builds.len(), 2);
        assert_eq!(rep.forbidden_items.len(), 5);

        let _ = fs::remove_dir_all(&root);
    }

    struct TempRepo(PathBuf);

    impl TempRepo {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "aiges-secret-scan-{name}-{}-{}",
                std::process::id(),
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
            ));
            fs::create_dir_all(&dir).unwrap();
            let repo = TempRepo(dir);
            repo.git(&["init", "-q"]);
            repo
        }
        fn git(&self, args: &[&str]) {
            let out = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
                .args(args)
                .current_dir(&self.0)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
        }
        fn commit(&self, name: &str, content: &[u8]) {
            fs::write(self.0.join(name), content).unwrap();
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", "x"]);
        }
        fn scan(&self, history: bool) -> Result<SecretScan, String> {
            collect_secret_findings(&self.0, history, "HEAD", false, &[])
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const SECRET_LINE: &str = "password = \"SuperSecret99!\"\n";

    fn utf16(text: &str, little_endian: bool) -> Vec<u8> {
        text.encode_utf16()
            .flat_map(|u| {
                if little_endian {
                    u.to_le_bytes()
                } else {
                    u.to_be_bytes()
                }
            })
            .collect()
    }

    fn locations(scan: &SecretScan) -> Vec<&str> {
        scan.findings.iter().map(|f| f.location.as_str()).collect()
    }

    #[test]
    fn utf16_and_nul_content_is_scanned_in_files_and_history() {
        let text = format!("first line\n{SECRET_LINE}");
        let mut le_bom = vec![0xFF, 0xFE];
        le_bom.extend(utf16(&text, true));
        let nul_first = [b"\0\0bin\n\0".as_slice(), SECRET_LINE.as_bytes()].concat();
        // Only splitting at the NUL finds this: without it the digits form a longer number.
        let embedded = b"x\n9\x0031000999888\0".to_vec();
        for (name, bytes) in [
            ("le", le_bom),
            ("be", utf16(&text, false)),
            ("nul", nul_first),
            ("embedded", embedded),
        ] {
            let repo = TempRepo::new(name);
            repo.commit("f.dat", &bytes);
            let scan = repo.scan(true).unwrap();
            let locs = locations(&scan);
            assert!(locs.contains(&"f.dat:2"), "{name} file: {locs:?}");
            assert!(
                locs.iter()
                    .any(|l| l.starts_with("git:") && l.ends_with(":f.dat:2")),
                "{name} history: {locs:?}"
            );
        }
    }

    #[test]
    fn non_ascii_file_names_are_scanned() {
        let repo = TempRepo::new("name");
        repo.commit("catatan-\u{e9}.md", SECRET_LINE.as_bytes());
        let scan = repo.scan(false).unwrap();
        assert_eq!(scan.files_scanned, 1);
        assert_eq!(locations(&scan), vec!["catatan-\u{e9}.md:1"]);
    }

    #[test]
    fn unreadable_missing_and_empty_scopes_are_errors_not_clean() {
        let repo = TempRepo::new("unreadable");
        assert!(repo.scan(false).is_err(), "an empty scope is not clean");
        repo.commit("a.txt", b"clean\n");
        repo.commit("b.txt", b"clean\n");
        assert!(repo.scan(true).unwrap().findings.is_empty());
        let err = collect_secret_findings(&repo.0, true, "no-such-ref", false, &[])
            .err()
            .unwrap();
        assert!(err.contains("no-such-ref"), "{err}");
        fs::remove_file(repo.0.join("a.txt")).unwrap();
        let err = repo.scan(false).err().unwrap();
        assert!(err.contains("cannot scan 'a.txt'"), "{err}");

        let missing = repo.0.join("nope");
        let err = collect_secret_findings(&repo.0, false, "HEAD", false, &[missing])
            .err()
            .unwrap();
        assert!(err.contains("does not exist"), "{err}");
    }

    #[test]
    fn history_finds_removed_secrets_behind_plus_signs_and_in_merges() {
        let repo = TempRepo::new("history");
        // An added line starting with `++ ` looks like a `+++ ` file header.
        repo.commit("a.txt", format!("one\n\n++ {SECRET_LINE}").as_bytes());
        repo.commit("a.txt", b"one\n\ntwo\n");
        // git may be configured to print blank context lines without their leading space.
        repo.git(&["config", "diff.suppressBlankEmpty", "true"]);
        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.commit("side.txt", b"side\n");
        repo.git(&["checkout", "-q", "-"]);
        repo.commit("main.txt", b"main\n");
        repo.git(&["merge", "-q", "--no-commit", "--no-ff", "side"]);
        repo.commit("evil.txt", SECRET_LINE.as_bytes());
        fs::write(repo.0.join("evil.txt"), b"clean\n").unwrap();
        let scan = repo.scan(true).unwrap();
        let locs = locations(&scan);
        assert_eq!(scan.commits_scanned, 5);
        assert!(locs.iter().any(|l| l.ends_with(":a.txt:3")), "{locs:?}");
        assert!(locs.iter().any(|l| l.ends_with(":evil.txt:1")), "{locs:?}");
    }

    #[test]
    fn shallow_history_is_an_error() {
        let repo = TempRepo::new("shallow");
        repo.commit("a.txt", b"one\n");
        repo.commit("a.txt", b"two\n");
        let clone = TempRepo::new("shallow-clone");
        let url = format!(
            "file:///{}",
            repo.0
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
        );
        clone.git(&["fetch", "-q", "--depth", "1", &url, "HEAD"]);
        clone.git(&["reset", "-q", "--hard", "FETCH_HEAD"]);
        let err = clone.scan(true).err().unwrap();
        assert!(err.contains("shallow clone"), "{err}");
        assert!(clone.scan(false).is_ok());
    }

    #[test]
    fn common_credential_forms_are_detected() {
        let hex = "a1b2c3d4".repeat(8);
        let hex_forms = [
            format!("wallet_seed: {hex}"),
            format!("signer = \"{hex}\""),
            format!("{{\"signer\": \"{hex}\"}}"),
            format!("# private key {hex}"),
        ];
        let plain = [
            "password: SuperSecret99",
            "  password: SuperSecret99  # prod",
            "api_key=SuperSecret99",
            "export EXN_TRADING_PASSWD=SuperSecret99",
            "EXN_TRADING_PASSWD=SuperSecret(99",
            "EXN_TRADING_PASSWD=SuperSecret",
            "$env:EXN_TRADING_PASSWD = \"SuperSecret99\"",
            "password = \"Super(SuperSecret99\"",
            "// password = \"SuperSecret99\"",
            "# EXN_TRADING_PASSWD=SuperSecret99",
            "* api_key: 'SuperSecret99'",
            "api_secret: SuperSecret99",
            r#"{"secretKey": "SuperSecret99"}"#,
            "privateKey = \"SuperSecret99\"",
            r#"{"password": "", "api_key": "SuperSecret99"}"#,
            r#"{"password": "<redacted>", "password": "SuperSecret99"}"#,
            r#"let s = "{\"password\":\"SuperSecret99\"}";"#,
        ];
        for line in plain
            .iter()
            .map(|l| l.to_string())
            .chain(hex_forms.iter().cloned())
        {
            let mut out = Vec::new();
            scan_line("tmp/x", 1, &line, &mut out);
            assert!(!out.is_empty(), "missed: {line}");
        }
    }

    #[test]
    fn code_types_placeholders_and_digests_are_not_credentials() {
        let hex = "a1b2c3d4".repeat(8);
        let lines = [
            "pub password: Option<String>,".to_string(),
            "let password = read_env(\"EXN_TRADING_PASSWD\")?;".to_string(),
            "password: cfg.password1.clone(),".to_string(),
            "api_key = std::env::var(NAME1)".to_string(),
            "EXN_TRADING_PASSWD=<your-password>".to_string(),
            "EXN_TRADING_PASSWD=".to_string(),
            "password: ${{ secrets.PASSWORD1 }}".to_string(),
            "password = \"\"".to_string(),
            "access_token: refresh_token_2".to_string(),
            format!("sha256: {hex}"),
            format!("\"payload_hash\": \"{hex}\""),
            format!("\"data/file.csv\": \"{hex}\""),
            format!("{hex}  data/file.csv"),
            format!("seed kalender legacy dengan penjelasan panjang di tengah, berkas `{hex}`"),
        ];
        for line in lines {
            let mut out = Vec::new();
            scan_line("tmp/x", 1, &line, &mut out);
            assert!(out.is_empty(), "false positive: {line} -> {out:?}");
        }
    }

    #[test]
    fn packaging_audit_rejects_missing_and_empty_release_dir() {
        let root = std::env::temp_dir().join(format!(
            "aiges-pkg-audit-missing-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let err = audit_packaging_dirs(&root, &root.join("release"))
            .err()
            .unwrap();
        assert!(err.contains("cannot list"), "{err}");
        fs::create_dir_all(root.join("release/sub")).unwrap();
        let err = audit_packaging_dirs(&root, &root.join("release"))
            .err()
            .unwrap();
        assert!(err.contains("holds no files"), "{err}");
        assert!(run_packaging_audit(&root, &root.join("release"), true).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
