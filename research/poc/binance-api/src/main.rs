mod limiter;
mod parser;

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use clap::{Parser, Subcommand};
use futures_util::StreamExt;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use limiter::WeightRateLimiter;
use parser::{
    canonical_klines_sha256, check_klines_quality, parse_archive_kline_csv_line,
    parse_rest_kline_array, validate_book_ticker, BookTickerEvent, KlineBar, KlineQualitySummary,
};

const REST_BASE: &str = "https://api.binance.com";
const ARCHIVE_BASE: &str = "https://data.binance.vision";
const WS_URL: &str =
    "wss://stream.binance.com:9443/stream?streams=btcusdt@bookTicker/ethusdt@bookTicker";
const SYMBOLS: [&str; 2] = ["BTCUSDT", "ETHUSDT"];

#[derive(Parser)]
#[command(
    name = "aiges-poc-binance-api",
    about = "Read-only public Binance Spot PoC (P0A-02)"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Probes exchangeInfo, earliest 1d/1h depth, 1-month REST vs archive + checksum, and writes revision snapshot #1.
    ProbeRest {
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        revision_snapshot_out: PathBuf,
    },
    /// Re-fetches the exact same window as snapshot #1 and compares digests (Butir 6).
    RevisionCheck {
        #[arg(long)]
        snapshot1: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Subscribes to public BTCUSDT & ETHUSDT bookTicker WS for >= 30 min, tests reconnect, writes stats JSON only.
    WsProbe {
        #[arg(long, default_value_t = 1860)]
        duration_sec: u64,
        #[arg(long)]
        out: PathBuf,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct SymbolMeta {
    symbol: String,
    status: String,
    base_asset: String,
    quote_asset: String,
    tick_size: Option<String>,
    step_size: Option<String>,
    min_qty: Option<String>,
    min_notional: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct EarliestDepth {
    symbol: String,
    interval: String,
    rest_earliest_open_utc: String,
    rest_earliest_open_ms: i64,
    archive_earliest_month_probed: String,
    archive_earliest_month_status: u16,
}

#[derive(Debug, Serialize, Deserialize)]
struct ArchiveComparison {
    symbol: String,
    interval: String,
    month: String,
    checksum_url: String,
    checksum_expected: String,
    checksum_actual: String,
    checksum_match: bool,
    archive_bar_count: usize,
    rest_bar_count: usize,
    exact_ohlc_match: bool,
    archive_digest_sha256: String,
    rest_digest_sha256: String,
    archive_quality: KlineQualitySummary,
    rest_quality: KlineQualitySummary,
}

#[derive(Debug, Serialize, Deserialize)]
struct RestArchiveSummary {
    recorded_utc: String,
    rest_base: String,
    archive_base: String,
    observed_used_weight_header: Option<String>,
    rate_limits: serde_json::Value,
    limiter_raw_weight_per_min: u32,
    limiter_headroom_pct: u32,
    limiter_effective_weight_per_min: u32,
    symbols: Vec<SymbolMeta>,
    earliest_depth: Vec<EarliestDepth>,
    archive_comparisons: Vec<ArchiveComparison>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RevisionSymbolSnapshot {
    symbol: String,
    interval: String,
    start_ms: i64,
    end_ms: i64,
    bar_count: usize,
    digest_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct RevisionSnapshot {
    captured_utc: String,
    captured_epoch_sec: i64,
    items: Vec<RevisionSymbolSnapshot>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RevisionComparisonItem {
    symbol: String,
    interval: String,
    bar_count_1: usize,
    bar_count_2: usize,
    digest_1: String,
    digest_2: String,
    identical: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct RevisionCheckReport {
    snapshot1_utc: String,
    snapshot2_utc: String,
    elapsed_seconds: i64,
    elapsed_ge_1h: bool,
    all_identical: bool,
    items: Vec<RevisionComparisonItem>,
}

#[derive(Debug, Serialize, Deserialize)]
struct WsSymbolStats {
    symbol: String,
    valid_ticks: u64,
    rejected_ticks: u64,
    rejected_reasons: BTreeMap<String, u64>,
    updates_per_sec_median: u64,
    updates_per_sec_p95: u64,
    updates_per_sec_max: u64,
    spread_bps_median: String,
    spread_bps_p99: String,
    spread_bps_max: String,
    spread_abs_median: String,
    spread_abs_p99: String,
    spread_abs_max: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct WsProbeSummary {
    started_utc: String,
    finished_utc: String,
    duration_sec: u64,
    ws_url: String,
    planned_reconnect_succeeded: bool,
    unexpected_disconnects: u32,
    symbols: Vec<WsSymbolStats>,
}

fn fmt_ms_utc(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|d| d.to_rfc3339())
        .unwrap_or_else(|| format!("invalid_ms:{ms}"))
}

async fn fetch_klines_range(
    client: &reqwest::Client,
    limiter: &mut WeightRateLimiter,
    symbol: &str,
    interval: &str,
    start_ms: i64,
    end_ms: i64,
) -> Result<Vec<KlineBar>, String> {
    let mut out = Vec::new();
    let mut cursor = start_ms;
    while cursor <= end_ms {
        limiter.acquire(2).await;
        let url = format!(
            "{REST_BASE}/api/v3/klines?symbol={symbol}&interval={interval}&startTime={cursor}&endTime={end_ms}&limit=1000"
        );
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("GET {url} failed: {e}"))?;
        if let Some(w) = resp
            .headers()
            .get("x-mbx-used-weight-1m")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u32>().ok())
        {
            limiter.observe_server_weight(w);
        }
        if !resp.status().is_success() {
            return Err(format!("GET {url} returned HTTP {}", resp.status()));
        }
        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("parse JSON {url} failed: {e}"))?;
        let arr = body
            .as_array()
            .ok_or_else(|| "klines response not JSON array".to_string())?;
        if arr.is_empty() {
            break;
        }
        let mut last_open = cursor;
        for row in arr {
            let bar = parse_rest_kline_array(row)?;
            last_open = bar.open_time_ms;
            out.push(bar);
        }
        if arr.len() < 1000 {
            break;
        }
        cursor = last_open + 1;
    }
    Ok(out)
}

async fn run_probe_rest(out: PathBuf, rev_out: PathBuf) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("aiges-poc-binance-readonly/0.1")
        .build()
        .map_err(|e| e.to_string())?;

    // Step 1: exchangeInfo (weight 2)
    let ex_url =
        format!("{REST_BASE}/api/v3/exchangeInfo?symbols=%5B%22BTCUSDT%22,%22ETHUSDT%22%5D");
    let ex_resp = client
        .get(&ex_url)
        .send()
        .await
        .map_err(|e| format!("exchangeInfo failed: {e}"))?;
    let observed_weight = ex_resp
        .headers()
        .get("x-mbx-used-weight-1m")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if !ex_resp.status().is_success() {
        return Err(format!("exchangeInfo HTTP {}", ex_resp.status()));
    }
    let ex_json: serde_json::Value = ex_resp.json().await.map_err(|e| e.to_string())?;
    let rate_limits = ex_json
        .get("rateLimits")
        .cloned()
        .unwrap_or(serde_json::Value::Null);

    let raw_weight_limit = rate_limits
        .as_array()
        .and_then(|arr| {
            arr.iter().find(|rl| {
                rl.get("rateLimitType").and_then(|v| v.as_str()) == Some("REQUEST_WEIGHT")
                    && rl.get("interval").and_then(|v| v.as_str()) == Some("MINUTE")
            })
        })
        .and_then(|rl| rl.get("limit").and_then(|v| v.as_u64()))
        .unwrap_or(6000) as u32;

    let mut limiter = WeightRateLimiter::new(raw_weight_limit, 75)?;

    let mut symbols_meta = Vec::new();
    if let Some(syms) = ex_json.get("symbols").and_then(|v| v.as_array()) {
        for s in syms {
            let filters = s.get("filters").and_then(|v| v.as_array());
            let find_filter = |ftype: &str, key: &str| -> Option<String> {
                filters.and_then(|fs| {
                    fs.iter()
                        .find(|f| f.get("filterType").and_then(|v| v.as_str()) == Some(ftype))
                        .and_then(|f| f.get(key).and_then(|v| v.as_str()))
                        .map(str::to_string)
                })
            };
            symbols_meta.push(SymbolMeta {
                symbol: s
                    .get("symbol")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                status: s
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                base_asset: s
                    .get("baseAsset")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                quote_asset: s
                    .get("quoteAsset")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                tick_size: find_filter("PRICE_FILTER", "tickSize"),
                step_size: find_filter("LOT_SIZE", "stepSize"),
                min_qty: find_filter("LOT_SIZE", "minQty"),
                min_notional: find_filter("NOTIONAL", "minNotional"),
            });
        }
    }

    // Step 2: Earliest 1d & 1h candle depth via REST and archive probe (2017-08)
    let mut earliest_depth = Vec::new();
    for sym in SYMBOLS {
        for tf in ["1d", "1h"] {
            limiter.acquire(2).await;
            let url =
                format!("{REST_BASE}/api/v3/klines?symbol={sym}&interval={tf}&startTime=0&limit=1");
            let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
            let arr: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            let first = arr
                .as_array()
                .and_then(|a| a.first())
                .ok_or_else(|| format!("no earliest bar for {sym} {tf}"))?;
            let bar = parse_rest_kline_array(first)?;
            let dt = DateTime::<Utc>::from_timestamp_millis(bar.open_time_ms)
                .ok_or_else(|| "invalid earliest open_time_ms".to_string())?;
            let ym = dt.format("%Y-%m").to_string();
            let arch_url =
                format!("{ARCHIVE_BASE}/data/spot/monthly/klines/{sym}/{tf}/{sym}-{tf}-{ym}.zip");
            let head_status = client
                .head(&arch_url)
                .send()
                .await
                .map(|r| r.status().as_u16())
                .unwrap_or(0);
            earliest_depth.push(EarliestDepth {
                symbol: sym.to_string(),
                interval: tf.to_string(),
                rest_earliest_open_utc: fmt_ms_utc(bar.open_time_ms),
                rest_earliest_open_ms: bar.open_time_ms,
                archive_earliest_month_probed: ym,
                archive_earliest_month_status: head_status,
            });
        }
    }

    // Step 3: 1-month REST vs Archive comparison (2024-11, BTCUSDT & ETHUSDT, 1d & 1h)
    let month = "2024-11";
    let start_ms: i64 = 1_730_419_200_000; // 2024-11-01T00:00:00Z
    let end_ms: i64 = 1_733_011_199_999; // 2024-11-30T23:59:59.999Z
    let mut comparisons = Vec::new();

    for sym in SYMBOLS {
        for (tf, step_ms) in [("1d", 86_400_000_i64), ("1h", 3_600_000_i64)] {
            let zip_url = format!(
                "{ARCHIVE_BASE}/data/spot/monthly/klines/{sym}/{tf}/{sym}-{tf}-{month}.zip"
            );
            let csum_url = format!("{zip_url}.CHECKSUM");

            let csum_text = client
                .get(&csum_url)
                .send()
                .await
                .map_err(|e| format!("checksum fetch failed: {e}"))?
                .text()
                .await
                .map_err(|e| e.to_string())?;
            let expected_hash = csum_text
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_lowercase();

            let zip_bytes = client
                .get(&zip_url)
                .send()
                .await
                .map_err(|e| format!("zip fetch failed: {e}"))?
                .bytes()
                .await
                .map_err(|e| e.to_string())?;
            let actual_hash = hex::encode(Sha256::digest(&zip_bytes));

            let mut archive_bars = Vec::new();
            let reader = Cursor::new(zip_bytes.as_ref());
            let mut archive = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
            let mut csv_file = archive.by_index(0).map_err(|e| e.to_string())?;
            let mut csv_text = String::new();
            csv_file
                .read_to_string(&mut csv_text)
                .map_err(|e| e.to_string())?;
            for line in csv_text.lines() {
                if !line.trim().is_empty() {
                    archive_bars.push(parse_archive_kline_csv_line(line)?);
                }
            }

            let rest_bars =
                fetch_klines_range(&client, &mut limiter, sym, tf, start_ms, end_ms).await?;
            let arch_digest = canonical_klines_sha256(&archive_bars);
            let rest_digest = canonical_klines_sha256(&rest_bars);
            let arch_q = check_klines_quality(&archive_bars, step_ms);
            let rest_q = check_klines_quality(&rest_bars, step_ms);

            comparisons.push(ArchiveComparison {
                symbol: sym.to_string(),
                interval: tf.to_string(),
                month: month.to_string(),
                checksum_url: csum_url,
                checksum_expected: expected_hash.clone(),
                checksum_actual: actual_hash.clone(),
                checksum_match: expected_hash == actual_hash && !expected_hash.is_empty(),
                archive_bar_count: archive_bars.len(),
                rest_bar_count: rest_bars.len(),
                exact_ohlc_match: arch_digest == rest_digest
                    && archive_bars.len() == rest_bars.len(),
                archive_digest_sha256: arch_digest,
                rest_digest_sha256: rest_digest,
                archive_quality: arch_q,
                rest_quality: rest_q,
            });
        }
    }

    // Step 4: Revision snapshot #1 (72 closed 1h bars ending 2 hours before now)
    let now = Utc::now();
    let end_rev_ms = ((now.timestamp() / 3600) - 2) * 3600 * 1000 - 1;
    let start_rev_ms = end_rev_ms - (72 * 3_600_000) + 1;
    let mut rev_items = Vec::new();
    for sym in SYMBOLS {
        let bars =
            fetch_klines_range(&client, &mut limiter, sym, "1h", start_rev_ms, end_rev_ms).await?;
        rev_items.push(RevisionSymbolSnapshot {
            symbol: sym.to_string(),
            interval: "1h".to_string(),
            start_ms: start_rev_ms,
            end_ms: end_rev_ms,
            bar_count: bars.len(),
            digest_sha256: canonical_klines_sha256(&bars),
        });
    }
    let rev_snap = RevisionSnapshot {
        captured_utc: now.to_rfc3339(),
        captured_epoch_sec: now.timestamp(),
        items: rev_items,
    };

    let summary = RestArchiveSummary {
        recorded_utc: now.to_rfc3339(),
        rest_base: REST_BASE.to_string(),
        archive_base: ARCHIVE_BASE.to_string(),
        observed_used_weight_header: observed_weight,
        rate_limits,
        limiter_raw_weight_per_min: limiter.raw_limit(),
        limiter_headroom_pct: 75,
        limiter_effective_weight_per_min: limiter.effective_limit(),
        symbols: symbols_meta,
        earliest_depth,
        archive_comparisons: comparisons,
    };

    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, serde_json::to_string_pretty(&summary).unwrap())
        .map_err(|e| e.to_string())?;
    if let Some(p) = rev_out.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(&rev_out, serde_json::to_string_pretty(&rev_snap).unwrap())
        .map_err(|e| e.to_string())?;
    println!(
        "PROBE_REST_OK out={} rev_snap={}",
        out.display(),
        rev_out.display()
    );
    Ok(())
}

async fn run_revision_check(snap1_path: PathBuf, out: PathBuf) -> Result<(), String> {
    let raw = std::fs::read_to_string(&snap1_path).map_err(|e| e.to_string())?;
    let snap1: RevisionSnapshot = serde_json::from_str(&raw).map_err(|e| e.to_string())?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("aiges-poc-binance-readonly/0.1")
        .build()
        .map_err(|e| e.to_string())?;
    let mut limiter = WeightRateLimiter::new(6000, 75)?;

    let now = Utc::now();
    let elapsed = now.timestamp() - snap1.captured_epoch_sec;
    let mut items = Vec::new();
    let mut all_identical = true;
    for item in &snap1.items {
        let bars = fetch_klines_range(
            &client,
            &mut limiter,
            &item.symbol,
            &item.interval,
            item.start_ms,
            item.end_ms,
        )
        .await?;
        let d2 = canonical_klines_sha256(&bars);
        let identical = d2 == item.digest_sha256 && bars.len() == item.bar_count;
        if !identical {
            all_identical = false;
        }
        items.push(RevisionComparisonItem {
            symbol: item.symbol.clone(),
            interval: item.interval.clone(),
            bar_count_1: item.bar_count,
            bar_count_2: bars.len(),
            digest_1: item.digest_sha256.clone(),
            digest_2: d2,
            identical,
        });
    }

    let report = RevisionCheckReport {
        snapshot1_utc: snap1.captured_utc,
        snapshot2_utc: now.to_rfc3339(),
        elapsed_seconds: elapsed,
        elapsed_ge_1h: elapsed >= 3600,
        all_identical,
        items,
    };
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap())
        .map_err(|e| e.to_string())?;
    println!(
        "REVISION_CHECK_OK elapsed_s={} ge_1h={} all_identical={}",
        elapsed, report.elapsed_ge_1h, all_identical
    );
    Ok(())
}

fn percentile_u64(sorted: &[u64], num: usize, den: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) * num) / den;
    sorted[idx]
}

fn percentile_dec(sorted: &[Decimal], num: usize, den: usize) -> Decimal {
    if sorted.is_empty() {
        return Decimal::ZERO;
    }
    let idx = ((sorted.len() - 1) * num) / den;
    sorted[idx]
}

async fn run_ws_probe(duration_sec: u64, out: PathBuf) -> Result<(), String> {
    let started_utc = Utc::now().to_rfc3339();
    let start = Instant::now();
    let deadline = start + Duration::from_secs(duration_sec);
    let reconnect_at = start + Duration::from_secs(duration_sec / 2);

    let mut valid_counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut rejected_counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut rejected_reasons: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    let mut per_sec_buckets: BTreeMap<String, BTreeMap<u64, u64>> = BTreeMap::new();
    let mut spreads_bps: BTreeMap<String, Vec<Decimal>> = BTreeMap::new();
    let mut spreads_abs: BTreeMap<String, Vec<Decimal>> = BTreeMap::new();

    for sym in SYMBOLS {
        valid_counts.insert(sym.to_string(), 0);
        rejected_counts.insert(sym.to_string(), 0);
        rejected_reasons.insert(sym.to_string(), BTreeMap::new());
        per_sec_buckets.insert(sym.to_string(), BTreeMap::new());
        spreads_bps.insert(sym.to_string(), Vec::new());
        spreads_abs.insert(sym.to_string(), Vec::new());
    }

    let mut did_planned_reconnect = false;
    let mut planned_reconnect_succeeded = false;
    let mut unexpected_disconnects: u32 = 0;

    while Instant::now() < deadline {
        let (mut ws_stream, _) = match connect_async(WS_URL).await {
            Ok(pair) => {
                if did_planned_reconnect {
                    planned_reconnect_succeeded = true;
                }
                pair
            }
            Err(e) => {
                unexpected_disconnects += 1;
                eprintln!("WS connect error: {e}; retrying in 2s");
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
        };

        while Instant::now() < deadline {
            if !did_planned_reconnect && Instant::now() >= reconnect_at {
                did_planned_reconnect = true;
                let _ = ws_stream.close(None).await;
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let timeout_dur = remaining.min(Duration::from_secs(10));
            let next_msg = tokio::time::timeout(timeout_dur, ws_stream.next()).await;
            match next_msg {
                Ok(Some(Ok(Message::Text(txt)))) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                        if let Some(d) = v.get("data") {
                            let sym = d.get("s").and_then(|x| x.as_str()).unwrap_or("");
                            let b_str = d.get("b").and_then(|x| x.as_str()).unwrap_or("");
                            let bq_str = d.get("B").and_then(|x| x.as_str()).unwrap_or("0");
                            let a_str = d.get("a").and_then(|x| x.as_str()).unwrap_or("");
                            let aq_str = d.get("A").and_then(|x| x.as_str()).unwrap_or("0");
                            let uid = d.get("u").and_then(|x| x.as_u64()).unwrap_or(0);
                            if let (Ok(bid), Ok(bid_qty), Ok(ask), Ok(ask_qty)) = (
                                Decimal::from_str(b_str),
                                Decimal::from_str(bq_str),
                                Decimal::from_str(a_str),
                                Decimal::from_str(aq_str),
                            ) {
                                let ev = BookTickerEvent {
                                    symbol: sym.to_string(),
                                    update_id: uid,
                                    bid,
                                    bid_qty,
                                    ask,
                                    ask_qty,
                                    receive_ts_us: Utc::now().timestamp_micros(),
                                };
                                match validate_book_ticker(&ev) {
                                    Ok(()) => {
                                        *valid_counts.entry(sym.to_string()).or_insert(0) += 1;
                                        let sec = start.elapsed().as_secs();
                                        *per_sec_buckets
                                            .entry(sym.to_string())
                                            .or_default()
                                            .entry(sec)
                                            .or_insert(0) += 1;
                                        let spread = ask - bid;
                                        let mid = (ask + bid) / Decimal::from(2);
                                        let bps = if mid > Decimal::ZERO {
                                            (spread / mid) * Decimal::from(10_000)
                                        } else {
                                            Decimal::ZERO
                                        };
                                        let sb = spreads_bps.entry(sym.to_string()).or_default();
                                        let sa = spreads_abs.entry(sym.to_string()).or_default();
                                        // Cap sample buffer at 500k per symbol to bound RAM on Celeron N4000.
                                        if sb.len() < 500_000 {
                                            sb.push(bps);
                                            sa.push(spread);
                                        }
                                    }
                                    Err(reason) => {
                                        *rejected_counts.entry(sym.to_string()).or_insert(0) += 1;
                                        *rejected_reasons
                                            .entry(sym.to_string())
                                            .or_default()
                                            .entry(reason.to_string())
                                            .or_insert(0) += 1;
                                    }
                                }
                            }
                        }
                    }
                }
                Ok(Some(Ok(Message::Ping(_)))) | Ok(Some(Ok(Message::Pong(_)))) => {}
                Ok(Some(Ok(Message::Close(_)))) | Ok(None) => {
                    unexpected_disconnects += 1;
                    break;
                }
                Ok(Some(Err(_))) => {
                    unexpected_disconnects += 1;
                    break;
                }
                Err(_) => {} // timeout tick, check deadline
                _ => {}
            }
        }
    }

    let finished_utc = Utc::now().to_rfc3339();
    let mut symbol_stats = Vec::new();
    for sym in SYMBOLS {
        let mut rates: Vec<u64> = (0..duration_sec)
            .map(|s| {
                per_sec_buckets
                    .get(sym)
                    .and_then(|m| m.get(&s))
                    .copied()
                    .unwrap_or(0)
            })
            .collect();
        rates.sort_unstable();

        let mut sb = spreads_bps.remove(sym).unwrap_or_default();
        sb.sort();
        let mut sa = spreads_abs.remove(sym).unwrap_or_default();
        sa.sort();

        symbol_stats.push(WsSymbolStats {
            symbol: sym.to_string(),
            valid_ticks: *valid_counts.get(sym).unwrap_or(&0),
            rejected_ticks: *rejected_counts.get(sym).unwrap_or(&0),
            rejected_reasons: rejected_reasons.remove(sym).unwrap_or_default(),
            updates_per_sec_median: percentile_u64(&rates, 50, 100),
            updates_per_sec_p95: percentile_u64(&rates, 95, 100),
            updates_per_sec_max: *rates.last().unwrap_or(&0),
            spread_bps_median: percentile_dec(&sb, 50, 100).round_dp(4).to_string(),
            spread_bps_p99: percentile_dec(&sb, 99, 100).round_dp(4).to_string(),
            spread_bps_max: sb
                .last()
                .copied()
                .unwrap_or(Decimal::ZERO)
                .round_dp(4)
                .to_string(),
            spread_abs_median: percentile_dec(&sa, 50, 100).normalize().to_string(),
            spread_abs_p99: percentile_dec(&sa, 99, 100).normalize().to_string(),
            spread_abs_max: sa
                .last()
                .copied()
                .unwrap_or(Decimal::ZERO)
                .normalize()
                .to_string(),
        });
    }

    let summary = WsProbeSummary {
        started_utc,
        finished_utc,
        duration_sec,
        ws_url: WS_URL.to_string(),
        planned_reconnect_succeeded,
        unexpected_disconnects,
        symbols: symbol_stats,
    };

    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, serde_json::to_string_pretty(&summary).unwrap())
        .map_err(|e| e.to_string())?;
    println!("WS_PROBE_OK out={}", out.display());
    Ok(())
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let res = match cli.cmd {
        Command::ProbeRest {
            out,
            revision_snapshot_out,
        } => run_probe_rest(out, revision_snapshot_out).await,
        Command::RevisionCheck { snapshot1, out } => run_revision_check(snapshot1, out).await,
        Command::WsProbe { duration_sec, out } => run_ws_probe(duration_sec, out).await,
    };
    if let Err(e) = res {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}
