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

fn is_placeholder_value(val: &str) -> bool {
    let v = val
        .trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == ',');
    if v.len() < 8 {
        return true;
    }
    let lower = v.to_ascii_lowercase();
    if lower.contains("redacted")
        || lower.contains("placeholder")
        || lower.contains("example")
        || lower.contains("changeme")
        || lower.contains("your_")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with('$')
        || lower.starts_with('<')
        || lower.starts_with("option<")
        || lower.starts_with("string")
        || lower.starts_with("vec<")
        || lower.starts_with("pub ")
        || lower.starts_with("fn ")
        || v.contains("***")
        || v.contains("::")
        || v.contains('(')
        || v.contains(')')
        || v.contains('{')
        || v.contains('}')
        || v.contains(' ')
    {
        return true;
    }
    // Reject pure snake_case identifiers (like Rust field/variable names)
    if v.bytes()
        .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
        && v.contains('_')
    {
        return true;
    }
    false
}

fn has_credential_assignment(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let keywords = [
        "api_key",
        "apikey",
        "exn_apikey",
        "exn_pub_key",
        "exn_trading_passwd",
        "private_key",
        "secret_key",
        "client_secret",
        "access_token",
        "refresh_token",
        "password",
        "passwd",
    ];
    for kw in keywords {
        if let Some(idx) = lower.find(kw) {
            let after = &trimmed[idx + kw.len()..];
            let after = after.trim_start_matches(['"', '\'', ' ']);
            if let Some(rest) = after.strip_prefix('=').or_else(|| after.strip_prefix(':')) {
                let rhs = rest.trim();
                // Must be a quoted literal or direct env assignment (not Rust type annotation)
                let is_quoted = rhs.starts_with('"') || rhs.starts_with('\'');
                let is_env_line = trimmed
                    .chars()
                    .take_while(|&c| c != '=')
                    .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit());
                if is_quoted || is_env_line {
                    let val = rhs.split_whitespace().next().unwrap_or("");
                    if !is_placeholder_value(val) {
                        return true;
                    }
                }
            }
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

fn scan_file(path: &Path, display_path: &str, out: &mut Vec<SecretFinding>) -> Result<(), String> {
    let Ok(bytes) = fs::read(path) else {
        return Ok(());
    };
    // Skip binary files (NUL byte in first 4 KB)
    if bytes.iter().take(4096).any(|&b| b == 0) {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&bytes);
    for (idx, line) in text.lines().enumerate() {
        scan_line(display_path, idx + 1, line, out);
    }
    Ok(())
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_files_recursive(&p, out);
        } else if p.is_file() {
            out.push(p);
        }
    }
}

fn run_secret_scan(
    repo_root: &Path,
    scan_history: bool,
    history_ref: &str,
    include_local_reports: bool,
    extra_paths: &[PathBuf],
) -> Result<ExitCode, String> {
    let mut findings = Vec::new();
    let mut files_scanned = 0usize;
    let mut commits_scanned = 0usize;

    if extra_paths.is_empty() {
        // 1. Tracked files via `git ls-files`
        let ls = Command::new("git")
            .args(["ls-files"])
            .current_dir(repo_root)
            .output()
            .map_err(|e| format!("failed to run git ls-files: {e}"))?;
        if !ls.status.success() {
            return Err("git ls-files failed".to_string());
        }
        let mut unique_paths = BTreeSet::new();
        for rel in String::from_utf8_lossy(&ls.stdout).lines() {
            if !rel.trim().is_empty() {
                unique_paths.insert(rel.trim().to_string());
            }
        }
        for rel in &unique_paths {
            let full = repo_root.join(rel);
            if full.is_file() {
                scan_file(&full, rel, &mut findings)?;
                files_scanned += 1;
            }
        }

        // 2. Local agent-reports/ if requested and present
        if include_local_reports {
            let reports_dir = repo_root.join("agent-reports");
            if reports_dir.is_dir() {
                let mut report_files = Vec::new();
                collect_files_recursive(&reports_dir, &mut report_files);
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
            let log = Command::new("git")
                .args(["log", "-p", history_ref, "--no-color"])
                .current_dir(repo_root)
                .output()
                .map_err(|e| format!("failed to run git log -p {history_ref}: {e}"))?;
            if !log.status.success() {
                return Err(format!("git log -p {history_ref} failed"));
            }
            let text = String::from_utf8_lossy(&log.stdout);
            let mut current_commit = String::new();
            let mut current_file = String::new();
            let mut line_counter = 0usize;
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix("commit ") {
                    current_commit = rest.chars().take(12).collect();
                    commits_scanned += 1;
                    current_file.clear();
                    line_counter = 0;
                } else if let Some(rest) = line.strip_prefix("+++ b/") {
                    current_file = rest.to_string();
                    line_counter = 0;
                } else if let Some(added) = line.strip_prefix('+') {
                    if !line.starts_with("+++") {
                        line_counter += 1;
                        let loc_path = format!("git:{current_commit}:{current_file}");
                        scan_line(&loc_path, line_counter, added, &mut findings);
                    }
                }
            }
        }
    } else {
        for p in extra_paths {
            if p.is_file() {
                let disp = p.to_string_lossy().replace('\\', "/");
                scan_file(p, &disp, &mut findings)?;
                files_scanned += 1;
            } else if p.is_dir() {
                let mut sub = Vec::new();
                collect_files_recursive(p, &mut sub);
                for f in sub {
                    let disp = f.to_string_lossy().replace('\\', "/");
                    scan_file(&f, &disp, &mut findings)?;
                    files_scanned += 1;
                }
            }
        }
    }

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

fn audit_packaging_dirs(target_dir: &Path, release_dir: &Path) -> PackagingReport {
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
    collect_files_recursive(release_dir, &mut files);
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

    rep
}

fn run_packaging_audit(target_dir: &Path, release_dir: &Path, fail_on_forbidden: bool) -> ExitCode {
    let rep = audit_packaging_dirs(target_dir, release_dir);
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
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("Usage: aiges-audit <secret-scan|packaging-audit|roadmap-status> [options]");
        return ExitCode::from(2);
    };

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
            run_packaging_audit(&target_dir, &release_dir, fail_on_forbidden)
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

        let rep = audit_packaging_dirs(&target, &release);
        assert_eq!(rep.release_files.len(), 1);
        assert_eq!(rep.release_files[0].0, "aiges-worker.exe");
        assert_eq!(rep.duplicate_builds.len(), 2);
        assert_eq!(rep.forbidden_items.len(), 5);

        let _ = fs::remove_dir_all(&root);
    }
}
