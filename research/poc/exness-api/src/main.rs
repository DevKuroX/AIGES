use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use clap::{Parser, Subcommand};
use serde::Serialize;

use aiges_poc05_exness_api::analysis::{
    analyze_quality, build_revision_snapshot, compare_with_dukascopy, diff_revisions,
    parse_exness_candles, timeframe_seconds, DukascopyComparisonRow, ParsedCandle, QualitySummary,
    RevisionDiffReport, RevisionSnapshot,
};
use aiges_poc05_exness_api::client::{AccountSummary, ExnessReadOnlyClient};
use aiges_poc05_exness_api::credentials::ExnessCredentials;
use aiges_poc05_exness_api::stock_probe::{
    run_stock_cfd_probe, run_stock_revision_check, StockProbeConfig,
};
use aiges_poc05_exness_api::ws::probe_ws_ticks;

const CORE_MAJORS: &[&str] = &["EURUSD", "GBPUSD", "USDJPY"];
const EXTRA_MAJORS: &[&str] = &["AUDUSD", "USDCAD", "USDCHF", "NZDUSD"];

#[derive(Parser)]
#[command(name = "aiges-poc05-exness-api")]
#[command(about = "PoC-05 read-only measurement tool for Exness Trader API (Demo only)")]
struct Cli {
    #[arg(long, default_value = "data/poc05")]
    raw_dir: PathBuf,
    #[arg(long, default_value = "research/poc/exness-api/results")]
    results_dir: PathBuf,
    #[arg(long, default_value = "research/p0-global/dukascopy-validation.json")]
    dukascopy_json: PathBuf,
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run REST measurements #1-#5, #6 (run 1), and #7 (Dukascopy comparison)
    RestProbe,
    /// Run #6 (run 2) stability/revision check against saved run 1 snapshot
    RevisionCheck,
    /// Run #8 WebSocket ticks probe (+ optional reconnect test)
    WsProbe {
        #[arg(long, default_value_t = 30)]
        duration_sec: u64,
        #[arg(long, default_value_t = true)]
        test_reconnect: bool,
    },
    /// P0A-04: read-only CFD stock capability probe (availability, conditions, history, sessions, bid/ask, splits, survivorship).
    StockCfdProbe {
        #[arg(long, default_value_t = 5)]
        top_n: usize,
        #[arg(long, default_value = "research/p0-a/exness-stock-cfd")]
        out_dir: PathBuf,
    },
    /// P0A-04: re-fetch the saved stock revision window after >= 1 hour and compare digests.
    StockRevisionCheck {
        #[arg(long, default_value = "research/p0-a/exness-stock-cfd")]
        out_dir: PathBuf,
    },
    /// P0A-04 diagnostic: single read-only instrument condition request.
    ConditionSmoke {
        #[arg(long)]
        instrument: String,
    },
    /// P0A-04 diagnostic: single read-only candle request.
    CandleSmoke {
        #[arg(long)]
        instrument: String,
        #[arg(long, default_value = "H1")]
        timeframe: String,
        #[arg(long, default_value = "2026-12-15T00:00:00Z")]
        from: String,
        #[arg(long, default_value_t = 5)]
        count: i64,
    },
}

#[derive(Debug, Serialize)]
struct DepthProbeResult {
    instrument: String,
    timeframe: String,
    earliest_utc: Option<String>,
    latest_utc: Option<String>,
    probe_requests: usize,
    estimated_full_history_requests: usize,
    full_bars_fetched: Option<usize>,
    full_fetch_requests: Option<usize>,
    bid_ask_separate: bool,
    note: Option<String>,
}

#[derive(Debug, Serialize)]
struct RestProbeReport {
    generated_at_utc: String,
    key_format: String,
    access_point_host: String,
    account: AccountSummary,
    limits: serde_json::Value,
    snapshot_keys: Vec<String>,
    total_instruments_count: usize,
    majors_available: Vec<String>,
    conditions_snapshot_utc: String,
    conditions_by_major: BTreeMap<String, serde_json::Value>,
    history_depth: Vec<DepthProbeResult>,
    quality_summaries: Vec<QualitySummary>,
    dukascopy_comparison: Vec<DukascopyComparisonRow>,
}

async fn find_earliest_candle(
    client: &ExnessReadOnlyClient,
    instrument: &str,
    tf: &str,
    now: DateTime<Utc>,
) -> (Option<DateTime<Utc>>, usize, bool, Option<String>) {
    let mut reqs = 0usize;

    // Candidate probes from oldest (2010) forward to locate the first available bar
    let probes = [
        "2010-01-01T00:00:00Z",
        "2015-01-01T00:00:00Z",
        "2018-01-01T00:00:00Z",
        "2020-01-01T00:00:00Z",
        "2022-01-01T00:00:00Z",
        "2024-01-01T00:00:00Z",
        "2025-01-01T00:00:00Z",
        "2026-01-01T00:00:00Z",
    ];
    for p in probes {
        reqs += 1;
        match client
            .get_candles_from_count(instrument, tf, p, 5, "both")
            .await
        {
            Ok(v) => {
                let (bars, s) = parse_exness_candles(&v);
                if !bars.is_empty() {
                    return (Some(bars[0].timestamp_utc), reqs, s, None);
                }
            }
            Err(e) => {
                // If API rejects very old `from`, continue probing newer date
                if p == probes[probes.len() - 1] {
                    return (None, reqs, false, Some(e.to_string()));
                }
            }
        }
    }

    // Fallback: backward from now (-1000)
    reqs += 1;
    let now_iso = now.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    match client
        .get_candles_from_count(instrument, tf, &now_iso, -1000, "both")
        .await
    {
        Ok(v) => {
            let (bars, s) = parse_exness_candles(&v);
            (bars.first().map(|b| b.timestamp_utc), reqs, s, None)
        }
        Err(e) => (None, reqs, false, Some(e.to_string())),
    }
}

async fn fetch_range_paginated(
    client: &ExnessReadOnlyClient,
    instrument: &str,
    tf: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    max_candles_per_req: i64,
) -> Result<(Vec<ParsedCandle>, usize, bool), String> {
    let step_sec = timeframe_seconds(tf);
    let mut cursor = start;
    let mut all = Vec::new();
    let mut reqs = 0usize;
    let mut sep_all = true;

    while cursor < end {
        let from_iso = cursor.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        reqs += 1;
        let resp = client
            .get_candles_from_count(instrument, tf, &from_iso, max_candles_per_req, "both")
            .await
            .map_err(|e| e.to_string())?;
        let (bars, sep) = parse_exness_candles(&resp);
        if bars.is_empty() {
            break;
        }
        if !sep {
            sep_all = false;
        }
        let last_ts = bars.last().unwrap().timestamp_utc;
        for b in bars {
            if b.timestamp_utc >= start && b.timestamp_utc <= end {
                all.push(b);
            }
        }
        if last_ts >= end {
            break;
        }
        let next_cursor = last_ts + Duration::seconds(step_sec);
        if next_cursor <= cursor {
            break;
        }
        cursor = next_cursor;
    }

    Ok((all, reqs, sep_all))
}

fn save_json<T: Serialize>(path: &Path, val: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    fs::write(path, body).map_err(|e| e.to_string())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    fs::create_dir_all(&cli.raw_dir)?;
    fs::create_dir_all(&cli.results_dir)?;

    let creds = ExnessCredentials::load_from_windows_credential_manager()?;
    let key_format = creds.key_format().to_string();
    eprintln!(
        "[PoC-05] Loaded credentials from Windows Credential Manager (format={key_format}, account={})",
        creds.masked_account_id()
    );

    let mut client = ExnessReadOnlyClient::new(creds)?;
    let ap = client.discover_access_point().await?;
    eprintln!("[PoC-05] Discovery OK -> access_point={ap}");

    let account = client.verify_demo_account().await?;
    eprintln!(
        "[PoC-05] Demo guard PASSED (is_demo={}, account_type={}, currency={:?})",
        account.is_demo, account.account_type, account.currency
    );

    let limits = client.get_and_apply_limits().await?;
    let max_candles = limits
        .get("rest")
        .and_then(|r| r.get("candles").or_else(|| r.get("market_data")))
        .and_then(|c| {
            c.get("max_candles_per_request")
                .or_else(|| c.get("max_candles"))
        })
        .and_then(|v| v.as_i64())
        .or_else(|| {
            limits
                .get("max_candles_per_request")
                .and_then(|v| v.as_i64())
        })
        .unwrap_or(1000);
    eprintln!("[PoC-05] Limits fetched & applied (max_candles_per_request={max_candles})");

    match cli.cmd {
        Command::RestProbe => {
            let snap = client.get_snapshot().await?;
            let mut snapshot_keys: Vec<String> = snap
                .as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default();
            snapshot_keys.sort();

            let inst_resp = client.get_available_instruments().await?;
            let inst_list: Vec<String> = inst_resp
                .get("instruments")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| {
                            x.as_str().map(|s| s.to_string()).or_else(|| {
                                x.get("instrument")
                                    .and_then(|n| n.as_str())
                                    .map(|s| s.to_string())
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            let mut majors = Vec::new();
            for &m in CORE_MAJORS.iter().chain(EXTRA_MAJORS.iter()) {
                if inst_list.iter().any(|x| x == m) {
                    majors.push(m.to_string());
                }
            }
            eprintln!(
                "[PoC-05] Instruments total={}, majors found={:?}",
                inst_list.len(),
                majors
            );

            let conditions_snapshot_utc = Utc::now().to_rfc3339();
            let mut conditions_by_major = BTreeMap::new();
            for m in &majors {
                let cond = client.get_instrument_condition(m).await?;
                conditions_by_major.insert(m.clone(), cond);
            }
            eprintln!(
                "[PoC-05] Fetched conditions for {} majors",
                conditions_by_major.len()
            );

            let now = Utc::now();
            let mut depth_results = Vec::new();
            let mut quality_summaries = Vec::new();
            let mut h1_by_sym: HashMap<String, Vec<ParsedCandle>> = HashMap::new();
            let mut rev_snapshots: Vec<RevisionSnapshot> = Vec::new();

            // 1. D1 full history for all available majors
            for sym in &majors {
                let (earliest, probe_reqs, sep, note) =
                    find_earliest_candle(&client, sym, "D1", now).await;
                let mut full_bars = None;
                let mut full_reqs = None;
                let mut latest = None;
                if let Some(start_dt) = earliest {
                    let (bars, freq, s_all) =
                        fetch_range_paginated(&client, sym, "D1", start_dt, now, max_candles)
                            .await?;
                    save_json(&cli.raw_dir.join(format!("{sym}_D1.json")), &bars)?;
                    latest = bars.last().map(|b| b.timestamp_utc.to_rfc3339());
                    full_bars = Some(bars.len());
                    full_reqs = Some(freq);
                    let q = analyze_quality(sym, "D1", &bars, s_all);
                    quality_summaries.push(q);
                    if CORE_MAJORS.contains(&sym.as_str()) {
                        let rev_from = now - Duration::days(365);
                        let slice: Vec<ParsedCandle> = bars
                            .iter()
                            .filter(|b| b.timestamp_utc >= rev_from)
                            .cloned()
                            .collect();
                        rev_snapshots.push(build_revision_snapshot(
                            sym,
                            "D1",
                            &rev_from.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                            &now.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                            &slice,
                        ));
                    }
                    eprintln!("[PoC-05] {sym} D1: {} bars ({freq} reqs)", bars.len());
                }
                depth_results.push(DepthProbeResult {
                    instrument: sym.clone(),
                    timeframe: "D1".to_string(),
                    earliest_utc: earliest.map(|d| d.to_rfc3339()),
                    latest_utc: latest,
                    probe_requests: probe_reqs,
                    estimated_full_history_requests: full_reqs.unwrap_or(0),
                    full_bars_fetched: full_bars,
                    full_fetch_requests: full_reqs,
                    bid_ask_separate: sep,
                    note,
                });
            }

            // 2. H1 full history + M15/M1 depth & 30d quality sample for core 3 majors
            for &sym in CORE_MAJORS {
                // H1 full
                let (earliest_h1, probe_reqs, sep, note) =
                    find_earliest_candle(&client, sym, "H1", now).await;
                let mut full_bars = None;
                let mut full_reqs = None;
                let mut latest = None;
                if let Some(start_dt) = earliest_h1 {
                    let (bars, freq, s_all) =
                        fetch_range_paginated(&client, sym, "H1", start_dt, now, max_candles)
                            .await?;
                    save_json(&cli.raw_dir.join(format!("{sym}_H1.json")), &bars)?;
                    latest = bars.last().map(|b| b.timestamp_utc.to_rfc3339());
                    full_bars = Some(bars.len());
                    full_reqs = Some(freq);
                    let q = analyze_quality(sym, "H1", &bars, s_all);
                    quality_summaries.push(q);

                    // Save 30-day revision snapshot for H1
                    let rev_from = now - Duration::days(30);
                    let slice: Vec<ParsedCandle> = bars
                        .iter()
                        .filter(|b| b.timestamp_utc >= rev_from)
                        .cloned()
                        .collect();
                    rev_snapshots.push(build_revision_snapshot(
                        sym,
                        "H1",
                        &rev_from.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                        &now.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                        &slice,
                    ));

                    eprintln!("[PoC-05] {sym} H1: {} bars ({freq} reqs)", bars.len());
                    h1_by_sym.insert(sym.to_string(), bars);
                }
                depth_results.push(DepthProbeResult {
                    instrument: sym.to_string(),
                    timeframe: "H1".to_string(),
                    earliest_utc: earliest_h1.map(|d| d.to_rfc3339()),
                    latest_utc: latest,
                    probe_requests: probe_reqs,
                    estimated_full_history_requests: full_reqs.unwrap_or(0),
                    full_bars_fetched: full_bars,
                    full_fetch_requests: full_reqs,
                    bid_ask_separate: sep,
                    note,
                });

                // M15 & M1 earliest depth + 14-day quality sample
                for tf in ["M15", "M1"] {
                    let (earliest, probe_reqs, sep, note) =
                        find_earliest_candle(&client, sym, tf, now).await;
                    let est_reqs = earliest
                        .map(|e| {
                            let span_days = (now - e).num_days().max(1) as f64;
                            let trading_days = span_days * (5.0 / 7.0);
                            let bars_per_day = 86400.0 / (timeframe_seconds(tf) as f64);
                            ((trading_days * bars_per_day) / (max_candles as f64)).ceil() as usize
                        })
                        .unwrap_or(0);
                    let sample_days = if tf == "M1" { 7 } else { 30 };
                    let sample_start = now - Duration::days(sample_days);
                    let (sample_bars, sreqs, s_all) =
                        fetch_range_paginated(&client, sym, tf, sample_start, now, max_candles)
                            .await?;
                    save_json(
                        &cli.raw_dir.join(format!("{sym}_{tf}_sample.json")),
                        &sample_bars,
                    )?;
                    let latest = sample_bars.last().map(|b| b.timestamp_utc.to_rfc3339());
                    let q = analyze_quality(sym, tf, &sample_bars, s_all);
                    quality_summaries.push(q);
                    eprintln!(
                        "[PoC-05] {sym} {tf}: earliest={:?}, sample={} bars ({sreqs} reqs), est_full_reqs={est_reqs}",
                        earliest,
                        sample_bars.len()
                    );
                    depth_results.push(DepthProbeResult {
                        instrument: sym.to_string(),
                        timeframe: tf.to_string(),
                        earliest_utc: earliest.map(|d| d.to_rfc3339()),
                        latest_utc: latest,
                        probe_requests: probe_reqs,
                        estimated_full_history_requests: est_reqs,
                        full_bars_fetched: Some(sample_bars.len()),
                        full_fetch_requests: Some(sreqs),
                        bid_ask_separate: sep,
                        note: note.or_else(|| {
                            Some(format!("sample_window_days={sample_days}; full history estimated from earliest_utc"))
                        }),
                    });
                }
            }

            // Save run-1 revision snapshots (stored in data/poc05)
            save_json(&cli.raw_dir.join("revision_run1.json"), &rev_snapshots)?;

            // Compare H1 against Dukascopy validation JSON
            let duka_str = fs::read_to_string(&cli.dukascopy_json)?;
            let duka_json: serde_json::Value = serde_json::from_str(&duka_str)?;
            let comparison = compare_with_dukascopy(&duka_json, &h1_by_sym);

            let report = RestProbeReport {
                generated_at_utc: Utc::now().to_rfc3339(),
                key_format,
                access_point_host: ap,
                account,
                limits,
                snapshot_keys,
                total_instruments_count: inst_list.len(),
                majors_available: majors,
                conditions_snapshot_utc,
                conditions_by_major,
                history_depth: depth_results,
                quality_summaries,
                dukascopy_comparison: comparison,
            };
            save_json(&cli.results_dir.join("rest_probe_summary.json"), &report)?;
            eprintln!("[PoC-05] Saved rest_probe_summary.json successfully.");
        }

        Command::RevisionCheck => {
            let run1_path = cli.raw_dir.join("revision_run1.json");
            let run1_str = fs::read_to_string(&run1_path)?;
            let run1_snaps: Vec<RevisionSnapshot> = serde_json::from_str(&run1_str)?;
            let mut diffs: Vec<RevisionDiffReport> = Vec::new();

            for snap1 in &run1_snaps {
                let start = DateTime::parse_from_rfc3339(&snap1.from_utc)?.with_timezone(&Utc);
                let end = DateTime::parse_from_rfc3339(&snap1.to_utc)?.with_timezone(&Utc);
                let (bars2, reqs, _) = fetch_range_paginated(
                    &client,
                    &snap1.instrument,
                    &snap1.timeframe,
                    start,
                    end,
                    max_candles,
                )
                .await?;
                let snap2 = build_revision_snapshot(
                    &snap1.instrument,
                    &snap1.timeframe,
                    &snap1.from_utc,
                    &snap1.to_utc,
                    &bars2,
                );
                let diff = diff_revisions(snap1, &snap2);
                eprintln!(
                    "[PoC-05] Revision {} {}: elapsed={}s, common={}, unchanged={}, modified={} ({reqs} reqs)",
                    diff.instrument,
                    diff.timeframe,
                    diff.elapsed_seconds,
                    diff.common_bars,
                    diff.unchanged_bars,
                    diff.modified_bars
                );
                diffs.push(diff);
            }
            save_json(&cli.results_dir.join("revision_check_summary.json"), &diffs)?;
        }

        Command::WsProbe {
            duration_sec,
            test_reconnect,
        } => {
            let insts: Vec<String> = CORE_MAJORS.iter().map(|s| s.to_string()).collect();
            let summary = probe_ws_ticks(
                &ap,
                client.credentials(),
                &insts,
                duration_sec,
                test_reconnect,
            )
            .await?;
            save_json(&cli.results_dir.join("ws_probe_summary.json"), &summary)?;
            eprintln!(
                "[PoC-05] WS probe done: ticks={}, subprotocol={:?}, ack={}, reconnect_ok={}",
                summary.total_ticks,
                summary.negotiated_subprotocol,
                summary.ack_received,
                summary.reconnect_succeeded
            );
        }
        Command::StockCfdProbe { top_n, out_dir } => {
            let cfg = StockProbeConfig {
                results_dir: out_dir,
                raw_dir: cli.raw_dir.clone(),
                top_n,
            };
            run_stock_cfd_probe(&client, &cfg, &account, max_candles)
                .await
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
        }
        Command::StockRevisionCheck { out_dir } => {
            let cfg = StockProbeConfig {
                results_dir: out_dir,
                raw_dir: cli.raw_dir.clone(),
                top_n: 5,
            };
            run_stock_revision_check(&client, &cfg, max_candles)
                .await
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
        }
        Command::ConditionSmoke { instrument } => {
            let res = client.get_instrument_condition(&instrument).await;
            let (reqs, r429) = client.stats().await;
            match res {
                Ok(v) => eprintln!(
                    "[ConditionSmoke] {instrument} OK reqs={reqs} 429={r429}\n{}",
                    serde_json::to_string_pretty(&v).unwrap_or_default()
                ),
                Err(e) => {
                    eprintln!("[ConditionSmoke] {instrument} ERR {e} reqs={reqs} 429={r429}")
                }
            }
        }
        Command::CandleSmoke {
            instrument,
            timeframe,
            from,
            count,
        } => {
            let res = client
                .get_candles_from_count(&instrument, &timeframe, &from, count, "both")
                .await;
            let (reqs, r429) = client.stats().await;
            match res {
                Ok(v) => eprintln!(
                    "[CandleSmoke] {instrument} {timeframe} OK keys={:?} reqs={reqs} 429={r429}",
                    v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>())
                ),
                Err(e) => eprintln!(
                    "[CandleSmoke] {instrument} {timeframe} ERR {e} reqs={reqs} 429={r429}"
                ),
            }
        }
    }

    Ok(())
}
