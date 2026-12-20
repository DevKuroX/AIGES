pub mod common;
pub mod segment_store;
pub mod sqlite_store;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use crate::common::{
        format_price_from_points, parse_price_to_points, DeterministicTickGen, IntegrityError,
        DEFAULT_SEED, MAJORS,
    };
    use crate::segment_store::{verify_and_decode_segment_bytes, SegmentTickStore};
    use crate::sqlite_store::SqliteTickStore;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "aiges-poc10-test-{tag}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn k_p10_1_roundtrip_lossless_price_and_timestamp_both_candidates() {
        let dir = temp_dir("lossless");
        let mut gen = DeterministicTickGen::new(DEFAULT_SEED, 1_766_000_000_000_000);
        let ticks = gen.next_batch(5_000);

        // Verify exact text reconstruction round-trip for every major & digit count
        for t in &ticks {
            let digits = MAJORS[usize::from(t.instrument_idx)].1;
            let bid_txt = format_price_from_points(t.bid_pts, digits);
            let ask_txt = format_price_from_points(t.ask_pts, digits);
            assert_eq!(parse_price_to_points(&bid_txt, digits).unwrap(), t.bid_pts);
            assert_eq!(parse_price_to_points(&ask_txt, digits).unwrap(), t.ask_pts);
        }

        // Candidate A: SQLite
        let mut sql = SqliteTickStore::open(&dir.join("a.sqlite")).unwrap();
        for chunk in ticks.chunks(1_000) {
            sql.append_batch("2026-W51", chunk).unwrap();
        }
        let sql_read = sql.read_all_sequential().unwrap();
        assert_eq!(sql_read, ticks);
        assert_eq!(sql.verify_integrity().unwrap(), (5, 5_000));

        // Candidate B: Binary segment + SQLite index
        let mut seg = SegmentTickStore::open(&dir.join("seg")).unwrap();
        for chunk in ticks.chunks(1_000) {
            seg.append_batch("2026-W51", chunk).unwrap();
        }
        let (seg_read, frames) = seg.read_and_verify_segment("2026-W51", 1).unwrap();
        assert_eq!(frames, 5);
        assert_eq!(seg_read, ticks);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn negative_tests_segment_truncated_checksum_seq_gap_and_ledger_retention() {
        let dir = temp_dir("neg-seg");
        let mut gen = DeterministicTickGen::new(DEFAULT_SEED, 1_766_000_000_000_000);
        let mut seg = SegmentTickStore::open(&dir).unwrap();
        seg.append_batch("seg-01", &gen.next_batch(1_000)).unwrap();
        seg.append_batch("seg-01", &gen.next_batch(1_000)).unwrap();

        let orig = fs::read(seg.segment_path("seg-01")).unwrap();

        // 1. Truncated segment -> Truncated
        let trunc = &orig[..orig.len() - 17];
        assert!(matches!(
            verify_and_decode_segment_bytes(trunc, 1),
            Err(IntegrityError::Truncated { .. })
        ));

        // 2. Modified checksum -> ChecksumMismatch
        let mut bad_sha = orig.clone();
        bad_sha[40] ^= 0xFF;
        assert!(matches!(
            verify_and_decode_segment_bytes(&bad_sha, 1),
            Err(IntegrityError::ChecksumMismatch { .. })
        ));

        // 3. Sequence number jump -> SequenceGap
        let mut bad_seq = orig.clone();
        bad_seq[4..12].copy_from_slice(&99u64.to_le_bytes());
        assert!(matches!(
            verify_and_decode_segment_bytes(&bad_seq, 1),
            Err(IntegrityError::SequenceGap {
                expected: 1,
                actual: 99
            })
        ));

        // 4. Ledger retention blocks delete & archive of referenced segment
        seg.add_ledger_ref("ledger-sig-001", "seg-01").unwrap();
        assert!(matches!(
            seg.delete_segment("seg-01"),
            Err(IntegrityError::LedgerRetentionBlocked { .. })
        ));
        assert!(matches!(
            seg.archive_and_verify_segment("seg-01", &dir.join("ref.bak")),
            Err(IntegrityError::LedgerRetentionBlocked { .. })
        ));

        // 5. Unreferenced segment archives, verifies SHA-256, and restores identically
        seg.append_batch("seg-02", &gen.next_batch(500)).unwrap();
        let archive_file = dir.join("seg-02.archive");
        let sha = seg
            .archive_and_verify_segment("seg-02", &archive_file)
            .unwrap();
        seg.delete_segment("seg-02").unwrap();
        assert!(!seg.segment_path("seg-02").exists());
        let restored = seg
            .restore_segment_from_archive("seg-02", &archive_file, &sha)
            .unwrap();
        assert_eq!(restored, 500);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn negative_tests_sqlite_checksum_seq_gap_and_ledger_retention() {
        let dir = temp_dir("neg-sql");
        let mut gen = DeterministicTickGen::new(DEFAULT_SEED, 1_766_000_000_000_000);
        let mut sql = SqliteTickStore::open(&dir.join("t.sqlite")).unwrap();
        sql.append_batch("p-01", &gen.next_batch(1_000)).unwrap();
        sql.append_batch("p-01", &gen.next_batch(1_000)).unwrap();

        // Ledger retention blocks delete & archive
        sql.add_ledger_ref("ledger-sig-002", "p-01").unwrap();
        assert!(matches!(
            sql.delete_period("p-01"),
            Err(IntegrityError::LedgerRetentionBlocked { .. })
        ));
        assert!(matches!(
            sql.archive_db_file("p-01", &dir.join("p01.bak")),
            Err(IntegrityError::LedgerRetentionBlocked { .. })
        ));

        // Tamper checksum -> ChecksumMismatch
        sql.conn()
            .execute(
                "UPDATE tick_batches SET sha256_hex = '0000' WHERE seq_no = 1",
                [],
            )
            .unwrap();
        assert!(matches!(
            sql.verify_integrity(),
            Err(IntegrityError::ChecksumMismatch { seq: 1, .. })
        ));

        // Sequence gap -> SequenceGap
        let mut sql2 = SqliteTickStore::open(&dir.join("t2.sqlite")).unwrap();
        sql2.append_batch("p-02", &gen.next_batch(100)).unwrap();
        sql2.append_batch("p-02", &gen.next_batch(100)).unwrap();
        sql2.conn()
            .execute("DELETE FROM tick_batches WHERE seq_no = 1", [])
            .unwrap();
        assert!(matches!(
            sql2.verify_integrity(),
            Err(IntegrityError::SequenceGap {
                expected: 1,
                actual: 2
            })
        ));

        let _ = fs::remove_dir_all(&dir);
    }
}
