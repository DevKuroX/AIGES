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
//!    paths, not both adding migrations, not both Critical, declared on both sides);
//! 5. batch references in STATUS point to existing batch files, and finished batches have a
//!    committed report.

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

fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    if !t.starts_with('|') || !t.ends_with('|') || t.len() < 2 {
        return Vec::new();
    }
    t[1..t.len() - 1]
        .split('|')
        .map(|c| c.trim().to_string())
        .collect()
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
            "classify" => {
                if let Some(risk) = c.get(1).and_then(|r| Risk::parse(r)) {
                    for id in c[0].split(',').map(str::trim).filter(|id| is_task_id(id)) {
                        rm.risk.insert(id.to_string(), risk);
                    }
                }
            }
            _ => {}
        }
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
    let mut errs = Vec::new();
    let rm = input.roadmap;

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
            if let Some(r) = rm.risk.get(t) {
                max_risk = max_risk.max(*r);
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
                let risk_of = |x: &Batch| Risk::parse(&strip_markup(x.get("Risiko")));
                if risk_of(b) == Some(Risk::Critical) && risk_of(other) == Some(Risk::Critical) {
                    errs.push(format!(
                        "batches {id} and {other_id}: two Critical batches may not run in parallel"
                    ));
                }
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
}
