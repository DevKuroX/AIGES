//! P0A-18 (T0-15, AUD-P0-STORAGE-15, AUD-P0-STORAGE-30): real-binary crash-and-retry and
//! full re-ingest idempotency test for `corporate_action_events`, `trading_state_events`, and
//! `quarantine_records`.
//!
//! Self-contained synthetic BEI-format fixture (zero provider files required, runs in CI on
//! both Linux and Windows).

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use aiges_storage::{encode_single_entry_zip_deflate, SqliteMarketStore};

fn write_synthetic_bei_fixture(dir: &Path, trading_state_count: usize) {
    // 1. Minimal E0X3 XML producing 1 corporate_action_events row (with NULL optional fields).
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <formData>
    <header>
      <formCode>E0X3</formCode>
      <formName>Synthetic Dividend Notice</formName>
      <dataId>syn-ca-1</dataId>
      <dataVersion>1</dataVersion>
      <kodeEmiten>BBCA</kodeEmiten>
      <submitDateTime>2021-01-04T09:00:00</submitDateTime>
    </header>
    <jenisForm>Dividen Tunai</jenisForm>
    <korpDividen>
      <tglExRegulerDanNegosiasi>2021-01-10</tglExRegulerDanNegosiasi>
    </korpDividen>
  </formData>
</root>"#;
    std::fs::write(
        dir.join("20210104_idx-data-reference-sample_e0x3.txt"),
        xml.as_bytes(),
    )
    .unwrap();

    // 2. Minimal ITCH zip producing `trading_state_count` trading_state_events rows (plus 1
    //    quarantine_records row from a malformed line).
    let mut itch_txt = String::with_capacity(trading_state_count * 96 + 256);
    itch_txt.push_str(
        "[{\"Type\":\"R\",\"Orderbook\":101,\"ISIN\":\"ID1000109507\",\"SecCode\":\"BBCA\",\"Currency\":\"IDR\",\"Group\":\"RG\"}\n",
    );
    for i in 0..trading_state_count {
        itch_txt.push_str(&format!(
            ",{{\"Type\":\"H\",\"Orderbook\":101,\"Timestamp\":{},\"TradingState\":\"TRADING\",\"Reason\":\"OPEN\"}}\n",
            100_000 + i
        ));
    }
    itch_txt.push_str(",{\"Type\":\"H\",\"Orderbook\":}\n]\n");
    let zip_bytes = encode_single_entry_zip_deflate("20210104_itch.txt", itch_txt.as_bytes());
    std::fs::write(dir.join("itch-basic-message.zip"), zip_bytes).unwrap();
}

fn run_ingest_bei(fixture: &Path, db: &Path) {
    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    let output = Command::new(bin)
        .args([
            "ingest-bei",
            "--dir",
            fixture.to_str().unwrap(),
            "--db",
            db.to_str().unwrap(),
        ])
        .output()
        .expect("failed to execute aiges-worker");
    assert!(
        output.status.success(),
        "ingest-bei failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn real_binary_kill_mid_ingest_retry_and_reingest_produce_zero_duplicates() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture = tmp.path().join("fixture");
    std::fs::create_dir_all(&fixture).unwrap();
    // Large enough to give the OS kill window a real chance to land mid-ingest while staying fast.
    let ts_count = 5_000usize;
    write_synthetic_bei_fixture(&fixture, ts_count);

    // 1. Single clean reference run.
    let ref_db = tmp.path().join("ref.sqlite");
    run_ingest_bei(&fixture, &ref_db);
    let ref_store = SqliteMarketStore::open(&ref_db).unwrap();
    let (ref_ca, ref_ts, ref_q) = ref_store.load_event_rows_for_verification().unwrap();
    let ref_summary = ref_store.readback_summary().unwrap();
    assert_eq!(ref_ca.len(), 1, "expected 1 corporate action row");
    assert_eq!(
        ref_ts.len(),
        ts_count,
        "expected {ts_count} trading state rows"
    );
    assert_eq!(ref_q.len(), 1, "expected 1 quarantine row");
    drop(ref_store);

    // 2. Kill real `aiges-worker ingest-bei` binary mid-flight, verify DB integrity, then retry.
    let crash_db = tmp.path().join("crash.sqlite");
    drop(SqliteMarketStore::open(&crash_db).unwrap());

    let bin = env!("CARGO_BIN_EXE_aiges-worker");
    for delay_ms in [15u64, 40, 80] {
        let mut child = Command::new(bin)
            .args([
                "ingest-bei",
                "--dir",
                fixture.to_str().unwrap(),
                "--db",
                crash_db.to_str().unwrap(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn aiges-worker");
        std::thread::sleep(Duration::from_millis(delay_ms));
        let _ = child.kill();
        let _ = child.wait();
    }

    let check_store = SqliteMarketStore::open(&crash_db).unwrap();
    assert_eq!(
        check_store.integrity_check().unwrap(),
        vec!["ok".to_string()],
        "DB must stay intact after mid-ingest kills"
    );
    assert!(
        check_store.foreign_key_check().unwrap().is_empty(),
        "foreign_key_check must be empty after mid-ingest kills"
    );
    drop(check_store);

    // Retry to completion.
    run_ingest_bei(&fixture, &crash_db);
    let store1 = SqliteMarketStore::open(&crash_db).unwrap();
    let (ca1, ts1, q1) = store1.load_event_rows_for_verification().unwrap();
    let summary1 = store1.readback_summary().unwrap();
    let (run_id1, started1) = store1
        .load_first_ingestion_run()
        .unwrap()
        .expect("ingestion_runs row must exist");
    assert_eq!(ca1, ref_ca);
    assert_eq!(ts1, ref_ts);
    assert_eq!(q1, ref_q);
    assert_eq!(
        summary1.db_canonical_digest_sha256,
        ref_summary.db_canonical_digest_sha256
    );
    drop(store1);

    // 3. Full re-ingest at a later wall-clock time (different received_at & started_at).
    std::thread::sleep(Duration::from_millis(25));
    run_ingest_bei(&fixture, &crash_db);
    let store2 = SqliteMarketStore::open(&crash_db).unwrap();
    let (ca2, ts2, q2) = store2.load_event_rows_for_verification().unwrap();
    let summary2 = store2.readback_summary().unwrap();
    let started2 = store2
        .load_ingestion_run_started_at(&run_id1)
        .unwrap()
        .expect("ingestion_runs row must persist");
    assert_eq!(ca2, ref_ca);
    assert_eq!(ts2, ref_ts);
    assert_eq!(q2, ref_q);
    assert_eq!(
        summary2.db_canonical_digest_sha256,
        ref_summary.db_canonical_digest_sha256
    );
    assert_eq!(
        started2, started1,
        "ingestion_runs.started_at must stay from the first completed run (M9)"
    );
    assert_eq!(summary2.corporate_actions_repeated_rows, 0);
    assert_eq!(summary2.trading_state_events_repeated_rows, 0);
    assert_eq!(summary2.quarantine_repeated_rows, 0);
    assert_eq!(store2.integrity_check().unwrap(), vec!["ok".to_string()]);
    assert!(store2.foreign_key_check().unwrap().is_empty());
}
