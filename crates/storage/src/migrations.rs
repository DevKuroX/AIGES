//! In-house versioned SQLite migrations (ADR-037, TO-03, T0-15).
//!
//! Contract (ARCHITECTURE Bab 8.1):
//! - numbered SQL files embedded in the binary and one schema-version table;
//! - every migration runs in its own transaction;
//! - re-running is a no-op;
//! - a failing migration is rolled back completely;
//! - a database newer than this binary is refused at open;
//! - a versionless legacy database (user tables without `schema_migrations`) is refused
//!   without being modified, auto-adopted, or deleted.

use std::fmt;

use rusqlite::{params, Connection, TransactionBehavior};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub sql: &'static str,
}

pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "universal_schema",
        sql: include_str!("../migrations/0001_universal_schema.sql"),
    },
    Migration {
        version: 2,
        name: "venue_calendar",
        sql: include_str!("../migrations/0002_venue_calendar.sql"),
    },
    Migration {
        version: 3,
        name: "engine_host",
        sql: include_str!("../migrations/0003_engine_host.sql"),
    },
    Migration {
        version: 4,
        name: "intraday_bars",
        sql: include_str!("../migrations/0004_intraday_bars.sql"),
    },
    Migration {
        version: 5,
        name: "tick_recorder",
        sql: include_str!("../migrations/0005_tick_recorder.sql"),
    },
    Migration {
        version: 6,
        name: "tick_recorder_v2",
        sql: include_str!("../migrations/0006_tick_recorder_v2.sql"),
    },
    Migration {
        version: 7,
        name: "exit_event",
        sql: include_str!("../migrations/0007_exit_event.sql"),
    },
    Migration {
        version: 8,
        name: "team_registry",
        sql: include_str!("../migrations/0008_team_registry.sql"),
    },
    Migration {
        version: 9,
        name: "storage_integrity",
        sql: include_str!("../migrations/0009_storage_integrity.sql"),
    },
    Migration {
        version: 10,
        name: "job_team_admission",
        sql: include_str!("../migrations/0010_job_team_admission.sql"),
    },
    Migration {
        version: 11,
        name: "raw_payload_store",
        sql: include_str!("../migrations/0011_raw_payload_store.sql"),
    },
    Migration {
        version: 12,
        name: "saksi_price_versions",
        sql: include_str!("../migrations/0012_saksi_price_versions.sql"),
    },
    Migration {
        version: 13,
        name: "event_natural_keys",
        sql: include_str!("../migrations/0013_event_natural_keys.sql"),
    },
    Migration {
        version: 14,
        name: "derived_daily_bars",
        sql: include_str!("../migrations/0014_derived_daily_bars.sql"),
    },
    Migration {
        version: 15,
        name: "derived_daily_bar_versions",
        sql: include_str!("../migrations/0015_derived_daily_bar_versions.sql"),
    },
    Migration {
        version: 16,
        name: "strategy_storage",
        sql: include_str!("../migrations/0016_strategy_storage.sql"),
    },
    Migration {
        version: 17,
        name: "execution_safety",
        sql: include_str!("../migrations/0017_execution_safety.sql"),
    },
    Migration {
        version: 18,
        name: "order_execution",
        sql: include_str!("../migrations/0018_order_execution.sql"),
    },
    Migration {
        version: 19,
        name: "api_auth",
        sql: include_str!("../migrations/0019_api_auth.sql"),
    },
    Migration {
        version: 20,
        name: "account_safety",
        sql: include_str!("../migrations/0020_account_safety.sql"),
    },
    Migration {
        version: 21,
        name: "versioned_registry_profiles",
        sql: include_str!("../migrations/0021_versioned_registry_profiles.sql"),
    },
    Migration {
        version: 22,
        name: "position_stop_loss_changes",
        sql: include_str!("../migrations/0022_position_stop_loss_changes.sql"),
    },
    Migration {
        version: 23,
        name: "saksi_fill_ledger",
        sql: include_str!("../migrations/0023_saksi_fill_ledger.sql"),
    },
];

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MigrationError {
    /// Database schema is older than this binary and may not be migrated (read-only open).
    OlderSchemaVersion {
        db_version: u32,
        binary_max: u32,
    },
    /// Database schema is newer than this binary: refuse to start.
    NewerSchemaVersion {
        db_version: u32,
        binary_max: u32,
    },
    /// An applied migration differs from the one embedded in this binary.
    ChecksumMismatch {
        version: u32,
    },
    /// Applied migration versions in `schema_migrations` are not contiguous from 1..=max.
    MissingSchemaVersions {
        missing: Vec<u32>,
        max_version: u32,
    },
    /// A non-positive version number was found in `schema_migrations`.
    InvalidAppliedVersion {
        version: i64,
    },
    /// User tables exist but there is no schema-version table.
    VersionlessDatabase,
    /// Migration list itself is malformed (gaps or unordered versions).
    InvalidMigrationList,
    /// SQL failure; the failing migration was rolled back.
    Sql {
        version: u32,
        message: String,
    },
    Database(String),
}

impl fmt::Display for MigrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MigrationError::OlderSchemaVersion {
                db_version,
                binary_max,
            } => write!(
                f,
                "database schema version {db_version} is older than this binary needs ({binary_max}) and a read-only open does not migrate it; start the engine on it (or on a copy) first"
            ),
            MigrationError::NewerSchemaVersion {
                db_version,
                binary_max,
            } => write!(
                f,
                "database schema version {db_version} is newer than this binary supports (max {binary_max}); refusing to start"
            ),
            MigrationError::ChecksumMismatch { version } => write!(
                f,
                "applied migration {version} checksum does not match the migration embedded in this binary"
            ),
            MigrationError::MissingSchemaVersions {
                missing,
                max_version,
            } => {
                let list = missing
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(
                    f,
                    "database schema_migrations has missing version(s) [{list}] below max version {max_version}; refusing to open"
                )
            }
            MigrationError::InvalidAppliedVersion { version } => write!(
                f,
                "database schema_migrations contains invalid non-positive version {version}; refusing to open"
            ),
            MigrationError::VersionlessDatabase => write!(
                f,
                "database has no schema_migrations table (versionless legacy schema); refusing to auto-adopt or modify it"
            ),
            MigrationError::InvalidMigrationList => {
                write!(f, "migration list is not numbered contiguously from 1")
            }
            MigrationError::Sql { version, message } => {
                write!(f, "migration {version} failed and was rolled back: {message}")
            }
            MigrationError::Database(message) => write!(f, "database error: {message}"),
        }
    }
}

impl From<rusqlite::Error> for MigrationError {
    fn from(e: rusqlite::Error) -> Self {
        MigrationError::Database(e.to_string())
    }
}

/// SHA-256 of the migration SQL with line endings normalised to LF, so a checkout with CRLF
/// (Windows `core.autocrlf`) and one with LF produce the same checksum for the same migration.
/// Without this, a database created by a Linux build would be refused by a Windows build.
pub(crate) fn checksum(sql: &str) -> String {
    let lf = sql.replace("\r\n", "\n").replace('\r', "\n");
    hex::encode(Sha256::digest(lf.as_bytes()))
}

pub(crate) const VERSION_TABLE: &str = "CREATE TABLE IF NOT EXISTS schema_migrations (
    version    INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    checksum   TEXT NOT NULL,
    applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
)";

pub(crate) fn table_exists(conn: &Connection, name: &str) -> Result<bool, MigrationError> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |r| r.get(0),
    )?;
    Ok(n == 1)
}

/// True when the database already contains user tables/views/triggers other than SQLite
/// internal objects. Used to distinguish a fresh database from a versionless legacy one.
pub(crate) fn has_user_objects(conn: &Connection) -> Result<bool, MigrationError> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master
         WHERE name NOT LIKE 'sqlite_%' AND type IN ('table','view','trigger')",
        [],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// Checks the applied migrations against the embedded ones and returns the database version.
fn verify_applied(conn: &Connection, migrations: &[Migration]) -> Result<i64, MigrationError> {
    let binary_max = migrations.len() as u32;
    let mut recorded_versions: Vec<i64> = Vec::new();

    // Verify every applied migration still matches the embedded SQL. Versions above the
    // binary maximum are left to the explicit newer-version check below.
    {
        let mut stmt =
            conn.prepare("SELECT version, checksum FROM schema_migrations ORDER BY version ASC")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (version, recorded) = row?;
            if version <= 0 {
                return Err(MigrationError::InvalidAppliedVersion { version });
            }
            if version <= i64::from(binary_max) {
                let embedded = &migrations[(version - 1) as usize];
                if checksum(embedded.sql) != recorded {
                    return Err(MigrationError::ChecksumMismatch {
                        version: version as u32,
                    });
                }
            }
            recorded_versions.push(version);
        }
    }

    let db_version = recorded_versions.last().copied().unwrap_or(0);
    if db_version > i64::from(binary_max) {
        return Err(MigrationError::NewerSchemaVersion {
            db_version: db_version as u32,
            binary_max,
        });
    }

    // AUD-P0-STORAGE-23: applied versions must form a contiguous 1..=db_version sequence.
    if db_version > 0 {
        let mut missing = Vec::new();
        let mut idx = 0usize;
        for expected in 1..=(db_version as u32) {
            if recorded_versions.get(idx).copied() == Some(i64::from(expected)) {
                idx += 1;
            } else {
                missing.push(expected);
            }
        }
        if !missing.is_empty() {
            return Err(MigrationError::MissingSchemaVersions {
                missing,
                max_version: db_version as u32,
            });
        }
    }

    Ok(db_version)
}

/// Accepts only a database on exactly this binary's schema version, without writing to it.
pub(crate) fn require_current(
    conn: &Connection,
    migrations: &[Migration],
) -> Result<(), MigrationError> {
    if !table_exists(conn, "schema_migrations")? {
        return Err(MigrationError::VersionlessDatabase);
    }
    let db_version = verify_applied(conn, migrations)? as u32;
    let binary_max = migrations.len() as u32;
    if db_version != binary_max {
        return Err(MigrationError::OlderSchemaVersion {
            db_version,
            binary_max,
        });
    }
    Ok(())
}

/// Applies pending migrations. Returns the versions applied in this call.
pub(crate) fn migrate(
    conn: &mut Connection,
    migrations: &[Migration],
) -> Result<Vec<u32>, MigrationError> {
    for (i, m) in migrations.iter().enumerate() {
        if m.version != (i as u32) + 1 {
            return Err(MigrationError::InvalidMigrationList);
        }
    }

    // AUD-P0-STORAGE-14: check schema_migrations, reject versionless legacy DBs, initialize
    // the version table, and verify applied checksums/versions while holding an IMMEDIATE lock
    // so concurrent first-openers never observe a split snapshot.
    let db_version = {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut created_version_table = false;
        if !table_exists(&tx, "schema_migrations")? {
            if has_user_objects(&tx)? {
                return Err(MigrationError::VersionlessDatabase);
            }
            tx.execute_batch(VERSION_TABLE)?;
            created_version_table = true;
        }
        let version = verify_applied(&tx, migrations)?;
        if created_version_table {
            tx.commit()?;
        }
        version
    };

    let mut applied = Vec::new();
    for m in migrations
        .iter()
        .filter(|m| i64::from(m.version) > db_version)
    {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Re-read and verify current version inside this migration's IMMEDIATE lock so a
        // concurrent opener that already applied `m.version` turns this step into a no-op.
        let current_version = verify_applied(&tx, migrations)?;
        if i64::from(m.version) <= current_version {
            continue;
        }
        if let Err(e) = tx.execute_batch(m.sql) {
            // Dropping `tx` without commit rolls back DDL and data of this migration.
            return Err(MigrationError::Sql {
                version: m.version,
                message: e.to_string(),
            });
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

#[cfg(test)]
mod tests {
    use super::*;

    const M1: Migration = Migration {
        version: 1,
        name: "one",
        sql: "CREATE TABLE t1 (id INTEGER PRIMARY KEY); INSERT INTO t1 (id) VALUES (1);",
    };
    const M2: Migration = Migration {
        version: 2,
        name: "two",
        sql: "CREATE TABLE t2 (id INTEGER PRIMARY KEY); INSERT INTO t2 (id) VALUES (2);",
    };
    const M2_FAILING: Migration = Migration {
        version: 2,
        name: "two_failing",
        sql: "CREATE TABLE half_done (id INTEGER PRIMARY KEY);
              INSERT INTO t1 (id) VALUES (2);
              INSERT INTO does_not_exist (id) VALUES (3);",
    };

    fn open_memory() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn
    }

    #[test]
    fn checksum_is_identical_for_lf_and_crlf_checkouts() {
        let lf = MIGRATIONS[0].sql.replace("\r\n", "\n");
        let crlf = lf.replace('\n', "\r\n");
        assert_ne!(lf, crlf);
        assert_eq!(checksum(&lf), checksum(&crlf));
        assert_eq!(checksum(&lf), checksum(MIGRATIONS[0].sql));
        // Content changes must still change the checksum.
        assert_ne!(checksum(&lf), checksum(&format!("{lf}\n-- edit")));
    }

    #[test]
    fn database_created_from_lf_migration_opens_with_crlf_binary() {
        let lf = Migration {
            version: 1,
            name: "one",
            sql: "CREATE TABLE t1 (id INTEGER PRIMARY KEY);\nINSERT INTO t1 (id) VALUES (1);\n",
        };
        let crlf = Migration {
            version: 1,
            name: "one",
            sql: "CREATE TABLE t1 (id INTEGER PRIMARY KEY);\r\nINSERT INTO t1 (id) VALUES (1);\r\n",
        };
        let mut conn = open_memory();
        assert_eq!(migrate(&mut conn, &[lf]).unwrap(), vec![1]);
        assert_eq!(migrate(&mut conn, &[crlf]).unwrap(), Vec::<u32>::new());
    }

    #[test]
    fn applies_pending_migrations_and_rerun_is_noop() {
        let mut conn = open_memory();
        assert_eq!(migrate(&mut conn, &[M1, M2]).unwrap(), vec![1, 2]);
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 2);
        assert_eq!(migrate(&mut conn, &[M1, M2]).unwrap(), Vec::<u32>::new());
        let rows_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows_after, 2);
        let t2: i64 = conn
            .query_row("SELECT COUNT(*) FROM t2", [], |r| r.get(0))
            .unwrap();
        assert_eq!(t2, 1);
    }

    #[test]
    fn failing_migration_is_rolled_back_entirely() {
        let mut conn = open_memory();
        let err = migrate(&mut conn, &[M1, M2_FAILING]).unwrap_err();
        assert!(matches!(err, MigrationError::Sql { version: 2, .. }));
        // Neither the created table nor the inserted row nor the version row may survive.
        assert!(!table_exists(&conn, "half_done").unwrap());
        let t1_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM t1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            t1_rows, 1,
            "partial DML of the failing migration must roll back"
        );
        let versions: Vec<i64> = {
            let mut stmt = conn
                .prepare("SELECT version FROM schema_migrations ORDER BY version")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(versions, vec![1]);
    }

    #[test]
    fn newer_database_version_is_rejected() {
        let mut conn = open_memory();
        migrate(&mut conn, &[M1, M2]).unwrap();
        let err = migrate(&mut conn, &[M1]).unwrap_err();
        assert_eq!(
            err,
            MigrationError::NewerSchemaVersion {
                db_version: 2,
                binary_max: 1
            }
        );
    }

    #[test]
    fn checksum_mismatch_is_rejected() {
        let mut conn = open_memory();
        migrate(&mut conn, &[M1]).unwrap();
        let changed = Migration {
            version: 1,
            name: "one",
            sql: "CREATE TABLE t1 (id INTEGER PRIMARY KEY);",
        };
        let err = migrate(&mut conn, &[changed]).unwrap_err();
        assert_eq!(err, MigrationError::ChecksumMismatch { version: 1 });
    }

    #[test]
    fn versionless_database_is_rejected_without_modification() {
        let mut conn = open_memory();
        conn.execute_batch(
            "CREATE TABLE legacy_table (id INTEGER); INSERT INTO legacy_table VALUES (7);",
        )
        .unwrap();
        let err = migrate(&mut conn, &[M1]).unwrap_err();
        assert_eq!(err, MigrationError::VersionlessDatabase);
        assert!(!table_exists(&conn, "schema_migrations").unwrap());
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM legacy_table", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }
}
