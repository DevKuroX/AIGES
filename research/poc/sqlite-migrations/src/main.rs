//! Runs the PoC-09 scenarios against real on-disk WAL databases and prints evidence.
use poc_sqlite_migrations::*;

fn db() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("engine.db");
    (dir, path)
}

fn report(id: &str, what: &str, ok: bool, detail: String) -> bool {
    println!("{} {id} {what}\n    {detail}", if ok { "PASS" } else { "FAIL" });
    ok
}

/// Child mode for S9: start a migration-like transaction, write, then hang until killed.
fn crash_child(path: &str) -> ! {
    let mut c = open(std::path::Path::new(path)).unwrap();
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
    tx.execute_batch("CREATE TABLE crash_t (x INTEGER);").unwrap();
    for i in 0..200_000 { tx.execute("INSERT INTO crash_t VALUES (?1)", [i]).unwrap(); }
    tx.execute("INSERT INTO schema_migrations (version, name, checksum) VALUES (4, 'crash', 'x')", []).unwrap();
    println!("READY");
    use std::io::Write; std::io::stdout().flush().unwrap();
    loop { std::thread::sleep(std::time::Duration::from_secs(60)); }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "crash-child" { crash_child(&args[2]); }
    let mut all = true;
    println!("sqlite {}", rusqlite::version());

    // S1 fresh apply
    let (_d1, p1) = db();
    let mut c = open(&p1).unwrap();
    let applied = migrate(&mut c, MIGRATIONS).unwrap();
    let v = current_version(&c).unwrap();
    all &= report("S1", "fresh database applies 1..N", applied == vec![1, 2, 3] && v == 3,
        format!("applied={applied:?} version={v}"));

    // S2 re-run is a no-op (also after reopening, as at engine restart)
    let before = schema_dump(&c).unwrap();
    drop(c);
    let mut c = open(&p1).unwrap();
    let applied2 = migrate(&mut c, MIGRATIONS).unwrap();
    let after = schema_dump(&c).unwrap();
    all &= report("S2", "re-run after reopen changes nothing", applied2.is_empty() && before == after,
        format!("applied={applied2:?} schema_identical={}", before == after));

    // S3 failing migration rolls back fully
    const BAD: Migration = Migration { version: 4, name: "bad",
        sql: "CREATE TABLE half_done (x INTEGER); INSERT INTO half_done VALUES (1); INSERT INTO no_such_table VALUES (1);" };
    let mut with_bad = MIGRATIONS.to_vec();
    with_bad.push(BAD);
    let err = migrate(&mut c, &with_bad).unwrap_err();
    let v = current_version(&c).unwrap();
    let leftover = table_exists(&c, "half_done").unwrap();
    let unchanged = schema_dump(&c).unwrap() == after;
    all &= report("S3", "failing migration is rolled back completely",
        matches!(err, MigrateError::Sql { version: 4, .. }) && v == 3 && !leftover && unchanged,
        format!("err={err:?} version={v} half_done_exists={leftover} schema_identical={unchanged}"));

    // S4 database newer than binary is refused
    let (_d4, p4) = db();
    let mut c4 = open(&p4).unwrap();
    migrate(&mut c4, MIGRATIONS).unwrap();
    c4.execute("INSERT INTO schema_migrations (version, name, checksum) VALUES (5, 'future', 'x')", []).unwrap();
    let before4 = schema_dump(&c4).unwrap();
    let err = migrate(&mut c4, MIGRATIONS).unwrap_err();
    let untouched = schema_dump(&c4).unwrap() == before4;
    all &= report("S4", "unknown (newer) schema version refuses start",
        err == MigrateError::UnknownVersion { db_version: 5, binary_max: 3 } && untouched,
        format!("err={err:?} db_untouched={untouched}"));

    // S5 edited migration after it was applied is refused
    let (_d5, p5) = db();
    let mut c5 = open(&p5).unwrap();
    migrate(&mut c5, MIGRATIONS).unwrap();
    let mut edited = MIGRATIONS.to_vec();
    edited[1].sql = "CREATE TABLE listing (listing_id TEXT PRIMARY KEY);";
    let err = migrate(&mut c5, &edited).unwrap_err();
    all &= report("S5", "edited applied migration is refused (checksum)",
        err == MigrateError::ChecksumMismatch { version: 2 }, format!("err={err:?}"));

    // S6 incremental upgrade from an older binary
    let (_d6, p6) = db();
    let mut c6 = open(&p6).unwrap();
    let first = migrate(&mut c6, &MIGRATIONS[..1]).unwrap();
    drop(c6);
    let mut c6 = open(&p6).unwrap();
    let second = migrate(&mut c6, MIGRATIONS).unwrap();
    all &= report("S6", "upgrade v1 -> v3 applies only pending", first == vec![1] && second == vec![2, 3],
        format!("first={first:?} second={second:?}"));

    // S7 raw table from migration 3 is append-only
    c6.execute("INSERT INTO raw_observation (payload) VALUES (x'01')", []).unwrap();
    let upd = c6.execute("UPDATE raw_observation SET payload = x'02'", []).is_err();
    let del = c6.execute("DELETE FROM raw_observation", []).is_err();
    all &= report("S7", "migrated raw table rejects UPDATE/DELETE", upd && del,
        format!("update_rejected={upd} delete_rejected={del}"));

    // S8 WAL actually active on disk
    let mode: String = c6.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    all &= report("S8", "database runs in WAL mode", mode == "wal", format!("journal_mode={mode}"));

    // S9 process killed in the middle of a migration (uncommitted) leaves the DB at the old version
    let (_d9, p9) = db();
    { let mut c9 = open(&p9).unwrap(); migrate(&mut c9, MIGRATIONS).unwrap(); }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["crash-child", p9.to_str().unwrap()])
        .stdout(std::process::Stdio::piped()).spawn().unwrap();
    {
        use std::io::BufRead;
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "READY");
    }
    child.kill().unwrap(); // SIGKILL on Unix, TerminateProcess on Windows
    child.wait().unwrap();
    let mut c9 = open(&p9).unwrap();
    let v9 = current_version(&c9).unwrap();
    let crash_left = table_exists(&c9, "crash_t").unwrap();
    let rerun = migrate(&mut c9, MIGRATIONS).unwrap();
    let integrity: String = c9.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    all &= report("S9", "kill during uncommitted migration leaves old version intact",
        v9 == 3 && !crash_left && rerun.is_empty() && integrity == "ok",
        format!("version={v9} crash_t_exists={crash_left} rerun={rerun:?} integrity_check={integrity}"));

    // Timing: N x full migrate on fresh DB (cost at first start) and no-op re-run (cost at every start)
    let n = 200;
    let t = std::time::Instant::now();
    for _ in 0..n {
        let (_d, p) = db();
        let mut c = open(&p).unwrap();
        migrate(&mut c, MIGRATIONS).unwrap();
    }
    let fresh = t.elapsed() / n;
    let t = std::time::Instant::now();
    for _ in 0..n { migrate(&mut c6, MIGRATIONS).unwrap(); }
    let noop = t.elapsed() / n;
    println!("TIMING fresh_migrate_avg={fresh:?} noop_rerun_avg={noop:?} (n={n})");

    println!("{}", if all { "RESULT: ALL PASS" } else { "RESULT: FAILURES" });
    std::process::exit(if all { 0 } else { 1 });
}
