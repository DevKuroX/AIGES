//! Read-only SQLite inspector for backup, upgrade, and rollback (P0A-13, F-64).
//!
//! Opens the database with `SQLITE_OPEN_READ_ONLY` and never runs migrations. Prints JSON with
//! the schema version, row count of every table, `PRAGMA integrity_check`, and
//! `PRAGMA foreign_key_check`.
//!
//! Only run this on a copy: SQLite may leave `-wal` / `-shm` sidecar files next to a WAL-mode
//! database even when opened read-only.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

#[derive(Debug, Serialize)]
struct InspectReport {
    path: String,
    schema_version: Option<i64>,
    tables: BTreeMap<String, i64>,
    integrity_check: Vec<String>,
    foreign_key_check: Vec<ForeignKeyViolation>,
}

#[derive(Debug, Serialize)]
struct ForeignKeyViolation {
    table: String,
    rowid: Option<i64>,
    parent: String,
    fkid: i64,
}

fn inspect(path: &Path) -> Result<InspectReport, String> {
    let metadata = std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("database file not found: {}", path.display()),
        _ => format!("cannot read database file '{}': {e}", path.display()),
    })?;
    if !metadata.is_file() {
        return Err(format!("not a regular file: {}", path.display()));
    }
    if metadata.len() == 0 {
        return Err(format!("database file is empty: {}", path.display()));
    }

    let mut header = [0u8; 16];
    let mut file =
        File::open(path).map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    let read = file
        .read(&mut header)
        .map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    if read < SQLITE_HEADER.len() {
        return Err(format!(
            "not a SQLite database (file shorter than the 16-byte SQLite header): {}",
            path.display()
        ));
    }
    if &header != SQLITE_HEADER {
        return Err(format!(
            "not a SQLite database (missing SQLite header): {}",
            path.display()
        ));
    }

    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("cannot open database read-only '{}': {e}", path.display()))?;

    let corrupt =
        |e: rusqlite::Error| format!("corrupted or unreadable database '{}': {e}", path.display());

    let has_schema_migrations: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
            [],
            |row| row.get(0),
        )
        .map_err(corrupt)?;
    let schema_version = if has_schema_migrations == 1 {
        Some(
            conn.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .map_err(corrupt)?,
        )
    } else {
        None
    };

    let table_names: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .map_err(corrupt)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(corrupt)?;
        let mut names = Vec::new();
        for row in rows {
            names.push(row.map_err(corrupt)?);
        }
        names
    };

    let mut tables = BTreeMap::new();
    for name in table_names {
        let quoted = format!("\"{}\"", name.replace('"', "\"\""));
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {quoted}"), [], |row| {
                row.get(0)
            })
            .map_err(|e| {
                format!(
                    "corrupted or unreadable database '{}': cannot count rows in table '{name}': {e}",
                    path.display()
                )
            })?;
        tables.insert(name, count);
    }

    let integrity_check: Vec<String> = {
        let mut stmt = conn.prepare("PRAGMA integrity_check").map_err(corrupt)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(corrupt)?;
        let mut lines = Vec::new();
        for row in rows {
            lines.push(row.map_err(corrupt)?);
        }
        lines
    };
    if integrity_check.as_slice() != ["ok"] {
        return Err(format!(
            "integrity_check failed for '{}': {}",
            path.display(),
            integrity_check.join("; ")
        ));
    }

    let foreign_key_check: Vec<ForeignKeyViolation> = {
        let mut stmt = conn.prepare("PRAGMA foreign_key_check").map_err(corrupt)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ForeignKeyViolation {
                    table: row.get(0)?,
                    rowid: row.get(1)?,
                    parent: row.get(2)?,
                    fkid: row.get(3)?,
                })
            })
            .map_err(corrupt)?;
        let mut violations = Vec::new();
        for row in rows {
            violations.push(row.map_err(corrupt)?);
        }
        violations
    };

    Ok(InspectReport {
        path: path.display().to_string(),
        schema_version,
        tables,
        integrity_check,
        foreign_key_check,
    })
}

fn run_cli(args: &[String]) -> Result<String, String> {
    if args.len() != 1 {
        return Err("usage: db_inspect <path-to-sqlite-db>".to_string());
    }
    let report = inspect(Path::new(&args[0]))?;
    serde_json::to_string_pretty(&report)
        .map_err(|e| format!("failed to serialize inspection result as JSON: {e}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run_cli(&args) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("db_inspect: {message}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock before unix epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "aiges-db-inspect-{label}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn sha256_file(path: &Path) -> String {
        let bytes = fs::read(path).expect("read file for sha256");
        hex::encode(Sha256::digest(&bytes))
    }

    fn create_old_version_database(path: &Path) {
        let migration_one = include_str!("../migrations/0001_universal_schema.sql");
        let checksum = hex::encode(Sha256::digest(
            migration_one
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .as_bytes(),
        ));
        let conn = Connection::open(path).expect("create old database");
        conn.execute_batch(migration_one)
            .expect("apply migration 1 schema");
        conn.execute_batch(
            "CREATE TABLE schema_migrations (
                 version INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 checksum TEXT NOT NULL,
                 applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             );",
        )
        .expect("create schema_migrations");
        conn.execute(
            "INSERT INTO schema_migrations (version, name, checksum) VALUES (1, 'universal_schema', ?1)",
            [checksum],
        )
        .expect("insert schema version");
    }

    #[test]
    fn old_schema_version_and_file_hash_are_unchanged_by_inspect() {
        let dir = TempDir::new("old-db");
        let db = dir.path.join("old.sqlite");
        create_old_version_database(&db);
        let hash_before = sha256_file(&db);

        let report = inspect(&db).expect("inspect old database");
        assert_eq!(report.schema_version, Some(1));
        assert_eq!(report.integrity_check, vec!["ok".to_string()]);
        assert!(report.foreign_key_check.is_empty());
        assert_eq!(
            report.tables.get("schema_migrations"),
            Some(&1),
            "schema_migrations must be counted"
        );
        assert_eq!(
            sha256_file(&db),
            hash_before,
            "db_inspect must not modify the database file"
        );

        // A second inspection must still see the old schema version, not a migrated one.
        let again = inspect(&db).expect("inspect old database again");
        assert_eq!(again.schema_version, Some(1));
    }

    #[test]
    fn all_tables_appear_with_their_row_counts() {
        let dir = TempDir::new("tables");
        let db = dir.path.join("tables.sqlite");
        {
            let conn = Connection::open(&db).expect("create database");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY);
                 INSERT INTO schema_migrations (version) VALUES (1);
                 CREATE TABLE alpha (id INTEGER PRIMARY KEY);
                 CREATE TABLE beta (id INTEGER PRIMARY KEY, value TEXT);
                 INSERT INTO beta (id, value) VALUES (1, 'a');
                 CREATE TABLE gamma (id INTEGER PRIMARY KEY);
                 INSERT INTO gamma (id) VALUES (1), (2);",
            )
            .expect("create tables");
        }

        let report = inspect(&db).expect("inspect tables database");
        let mut expected = BTreeMap::new();
        expected.insert("schema_migrations".to_string(), 1);
        expected.insert("alpha".to_string(), 0);
        expected.insert("beta".to_string(), 1);
        expected.insert("gamma".to_string(), 2);
        assert_eq!(report.tables, expected);
        assert_eq!(report.integrity_check, vec!["ok".to_string()]);
    }

    #[test]
    fn missing_empty_non_sqlite_and_corrupt_files_fail_without_new_database() {
        let dir = TempDir::new("failures");

        let missing = dir.path.join("missing.sqlite");
        let err = inspect(&missing).expect_err("missing file must fail");
        assert!(err.contains("not found"), "unexpected message: {err}");
        assert!(!missing.exists(), "missing database must not be created");
        assert!(!dir.path.join("missing.sqlite-wal").exists());
        assert!(!dir.path.join("missing.sqlite-shm").exists());

        let empty = dir.path.join("empty.sqlite");
        fs::write(&empty, b"").expect("create empty file");
        let err = inspect(&empty).expect_err("empty file must fail");
        assert!(err.contains("empty"), "unexpected message: {err}");
        assert_eq!(fs::metadata(&empty).expect("metadata").len(), 0);
        assert!(fs::read(&empty).expect("read empty file").is_empty());
        assert!(!dir.path.join("empty.sqlite-wal").exists());
        assert!(!dir.path.join("empty.sqlite-shm").exists());

        let text = dir.path.join("not-sqlite.sqlite");
        fs::write(&text, b"this is not a sqlite database").expect("create text file");
        let text_hash = sha256_file(&text);
        let err = inspect(&text).expect_err("non-SQLite file must fail");
        assert!(
            err.contains("not a SQLite database"),
            "unexpected message: {err}"
        );
        assert_eq!(sha256_file(&text), text_hash);
        assert!(!dir.path.join("not-sqlite.sqlite-wal").exists());
        assert!(!dir.path.join("not-sqlite.sqlite-shm").exists());

        let corrupt = dir.path.join("corrupt.sqlite");
        let mut bytes = vec![0xAAu8; 4096];
        bytes[..SQLITE_HEADER.len()].copy_from_slice(SQLITE_HEADER);
        fs::write(&corrupt, &bytes).expect("create corrupt file");
        let corrupt_hash = sha256_file(&corrupt);
        let err = inspect(&corrupt).expect_err("corrupt database must fail");
        assert!(
            err.contains("corrupted") || err.contains("not a SQLite database"),
            "unexpected message: {err}"
        );
        assert_eq!(sha256_file(&corrupt), corrupt_hash);
        assert!(!dir.path.join("corrupt.sqlite-wal").exists());
        assert!(!dir.path.join("corrupt.sqlite-shm").exists());
    }

    #[test]
    fn cli_returns_errors_for_bad_inputs_and_json_for_valid_database() {
        let dir = TempDir::new("cli");
        let missing = dir.path.join("missing.sqlite");
        let err = run_cli(&[missing.display().to_string()]).expect_err("missing file must fail");
        assert!(err.contains("not found"), "unexpected message: {err}");
        assert!(!missing.exists());

        let err = run_cli(&[]).expect_err("missing argument must fail");
        assert!(err.contains("usage:"), "unexpected message: {err}");

        let db = dir.path.join("valid.sqlite");
        {
            let conn = Connection::open(&db).expect("create database");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY);
                 INSERT INTO schema_migrations (version) VALUES (1);
                 CREATE TABLE sample (id INTEGER PRIMARY KEY);",
            )
            .expect("create tables");
        }
        let json = run_cli(&[db.display().to_string()]).expect("inspect valid database");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid JSON output");
        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["tables"]["sample"], 0);
        assert_eq!(value["integrity_check"][0], "ok");
        assert_eq!(value["foreign_key_check"], serde_json::json!([]));
    }

    #[test]
    fn foreign_key_violations_are_reported() {
        let dir = TempDir::new("fk");
        let db = dir.path.join("fk.sqlite");
        {
            let conn = Connection::open(&db).expect("create database");
            conn.execute_batch(
                "PRAGMA foreign_keys = OFF;
                 CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY);
                 INSERT INTO schema_migrations (version) VALUES (1);
                 CREATE TABLE parent (id INTEGER PRIMARY KEY);
                 CREATE TABLE child (
                     id INTEGER PRIMARY KEY,
                     parent_id INTEGER NOT NULL REFERENCES parent(id)
                 );
                 INSERT INTO child (id, parent_id) VALUES (1, 42);",
            )
            .expect("create foreign key violation");
        }

        let report = inspect(&db).expect("inspect database with foreign key violation");
        assert_eq!(report.foreign_key_check.len(), 1);
        assert_eq!(report.foreign_key_check[0].table, "child");
        assert_eq!(report.foreign_key_check[0].parent, "parent");
    }
}
