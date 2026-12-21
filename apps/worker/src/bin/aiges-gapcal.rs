//! `aiges-gapcal` — calibrate the conditional gap profile from the A-06 H1 database (OD-22e,
//! B-04b / P0B-03).
//!
//! The source database is treated strictly read-only: it is copied to a temporary directory,
//! the copy is opened through `SqliteMarketStore` (which may migrate only the copy), H1
//! bid/ask bars are loaded, and the copy is deleted. Source file size and modification time
//! are checked before and after; the source database is never opened for writing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

use aiges_domain::config::{
    config_sha256, load_gap_profile_v2, GapProfileConfigV2, GAP_PROFILE_EXNESS_FX_H1_V0_1_VERSION,
    GAP_PROFILE_STATUS_CALIBRATED_OD22,
};
use aiges_domain::{
    decimal_to_canonical_text, utc_from_text, utc_to_text, BarPriceBasis, DataQuality, Decimal,
};
use aiges_risk_event::gapcal::{
    calibrate_instrument, gap_calibration_quantile, render_gap_profile_v2_toml, CalibrationBar,
    CalibrationInput, CalibrationOutcome, GAP_CALIBRATION_MIN_OBSERVATIONS,
};
use aiges_storage::SqliteMarketStore;
use chrono::{DateTime, Duration, Utc};

const DEFAULT_SYMBOLS: &[&str] = &[
    "EURUSD", "GBPUSD", "USDJPY", "AUDUSD", "USDCAD", "USDCHF", "NZDUSD",
];

struct Args {
    data_dir: PathBuf,
    out: PathBuf,
    timeframe: String,
    symbols: Vec<String>,
    valid_days: i64,
    recorded_at: Option<DateTime<Utc>>,
}

fn parse_args() -> Result<Args, String> {
    let mut data_dir: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut timeframe = "H1".to_string();
    let mut symbols: Vec<String> = DEFAULT_SYMBOLS.iter().map(|s| s.to_string()).collect();
    let mut valid_days = 365i64;
    let mut recorded_at: Option<DateTime<Utc>> = None;

    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut take = |name: &str| -> Result<String, String> {
            it.next().ok_or_else(|| format!("missing value for {name}"))
        };
        match arg.as_str() {
            "--data-dir" => data_dir = Some(PathBuf::from(take("--data-dir")?)),
            "--out" => out = Some(PathBuf::from(take("--out")?)),
            "--timeframe" => timeframe = take("--timeframe")?,
            "--symbols" => {
                symbols = take("--symbols")?
                    .split(',')
                    .map(|s| s.trim().to_uppercase())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "--valid-days" => {
                valid_days = take("--valid-days")?
                    .parse::<i64>()
                    .map_err(|e| format!("invalid --valid-days: {e}"))?;
            }
            "--recorded-at" => {
                recorded_at =
                    Some(utc_from_text(&take("--recorded-at")?).map_err(|e| e.to_string())?)
            }
            "--help" | "-h" => {
                return Err("usage: aiges-gapcal --data-dir <dir> --out <config.toml> [--timeframe H1] [--symbols A,B] [--valid-days 365] [--recorded-at RFC3339]".to_string());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if symbols.is_empty() {
        return Err("--symbols must list at least one instrument".to_string());
    }
    if valid_days <= 0 {
        return Err("--valid-days must be > 0".to_string());
    }
    Ok(Args {
        data_dir: data_dir.ok_or("--data-dir is required")?,
        out: out.ok_or("--out is required")?,
        timeframe,
        symbols,
        valid_days,
        recorded_at,
    })
}

fn file_stamp(path: &Path) -> Result<(u64, Option<SystemTime>), String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("cannot stat {}: {e}", path.display()))?;
    Ok((meta.len(), meta.modified().ok()))
}

fn point_digits_for(symbol: &str) -> u32 {
    if symbol.to_ascii_uppercase().ends_with("JPY") {
        3
    } else {
        5
    }
}

fn pair_bars(rows: &[aiges_storage::StoredIntradayRow]) -> (Vec<CalibrationBar>, u64) {
    #[derive(Default, Clone, Copy)]
    struct Side {
        open: Option<Decimal>,
        close: Option<Decimal>,
    }
    let mut by_ts: BTreeMap<(String, String), (Option<Side>, Option<Side>)> = BTreeMap::new();
    for row in rows {
        if row.data_quality != DataQuality::Fresh {
            continue;
        }
        let Some(open) = row.open else {
            continue;
        };
        let slot = by_ts
            .entry((row.period_start.clone(), row.period_end.clone()))
            .or_default();
        let side = Some(Side {
            open: Some(open),
            close: Some(row.close),
        });
        match row.price_basis {
            BarPriceBasis::Bid => slot.0 = side,
            BarPriceBasis::Ask => slot.1 = side,
            _ => {}
        }
    }
    let mut bars = Vec::new();
    let mut unpaired = 0u64;
    for ((start_s, end_s), (bid, ask)) in by_ts {
        let (Some(bid), Some(ask)) = (bid, ask) else {
            unpaired += 1;
            continue;
        };
        let (Ok(start), Ok(end)) = (utc_from_text(&start_s), utc_from_text(&end_s)) else {
            unpaired += 1;
            continue;
        };
        bars.push(CalibrationBar {
            period_start: start,
            period_end: end,
            open_bid: bid.open.unwrap_or(Decimal::ZERO),
            close_bid: bid.close.unwrap_or(Decimal::ZERO),
            open_ask: ask.open.unwrap_or(Decimal::ZERO),
            close_ask: ask.close.unwrap_or(Decimal::ZERO),
        });
    }
    bars.sort_by_key(|b| b.period_start);
    (bars, unpaired)
}

fn run(args: &Args) -> Result<(), String> {
    let source_db = args.data_dir.join("aiges.sqlite");
    let (src_size_before, src_mtime_before) = file_stamp(&source_db)?;

    // Copy the source database into a temporary directory; the source is never opened.
    let temp_dir = std::env::temp_dir().join(format!(
        "aiges-gapcal-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&temp_dir)
        .map_err(|e| format!("cannot create temp dir {}: {e}", temp_dir.display()))?;
    let copy_db = temp_dir.join("aiges.sqlite");
    let result = (|| -> Result<(Vec<CalibrationOutcome>, u64), String> {
        std::fs::copy(&source_db, &copy_db)
            .map_err(|e| format!("cannot copy source db to temp: {e}"))?;
        // If the source is in WAL mode with a pending WAL file, copy it alongside the main db.
        let wal = args.data_dir.join("aiges.sqlite-wal");
        if wal.is_file() {
            std::fs::copy(&wal, temp_dir.join("aiges.sqlite-wal"))
                .map_err(|e| format!("cannot copy source WAL to temp: {e}"))?;
        }
        let store = SqliteMarketStore::open(&copy_db)
            .map_err(|e| format!("cannot open copied database: {e}"))?;
        let listings = store
            .load_listing_venues()
            .map_err(|e| format!("cannot list listings: {e}"))?;
        let quantile = gap_calibration_quantile();
        let mut outcomes = Vec::new();
        let mut total_unpaired = 0u64;
        for symbol in &args.symbols {
            let listing = listings
                .keys()
                .find(|lid| {
                    lid.as_str()
                        .split(':')
                        .any(|part| part.eq_ignore_ascii_case(symbol))
                })
                .ok_or_else(|| format!("symbol {symbol} not found in database listings"))?;
            let rows = store
                .load_intraday_bars(listing, &args.timeframe)
                .map_err(|e| format!("cannot load intraday bars for {symbol}: {e}"))?;
            let (bars, unpaired) = pair_bars(&rows);
            total_unpaired += unpaired;
            if bars.is_empty() {
                return Err(format!("no paired fresh bid/ask bars for {symbol}"));
            }
            let outcome = calibrate_instrument(
                &CalibrationInput {
                    canonical_instrument: symbol.clone(),
                    point_digits: point_digits_for(symbol),
                    bars,
                },
                quantile,
                GAP_CALIBRATION_MIN_OBSERVATIONS,
            );
            if outcome.instrument.intra_session.is_none()
                && outcome.instrument.cross_close.is_none()
            {
                return Err(format!(
                    "{symbol} has no gap group with >= {GAP_CALIBRATION_MIN_OBSERVATIONS} observations"
                ));
            }
            outcomes.push(outcome);
        }
        Ok((outcomes, total_unpaired))
    })();
    let _ = std::fs::remove_dir_all(&temp_dir);
    let (outcomes, total_unpaired) = result?;

    let recorded_at = args.recorded_at.unwrap_or_else(Utc::now);
    let valid_to = recorded_at + Duration::days(args.valid_days);

    let total_bars: u64 = outcomes.iter().map(|o| o.instrument.bars_used).sum();
    let data_start = outcomes
        .iter()
        .map(|o| o.instrument.data_period_start)
        .min()
        .unwrap_or(recorded_at);
    let data_end = outcomes
        .iter()
        .map(|o| o.instrument.data_period_end)
        .max()
        .unwrap_or(recorded_at);
    let data_version = format!(
        "exness-h1-bid-ask-{}-to-{}-bars-{total_bars}",
        data_start.format("%Y-%m-%d"),
        data_end.format("%Y-%m-%d")
    );
    let methodology = "gap = |open of first bar after break - close of last bar before break| in price units, taken as max(bid gap, ask gap); groups: intra-session = consecutive bars or break < 12h, cross-close = break >= 12h; nearest-rank quantiles (ceil(q*n)); G = p99; source = Exness demo H1 bid/ask bars (A-06); G is not a maximum-loss guarantee";

    let profile = GapProfileConfigV2 {
        version: GAP_PROFILE_EXNESS_FX_H1_V0_1_VERSION.to_string(),
        sha256: String::new(),
        status: GAP_PROFILE_STATUS_CALIBRATED_OD22.to_string(),
        source: "exness_trader_api_h1_bid_ask".to_string(),
        data_version: data_version.clone(),
        quantile: gap_calibration_quantile(),
        min_observations: GAP_CALIBRATION_MIN_OBSERVATIONS,
        methodology: methodology.to_string(),
        valid_from: recorded_at,
        valid_to,
        recorded_at,
        instruments: outcomes.iter().map(|o| o.instrument.clone()).collect(),
    };
    let toml_text = render_gap_profile_v2_toml(&profile);
    let profile_sha256 = config_sha256(&toml_text);

    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create output dir {}: {e}", parent.display()))?;
        }
    }
    std::fs::write(&args.out, toml_text.as_bytes())
        .map_err(|e| format!("cannot write {}: {e}", args.out.display()))?;

    // Read back through the fail-closed loader to prove the written file is valid.
    let reloaded = load_gap_profile_v2(&args.out)
        .map_err(|e| format!("written profile failed validation: {e}"))?;
    if reloaded.sha256 != profile_sha256 {
        return Err(format!(
            "profile hash mismatch after reload: {} != {}",
            reloaded.sha256, profile_sha256
        ));
    }

    let (src_size_after, src_mtime_after) = file_stamp(&source_db)?;
    let source_unchanged = src_size_before == src_size_after && src_mtime_before == src_mtime_after;

    println!("AIGES_GAPCAL batch=P0B-03 task=B-04b od=OD-22e");
    println!(
        "source_db={} size_before={} size_after={} mtime_unchanged={} source_unchanged={} temp_copy_removed=true",
        source_db.display(),
        src_size_before,
        src_size_after,
        src_mtime_before == src_mtime_after,
        source_unchanged
    );
    println!(
        "out={} profile_sha256={} version={} status={} quantile={} min_observations={}",
        args.out.display(),
        profile_sha256,
        profile.version,
        profile.status,
        decimal_to_canonical_text(&profile.quantile),
        profile.min_observations
    );
    println!(
        "data_version={} bars_total={} data_period_start={} data_period_end={} unpaired_rows_skipped={}",
        data_version,
        total_bars,
        utc_to_text(&data_start),
        utc_to_text(&data_end),
        total_unpaired
    );
    println!(
        "recorded_at={} valid_from={} valid_to={}",
        utc_to_text(&profile.recorded_at),
        utc_to_text(&profile.valid_from),
        utc_to_text(&profile.valid_to)
    );
    for outcome in &outcomes {
        let i = &outcome.instrument;
        let fmt_group = |g: &Option<aiges_domain::config::GapQuantiles>| match g {
            Some(q) => format!(
                "obs={} p50={} p95={} p99={} max={}",
                q.observations,
                decimal_to_canonical_text(&q.p50_price),
                decimal_to_canonical_text(&q.p95_price),
                decimal_to_canonical_text(&q.p99_price),
                decimal_to_canonical_text(&q.max_price)
            ),
            None => format!(
                "UNAVAILABLE({})",
                outcome
                    .intra_session_note
                    .clone()
                    .or_else(|| outcome.cross_close_note.clone())
                    .unwrap_or_else(|| "no group".to_string())
            ),
        };
        println!(
            "INSTRUMENT {} digits={} bars_used={} period={}..{} intra[{}] cross[{}]",
            i.canonical_instrument,
            i.point_digits,
            i.bars_used,
            utc_to_text(&i.data_period_start),
            utc_to_text(&i.data_period_end),
            fmt_group(&i.intra_session),
            fmt_group(&i.cross_close)
        );
    }
    if !source_unchanged {
        return Err("source database metadata changed during calibration".to_string());
    }
    Ok(())
}

fn main() -> ExitCode {
    match parse_args().and_then(|args| run(&args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("aiges-gapcal error: {err}");
            ExitCode::FAILURE
        }
    }
}
