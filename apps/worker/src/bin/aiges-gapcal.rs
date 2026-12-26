//! `aiges-gapcal` — calibrate the conditional gap profile from H1 bid/ask bars (OD-22e,
//! B-04b / P0B-03, point-in-time cutoff P0B-14 / K-41).
//!
//! The source database is treated strictly read-only: it is copied to a temporary directory,
//! the copy is opened through `SqliteMarketStore` (which may migrate only the copy), H1
//! bid/ask bars are loaded through `load_intraday_bars_as_of(..., data_end)`, and the copy is
//! deleted. Source file size and modification time are checked before and after; the source
//! database is never opened for writing.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

use aiges_data::providers::exness::exness_listing_id;
use aiges_domain::config::{
    config_sha256, load_gap_profile_v2, load_gap_profile_v2_from_str, GapProfileConfigV2,
    GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION, GAP_PROFILE_STATUS_CALIBRATED_OD22,
};
use aiges_domain::{
    decimal_to_canonical_text, utc_from_text, utc_to_text, BarPriceBasis, DataQuality, Decimal,
};
use aiges_risk_event::gapcal::{
    calibrate_instrument, gap_calibration_quantile, render_gap_profile_v2_toml, CalibrationBar,
    CalibrationInput, CalibrationOutcome, GAP_CALIBRATION_MIN_OBSERVATIONS,
};
use aiges_storage::SqliteMarketStore;
use chrono::{DateTime, Datelike, Duration, Utc};

const DEFAULT_SYMBOLS: &[&str] = &[
    "EURUSD", "GBPUSD", "USDJPY", "AUDUSD", "USDCAD", "USDCHF", "NZDUSD",
];

struct Args {
    data_dir: PathBuf,
    out: PathBuf,
    data_end: DateTime<Utc>,
    valid_from: Option<DateTime<Utc>>,
    timeframe: String,
    symbols: Vec<String>,
    valid_days: i64,
    recorded_at: Option<DateTime<Utc>>,
}

fn parse_args() -> Result<Args, String> {
    let mut data_dir: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut data_end: Option<DateTime<Utc>> = None;
    let mut valid_from: Option<DateTime<Utc>> = None;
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
            "--data-end" => {
                data_end = Some(utc_from_text(&take("--data-end")?).map_err(|e| e.to_string())?)
            }
            "--valid-from" => {
                valid_from = Some(utc_from_text(&take("--valid-from")?).map_err(|e| e.to_string())?)
            }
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
                return Err("usage: aiges-gapcal --data-dir <dir> --out <config.toml> --data-end <RFC3339> [--valid-from RFC3339] [--timeframe H1] [--symbols A,B] [--valid-days 365] [--recorded-at RFC3339]".to_string());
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
    let data_end = data_end.ok_or("--data-end <RFC3339> is required")?;
    if let Some(vf) = valid_from {
        if vf < data_end {
            return Err(format!(
                "--valid-from ({}) must be >= --data-end ({})",
                utc_to_text(&vf),
                utc_to_text(&data_end)
            ));
        }
    }
    Ok(Args {
        data_dir: data_dir.ok_or("--data-dir is required")?,
        out: out.ok_or("--out is required")?,
        data_end,
        valid_from,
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

/// Refuses an output entry that is the source database or one of its sidecar files (`-wal`,
/// `-shm`, `-journal`), directly or through a symlink. `dir` must exist.
fn refuse_out_on_source(
    dir: &Path,
    name: &OsStr,
    data_dir: &Path,
    source_db: &Path,
) -> Result<(), String> {
    let resolve = |p: &Path| {
        std::fs::canonicalize(p).map_err(|e| format!("cannot resolve {}: {e}", p.display()))
    };
    let entry = resolve(dir)?.join(name);
    let source = resolve(source_db)?;
    let protected = [resolve(data_dir)?.join("aiges.sqlite"), source];
    let hits = |target: &Path| {
        protected.iter().any(|db| {
            let lower = |p: &Path| {
                p.file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default()
            };
            target.parent() == db.parent() && lower(target).starts_with(&lower(db))
        })
    };
    if hits(&entry) || std::fs::canonicalize(&entry).is_ok_and(|t| hits(&t)) {
        return Err(format!(
            "--out {} points at the source database; choose another path",
            entry.display()
        ));
    }
    Ok(())
}

/// Splits `--out` into its directory (`.` when omitted) and file name.
fn split_out(out: &Path) -> Result<(&Path, &OsStr), String> {
    let name = out.file_name().ok_or("--out must name a file")?;
    let dir = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    Ok((dir, name))
}

/// Writes `text` to a new temporary file next to the target, validates it through the
/// fail-closed loader, then renames it into place. An existing file is replaced, never written
/// into, and any failure leaves the target as it was.
fn write_profile(dir: &Path, name: &OsStr, text: &str, sha256: &str) -> Result<(), String> {
    let mut temp_name = OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".tmp-{}", std::process::id()));
    let temp = dir.join(temp_name);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| format!("cannot create {}: {e}", temp.display()))?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", temp.display()));
    drop(file);
    let result = written.and_then(|()| {
        let reloaded = load_gap_profile_v2(&temp)
            .map_err(|e| format!("written profile failed validation: {e}"))?;
        if reloaded.sha256 != sha256 {
            return Err(format!(
                "profile hash mismatch after reload: {} != {sha256}",
                reloaded.sha256
            ));
        }
        let target = dir.join(name);
        std::fs::rename(&temp, &target)
            .map_err(|e| format!("cannot write {}: {e}", target.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn point_digits_for(symbol: &str) -> u32 {
    if symbol.to_ascii_uppercase().ends_with("JPY") {
        3
    } else {
        5
    }
}

fn decimal_scale(value: Decimal) -> u32 {
    value.normalize().scale()
}

fn verified_point_digits(symbol: &str, observed_max_digits: Option<u32>) -> Result<u32, String> {
    let expected = point_digits_for(symbol);
    let observed = observed_max_digits
        .ok_or_else(|| format!("cannot determine observed decimal digits for {symbol}"))?;
    if observed != expected {
        return Err(format!(
            "point_digits mismatch for {symbol}: expected {expected} from symbol rule, observed max {observed} decimal digits in bar prices"
        ));
    }
    Ok(expected)
}

fn pair_bars(rows: &[aiges_storage::StoredIntradayRow]) -> (Vec<CalibrationBar>, u64, Option<u32>) {
    #[derive(Default, Clone, Copy)]
    struct Side {
        open: Option<Decimal>,
        close: Option<Decimal>,
        max_scale: u32,
    }
    let mut by_ts: BTreeMap<(String, String), (Option<Side>, Option<Side>)> = BTreeMap::new();
    for row in rows {
        // Post-holiday/weekend reopening bars are labeled GAP (P0A-16-F2 / AUD-P0-DATA-13);
        // their OHLC prices are valid and must be retained. All other qualities are excluded.
        if !matches!(row.data_quality, DataQuality::Fresh | DataQuality::Gap) {
            continue;
        }
        let Some(open) = row.open else {
            continue;
        };
        let mut max_scale = decimal_scale(open).max(decimal_scale(row.close));
        if let Some(high) = row.high {
            max_scale = max_scale.max(decimal_scale(high));
        }
        if let Some(low) = row.low {
            max_scale = max_scale.max(decimal_scale(low));
        }
        let slot = by_ts
            .entry((row.period_start.clone(), row.period_end.clone()))
            .or_default();
        let side = Some(Side {
            open: Some(open),
            close: Some(row.close),
            max_scale,
        });
        match row.price_basis {
            BarPriceBasis::Bid => slot.0 = side,
            BarPriceBasis::Ask => slot.1 = side,
            _ => {}
        }
    }
    let mut bars = Vec::new();
    let mut unpaired = 0u64;
    let mut observed_max_digits: Option<u32> = None;
    for ((start_s, end_s), (bid, ask)) in by_ts {
        let (Some(bid), Some(ask)) = (bid, ask) else {
            unpaired += 1;
            continue;
        };
        let (Ok(start), Ok(end)) = (utc_from_text(&start_s), utc_from_text(&end_s)) else {
            unpaired += 1;
            continue;
        };
        let bar_scale = bid.max_scale.max(ask.max_scale);
        observed_max_digits = Some(observed_max_digits.map_or(bar_scale, |cur| cur.max(bar_scale)));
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
    (bars, unpaired, observed_max_digits)
}

fn run(args: &Args) -> Result<(), String> {
    let now = Utc::now();
    if args.data_end > now {
        return Err(format!(
            "--data-end ({}) must not be in the future (now UTC: {})",
            utc_to_text(&args.data_end),
            utc_to_text(&now)
        ));
    }
    let recorded_at = args.recorded_at.unwrap_or(now);
    if recorded_at > now {
        return Err(format!(
            "--recorded-at ({}) must not be in the future (now UTC: {})",
            utc_to_text(&recorded_at),
            utc_to_text(&now)
        ));
    }
    if args.data_end > recorded_at {
        return Err(format!(
            "--data-end ({}) must be <= --recorded-at ({})",
            utc_to_text(&args.data_end),
            utc_to_text(&recorded_at)
        ));
    }
    let valid_from = args.valid_from.unwrap_or(args.data_end);
    if valid_from < args.data_end {
        return Err(format!(
            "--valid-from ({}) must be >= --data-end ({})",
            utc_to_text(&valid_from),
            utc_to_text(&args.data_end)
        ));
    }
    let valid_to = Duration::try_days(args.valid_days)
        .and_then(|d| valid_from.checked_add_signed(d))
        .filter(|t| t.year() <= 9999)
        .ok_or_else(|| format!("--valid-days {} is out of range", args.valid_days))?;

    let source_db = args.data_dir.join("aiges.sqlite");
    let (src_size_before, src_mtime_before) = file_stamp(&source_db)?;
    let (out_dir, out_name) = split_out(&args.out)?;
    // Early check to fail fast; repeated below once the output directory certainly exists.
    if out_dir.is_dir() {
        refuse_out_on_source(out_dir, out_name, &args.data_dir, &source_db)?;
    }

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
        // Copy SQLite sidecar files (-wal / -shm) when present so WAL commits are preserved.
        for sidecar in ["aiges.sqlite-wal", "aiges.sqlite-shm"] {
            let src_sidecar = args.data_dir.join(sidecar);
            if src_sidecar.is_file() {
                std::fs::copy(&src_sidecar, temp_dir.join(sidecar))
                    .map_err(|e| format!("cannot copy source {sidecar} to temp: {e}"))?;
            }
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
            // The profile declares Exness as its source: never match another provider's listing.
            let (_, listing) = exness_listing_id(symbol).map_err(|e| e.to_string())?;
            if !listings.contains_key(&listing) {
                return Err(format!("Exness listing {listing} not found in database"));
            }
            let rows = store
                .load_intraday_bars_as_of(&listing, &args.timeframe, args.data_end)
                .map_err(|e| format!("cannot load intraday bars for {symbol}: {e}"))?;
            let (bars, unpaired, observed_max_digits) = pair_bars(&rows);
            total_unpaired += unpaired;
            if bars.is_empty() {
                return Err(format!(
                    "no paired FRESH/GAP bid/ask bars for {symbol} at or before {}",
                    utc_to_text(&args.data_end)
                ));
            }
            if let Some(late) = bars.iter().find(|b| b.period_end > args.data_end) {
                return Err(format!(
                    "point-in-time violation for {symbol}: bar ending {} exceeds --data-end {}",
                    utc_to_text(&late.period_end),
                    utc_to_text(&args.data_end)
                ));
            }
            let point_digits = verified_point_digits(symbol, observed_max_digits)?;
            let outcome = calibrate_instrument(
                &CalibrationInput {
                    canonical_instrument: symbol.clone(),
                    point_digits,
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

    // Checked before anything is written, so a source file that changed during calibration never
    // leaves a profile behind. Commits that only reach the `-wal` file are not detected
    // (P0B-14-A8).
    let (src_size_after, src_mtime_after) = file_stamp(&source_db)?;
    if src_size_before != src_size_after || src_mtime_before != src_mtime_after {
        return Err("source database metadata changed during calibration".to_string());
    }

    let total_bars: u64 = outcomes.iter().map(|o| o.instrument.bars_used).sum();
    let data_start = outcomes
        .iter()
        .map(|o| o.instrument.data_period_start)
        .min()
        .unwrap_or(args.data_end);
    let data_end = outcomes
        .iter()
        .map(|o| o.instrument.data_period_end)
        .max()
        .unwrap_or(args.data_end);
    let data_version = format!(
        "exness-h1-bid-ask-{}-to-{}-bars-{total_bars}",
        data_start.format("%Y-%m-%d"),
        data_end.format("%Y-%m-%d")
    );
    let methodology = "gap = |open of first bar after break - close of last bar before break| in price units, taken as max(bid gap, ask gap); groups: intra-session = consecutive bars or break < 12h, cross-close = break >= 12h; nearest-rank quantiles (ceil(q*n)); G = p99; source = Exness demo H1 bid/ask bars (FRESH and GAP, P0B-14 / K-41); G is not a maximum-loss guarantee";

    let profile = GapProfileConfigV2 {
        version: GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION.to_string(),
        sha256: String::new(),
        status: GAP_PROFILE_STATUS_CALIBRATED_OD22.to_string(),
        source: "exness_trader_api_h1_bid_ask".to_string(),
        data_version: data_version.clone(),
        quantile: gap_calibration_quantile(),
        min_observations: GAP_CALIBRATION_MIN_OBSERVATIONS,
        methodology: methodology.to_string(),
        data_cutoff: args.data_end,
        valid_from,
        valid_to,
        recorded_at,
        instruments: outcomes.iter().map(|o| o.instrument.clone()).collect(),
    };
    let toml_text = render_gap_profile_v2_toml(&profile);
    // Validate before touching disk so failures never leave partial output files.
    let precheck = load_gap_profile_v2_from_str(&toml_text)
        .map_err(|e| format!("rendered profile failed validation: {e}"))?;
    let profile_sha256 = config_sha256(&toml_text);
    if precheck.sha256 != profile_sha256 {
        return Err(format!(
            "profile hash mismatch before write: {} != {}",
            precheck.sha256, profile_sha256
        ));
    }

    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("cannot create output dir {}: {e}", out_dir.display()))?;
    refuse_out_on_source(out_dir, out_name, &args.data_dir, &source_db)?;
    write_profile(out_dir, out_name, &toml_text, &profile_sha256)?;

    println!("AIGES_GAPCAL batch=P0B-14 task=B-04 od=OD-22e k=K-41");
    println!(
        "source_db={} size_before={} size_after={} mtime_unchanged=true source_unchanged=true temp_copy_removed=true",
        source_db.display(),
        src_size_before,
        src_size_after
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
        "data_version={} bars_total={} data_period_start={} data_period_end={} data_cutoff={} unpaired_rows_skipped={}",
        data_version,
        total_bars,
        utc_to_text(&data_start),
        utc_to_text(&data_end),
        utc_to_text(&profile.data_cutoff),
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
        let fmt_group =
            |g: &Option<aiges_domain::config::GapQuantiles>, note: &Option<String>| match g {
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
                    note.clone().unwrap_or_else(|| "no group".to_string())
                ),
            };
        println!(
            "INSTRUMENT {} digits={} bars_used={} period={}..{} intra_holes={} intra[{}] cross[{}]",
            i.canonical_instrument,
            i.point_digits,
            i.bars_used,
            utc_to_text(&i.data_period_start),
            utc_to_text(&i.data_period_end),
            outcome.intra_session_data_holes,
            fmt_group(&i.intra_session, &outcome.intra_session_note),
            fmt_group(&i.cross_close, &outcome.cross_close_note)
        );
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
