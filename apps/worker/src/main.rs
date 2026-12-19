use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aiges_domain::{decimal_to_canonical_text, Clock, Decimal, JobType};
use aiges_saksi_stats::DEFAULT_HORIZON_BARS;
use aiges_storage::SqliteMarketStore;
use aiges_worker::clock::SystemClock;
use aiges_worker::instance_lock::LOCK_FILE_NAME;
use aiges_worker::runner::{
    self, IngestBeiParams, RunResearchBaselineParams, RunSaksiShadowParams,
    VerifyReproducibilityParams,
};
use clap::{Parser, Subcommand};
use rust_decimal_macros::dec;

#[derive(Debug, Parser)]
#[command(
    name = "aiges-worker",
    version,
    about = "AIGES engine host CLI (job runner, daemon, BEI ingestion, research/SAKSI baseline)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Ingest official BEI sample directory into SQLite and emit an auditable IntegrityReport.
    IngestBei {
        /// Directory containing official BEI sample files (e.g., research/p0-a/bei)
        #[arg(long)]
        dir: PathBuf,
        /// Destination SQLite database file
        #[arg(long)]
        db: PathBuf,
        /// Optional JSON output path for the full integrity + readback report
        #[arg(long)]
        report_out: Option<PathBuf>,
    },
    /// Runs BEI ingestion twice with distinct timestamps into two independent in-memory SQLite DBs
    /// and proves deterministic byte-level canonical digest reproducibility.
    VerifyReproducibility {
        /// Directory containing official BEI sample files
        #[arg(long)]
        dir: PathBuf,
    },
    /// Runs P0-B exploratory Research Baseline + 2-tier Risk Guard + IDX Event Gate on SQLite BEI data.
    RunResearchBaseline {
        /// Existing SQLite database populated by `ingest-bei`
        #[arg(long)]
        db: PathBuf,
        /// Close decision date (YYYY-MM-DD, e.g. 2021-02-05)
        #[arg(long)]
        date: String,
        /// Hypothetical portfolio equity in IDR (exploratory screening parameter)
        #[arg(long, default_value_t = dec!(100_000_000))]
        equity_idr: Decimal,
        /// Versioned master rules TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/master_rules.idx_exploratory_p0.toml")]
        rules_config: PathBuf,
        /// Versioned IDX cost model TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/cost_model.idx_exploratory_v0_2.toml")]
        cost_model_config: PathBuf,
        /// Versioned Market Profile specification TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/market_profile.idx_equity_v0_1.toml")]
        market_profile_config: PathBuf,
        /// Versioned Event Gate TOML config (shock thresholds; fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/event_gate.idx_exploratory_v0_1.toml")]
        event_gate_config: PathBuf,
    },
    /// Runs P0-C end-to-end Research -> Tier-1 Risk/Event -> SAKSI Shadow Simulation + Tier-2 Portfolio
    /// -> Append-Only Evidence Ledger + Golden Replay verification on SQLite BEI data.
    RunSaksiShadow {
        /// Existing SQLite database populated by `ingest-bei`
        #[arg(long)]
        db: PathBuf,
        /// First signal evaluation date (YYYY-MM-DD, e.g. 2021-01-18)
        #[arg(long)]
        start_date: String,
        /// Last signal evaluation date (YYYY-MM-DD, e.g. 2021-02-05)
        #[arg(long)]
        end_date: String,
        /// Hypothetical portfolio equity in IDR
        #[arg(long, default_value_t = dec!(100_000_000))]
        equity_idr: Decimal,
        /// Maximum active holding bars before timeout close
        #[arg(long, default_value_t = DEFAULT_HORIZON_BARS)]
        horizon_bars: u32,
        /// Versioned master rules TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/master_rules.idx_exploratory_p0.toml")]
        rules_config: PathBuf,
        /// Versioned IDX cost model TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/cost_model.idx_exploratory_v0_2.toml")]
        cost_model_config: PathBuf,
        /// Versioned Market Profile specification TOML config (fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/market_profile.idx_equity_v0_1.toml")]
        market_profile_config: PathBuf,
        /// Versioned Event Gate TOML config (shock thresholds; fail-closed on missing/invalid file)
        #[arg(long, default_value = "config/event_gate.idx_exploratory_v0_1.toml")]
        event_gate_config: PathBuf,
    },
    /// Runs the headless engine daemon: one instance per data directory (lock file),
    /// processes the priority-FIFO job queue until stopped cleanly (signal or stop file).
    Daemon {
        /// Engine data directory (holds the SQLite database, lock file, and stop file)
        #[arg(long)]
        data_dir: PathBuf,
        /// SQLite database file name inside the data directory
        #[arg(long, default_value = "aiges.sqlite")]
        db_file: String,
        /// Queue poll interval in milliseconds when idle
        #[arg(long, default_value_t = 100)]
        poll_ms: u64,
    },
    /// Requests a clean stop of the running daemon for a data directory (creates engine.stop).
    StopDaemon {
        /// Engine data directory used by the running daemon
        #[arg(long)]
        data_dir: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ERROR: {err}");
            ExitCode::FAILURE
        }
    }
}

fn path_string(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| format!("path '{}' is not valid UTF-8", path.display()))
}

fn run_cli_job_command(
    job_type: JobType,
    payload: serde_json::Value,
    input_refs: Vec<String>,
    db: Option<&Path>,
    report_out: Option<&Path>,
    clock: &dyn Clock,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut store = match db {
        Some(path) => SqliteMarketStore::open(path)?,
        None => SqliteMarketStore::open_in_memory()?,
    };
    let outcome = runner::run_cli_job(job_type, payload, input_refs, &mut store, clock)
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
    if let Some(out_path) = report_out {
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(out_path, &outcome.output_json)?;
    }
    println!("{}", outcome.output_json);
    Ok(())
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let clock = SystemClock;
    match cli.command {
        Commands::IngestBei {
            dir,
            db,
            report_out,
        } => {
            let params = IngestBeiParams {
                dir: path_string(&dir)?,
            };
            let payload = serde_json::to_value(&params)?;
            let input_refs = vec![format!("dir:{}", params.dir)];
            run_cli_job_command(
                JobType::IngestBei,
                payload,
                input_refs,
                Some(&db),
                report_out.as_deref(),
                &clock,
            )
        }
        Commands::VerifyReproducibility { dir } => {
            let params = VerifyReproducibilityParams {
                dir: path_string(&dir)?,
            };
            let payload = serde_json::to_value(&params)?;
            let input_refs = vec![format!("dir:{}", params.dir)];
            run_cli_job_command(
                JobType::VerifyReproducibility,
                payload,
                input_refs,
                None,
                None,
                &clock,
            )
        }
        Commands::RunResearchBaseline {
            db,
            date,
            equity_idr,
            rules_config,
            cost_model_config,
            market_profile_config,
            event_gate_config,
        } => {
            let params = RunResearchBaselineParams {
                date,
                equity_idr: decimal_to_canonical_text(&equity_idr),
                rules_config: path_string(&rules_config)?,
                cost_model_config: path_string(&cost_model_config)?,
                market_profile_config: path_string(&market_profile_config)?,
                event_gate_config: path_string(&event_gate_config)?,
            };
            let payload = serde_json::to_value(&params)?;
            let input_refs = vec![
                format!("db:{}", db.display()),
                format!("config:{}", params.rules_config),
                format!("config:{}", params.cost_model_config),
                format!("config:{}", params.market_profile_config),
                format!("config:{}", params.event_gate_config),
            ];
            run_cli_job_command(
                JobType::RunResearchBaseline,
                payload,
                input_refs,
                Some(&db),
                None,
                &clock,
            )
        }
        Commands::RunSaksiShadow {
            db,
            start_date,
            end_date,
            equity_idr,
            horizon_bars,
            rules_config,
            cost_model_config,
            market_profile_config,
            event_gate_config,
        } => {
            let params = RunSaksiShadowParams {
                start_date,
                end_date,
                equity_idr: decimal_to_canonical_text(&equity_idr),
                horizon_bars,
                rules_config: path_string(&rules_config)?,
                cost_model_config: path_string(&cost_model_config)?,
                market_profile_config: path_string(&market_profile_config)?,
                event_gate_config: path_string(&event_gate_config)?,
            };
            let payload = serde_json::to_value(&params)?;
            let input_refs = vec![
                format!("db:{}", db.display()),
                format!("config:{}", params.rules_config),
                format!("config:{}", params.cost_model_config),
                format!("config:{}", params.market_profile_config),
                format!("config:{}", params.event_gate_config),
            ];
            run_cli_job_command(
                JobType::RunSaksiShadow,
                payload,
                input_refs,
                Some(&db),
                None,
                &clock,
            )
        }
        Commands::Daemon {
            data_dir,
            db_file,
            poll_ms,
        } => aiges_worker::daemon::run_daemon(&data_dir, &db_file, poll_ms)
            .map_err(|e| -> Box<dyn std::error::Error> { e.into() }),
        Commands::StopDaemon { data_dir } => {
            let stop_file = aiges_worker::daemon::request_stop(&data_dir)
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            let lock_present = data_dir.join(LOCK_FILE_NAME).exists();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "stop_requested": true,
                    "stop_file": stop_file.display().to_string(),
                    "lock_present": lock_present,
                }))?
            );
            Ok(())
        }
    }
}
