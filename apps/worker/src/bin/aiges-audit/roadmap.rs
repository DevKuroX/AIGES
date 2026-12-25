//! `roadmap-status`: keeps the task tracker and the batch plan honest (owner decision 20 Des 2026).
//!
//! Checks, all zero-dependency and purely textual:
//! 1. every task ID in `docs/roadmap/ROADMAP.md` (Bab 4.1–4.7 and the PoC table in Bab 6) has
//!    exactly one row in `docs/roadmap/STATUS.md`, and STATUS has no unknown IDs;
//! 2. every STATUS row uses an allowed status, and states a reason when the status is not
//!    `Selesai`/`Belum mulai`;
//! 3. a ROADMAP status cell that starts with a status word agrees with STATUS;
//! 4. every batch file in `docs/roadmap/batches/` has a well-formed header, names only known
//!    tasks, obeys the risk rules (a batch with a Critical task holds exactly that one task,
//!    Single mode, agent class A), and every declared parallel pair is safe (no overlapping
//!    paths, not both adding migrations, declared on both sides; two Critical batches may pair, K-32);
//! 5. batch references in STATUS point to existing batch files, the batch tables in STATUS agree
//!    with the batch file headers, and finished batches have a committed report (plus an audit
//!    report when their risk is Critical);
//! 6. the bug registry in `docs/reports/bug_finding.md` has unique IDs, known statuses, and no
//!    `RESOLVED` entry without a fix and its verification.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const TASK_STATUSES: &[&str] = &[
    "Selesai",
    "Sebagian",
    "Berjalan",
    "Belum mulai",
    "Menunggu keputusan",
    "Terhalang",
    "Tidak diperlukan",
];

/// Statuses that need no reason in STATUS.md.
const STATUSES_WITHOUT_REASON: &[&str] = &["Selesai", "Belum mulai"];

pub const BATCH_STATUSES: &[&str] = &[
    "Draft",
    "Siap",
    "Berjalan",
    "Review",
    "Selesai",
    "Dibatalkan",
];

/// Critical batches that finished without `docs/reports/<ID>-audit.md`, with the reason.
const AUDIT_FILE_EXCEPTIONS: &[(&str, &str)] = &[
    ("P0A-01", AUDITED_BEFORE_RULE),
    ("P0A-02", AUDITED_BEFORE_RULE),
    ("P0B-01", AUDITED_BEFORE_RULE),
    ("P0B-02", AUDITED_BEFORE_RULE),
];

const AUDITED_BEFORE_RULE: &str =
    "audited before the audit file rule; recorded in bug_finding.md and the PR";

pub const BUG_STATUSES: &[&str] = &[
    "SUSPECTED",
    "CONFIRMED",
    "INCONCLUSIVE",
    "FIXED_PENDING_VERIFICATION",
    "RESOLVED",
    "ACCEPTED_LIMITATION",
    "DEFERRED",
];

const REGISTRY_HEADING: &str = "## Registry sejak 23 Des 2026";

/// Registry columns; a header cell may add a note in parentheses, e.g. `Asal (PR/commit)`.
const REGISTRY_COLUMNS: [&str; 9] = [
    "ID",
    "Kategori",
    "Severity · Prioritas",
    "Asal",
    "Bug dan lokasi",
    "Fix",
    "Verifikasi",
    "Status",
    "Detail",
];

const TASK_PREFIXES: &[&str] = &["T0-", "A-", "B-", "C-", "D-", "P1-", "P2-", "PoC-"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    Low,
    High,
    Critical,
}

impl Risk {
    fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "Low" | "Medium" => Some(Risk::Low),
            "High" => Some(Risk::High),
            "Critical" => Some(Risk::Critical),
            _ => None,
        }
    }
}

fn is_task_id(cell: &str) -> bool {
    let cell = cell.trim();
    TASK_PREFIXES.iter().any(|p| {
        cell.strip_prefix(p)
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric()))
    })
}

/// Cells of a `| a | b |` table row; an escaped pipe (`\|`) is content, not a separator.
fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    if !t.starts_with('|') || !t.ends_with('|') || t.ends_with("\\|") || t.len() < 2 {
        return Vec::new();
    }
    let mut out = vec![String::new()];
    let mut chars = t[1..t.len() - 1].chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                out.last_mut().unwrap().push('|');
            }
            '|' => out.push(String::new()),
            _ => out.last_mut().unwrap().push(c),
        }
    }
    out.iter().map(|c| c.trim().to_string()).collect()
}

fn is_separator_row(cells: &[String]) -> bool {
    cells
        .iter()
        .all(|x| !x.is_empty() && x.chars().all(|ch| ch == '-' || ch == ':'))
}

fn strip_markup(text: &str) -> String {
    text.replace("**", "").replace('`', "").trim().to_string()
}

fn is_empty_reason(text: &str) -> bool {
    let t = strip_markup(text);
    t.is_empty() || t == "—" || t == "-"
}

/// Leading status word of a ROADMAP status cell, if it starts with one.
fn leading_status(cell: &str) -> Option<&'static str> {
    let t = strip_markup(cell);
    // Longest first so "Belum mulai" is not shadowed.
    let mut statuses: Vec<&&str> = TASK_STATUSES.iter().collect();
    statuses.sort_by_key(|s| std::cmp::Reverse(s.len()));
    statuses.into_iter().copied().find(|s| {
        t.strip_prefix(s)
            .is_some_and(|rest| rest.is_empty() || !rest.starts_with(|c: char| c.is_alphanumeric()))
    })
}

#[derive(Debug, Default)]
pub struct Roadmap {
    /// Task ID -> ROADMAP status cell.
    pub tasks: BTreeMap<String, String>,
    /// Task ID -> risk from Bab 4.9 (K-6).
    pub risk: BTreeMap<String, Risk>,
    /// Classification rows that could not be read, or a missing Bab 4.9.
    pub problems: Vec<String>,
}

pub fn parse_roadmap(text: &str) -> Roadmap {
    let mut rm = Roadmap::default();
    let mut section = "";
    for line in text.lines() {
        if line.starts_with("## ") || line.starts_with("### ") {
            section = if line.starts_with("### 4.9") {
                "classify"
            } else if line.starts_with("### 4.8") {
                ""
            } else if line.starts_with("### 4.") || line.starts_with("## 6") {
                "tasks"
            } else {
                ""
            };
            continue;
        }
        let c = cells(line);
        if c.len() < 2 {
            continue;
        }
        match section {
            "tasks" if is_task_id(&c[0]) => {
                rm.tasks.insert(c[0].clone(), c[c.len() - 1].clone());
            }
            "classify" if is_separator_row(&c) || (c[0] == "Task" && c[1] == "Risiko") => {}
            "classify" => {
                let Some(risk) = Risk::parse(&strip_markup(&c[1])) else {
                    rm.problems.push(format!(
                        "ROADMAP 4.9: '{}' has unknown risk '{}'",
                        c[0], c[1]
                    ));
                    continue;
                };
                let names = strip_markup(&c[0]);
                for id in names.split(',').map(str::trim).filter(|id| is_task_id(id)) {
                    if rm.risk.insert(id.to_string(), risk).is_some() {
                        rm.problems
                            .push(format!("ROADMAP 4.9: {id} is classified more than once"));
                    }
                }
            }
            _ => {}
        }
    }
    if rm.risk.is_empty() {
        rm.problems
            .push("ROADMAP: Bab 4.9 (task risk classification) is missing or empty".to_string());
    }
    rm
}

#[derive(Debug, Clone)]
pub struct StatusRow {
    /// `### ` heading the row sits under in STATUS.md (phase name).
    pub section: String,
    pub id: String,
    pub status: String,
    pub batch: String,
    pub reason: String,
}

/// Parses every table in STATUS.md whose header has `ID`, `Status`, `Batch` and `Alasan`.
pub fn parse_status(text: &str) -> Result<Vec<StatusRow>, String> {
    let mut rows = Vec::new();
    let mut cols: Option<(usize, usize, usize, usize)> = None;
    let mut section = String::new();
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("### ") {
            section = h.trim().to_string();
        } else if line.starts_with("## ") {
            section.clear();
        }
        let c = cells(line);
        if c.is_empty() {
            cols = None;
            continue;
        }
        let find = |name: &str| c.iter().position(|x| x == name);
        if let (Some(i), Some(s), Some(b), Some(r)) =
            (find("ID"), find("Status"), find("Batch"), find("Alasan"))
        {
            cols = Some((i, s, b, r));
            continue;
        }
        let Some((i, s, b, r)) = cols else { continue };
        if c.iter().all(|x| x.chars().all(|ch| ch == '-' || ch == ':')) {
            continue;
        }
        let id = strip_markup(c.get(i).map(String::as_str).unwrap_or(""));
        if !is_task_id(&id) {
            continue;
        }
        let max = i.max(s).max(b).max(r);
        if c.len() <= max {
            return Err(format!(
                "STATUS row for {id} has {} cells, expected > {max}",
                c.len()
            ));
        }
        rows.push(StatusRow {
            section: section.clone(),
            id,
            status: strip_markup(&c[s]),
            batch: strip_markup(&c[b]),
            reason: c[r].clone(),
        });
    }
    Ok(rows)
}

/// One row of the batch plan tables in STATUS.md (`Batch | Isi | Task | Risiko | Status | …`).
#[derive(Debug, Clone)]
pub struct PlanRow {
    pub batch: String,
    pub risk: String,
    pub status: String,
}

pub fn parse_batch_plan(text: &str) -> Result<Vec<PlanRow>, String> {
    let mut rows = Vec::new();
    let mut cols: Option<(usize, usize, usize, usize)> = None;
    for line in text.lines() {
        let c = cells(line);
        if c.is_empty() {
            cols = None;
            continue;
        }
        let find = |name: &str| c.iter().position(|x| x == name);
        if let (Some(0), Some(r), Some(s)) = (find("Batch"), find("Risiko"), find("Status")) {
            cols = Some((0, r, s, c.len()));
            continue;
        }
        let Some((b, r, s, width)) = cols else {
            continue;
        };
        if is_separator_row(&c) {
            continue;
        }
        if c.len() != width {
            return Err(format!(
                "STATUS batch row '{}' has {} cells, expected {width}",
                c[b],
                c.len()
            ));
        }
        // `[P0A-01](batches/P0A-01-….md)` or a plain ID.
        let name = strip_markup(&c[b]);
        let id = name
            .strip_prefix('[')
            .and_then(|n| n.split_once(']'))
            .map_or(name.as_str(), |(id, _)| id);
        rows.push(PlanRow {
            batch: id.to_string(),
            risk: strip_markup(&c[r]),
            status: strip_markup(&c[s]),
        });
    }
    Ok(rows)
}

/// Every batch file has exactly one plan row, with the same risk and status as its header.
pub fn check_batch_plan(plan: &[PlanRow], batches: &[Batch]) -> Vec<String> {
    let mut errs = Vec::new();
    for b in batches {
        let id = b.id();
        let n = plan.iter().filter(|r| r.batch == id).count();
        if n != 1 {
            errs.push(format!(
                "STATUS batch tables: batch {id} has {n} rows, expected 1"
            ));
        }
    }
    for row in plan {
        let Some(b) = batches.iter().find(|b| b.id() == row.batch) else {
            errs.push(format!(
                "STATUS batch tables: '{}' has no batch file",
                row.batch
            ));
            continue;
        };
        for (field, got) in [("Risiko", &row.risk), ("Status", &row.status)] {
            let want = strip_markup(b.get(field));
            if *got != want {
                errs.push(format!(
                    "STATUS batch tables: {} {field} is '{got}' but the batch file says '{want}'",
                    row.batch
                ));
            }
        }
    }
    errs
}

/// Checks the bug registry table(s) under [`REGISTRY_HEADING`]. Anything in the section that looks
/// like a table row but cannot be read as one is an error, never skipped.
pub fn check_bug_registry(text: &str) -> Vec<String> {
    let mut errs = Vec::new();
    let mut ids = BTreeSet::new();
    let mut in_section = false;
    let mut found_section = false;
    let mut found_table = false;
    let mut in_table = false;
    for (idx, line) in text.lines().enumerate() {
        let at = format!("bug_finding.md:{}", idx + 1);
        if line.starts_with("## ") || line.starts_with("# ") {
            in_section = line.trim_end() == REGISTRY_HEADING;
            found_section |= in_section;
            in_table = false;
            continue;
        }
        if !in_section {
            continue;
        }
        if line.trim().is_empty() || line.starts_with('#') {
            in_table = false;
            continue;
        }
        if !in_table && !line.trim_start().starts_with('|') {
            continue;
        }
        let c = cells(line);
        if !in_table {
            in_table = true;
            let header_ok = c.len() == REGISTRY_COLUMNS.len()
                && c.iter().zip(REGISTRY_COLUMNS).all(|(got, want)| {
                    got.strip_prefix(want)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with(" ("))
                });
            if header_ok {
                found_table = true;
            } else {
                errs.push(format!(
                    "{at}: registry table header must be: {}",
                    REGISTRY_COLUMNS.join(" | ")
                ));
            }
            continue;
        }
        if !c.is_empty() && is_separator_row(&c) {
            continue;
        }
        if c.len() != REGISTRY_COLUMNS.len() {
            errs.push(format!(
                "{at}: registry row has {} cells, expected {}",
                c.len(),
                REGISTRY_COLUMNS.len()
            ));
            continue;
        }
        let id = strip_markup(&c[0]);
        if is_empty_reason(&id) {
            errs.push(format!("{at}: registry row has no ID"));
        } else if !ids.insert(id.clone()) {
            errs.push(format!("{at}: bug {id} appears more than once"));
        }
        let status = strip_markup(&c[7]);
        if !BUG_STATUSES.contains(&status.as_str()) {
            errs.push(format!("{at}: bug {id} has invalid status '{status}'"));
        }
        if status == "RESOLVED" {
            for (name, cell) in [("Fix", &c[5]), ("Verifikasi", &c[6])] {
                if is_empty_reason(cell) {
                    errs.push(format!("{at}: bug {id} is RESOLVED but {name} is empty"));
                }
            }
        }
    }
    if !found_section {
        errs.push(format!(
            "bug_finding.md: heading '{REGISTRY_HEADING}' is missing"
        ));
    } else if !found_table {
        errs.push("bug_finding.md: the registry section has no registry table".to_string());
    }
    errs
}

#[derive(Debug, Clone, Default)]
pub struct Batch {
    pub file: String,
    pub fields: BTreeMap<String, String>,
}

impl Batch {
    fn get(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or("")
    }
    fn list(&self, key: &str) -> Vec<String> {
        strip_markup(self.get(key))
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "—" && s != "-")
            .collect()
    }
    pub fn id(&self) -> String {
        strip_markup(self.get("ID"))
    }
    pub fn tasks(&self) -> Vec<String> {
        self.list("Task")
    }
    pub fn touches(&self) -> Vec<String> {
        self.list("Touches")
    }
    pub fn parallel_with(&self) -> Vec<String> {
        self.list("Paralel dengan")
    }
    pub fn adds_migration(&self) -> bool {
        strip_markup(self.get("Migrasi"))
            .to_lowercase()
            .starts_with("ya")
    }
}

pub const BATCH_FIELDS: &[&str] = &[
    "ID",
    "Status",
    "Task",
    "Risiko",
    "Mode",
    "Kelas agen",
    "Touches",
    "Migrasi",
    "Paralel dengan",
    "Branch",
    "Laporan",
];

/// Reads the `| Field | Nilai |` header table at the top of a batch file.
pub fn parse_batch(file: &str, text: &str) -> Batch {
    let mut b = Batch {
        file: file.to_string(),
        ..Batch::default()
    };
    let mut in_header = false;
    for line in text.lines() {
        let c = cells(line);
        if c.len() >= 2 && c[0] == "Field" && c[1] == "Nilai" {
            in_header = true;
            continue;
        }
        if in_header {
            if c.len() < 2 {
                break;
            }
            if c[0].starts_with("---") {
                continue;
            }
            b.fields.insert(strip_markup(&c[0]), c[1].clone());
        }
    }
    b
}

/// Two repo paths overlap when one is a prefix of the other (directories end with `/`).
pub fn paths_overlap(a: &str, b: &str) -> bool {
    let a = a.trim().trim_start_matches("./");
    let b = b.trim().trim_start_matches("./");
    a == b || a.starts_with(b) && b.ends_with('/') || b.starts_with(a) && a.ends_with('/')
}

/// Files every batch may edit concurrently: each batch touches only its own rows/sections.
const SHARED_FILES: &[&str] = &["docs/roadmap/STATUS.md", "docs/roadmap/ROADMAP.md"];

/// One row of the `## Ringkasan` table: phase name -> (status column -> count).
pub type Summary = BTreeMap<String, BTreeMap<String, usize>>;

/// Parses the `## Ringkasan` table of STATUS.md (first column = phase, other columns = statuses).
pub fn parse_summary(text: &str) -> Result<Summary, String> {
    let mut out = Summary::new();
    let mut in_section = false;
    let mut header: Option<Vec<String>> = None;
    for line in text.lines() {
        if line.starts_with("## ") {
            if in_section {
                break;
            }
            in_section = line.trim() == "## Ringkasan";
            continue;
        }
        if !in_section {
            continue;
        }
        let c = cells(line);
        if c.is_empty() {
            continue;
        }
        let Some(h) = &header else {
            header = Some(c);
            continue;
        };
        if c.iter().all(|x| x.chars().all(|ch| ch == '-' || ch == ':')) {
            continue;
        }
        let mut counts = BTreeMap::new();
        for (name, value) in h.iter().zip(c.iter()).skip(1) {
            let n: usize = strip_markup(value)
                .parse()
                .map_err(|_| format!("Ringkasan: '{}' / '{}' is not a number", c[0], name))?;
            counts.insert(name.clone(), n);
        }
        out.insert(strip_markup(&c[0]), counts);
    }
    if out.is_empty() {
        return Err("STATUS.md has no '## Ringkasan' table".to_string());
    }
    Ok(out)
}

/// The summary must equal the counts recomputed from the task rows (so parallel PRs cannot
/// leave it stale), and every status column must be present.
pub fn check_summary(summary: &Summary, status: &[StatusRow]) -> Vec<String> {
    let mut errs = Vec::new();
    let mut actual: Summary = Summary::new();
    for row in status {
        *actual
            .entry(row.section.clone())
            .or_default()
            .entry(row.status.clone())
            .or_default() += 1;
    }
    for (phase, counts) in &actual {
        let Some(declared) = summary.get(phase) else {
            errs.push(format!("Ringkasan: no row for phase '{phase}'"));
            continue;
        };
        for st in TASK_STATUSES {
            let want = counts.get(*st).copied().unwrap_or(0);
            match declared.get(*st) {
                None if want > 0 => errs.push(format!(
                    "Ringkasan: column '{st}' is missing but phase '{phase}' has {want}"
                )),
                Some(got) if *got != want => errs.push(format!(
                    "Ringkasan: '{phase}' / '{st}' says {got}, task rows give {want}"
                )),
                _ => {}
            }
        }
    }
    for phase in summary.keys() {
        if !actual.contains_key(phase) {
            errs.push(format!("Ringkasan: phase '{phase}' has no task rows"));
        }
    }
    errs
}

pub struct CheckInput<'a> {
    pub roadmap: &'a Roadmap,
    pub status: &'a [StatusRow],
    pub batches: &'a [Batch],
    /// Paths (repo-relative) that exist, for report/batch existence checks.
    pub existing: &'a dyn Fn(&str) -> bool,
}

pub fn check(input: &CheckInput) -> Vec<String> {
    let rm = input.roadmap;
    let mut errs = rm.problems.clone();
    for id in rm.risk.keys() {
        if !rm.tasks.contains_key(id) {
            errs.push(format!("ROADMAP 4.9: {id} is not a task in ROADMAP"));
        }
    }

    // 1–3. STATUS coverage, statuses, reasons, agreement with ROADMAP.
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for row in input.status {
        *seen.entry(row.id.as_str()).or_default() += 1;
        if !rm.tasks.contains_key(&row.id) {
            errs.push(format!("STATUS: {} is not a task in ROADMAP", row.id));
        }
        if !TASK_STATUSES.contains(&row.status.as_str()) {
            errs.push(format!(
                "STATUS: {} has invalid status '{}'",
                row.id, row.status
            ));
        } else if !STATUSES_WITHOUT_REASON.contains(&row.status.as_str())
            && is_empty_reason(&row.reason)
        {
            errs.push(format!(
                "STATUS: {} is '{}' but gives no reason (Alasan)",
                row.id, row.status
            ));
        }
        if let Some(cell) = rm.tasks.get(&row.id) {
            if let Some(lead) = leading_status(cell) {
                if lead != row.status {
                    errs.push(format!(
                        "STATUS: {} is '{}' but ROADMAP status cell starts with '{}'",
                        row.id, row.status, lead
                    ));
                }
            }
        }
        for bid in row
            .batch
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "—" && *s != "-")
        {
            if !input.batches.iter().any(|b| b.id() == bid) {
                errs.push(format!(
                    "STATUS: {} references unknown batch '{bid}'",
                    row.id
                ));
            }
        }
    }
    for (id, n) in &seen {
        if *n > 1 {
            errs.push(format!("STATUS: {id} appears {n} times"));
        }
    }
    for id in rm.tasks.keys() {
        if !seen.contains_key(id.as_str()) {
            errs.push(format!("STATUS: ROADMAP task {id} has no row"));
        }
    }

    // 4–5. Batches.
    let mut ids = BTreeSet::new();
    for b in input.batches {
        let id = b.id();
        let tag = if id.is_empty() {
            b.file.clone()
        } else {
            id.clone()
        };
        for f in BATCH_FIELDS {
            if is_empty_reason(b.get(f)) && !matches!(*f, "Paralel dengan" | "Migrasi") {
                errs.push(format!("batch {tag}: header field '{f}' missing or empty"));
            }
        }
        if !ids.insert(id.clone()) {
            errs.push(format!("batch {tag}: duplicate batch ID"));
        }
        let file_name = Path::new(&b.file)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if !id.is_empty() && !file_name.starts_with(&id) {
            errs.push(format!(
                "batch {tag}: file name '{file_name}' must start with its ID"
            ));
        }
        let status = strip_markup(b.get("Status"));
        if !BATCH_STATUSES.contains(&status.as_str()) {
            errs.push(format!("batch {tag}: invalid status '{status}'"));
        }
        let tasks = b.tasks();
        if tasks.is_empty() {
            errs.push(format!("batch {tag}: names no task"));
        }
        let mut max_risk = Risk::Low;
        for t in &tasks {
            if !rm.tasks.contains_key(t) {
                errs.push(format!("batch {tag}: task {t} is not in ROADMAP"));
            }
            match rm.risk.get(t) {
                Some(r) => max_risk = max_risk.max(*r),
                // Tahap 0 and PoC tasks are not classified in Bab 4.9.
                None if t.starts_with("T0-") || t.starts_with("PoC-") => {}
                None => errs.push(format!("batch {tag}: task {t} has no risk in ROADMAP 4.9")),
            }
        }
        let declared = Risk::parse(&strip_markup(b.get("Risiko")));
        match declared {
            None => errs.push(format!("batch {tag}: Risiko must be Critical, High, or Low")),
            Some(d) if d < max_risk => errs.push(format!(
                "batch {tag}: Risiko {d:?} is below its tasks' classification {max_risk:?} (ROADMAP 4.9)"
            )),
            _ => {}
        }
        let risk = declared.unwrap_or(Risk::Low).max(max_risk);
        if risk == Risk::Critical {
            if tasks.len() != 1 {
                errs.push(format!(
                    "batch {tag}: a Critical batch must hold exactly one task, has {}",
                    tasks.len()
                ));
            }
            if strip_markup(b.get("Mode")) != "Single" {
                errs.push(format!("batch {tag}: a Critical batch must be Mode Single"));
            }
            if strip_markup(b.get("Kelas agen")) != "A" {
                errs.push(format!(
                    "batch {tag}: a Critical batch must use agent class A"
                ));
            }
        }
        if status == "Selesai" {
            let report = strip_markup(b.get("Laporan"));
            if !(input.existing)(&report) {
                errs.push(format!(
                    "batch {tag}: Selesai but report '{report}' is not committed"
                ));
            }
            let audit = format!("docs/reports/{id}-audit.md");
            if risk == Risk::Critical
                && !AUDIT_FILE_EXCEPTIONS
                    .iter()
                    .any(|(exempt, _)| *exempt == id)
                && !(input.existing)(&audit)
            {
                errs.push(format!(
                    "batch {tag}: Selesai with risk {risk:?} but audit report '{audit}' is not committed"
                ));
            }
        }
    }

    // Parallel pairs.
    let by_id: BTreeMap<String, &Batch> = input.batches.iter().map(|b| (b.id(), b)).collect();
    for b in input.batches {
        let id = b.id();
        for other_id in b.parallel_with() {
            let Some(other) = by_id.get(&other_id) else {
                errs.push(format!(
                    "batch {id}: 'Paralel dengan' names unknown batch {other_id}"
                ));
                continue;
            };
            if !other.parallel_with().contains(&id) {
                errs.push(format!(
                    "batch {id}: parallel with {other_id}, but {other_id} does not declare {id}"
                ));
            }
            if id < other_id {
                if b.adds_migration() && other.adds_migration() {
                    errs.push(format!(
                        "batches {id} and {other_id}: both add a migration; migration numbers would collide"
                    ));
                }
                for p in b.touches() {
                    if SHARED_FILES.contains(&p.as_str()) {
                        continue;
                    }
                    for q in other.touches() {
                        if paths_overlap(&p, &q) {
                            errs.push(format!(
                                "batches {id} and {other_id}: both touch '{p}' / '{q}'"
                            ));
                        }
                    }
                }
            }
        }
    }
    errs
}

pub fn run(repo_root: &Path) -> Result<Vec<String>, String> {
    let read = |rel: &str| {
        fs::read_to_string(repo_root.join(rel)).map_err(|e| format!("cannot read {rel}: {e}"))
    };
    let roadmap = parse_roadmap(&read("docs/roadmap/ROADMAP.md")?);
    let status_text = read("docs/roadmap/STATUS.md")?;
    let status = parse_status(&status_text)?;
    let summary = parse_summary(&status_text)?;
    let mut batches = Vec::new();
    let dir = repo_root.join("docs/roadmap/batches");
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .map_err(|e| format!("cannot list docs/roadmap/batches: {e}"))?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".md") && n != "README.md" && !n.starts_with('_'))
        .collect();
    entries.sort();
    for name in entries {
        let rel = format!("docs/roadmap/batches/{name}");
        batches.push(parse_batch(&rel, &read(&rel)?));
    }
    let existing = |rel: &str| !rel.is_empty() && repo_root.join(rel).is_file();
    let mut errs = check(&CheckInput {
        roadmap: &roadmap,
        status: &status,
        batches: &batches,
        existing: &existing,
    });
    errs.extend(check_summary(&summary, &status));
    errs.extend(check_batch_plan(&parse_batch_plan(&status_text)?, &batches));
    errs.extend(check_bug_registry(&read("docs/reports/bug_finding.md")?));
    Ok(errs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROADMAP: &str = "\
### 4.2 P0-A
| ID | Task | Prioritas | Ukuran | Dep | Ref | Status |
|---|---|---|---|---|---|---|
| A-01 | x | Critical | M | — | — | Selesai — done |
| A-02 | y | Critical | M | — | — | Belum mulai |
| A-07 | z | High | L | — | — | Belum mulai |
### 4.8 Req
| `FR-X-1` x | P0 | Belum mulai |
### 4.9 Klasifikasi
| Task | Risiko | Mode | Kelas agen |
|---|---|---|---|
| A-02 | Low | Paralel | C |
| A-07, A-01 | Critical | Single | A |
## 6. PoC Wajib
| ID | Q | M | K | D | Status |
| PoC-01 | q | m | k | d | **Selesai (x)** |
## 7. Traceability
| A-99 | not a task here |
";

    fn status_doc(rows: &[(&str, &str, &str, &str)]) -> String {
        let mut s = String::from(
            "| ID | Task | Status | Batch | Bukti | Alasan |\n|---|---|---|---|---|---|\n",
        );
        for (id, st, batch, reason) in rows {
            s.push_str(&format!("| {id} | t | {st} | {batch} | — | {reason} |\n"));
        }
        s
    }

    #[allow(clippy::too_many_arguments)]
    fn batch_doc(
        id: &str,
        status: &str,
        tasks: &str,
        risk: &str,
        mode: &str,
        class: &str,
        touches: &str,
        mig: &str,
        par: &str,
    ) -> String {
        format!(
            "# Batch\n\n| Field | Nilai |\n|---|---|\n| ID | {id} |\n| Status | {status} |\n| Task | {tasks} |\n| Risiko | {risk} |\n| Mode | {mode} |\n| Kelas agen | {class} |\n| Touches | {touches} |\n| Migrasi | {mig} |\n| Paralel dengan | {par} |\n| Branch | b/{id} |\n| Laporan | docs/reports/{id}.md |\n\n## Tujuan\n"
        )
    }

    fn run_check(status: &str, batches: &[(&str, String)]) -> Vec<String> {
        let rm = parse_roadmap(ROADMAP);
        let st = parse_status(status).unwrap();
        let bs: Vec<Batch> = batches
            .iter()
            .map(|(f, t)| parse_batch(&format!("docs/roadmap/batches/{f}"), t))
            .collect();
        let existing = |_: &str| false;
        check(&CheckInput {
            roadmap: &rm,
            status: &st,
            batches: &bs,
            existing: &existing,
        })
    }

    fn full_status() -> String {
        status_doc(&[
            ("A-01", "Selesai", "—", "—"),
            ("A-02", "Belum mulai", "—", "—"),
            ("A-07", "Belum mulai", "—", "—"),
            ("PoC-01", "Selesai", "—", "—"),
        ])
    }

    #[test]
    fn roadmap_parser_reads_task_sections_and_classification_only() {
        let rm = parse_roadmap(ROADMAP);
        assert_eq!(
            rm.tasks.keys().cloned().collect::<Vec<_>>(),
            vec!["A-01", "A-02", "A-07", "PoC-01"]
        );
        assert_eq!(rm.risk.get("A-01"), Some(&Risk::Critical));
        assert_eq!(rm.risk.get("A-07"), Some(&Risk::Critical));
        assert_eq!(rm.risk.get("A-02"), Some(&Risk::Low));
    }

    #[test]
    fn complete_consistent_tracker_passes() {
        assert_eq!(run_check(&full_status(), &[]), Vec::<String>::new());
    }

    #[test]
    fn missing_duplicate_unknown_and_invalid_rows_are_reported() {
        let st = status_doc(&[
            ("A-01", "Selesai", "—", "—"),
            ("A-01", "Selesai", "—", "—"),
            ("A-02", "Done", "—", "—"),
            ("A-55", "Belum mulai", "—", "—"),
            ("PoC-01", "Selesai", "—", "—"),
        ]);
        let errs = run_check(&st, &[]).join("\n");
        assert!(errs.contains("A-07 has no row"), "{errs}");
        assert!(errs.contains("A-01 appears 2 times"), "{errs}");
        assert!(errs.contains("A-02 has invalid status 'Done'"), "{errs}");
        assert!(errs.contains("A-55 is not a task in ROADMAP"), "{errs}");
    }

    #[test]
    fn blocked_partial_and_waiting_rows_need_a_reason() {
        for st in [
            "Sebagian",
            "Terhalang",
            "Menunggu keputusan",
            "Berjalan",
            "Tidak diperlukan",
        ] {
            let doc = status_doc(&[
                ("A-01", "Selesai", "—", "—"),
                ("A-02", st, "—", "—"),
                ("A-07", "Belum mulai", "—", "—"),
                ("PoC-01", "Selesai", "—", "—"),
            ]);
            let errs = run_check(&doc, &[]).join("\n");
            assert!(errs.contains("gives no reason"), "{st}: {errs}");
        }
    }

    #[test]
    fn status_must_agree_with_roadmap_leading_status_word() {
        let doc = status_doc(&[
            ("A-01", "Sebagian", "—", "masih ada sisa"),
            ("A-02", "Belum mulai", "—", "—"),
            ("A-07", "Belum mulai", "—", "—"),
            ("PoC-01", "Selesai", "—", "—"),
        ]);
        let errs = run_check(&doc, &[]).join("\n");
        assert!(
            errs.contains("A-01 is 'Sebagian' but ROADMAP status cell starts with 'Selesai'"),
            "{errs}"
        );
    }

    #[test]
    fn critical_batch_must_be_single_task_single_mode_class_a() {
        let b = batch_doc(
            "P0A-01",
            "Siap",
            "A-01, A-02",
            "Critical",
            "Paralel",
            "B",
            "crates/data/",
            "tidak",
            "—",
        );
        let errs = run_check(&full_status(), &[("P0A-01-x.md", b)]).join("\n");
        assert!(errs.contains("exactly one task"), "{errs}");
        assert!(errs.contains("must be Mode Single"), "{errs}");
        assert!(errs.contains("agent class A"), "{errs}");
    }

    #[test]
    fn batch_risk_cannot_be_below_task_classification() {
        let b = batch_doc(
            "P0A-02",
            "Siap",
            "A-07",
            "High",
            "Single",
            "A",
            "crates/data/",
            "tidak",
            "—",
        );
        let errs = run_check(&full_status(), &[("P0A-02-x.md", b)]).join("\n");
        assert!(errs.contains("below its tasks' classification"), "{errs}");
    }

    #[test]
    fn parallel_batches_must_not_overlap_or_both_migrate_and_must_declare_both_ways() {
        let a = batch_doc(
            "P0A-03",
            "Siap",
            "A-02",
            "Low",
            "Paralel",
            "C",
            "crates/data/src/providers/, docs/roadmap/STATUS.md",
            "ya",
            "P0A-04",
        );
        let b = batch_doc(
            "P0A-04",
            "Siap",
            "A-02",
            "Low",
            "Paralel",
            "C",
            "crates/data/src/providers/binance.rs, docs/roadmap/STATUS.md",
            "ya",
            "P0A-03",
        );
        let errs = run_check(
            &full_status(),
            &[("P0A-03-a.md", a.clone()), ("P0A-04-b.md", b)],
        )
        .join("\n");
        assert!(
            errs.contains("both touch 'crates/data/src/providers/'"),
            "{errs}"
        );
        assert!(errs.contains("both add a migration"), "{errs}");
        assert!(
            !errs.contains("docs/roadmap/STATUS.md'"),
            "shared tracker must not count: {errs}"
        );

        let c = batch_doc(
            "P0A-05",
            "Siap",
            "A-02",
            "Low",
            "Paralel",
            "C",
            "apps/worker/",
            "tidak",
            "—",
        );
        let a2 = a.replace("| Paralel dengan | P0A-04 |", "| Paralel dengan | P0A-05 |");
        let errs = run_check(&full_status(), &[("P0A-03-a.md", a2), ("P0A-05-c.md", c)]).join("\n");
        assert!(errs.contains("P0A-05 does not declare P0A-03"), "{errs}");
    }

    #[test]
    fn disjoint_declared_parallel_batches_pass() {
        let a = batch_doc(
            "P0A-06",
            "Siap",
            "A-02",
            "Low",
            "Paralel",
            "C",
            "research/poc/binance/",
            "tidak",
            "P0B-01",
        );
        let b = batch_doc(
            "P0B-01",
            "Siap",
            "A-07",
            "Critical",
            "Single",
            "A",
            "crates/research/",
            "tidak",
            "P0A-06",
        );
        let errs = run_check(&full_status(), &[("P0A-06-a.md", a), ("P0B-01-b.md", b)]);
        assert_eq!(errs, Vec::<String>::new());
    }

    /// K-32: independent Critical batches may pair; the overlap rules still apply to them.
    #[test]
    fn two_critical_batches_may_pair_only_when_their_files_do_not_overlap() {
        let doc = |id: &str, task: &str, touches: &str, other: &str| {
            batch_doc(
                id, "Siap", task, "Critical", "Single", "A", touches, "tidak", other,
            )
        };
        let a = doc("P0A-06", "A-01", "crates/storage/src/jobs.rs", "P0B-01");
        for (touches, clash) in [
            ("crates/storage/src/lib.rs", false),
            ("crates/storage/src/", true),
        ] {
            let b = doc("P0B-01", "A-07", touches, "P0A-06");
            let files = [("P0A-06-a.md", a.clone()), ("P0B-01-b.md", b)];
            let errs = run_check(&full_status(), &files);
            assert_eq!(
                errs.iter().any(|e| e.contains("both touch")),
                clash,
                "{errs:?}"
            );
            assert_eq!(errs.is_empty(), !clash, "{errs:?}");
        }
    }

    #[test]
    fn finished_batch_needs_committed_report_and_status_batch_refs_must_exist() {
        let a = batch_doc(
            "P0A-07", "Selesai", "A-02", "Low", "Paralel", "C", "x/", "tidak", "—",
        );
        let st = status_doc(&[
            ("A-01", "Selesai", "P0A-99", "—"),
            ("A-02", "Belum mulai", "P0A-07", "—"),
            ("A-07", "Belum mulai", "—", "—"),
            ("PoC-01", "Selesai", "—", "—"),
        ]);
        let errs = run_check(&st, &[("P0A-07-a.md", a)]).join("\n");
        assert!(
            errs.contains("report 'docs/reports/P0A-07.md' is not committed"),
            "{errs}"
        );
        assert!(errs.contains("unknown batch 'P0A-99'"), "{errs}");
    }

    #[test]
    fn summary_must_match_task_rows_and_have_every_used_status_column() {
        let doc = "## Ringkasan\n\n| Fase | Selesai | Belum mulai |\n|---|---|---|\n| P0-A | 1 | 1 |\n\n## Task\n\n### P0-A\n\n| ID | Task | Status | Batch | Bukti | Alasan |\n|---|---|---|---|---|---|\n| A-01 | t | Selesai | — | — | — |\n| A-02 | t | Belum mulai | — | — | — |\n| A-07 | t | Sebagian | — | — | x |\n";
        let st = parse_status(doc).unwrap();
        assert!(st.iter().all(|r| r.section == "P0-A"));
        let sum = parse_summary(doc).unwrap();
        let errs = check_summary(&sum, &st).join("\n");
        assert!(errs.contains("column 'Sebagian' is missing"), "{errs}");

        let ok = doc.replace(
            "| Fase | Selesai | Belum mulai |\n|---|---|---|\n| P0-A | 1 | 1 |",
            "| Fase | Selesai | Sebagian | Belum mulai |\n|---|---|---|---|\n| P0-A | 1 | 1 | 1 |",
        );
        let st = parse_status(&ok).unwrap();
        assert_eq!(
            check_summary(&parse_summary(&ok).unwrap(), &st),
            Vec::<String>::new()
        );

        let stale = ok.replace("| P0-A | 1 | 1 | 1 |", "| P0-A | 2 | 0 | 1 |");
        let errs = check_summary(&parse_summary(&stale).unwrap(), &st).join("\n");
        assert!(
            errs.contains("'P0-A' / 'Selesai' says 2, task rows give 1"),
            "{errs}"
        );
    }

    #[test]
    fn path_overlap_rules() {
        assert!(paths_overlap("crates/data/", "crates/data/src/x.rs"));
        assert!(paths_overlap("a/b.rs", "a/b.rs"));
        assert!(!paths_overlap("crates/data", "crates/database/"));
        assert!(!paths_overlap("crates/data/", "crates/domain/"));
    }

    /// Control: P0A-02 declares A-07 (Critical in 4.9) as Low, so the rule must fire.
    fn downgraded_batch() -> String {
        batch_doc(
            "P0A-02", "Siap", "A-07", "Low", "Paralel", "C", "x/", "tidak", "—",
        )
    }

    fn check_roadmap(roadmap: &str, batches: &[Batch]) -> Vec<String> {
        check(&CheckInput {
            roadmap: &parse_roadmap(roadmap),
            status: &parse_status(&full_status()).unwrap(),
            batches,
            existing: &|_: &str| false,
        })
    }

    #[test]
    fn missing_or_unreadable_classification_is_an_error() {
        let b = [parse_batch("P0A-02-x.md", &downgraded_batch())];
        assert!(check_roadmap(ROADMAP, &b)
            .join("\n")
            .contains("below its tasks' classification"));

        let renamed = ROADMAP.replace("### 4.9", "### 4.10");
        let errs = check_roadmap(&renamed, &b).join("\n");
        assert!(errs.contains("Bab 4.9"), "{errs}");
        assert!(errs.contains("A-07 has no risk in ROADMAP 4.9"), "{errs}");

        let bold = ROADMAP.replace("| Critical | Single |", "| **Critical** | Single |");
        let errs = check_roadmap(&bold, &b).join("\n");
        assert!(errs.contains("below its tasks' classification"), "{errs}");

        let typo = ROADMAP.replace("| Critical | Single |", "| Kritis | Single |");
        let errs = check_roadmap(&typo, &[]).join("\n");
        assert!(errs.contains("unknown risk 'Kritis'"), "{errs}");

        let unknown = ROADMAP.replace("| A-07, A-01 |", "| A-77, A-01 |");
        let errs = check_roadmap(&unknown, &[]).join("\n");
        assert!(errs.contains("ROADMAP 4.9: A-77 is not a task"), "{errs}");

        let twice = ROADMAP.replace("| A-02 | Low |", "| A-02, A-07 | Low |");
        let errs = check_roadmap(&twice, &[]).join("\n");
        assert!(errs.contains("A-07 is classified more than once"), "{errs}");
    }

    fn plan_doc(rows: &[(&str, &str, &str)]) -> String {
        let mut s = String::from(
            "**P0-A**\n\n| Batch | Isi | Task | Risiko | Status | Menunggu |\n|---|---|---|---|---|---|\n",
        );
        for (id, risk, status) in rows {
            s.push_str(&format!(
                "| [{id}](batches/{id}-x.md) | a \\| b | A-02 | {risk} | {status} | — |\n"
            ));
        }
        s
    }

    #[test]
    fn batch_plan_must_agree_with_batch_headers() {
        let batches: Vec<Batch> = ["P0A-02", "P0A-03"]
            .iter()
            .map(|id| {
                let doc = batch_doc(
                    id, "Draft", "A-02", "Low", "Paralel", "C", "x/", "tidak", "—",
                );
                parse_batch(&format!("{id}-x.md"), &doc)
            })
            .collect();
        let errs =
            |rows: &[_]| check_batch_plan(&parse_batch_plan(&plan_doc(rows)).unwrap(), &batches);

        let ok = ("P0A-03", "Low", "Draft");
        assert_eq!(
            errs(&[("P0A-02", "Low", "Draft"), ok]),
            Vec::<String>::new()
        );
        let e = errs(&[("P0A-02", "Low", "Selesai"), ok]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("P0A-02 Status is 'Selesai' but the batch file says 'Draft'"));
        let e = errs(&[("P0A-02", "High", "Draft"), ok]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("P0A-02 Risiko is 'High'"));
        let e = errs(&[ok]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("batch P0A-02 has 0 rows"));
        let e = errs(&[("P0A-02", "Low", "Draft"), ok, ok]).join("\n");
        assert!(e.contains("batch P0A-03 has 2 rows"), "{e}");
        let e = errs(&[("P0A-02", "Low", "Draft"), ok, ("P0A-09", "Low", "Draft")]).join("\n");
        assert!(e.contains("'P0A-09' has no batch file"), "{e}");
        assert!(parse_batch_plan(&plan_doc(&[ok]).replace("a \\|", "a |")).is_err());
    }

    fn finished_errors(id: &str, tasks: &str, risk: &str, files: &[&str]) -> Vec<String> {
        let doc = batch_doc(
            id, "Selesai", tasks, risk, "Single", "A", "x/", "tidak", "—",
        );
        check(&CheckInput {
            roadmap: &parse_roadmap(ROADMAP),
            status: &parse_status(&full_status()).unwrap(),
            batches: &[parse_batch(&format!("{id}-x.md"), &doc)],
            existing: &|p: &str| files.contains(&p),
        })
    }

    #[test]
    fn only_a_finished_critical_batch_needs_an_audit_report() {
        let report = "docs/reports/P0B-03.md";
        let errs = finished_errors("P0B-03", "A-07", "Critical", &[report]);
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(errs[0].contains("'docs/reports/P0B-03-audit.md' is not committed"));
        let both = [report, "docs/reports/P0B-03-audit.md"];
        assert!(finished_errors("P0B-03", "A-07", "Critical", &both).is_empty());
        // The task's own classification counts, not only the header: a lower label is no way out.
        let errs = finished_errors("P0B-03", "A-07", "High", &[report]).join("\n");
        assert!(errs.contains("audit report"), "{errs}");
        // K-30, K-32: High and Low rely on the executor's report and CI.
        assert!(finished_errors("P0B-03", "A-02", "High", &[report]).is_empty());
        assert!(finished_errors("P0B-03", "A-02", "Low", &[report]).is_empty());
        // Only the listed batches are exempt.
        assert!(
            finished_errors("P0B-01", "A-07", "Critical", &["docs/reports/P0B-01.md"]).is_empty()
        );
        assert_eq!(
            AUDIT_FILE_EXCEPTIONS
                .iter()
                .map(|e| e.0)
                .collect::<Vec<_>>(),
            ["P0A-01", "P0A-02", "P0B-01", "P0B-02"]
        );
        assert!(AUDIT_FILE_EXCEPTIONS.iter().all(|e| !e.1.trim().is_empty()));
    }

    fn registry(rows: &[&str]) -> String {
        format!(
            "# Log\n\n## Lama\n\n| ID | Status |\n|---|---|\n| F-1 | Fixed |\n\n{REGISTRY_HEADING}\n\nTeks.\n\n| ID | Kategori | Severity · Prioritas | Asal (PR/commit) | Bug dan lokasi | Fix (PR · commit) | Verifikasi | Status | Detail |\n|---|---|---|---|---|---|---|---|---|\n{}\n\n## Sesudah\n\n| X |\n",
            rows.join("\n")
        )
    }

    #[test]
    fn bug_registry_accepts_valid_rows_and_escaped_pipes() {
        let rows: Vec<String> = BUG_STATUSES
            .iter()
            .enumerate()
            .map(|(i, st)| {
                format!("| AUD-{i} | `LOGIC_BUG` | High · P0 | `abc` | `a \\| b` | #1 | ok | `{st}` | x |")
            })
            .collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        assert_eq!(check_bug_registry(&registry(&rows)), Vec::<String>::new());
        assert_eq!(cells(r"| a \| b | c |"), ["a | b", "c"]);
        assert!(cells(r"| a | b \|").is_empty());
    }

    #[test]
    fn bug_registry_violations_are_reported() {
        let good = "| AUD-1 | k | High · P0 | a | b | — | — | CONFIRMED | d |";
        let cases = [
            (vec![good, good], "AUD-1 appears more than once"),
            (
                vec!["| AUD-2 | k | s | a | b | — | — | Fixed | d |"],
                "invalid status 'Fixed'",
            ),
            (
                vec!["| AUD-2 | k | s | a | b | — | ok | RESOLVED | d |"],
                "Fix is empty",
            ),
            (
                vec!["| AUD-2 | k | s | a | b | #1 |  | RESOLVED | d |"],
                "Verifikasi is empty",
            ),
            (
                vec!["| — | k | s | a | b | — | — | CONFIRMED | d |"],
                "no ID",
            ),
            (
                vec!["| AUD-2 | k | s | a | b | c | — | — | CONFIRMED | d |"],
                "10 cells",
            ),
            (
                vec!["| AUD-2 | k | s | a | b | — | — | CONFIRMED | d"],
                "0 cells",
            ),
            (vec![good, "", good], "registry table header must be"),
        ];
        for (rows, want) in cases {
            let errs = check_bug_registry(&registry(&rows));
            assert_eq!(errs.len(), 1, "{want}: {errs:?}");
            assert!(errs[0].contains(want), "{want}: {errs:?}");
        }

        let doc = registry(&[good]);
        let errs = check_bug_registry(&doc.replace(REGISTRY_HEADING, "## Registry")).join("\n");
        assert!(errs.contains("is missing"), "{errs}");
        let errs = check_bug_registry(&doc.replace("| Verifikasi |", "| Bukti |")).join("\n");
        assert!(errs.contains("registry table header must be"), "{errs}");
        assert!(errs.contains("no registry table"), "{errs}");
    }

    #[test]
    fn run_reads_batch_plan_and_bug_registry_from_the_repo() {
        let root = std::env::temp_dir().join(format!(
            "aiges-roadmap-status-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let write = |rel: &str, text: &str| {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        let summary =
            "## Ringkasan\n\n| Fase | Selesai | Belum mulai |\n|---|---|---|\n| P0-A | 2 | 2 |\n\n";
        let status = |plan: &str| {
            format!(
                "{summary}## Rencana\n\n{plan}\n### P0-A\n\n{}",
                full_status()
            )
        };
        let batch = batch_doc(
            "P0A-02", "Draft", "A-02", "Low", "Paralel", "C", "x/", "tidak", "—",
        );
        write("docs/roadmap/ROADMAP.md", ROADMAP);
        write("docs/roadmap/batches/P0A-02-x.md", &batch);
        write(
            "docs/roadmap/STATUS.md",
            &status(&plan_doc(&[("P0A-02", "Low", "Draft")])),
        );
        write("docs/reports/bug_finding.md", &registry(&[]));
        assert_eq!(run(&root).unwrap(), Vec::<String>::new());

        write(
            "docs/roadmap/STATUS.md",
            &status(&plan_doc(&[("P0A-02", "Low", "Siap")])),
        );
        write("docs/reports/bug_finding.md", "# Log\n");
        let errs = run(&root).unwrap().join("\n");
        assert!(errs.contains("P0A-02 Status is 'Siap'"), "{errs}");
        assert!(errs.contains(REGISTRY_HEADING), "{errs}");

        fs::remove_file(root.join("docs/reports/bug_finding.md")).unwrap();
        assert!(run(&root).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
