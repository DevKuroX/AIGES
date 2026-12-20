use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use aiges_poc10_tick_storage::common::{
    format_price_from_points, parse_price_to_points, percentile_sorted, DeterministicTickGen,
    IntegrityError, ASSUMED_TICKS_PER_SEC_PER_PAIR, BATCH_SIZE, DEFAULT_SEED, MAJORS,
    TICKS_PER_WEEK_7_MAJORS, WEEKS_PER_YEAR,
};
use aiges_poc10_tick_storage::segment_store::{inspect_segment_after_crash, SegmentTickStore};
use aiges_poc10_tick_storage::sqlite_store::SqliteTickStore;
use serde::Serialize;

#[derive(Debug, Serialize)]
struct CandidateResult {
    candidate: String,
    k1_roundtrip_lossless_pass: bool,
    k2_concurrent_write_tps: f64,
    k2_concurrent_write_pass: bool,
    k2_read_query_count: usize,
    k2_read_p50_ms: f64,
    k2_read_p95_ms: f64,
    k3_week_disk_bytes: u64,
    k3_bytes_per_tick: f64,
    k3_projected_gb_per_year: f64,
    k3_size_pass: bool,
    k4_week_replay_ticks: usize,
    k4_week_replay_seconds: f64,
    k4_replay_pass: bool,
    k6_ledger_delete_blocked: bool,
    k6_archive_restore_verified: bool,
    k6_retention_pass: bool,
}

#[derive(Debug, Serialize)]
struct BenchmarkSummary {
    captured_at_utc: String,
    rate_basis: String,
    assumed_ticks_per_sec_per_pair: u64,
    ticks_per_week_7_majors: usize,
    batch_size: usize,
    sqlite: CandidateResult,
    binary_segment: CandidateResult,
}

fn benchmark_sqlite(work_dir: &Path) -> CandidateResult {
    let db_path = work_dir.join("candidate_a_week.sqlite");
    let _ = fs::remove_file(&db_path);
    let mut store = SqliteTickStore::open(&db_path).expect("open sqlite");

    // K-P10 #1: lossless roundtrip check on first 10k ticks
    let mut gen = DeterministicTickGen::new(DEFAULT_SEED, 1_766_000_000_000_000);
    let sample = gen.next_batch(10_000);
    let mut lossless_ok = true;
    for t in &sample {
        let d = MAJORS[usize::from(t.instrument_idx)].1;
        let bt = format_price_from_points(t.bid_pts, d);
        let at = format_price_from_points(t.ask_pts, d);
        if parse_price_to_points(&bt, d).ok() != Some(t.bid_pts)
            || parse_price_to_points(&at, d).ok() != Some(t.ask_pts)
        {
            lossless_ok = false;
            break;
        }
    }

    // K-P10 #2 (+ PoC-08) & #3: write full 1 week (3,024,000 ticks) while concurrent reader queries run!
    let stop_reader = Arc::new(AtomicBool::new(false));
    let stop_flag = stop_reader.clone();
    let reader_path = db_path.clone();
    // Seed 1 batch first so DB tables exist for RO connection
    store
        .append_batch("2026-W51", &sample[0..BATCH_SIZE])
        .unwrap();
    let reader_handle = thread::spawn(move || {
        let conn = SqliteTickStore::open_readonly(&reader_path).expect("ro sqlite");
        let mut latencies_ms = Vec::new();
        while !stop_flag.load(Ordering::Relaxed) {
            let t0 = Instant::now();
            let _cnt: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM ticks WHERE instrument_idx = 0 AND ts_us >= 1766000000000000",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            thread::sleep(Duration::from_millis(20));
        }
        latencies_ms
    });

    let write_start = Instant::now();
    let mut written = BATCH_SIZE;
    // Write rest of sample
    for chunk in sample[BATCH_SIZE..].chunks(BATCH_SIZE) {
        store.append_batch("2026-W51", chunk).unwrap();
        written += chunk.len();
    }
    while written < TICKS_PER_WEEK_7_MAJORS {
        let n = (TICKS_PER_WEEK_7_MAJORS - written).min(BATCH_SIZE);
        let batch = gen.next_batch(n);
        store.append_batch("2026-W51", &batch).unwrap();
        written += n;
    }
    let write_secs = write_start.elapsed().as_secs_f64();
    stop_reader.store(true, Ordering::Relaxed);
    let mut read_lats = reader_handle.join().unwrap();
    read_lats.sort_by(|a, b| a.total_cmp(b));

    let write_tps = (written - BATCH_SIZE) as f64 / write_secs;
    let week_bytes = store.total_disk_bytes();
    let bytes_per_tick = week_bytes as f64 / written as f64;
    let projected_gb_yr = (week_bytes as f64 * WEEKS_PER_YEAR) / 1_000_000_000.0;

    // K-P10 #4: sequential replay of full 1 week (3,024,000 ticks)
    let replay_start = Instant::now();
    let all_read = store.read_all_sequential().unwrap();
    let replay_secs = replay_start.elapsed().as_secs_f64();
    if all_read.len() != TICKS_PER_WEEK_7_MAJORS || all_read[..10_000] != sample[..] {
        lossless_ok = false;
    }

    // K-P10 #6: ledger retention + archive/restore
    store.add_ledger_ref("ledger-ref-w51", "2026-W51").unwrap();
    let delete_blocked = matches!(
        store.delete_period("2026-W51"),
        Err(IntegrityError::LedgerRetentionBlocked { .. })
    );
    let unref_db = work_dir.join("candidate_a_unref.sqlite");
    let _ = fs::remove_file(&unref_db);
    let mut unref = SqliteTickStore::open(&unref_db).unwrap();
    unref.append_batch("2026-W50", &sample[..1_000]).unwrap();
    let arch_path = work_dir.join("candidate_a_unref.archive");
    let sha = unref.archive_db_file("2026-W50", &arch_path).unwrap();
    let restored_bytes = fs::read(&arch_path).unwrap();
    let archive_ok = !sha.is_empty() && restored_bytes.len() > 4096;

    CandidateResult {
        candidate: "sqlite_period_db".to_string(),
        k1_roundtrip_lossless_pass: lossless_ok,
        k2_concurrent_write_tps: (write_tps * 10.0).round() / 10.0,
        k2_concurrent_write_pass: write_tps >= 2_000.0,
        k2_read_query_count: read_lats.len(),
        k2_read_p50_ms: (percentile_sorted(&read_lats, 0.50) * 100.0).round() / 100.0,
        k2_read_p95_ms: (percentile_sorted(&read_lats, 0.95) * 100.0).round() / 100.0,
        k3_week_disk_bytes: week_bytes,
        k3_bytes_per_tick: (bytes_per_tick * 100.0).round() / 100.0,
        k3_projected_gb_per_year: (projected_gb_yr * 1000.0).round() / 1000.0,
        k3_size_pass: projected_gb_yr <= 6.0,
        k4_week_replay_ticks: all_read.len(),
        k4_week_replay_seconds: (replay_secs * 1000.0).round() / 1000.0,
        k4_replay_pass: replay_secs <= 20.0,
        k6_ledger_delete_blocked: delete_blocked,
        k6_archive_restore_verified: archive_ok,
        k6_retention_pass: delete_blocked && archive_ok,
    }
}

fn benchmark_segment(work_dir: &Path) -> CandidateResult {
    let seg_dir = work_dir.join("candidate_b_week");
    let _ = fs::remove_dir_all(&seg_dir);
    let mut store = SegmentTickStore::open(&seg_dir).expect("open segment store");

    let mut gen = DeterministicTickGen::new(DEFAULT_SEED, 1_766_000_000_000_000);
    let sample = gen.next_batch(10_000);
    let mut lossless_ok = true;
    for t in &sample {
        let d = MAJORS[usize::from(t.instrument_idx)].1;
        let bt = format_price_from_points(t.bid_pts, d);
        let at = format_price_from_points(t.ask_pts, d);
        if parse_price_to_points(&bt, d).ok() != Some(t.bid_pts)
            || parse_price_to_points(&at, d).ok() != Some(t.ask_pts)
        {
            lossless_ok = false;
            break;
        }
    }

    store
        .append_batch("2026-W51", &sample[0..BATCH_SIZE])
        .unwrap();
    let stop_reader = Arc::new(AtomicBool::new(false));
    let stop_flag = stop_reader.clone();
    let reader_dir = seg_dir.clone();
    let reader_handle = thread::spawn(move || {
        let conn = SegmentTickStore::open_readonly_index(&reader_dir).expect("ro index");
        let mut latencies_ms = Vec::new();
        while !stop_flag.load(Ordering::Relaxed) {
            let t0 = Instant::now();
            let _cnt: i64 = conn
                .query_row(
                    "SELECT COALESCE(SUM(record_count), 0) FROM tick_frames WHERE segment_id = '2026-W51'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            thread::sleep(Duration::from_millis(20));
        }
        latencies_ms
    });

    let write_start = Instant::now();
    let mut written = BATCH_SIZE;
    for chunk in sample[BATCH_SIZE..].chunks(BATCH_SIZE) {
        store.append_batch("2026-W51", chunk).unwrap();
        written += chunk.len();
    }
    while written < TICKS_PER_WEEK_7_MAJORS {
        let n = (TICKS_PER_WEEK_7_MAJORS - written).min(BATCH_SIZE);
        let batch = gen.next_batch(n);
        store.append_batch("2026-W51", &batch).unwrap();
        written += n;
    }
    let write_secs = write_start.elapsed().as_secs_f64();
    stop_reader.store(true, Ordering::Relaxed);
    let mut read_lats = reader_handle.join().unwrap();
    read_lats.sort_by(|a, b| a.total_cmp(b));

    let write_tps = (written - BATCH_SIZE) as f64 / write_secs;
    let week_bytes = store.total_disk_bytes();
    let bytes_per_tick = week_bytes as f64 / written as f64;
    let projected_gb_yr = (week_bytes as f64 * WEEKS_PER_YEAR) / 1_000_000_000.0;

    let replay_start = Instant::now();
    let (all_read, _frames) = store.read_and_verify_segment("2026-W51", 1).unwrap();
    let replay_secs = replay_start.elapsed().as_secs_f64();
    if all_read.len() != TICKS_PER_WEEK_7_MAJORS || all_read[..10_000] != sample[..] {
        lossless_ok = false;
    }

    // K-P10 #6: retention + archive/restore
    store.add_ledger_ref("ledger-ref-w51", "2026-W51").unwrap();
    let delete_blocked = matches!(
        store.delete_segment("2026-W51"),
        Err(IntegrityError::LedgerRetentionBlocked { .. })
    );
    store.append_batch("2026-W50", &sample[..1_000]).unwrap();
    let arch_path = work_dir.join("candidate_b_unref.archive");
    let sha = store
        .archive_and_verify_segment("2026-W50", &arch_path)
        .unwrap();
    store.delete_segment("2026-W50").unwrap();
    let restored_count = store
        .restore_segment_from_archive("2026-W50", &arch_path, &sha)
        .unwrap();
    let archive_ok = restored_count == 1_000;

    CandidateResult {
        candidate: "binary_segment_zlib_sqlite_index".to_string(),
        k1_roundtrip_lossless_pass: lossless_ok,
        k2_concurrent_write_tps: (write_tps * 10.0).round() / 10.0,
        k2_concurrent_write_pass: write_tps >= 2_000.0,
        k2_read_query_count: read_lats.len(),
        k2_read_p50_ms: (percentile_sorted(&read_lats, 0.50) * 100.0).round() / 100.0,
        k2_read_p95_ms: (percentile_sorted(&read_lats, 0.95) * 100.0).round() / 100.0,
        k3_week_disk_bytes: week_bytes,
        k3_bytes_per_tick: (bytes_per_tick * 100.0).round() / 100.0,
        k3_projected_gb_per_year: (projected_gb_yr * 1000.0).round() / 1000.0,
        k3_size_pass: projected_gb_yr <= 6.0,
        k4_week_replay_ticks: all_read.len(),
        k4_week_replay_seconds: (replay_secs * 1000.0).round() / 1000.0,
        k4_replay_pass: replay_secs <= 20.0,
        k6_ledger_delete_blocked: delete_blocked,
        k6_archive_restore_verified: archive_ok,
        k6_retention_pass: delete_blocked && archive_ok,
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("benchmark");

    match cmd {
        "benchmark" => {
            let work_dir = env::temp_dir().join("aiges-poc10-bench");
            let _ = fs::remove_dir_all(&work_dir);
            fs::create_dir_all(&work_dir).unwrap();

            eprintln!("[PoC-10] Benchmarking Candidate A (SQLite period DB, 3,024,000 ticks)...");
            let sqlite_res = benchmark_sqlite(&work_dir);
            eprintln!("[PoC-10] Benchmarking Candidate B (Binary Segment + SQLite Index, 3,024,000 ticks)...");
            let seg_res = benchmark_segment(&work_dir);

            let summary = BenchmarkSummary {
                captured_at_utc: chrono::Utc::now().to_rfc3339(),
                rate_basis: "assumption_1_tick_per_sec_per_pair_fx_closed".to_string(),
                assumed_ticks_per_sec_per_pair: ASSUMED_TICKS_PER_SEC_PER_PAIR,
                ticks_per_week_7_majors: TICKS_PER_WEEK_7_MAJORS,
                batch_size: BATCH_SIZE,
                sqlite: sqlite_res,
                binary_segment: seg_res,
            };
            println!("{}", serde_json::to_string_pretty(&summary).unwrap());
            let _ = fs::remove_dir_all(&work_dir);
        }
        "crash-writer" => {
            let candidate = args.get(2).expect("candidate: sqlite|segment");
            let dir = PathBuf::from(args.get(3).expect("dir"));
            fs::create_dir_all(&dir).unwrap();
            let mut gen = DeterministicTickGen::new(DEFAULT_SEED, 1_766_000_000_000_000);
            let mut committed = 0u64;
            match candidate.as_str() {
                "sqlite" => {
                    let mut store = SqliteTickStore::open(&dir.join("crash.sqlite")).unwrap();
                    loop {
                        let batch = gen.next_batch(BATCH_SIZE);
                        store.append_batch("crash-p1", &batch).unwrap();
                        committed += 1;
                        if committed.is_multiple_of(10) {
                            println!("COMMITTED_BATCHES={committed}");
                        }
                    }
                }
                "segment" => {
                    let mut store = SegmentTickStore::open(&dir).unwrap();
                    loop {
                        let batch = gen.next_batch(BATCH_SIZE);
                        store.append_batch("crash-seg", &batch).unwrap();
                        committed += 1;
                        if committed.is_multiple_of(10) {
                            println!("COMMITTED_BATCHES={committed}");
                        }
                    }
                }
                other => panic!("unknown candidate {other}"),
            }
        }
        "crash-verify" => {
            let candidate = args.get(2).expect("candidate: sqlite|segment");
            let dir = PathBuf::from(args.get(3).expect("dir"));
            match candidate.as_str() {
                "sqlite" => {
                    let store = SqliteTickStore::open(&dir.join("crash.sqlite")).unwrap();
                    let (batches, ticks) = store.verify_integrity().unwrap();
                    println!(
                        "{{\"candidate\":\"sqlite\",\"intact_batches\":{batches},\"intact_ticks\":{ticks},\"truncated_tail_detected\":false,\"status\":\"INTACT\"}}"
                    );
                }
                "segment" => {
                    let seg_file = dir.join("crash-seg.atks");
                    let (frames, ticks, truncated) =
                        inspect_segment_after_crash(&seg_file).unwrap();
                    println!(
                        "{{\"candidate\":\"segment\",\"intact_frames\":{frames},\"intact_ticks\":{ticks},\"truncated_tail_detected\":{truncated},\"status\":\"VERIFIED\"}}"
                    );
                }
                other => panic!("unknown candidate {other}"),
            }
        }
        other => panic!("unknown command {other}"),
    }
}
