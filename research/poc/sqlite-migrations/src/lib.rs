//! PoC-09: in-house SQLite schema migrations (ADR-037, TO-03).
//!
//! Contract under test (ARCHITECTURE Bab 8.1):
//! - numbered SQL files embedded in the binary, one schema-version table;
//! - every migration runs in its own transaction;
//! - re-running is a no-op;
//! - a failing migration is rolled back completely;
//! - the engine refuses to start when the database has a version the binary does not know,
//!   or when an applied migration no longer matches its recorded checksum.

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[
    Migration { version: 1, name: "registry", sql: include_str!("../migrations/0001_registry.sql") },
    Migration { version: 2, name: "listing", sql: include_str!("../migrations/0002_listing.sql") },
    Migration { version: 3, name: "raw_immutable", sql: include_str!("../migrations/0003_raw_immutable.sql") },
];

#[derive(Debug, PartialEq, Eq)]
pub enum MigrateError {
    /// Database schema is newer than this binary: refuse to start.
    UnknownVersion { db_version: u32, binary_max: u32 },
    /// An applied migration differs from the one embedded in this binary.
    ChecksumMismatch { version: u32 },
    /// Migration list itself is malformed (gaps or unordered versions).
    InvalidMigrationList,
    /// SQL failure; the failing migration was rolled back.
    Sql { version: u32, message: String },
    Db(String),
}

impl From<rusqlite::Error> for MigrateError {
    fn from(e: rusqlite::Error) -> Self {
        MigrateError::Db(e.to_string())
    }
}

pub fn checksum(sql: &str) -> String {
    hex::encode(Sha256::digest(sql.as_bytes()))
}

const VERSION_TABLE: &str = "CREATE TABLE IF NOT EXISTS schema_migrations (
    version    INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    checksum   TEXT NOT NULL,
    applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
)";

/// Opens a database the way the engine does: WAL, foreign keys on.
pub fn open(path: &std::path::Path) -> Result<Connection, MigrateError> {
    let conn = Connection::open(path)?;
    let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    if mode.to_lowercase() != "wal" {
        return Err(MigrateError::Db(format!("journal_mode is {mode}, expected wal")));
    }
    conn.execute_batch("PRAGMA foreign_keys=ON;")?;
    Ok(conn)
}

pub fn current_version(conn: &Connection) -> Result<u32, MigrateError> {
    conn.execute_batch(VERSION_TABLE)?;
    let v: Option<u32> = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
        .optional()?
        .flatten();
    Ok(v.unwrap_or(0))
}

/// Applies pending migrations. Returns the versions applied in this call.
pub fn migrate(conn: &mut Connection, migrations: &[Migration]) -> Result<Vec<u32>, MigrateError> {
    for (i, m) in migrations.iter().enumerate() {
        if m.version != (i as u32) + 1 {
            return Err(MigrateError::InvalidMigrationList);
        }
    }
    let binary_max = migrations.len() as u32;
    let db_version = current_version(conn)?;
    if db_version > binary_max {
        return Err(MigrateError::UnknownVersion { db_version, binary_max });
    }

    // Verify every applied migration still matches the embedded SQL.
    {
        let mut stmt = conn.prepare("SELECT version, checksum FROM schema_migrations ORDER BY version")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (version, recorded) = row?;
            let embedded = migrations
                .get((version as usize).wrapping_sub(1))
                .ok_or(MigrateError::UnknownVersion { db_version: version, binary_max })?;
            if checksum(embedded.sql) != recorded {
                return Err(MigrateError::ChecksumMismatch { version });
            }
        }
    }

    let mut applied = Vec::new();
    for m in migrations.iter().filter(|m| m.version > db_version) {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Err(e) = tx.execute_batch(m.sql) {
            // Dropping `tx` without commit rolls back DDL and data of this migration.
            return Err(MigrateError::Sql { version: m.version, message: e.to_string() });
        }
        tx.execute(
            "INSERT INTO schema_migrations (version, name, checksum) VALUES (?1, ?2, ?3)",
            params![m.version, m.name, checksum(m.sql)],
        )?;
        tx.commit()?;
        applied.push(m.version);
    }
    Ok(applied)
}

/// Schema fingerprint used to prove that a re-run changed nothing.
pub fn schema_dump(conn: &Connection) -> Result<String, MigrateError> {
    let mut stmt = conn.prepare(
        "SELECT type, name, COALESCE(sql,'') FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(format!("{}|{}|{}", r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    let mut out = String::new();
    for r in rows {
        out.push_str(&r?);
        out.push('\n');
    }
    let mut stmt = conn.prepare("SELECT version, name, checksum, applied_at FROM schema_migrations ORDER BY version")?;
    let rows = stmt.query_map([], |r| {
        Ok(format!(
            "{}|{}|{}|{}",
            r.get::<_, u32>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?
        ))
    })?;
    for r in rows {
        out.push_str(&r?);
        out.push('\n');
    }
    Ok(out)
}

pub fn table_exists(conn: &Connection, name: &str) -> Result<bool, MigrateError> {
    let n: u32 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |r| r.get(0),
    )?;
    Ok(n == 1)
}
