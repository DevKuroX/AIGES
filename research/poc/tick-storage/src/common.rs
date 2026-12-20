//! Shared types, deterministic synthetic tick generator, lossless price formatting,
//! and K-P10 constants for PoC-10 tick storage comparison.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 7 forex majors with Exness `point_digits` verified in PoC-05.
pub const MAJORS: &[(&str, u8, i64, i64)] = &[
    // (symbol, digits, base_bid_pts, base_spread_pts)
    ("EURUSD", 5, 108_500, 10),
    ("GBPUSD", 5, 127_200, 12),
    ("USDJPY", 3, 152_400, 11),
    ("AUDUSD", 5, 65_800, 14),
    ("USDCAD", 5, 138_900, 21),
    ("USDCHF", 5, 88_100, 14),
    ("NZDUSD", 5, 60_200, 20),
];

/// Written assumption when FX market is closed (Part 0.3 NOT RUN):
/// 1 tick/sec/pair * 7 pairs * 86,400 sec/day * 5 days/week = 3,024,000 ticks/week.
pub const ASSUMED_TICKS_PER_SEC_PER_PAIR: u64 = 1;
pub const TICKS_PER_WEEK_7_MAJORS: usize = 7 * 86_400 * 5; // 3,024,000
pub const WEEKS_PER_YEAR: f64 = 52.0;
pub const BATCH_SIZE: usize = 1_000;
pub const DEFAULT_SEED: u64 = 0xA16E_5010_2026_1220;

/// One bid/ask tick represented losslessly as integer points + integer UTC microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickRecord {
    pub instrument_idx: u16,
    pub ts_us: i64,
    pub bid_pts: i64,
    pub ask_pts: i64,
}

/// Formats integer point price back to exact canonical decimal string matching `digits`.
pub fn format_price_from_points(pts: i64, digits: u8) -> String {
    let sign = if pts < 0 { "-" } else { "" };
    let abs = pts.unsigned_abs();
    let scale = 10u64.pow(u32::from(digits));
    let whole = abs / scale;
    let frac = abs % scale;
    if digits == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{frac:0width$}", width = usize::from(digits))
    }
}

/// Parses exact decimal text (e.g. `"1.08510"`) into integer points for `digits` (no `f64`).
pub fn parse_price_to_points(text: &str, digits: u8) -> Result<i64, String> {
    let trimmed = text.trim();
    let (neg, body) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let (whole_s, frac_s) = match body.split_once('.') {
        Some((w, f)) => (w, f),
        None => (body, ""),
    };
    if frac_s.len() > usize::from(digits) {
        return Err(format!(
            "price '{text}' has more fractional digits than digits={digits}"
        ));
    }
    let whole: i64 = whole_s
        .parse()
        .map_err(|_| format!("invalid whole part in '{text}'"))?;
    let mut frac_padded = frac_s.to_string();
    while frac_padded.len() < usize::from(digits) {
        frac_padded.push('0');
    }
    let frac: i64 = if frac_padded.is_empty() {
        0
    } else {
        frac_padded
            .parse()
            .map_err(|_| format!("invalid frac part in '{text}'"))?
    };
    let scale = 10i64.pow(u32::from(digits));
    let val = whole * scale + frac;
    Ok(if neg { -val } else { val })
}

/// Deterministic xorshift64* PRNG for reproducible synthetic ticks.
pub struct DeterministicTickGen {
    state: u64,
    bids: [i64; 7],
    seq: u64,
    base_ts_us: i64,
}

impl DeterministicTickGen {
    pub fn new(seed: u64, base_ts_us: i64) -> Self {
        let mut bids = [0i64; 7];
        for (i, &(_, _, b, _)) in MAJORS.iter().enumerate() {
            bids[i] = b;
        }
        Self {
            state: seed.max(1),
            bids,
            seq: 0,
            base_ts_us,
        }
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Generates the next deterministic tick (round-robin across 7 majors, ~1 tick/sec/pair).
    #[inline]
    pub fn next_tick(&mut self) -> TickRecord {
        let idx = (self.seq % 7) as usize;
        let second = (self.seq / 7) as i64;
        let r = self.next_u64();
        let delta = ((r % 5) as i64) - 2; // -2..=+2 points random walk
        let new_bid = (self.bids[idx] + delta).max(1_000);
        self.bids[idx] = new_bid;
        let base_spread = MAJORS[idx].3;
        let spread_jitter = ((r >> 8) % 7) as i64;
        let ask = new_bid + base_spread + spread_jitter;
        // Spread sub-second timestamps monotonically across the 7 pairs
        let sub_us = ((idx as i64) * 140_000) + (((r >> 16) % 5_000) as i64);
        let ts_us = self.base_ts_us + second * 1_000_000 + sub_us;
        self.seq += 1;
        TickRecord {
            instrument_idx: idx as u16,
            ts_us,
            bid_pts: new_bid,
            ask_pts: ask,
        }
    }

    pub fn next_batch(&mut self, n: usize) -> Vec<TickRecord> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.next_tick());
        }
        out
    }
}

/// Deterministic SHA-256 checksum over a slice of ticks (little-endian canonical encoding).
pub fn checksum_ticks(ticks: &[TickRecord]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for t in ticks {
        hasher.update(t.instrument_idx.to_le_bytes());
        hasher.update(t.ts_us.to_le_bytes());
        hasher.update(t.bid_pts.to_le_bytes());
        hasher.update(t.ask_pts.to_le_bytes());
    }
    hasher.finalize().into()
}

pub fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntegrityError {
    Truncated {
        detail: String,
    },
    ChecksumMismatch {
        seq: u64,
        expected: String,
        actual: String,
    },
    SequenceGap {
        expected: u64,
        actual: u64,
    },
    RecordCountMismatch {
        seq: u64,
        expected: u32,
        actual: u32,
    },
    LedgerRetentionBlocked {
        segment_id: String,
    },
    Io(String),
    Storage(String),
}
