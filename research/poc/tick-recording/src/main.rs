// PoC: throughput of recording bid/ask ticks. SQLite (WAL, batched) vs append-only binary file.
use rusqlite::{params, Connection};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

const N: u64 = 2_000_000; // ticks
const LISTINGS: u64 = 100; // instruments interleaved

// Portable temp location: `std::env::temp_dir()` is `/tmp` on Unix and `%TEMP%` on Windows.
fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

fn tick(i: u64) -> (u64, i64, i64, i64) {
    let listing = i % LISTINGS;
    let ts_ns: i64 = 1_734_480_000_000_000_000 + (i as i64) * 7_000_000; // ~7ms apart
    let bid: i64 = 108_000 + ((i * 7919) % 500) as i64; // price in 1e-5 units
    let ask: i64 = bid + 2;
    (listing, ts_ns, bid, ask)
}

fn sqlite(batch: u64, sync: &str, label: &str) {
    let path = temp_path(&format!("poc_{label}.sqlite"));
    let path_s = path.to_string_lossy().to_string();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(format!("{path_s}-wal"));
    let _ = std::fs::remove_file(format!("{path_s}-shm"));
    let mut c = Connection::open(&path).unwrap();
    c.execute_batch(&format!("PRAGMA journal_mode=WAL; PRAGMA synchronous={sync};
        CREATE TABLE tick(listing_id INTEGER NOT NULL, ts_ns INTEGER NOT NULL, bid INTEGER NOT NULL, ask INTEGER NOT NULL,
        PRIMARY KEY(listing_id, ts_ns)) WITHOUT ROWID;")).unwrap();
    let t = Instant::now();
    let mut i = 0;
    while i < N {
        let tx = c.transaction().unwrap();
        {
            let mut st = tx
                .prepare_cached("INSERT INTO tick VALUES (?1,?2,?3,?4)")
                .unwrap();
            let end = (i + batch).min(N);
            while i < end {
                let (l, ts, b, a) = tick(i);
                st.execute(params![l as i64, ts, b, a]).unwrap();
                i += 1;
            }
        }
        tx.commit().unwrap();
    }
    let s = t.elapsed().as_secs_f64();
    drop(c);
    let sz = std::fs::metadata(&path).unwrap().len()
        + std::fs::metadata(format!("{path_s}-wal"))
            .map(|m| m.len())
            .unwrap_or(0);
    println!(
        "{label:32} {:>10.0} ticks/s  {:>6.1} bytes/tick  ({:.2}s)",
        N as f64 / s,
        sz as f64 / N as f64,
        s
    );
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(format!("{path_s}-wal"));
    let _ = std::fs::remove_file(format!("{path_s}-shm"));
}

fn binary(flush_every: u64, fsync: bool, label: &str) {
    let path = temp_path(&format!("poc_{label}.bin"));
    let f = std::fs::File::create(&path).unwrap();
    let mut w = BufWriter::with_capacity(1 << 16, f);
    let t = Instant::now();
    for i in 0..N {
        let (l, ts, b, a) = tick(i);
        w.write_all(&(l as u32).to_le_bytes()).unwrap();
        w.write_all(&ts.to_le_bytes()).unwrap();
        w.write_all(&b.to_le_bytes()).unwrap();
        w.write_all(&a.to_le_bytes()).unwrap();
        if (i + 1) % flush_every == 0 {
            w.flush().unwrap();
            if fsync {
                w.get_ref().sync_data().unwrap();
            }
        }
    }
    w.flush().unwrap();
    if fsync {
        w.get_ref().sync_data().unwrap();
    }
    let s = t.elapsed().as_secs_f64();
    let sz = std::fs::metadata(&path).unwrap().len();
    println!(
        "{label:32} {:>10.0} ticks/s  {:>6.1} bytes/tick  ({:.2}s)",
        N as f64 / s,
        sz as f64 / N as f64,
        s
    );
    let _ = std::fs::remove_file(&path);
}

fn main() {
    println!("N = {N} ticks, {LISTINGS} listings interleaved");
    println!("temp_dir = {}", std::env::temp_dir().display());
    sqlite(1, "NORMAL", "sqlite_wal_normal_batch1");
    sqlite(100, "NORMAL", "sqlite_wal_normal_batch100");
    sqlite(1000, "NORMAL", "sqlite_wal_normal_batch1000");
    sqlite(1000, "FULL", "sqlite_wal_full_batch1000");
    binary(1000, false, "binary_append_flush1000");
    binary(1000, true, "binary_append_fsync1000");
}
