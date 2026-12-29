//! P0B-11 (B-07) integration & end-to-end tests: proves team job admission, K-24 v2
//! idempotency, scope derivation, concurrent CLI processes, and legacy NULL `team_id`
//! rejection through the real `aiges-worker` binary and daemon.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aiges_data::{
    synthetic_decision_date, HistoricalRequest, SyntheticMarketDataAdapter, DEFAULT_SYNTHETIC_SEED,
};
use aiges_domain::{
    utc_from_text, AttemptOutcome, DataOriginClass, ErrorClass, JobAdmissionDecision, JobId,
    JobScope, JobStatus, JobType, NewJob, ADMISSION_REJECT_CONCURRENCY_LIMIT,
    ADMISSION_REJECT_INSTRUMENT, ADMISSION_REJECT_MARKET_CLASS, ADMISSION_REJECT_PERMISSION,
    ADMISSION_REJECT_TEAM_INACTIVE, ADMISSION_REJECT_TEAM_UNREGISTERED, ADMISSION_REJECT_VENUE,
};
use aiges_storage::{SqliteMarketStore, ADMISSION_REJECT_IDEMPOTENCY_CONFLICT};
use aiges_worker::fetch_for_research_saksi;
use aiges_worker::instance_lock::{is_held, is_ready_held};
use aiges_worker::runner::{
    BackfillProviderBarsParams, RunResearchBaselineParams, RunSaksiShadowParams,
};
use serde_json::Value;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_aiges-worker")
}

fn config_path(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("config")
        .join(name);
    std::fs::canonicalize(&path)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn research_params(date: &str, decision_time: &str) -> RunResearchBaselineParams {
    RunResearchBaselineParams {
        date: date.to_string(),
        decision_time: Some(decision_time.to_string()),
        equity_idr: "100000000".to_string(),
        rules_config: config_path("master_rules.idx_exploratory_p0.toml"),
        cost_model_config: config_path("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: config_path("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: config_path("event_gate.idx_exploratory_v0_1.toml"),
    }
}

fn build_synthetic_bei_source_store(db_path: &Path) {
    let adapter = SyntheticMarketDataAdapter::new(DEFAULT_SYNTHETIC_SEED);
    let mut batch = fetch_for_research_saksi(
        &adapter,
        &HistoricalRequest {
            source: "synthetic_fixture".to_string(),
            origin_class: DataOriginClass::SyntheticFixture,
            received_at: utc_from_text("2026-12-15T10:00:00Z").unwrap(),
        },
    )
    .unwrap();
    for bar in &mut batch.daily_bars {
        bar.source_product = "idx_equity_eod_professional".to_string();
    }
    let mut store = SqliteMarketStore::open(db_path).unwrap();
    store
        .persist_ingestion(
            &batch.provenance,
            &batch.artifacts,
            &batch.instruments,
            &batch.daily_bars,
            &batch.index_bars,
            &batch.corporate_actions,
            &batch.trading_states,
            &batch.quarantine,
        )
        .unwrap();
}

fn register_and_start_team(
    db: &Path,
    team_id: &str,
    market_class: &str,
    venue: &str,
    instrument: &str,
    permissions: &[&str],
    max_concurrent: u32,
) {
    let mut cmd = Command::new(bin());
    cmd.args(["team-register", "--db"]).arg(db).args([
        "--team-id",
        team_id,
        "--market-class",
        market_class,
        "--venue",
        venue,
        "--instrument",
        instrument,
        "--max-concurrent-jobs",
        &max_concurrent.to_string(),
    ]);
    for perm in permissions {
        cmd.args(["--permission", perm]);
    }
    let out = cmd.output().expect("team-register must run");
    assert!(
        out.status.success(),
        "team-register failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s = Command::new(bin())
        .args(["team-start", "--db"])
        .arg(db)
        .args(["--team-id", team_id])
        .output()
        .expect("team-start must run");
    assert!(
        s.status.success(),
        "team-start failed: {}",
        String::from_utf8_lossy(&s.stderr)
    );
}

fn wait_until_locked(data_dir: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if is_held(data_dir) && is_ready_held(data_dir) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Criterion 1: reproduction with `--team nobody-registered` (3x rejected, 0 jobs, 3 audit rows)
/// and without `--team` (fails mentioning `--team`, 0 jobs, 0 audit rows).
#[test]
fn cli_repro_unregistered_and_missing_team_are_rejected_and_audited() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("aiges.sqlite");
    let params_json =
        serde_json::to_string(&research_params("2021-02-05", "2021-02-05T09:00:00Z")).unwrap();

    // 1. Without --team: fails mentioning `--team`, 0 jobs, 0 audit rows.
    let no_team = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db_path)
        .args([
            "--job-type",
            "run_research_baseline",
            "--params-json",
            &params_json,
            "--input-ref",
            "db:empty",
            "--idempotency-key",
            "repro-no-team",
            "--requester",
            "nobody-registered",
        ])
        .output()
        .expect("submit-job must execute");
    assert!(
        !no_team.status.success(),
        "submit-job without --team must fail, stdout={}",
        String::from_utf8_lossy(&no_team.stdout)
    );
    let no_team_err = String::from_utf8_lossy(&no_team.stderr);
    assert!(
        no_team_err.contains("--team"),
        "error must mention --team, got: {no_team_err}"
    );
    assert!(
        !db_path.exists(),
        "missing --team must fail before touching or creating DB"
    );

    // 2. With --team nobody-registered (3x different keys): 3 rejected, 0 jobs, 3 audit rows.
    for i in 1..=3 {
        let out = Command::new(bin())
            .args(["submit-job", "--db"])
            .arg(&db_path)
            .args([
                "--job-type",
                "run_research_baseline",
                "--team",
                "nobody-registered",
                "--params-json",
                &params_json,
                "--input-ref",
                "db:empty",
                "--idempotency-key",
                &format!("repro-unreg-{i}"),
                "--requester",
                "nobody-registered",
            ])
            .output()
            .expect("submit-job must execute");
        assert!(
            !out.status.success(),
            "call {i} with unregistered team must fail"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(ADMISSION_REJECT_TEAM_UNREGISTERED),
            "call {i} must report team_not_registered, got: {stderr}"
        );
    }
    let store = SqliteMarketStore::open(&db_path).unwrap();
    assert_eq!(store.list_jobs().unwrap().len(), 0);
    let audit = store.load_job_admission_audit("nobody-registered").unwrap();
    assert_eq!(audit.len(), 3);
    assert!(audit.iter().all(|a| matches!(
        &a.decision,
        JobAdmissionDecision::Rejected { reason_code, .. }
            if reason_code == ADMISSION_REJECT_TEAM_UNREGISTERED
    )));
}

/// Criterion 2: paused, wrong market class, wrong venue, out-of-scope instrument, and missing
/// permission are rejected through CLI with the exact `reason_code` and audit entries.
#[test]
fn cli_rejects_paused_scope_mismatch_and_missing_permission_with_exact_reason_codes() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    let params_research =
        serde_json::to_string(&research_params("2021-02-05", "2021-02-05T09:00:00Z")).unwrap();
    let params_saksi = serde_json::to_string(&RunSaksiShadowParams {
        start_date: "2021-02-05".to_string(),
        end_date: "2021-02-05".to_string(),
        decision_time: Some("2021-02-05T09:00:00Z".to_string()),
        equity_idr: "100000000".to_string(),
        horizon_bars: 10,
        rules_config: config_path("master_rules.idx_exploratory_p0.toml"),
        cost_model_config: config_path("cost_model.idx_exploratory_v0_2.toml"),
        market_profile_config: config_path("market_profile.idx_equity_v0_1.toml"),
        event_gate_config: config_path("event_gate.idx_exploratory_v0_1.toml"),
    })
    .unwrap();

    register_and_start_team(&db, "t-paused", "equity", "IDX", "*", &["run_research"], 2);
    let stop = Command::new(bin())
        .args(["team-stop", "--db"])
        .arg(&db)
        .args(["--team-id", "t-paused"])
        .output()
        .unwrap();
    assert!(stop.status.success());

    register_and_start_team(&db, "t-forex", "forex", "IDX", "*", &["run_research"], 2);
    register_and_start_team(
        &db,
        "t-exness-venue",
        "equity",
        "EXNESS",
        "*",
        &["run_research"],
        2,
    );
    register_and_start_team(
        &db,
        "t-bbca-only",
        "equity",
        "IDX",
        "BBCA",
        &["run_research"],
        2,
    );
    register_and_start_team(
        &db,
        "t-no-saksi",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        2,
    );

    let cases = [
        (
            "run_research_baseline",
            &params_research,
            "t-paused",
            ADMISSION_REJECT_TEAM_INACTIVE,
        ),
        (
            "run_research_baseline",
            &params_research,
            "t-forex",
            ADMISSION_REJECT_MARKET_CLASS,
        ),
        (
            "run_research_baseline",
            &params_research,
            "t-exness-venue",
            ADMISSION_REJECT_VENUE,
        ),
        (
            "run_research_baseline",
            &params_research,
            "t-bbca-only",
            ADMISSION_REJECT_INSTRUMENT,
        ),
        (
            "run_saksi_shadow",
            &params_saksi,
            "t-no-saksi",
            ADMISSION_REJECT_PERMISSION,
        ),
    ];

    for (idx, (jt, params, team, expected_code)) in cases.iter().enumerate() {
        let out = Command::new(bin())
            .args(["submit-job", "--db"])
            .arg(&db)
            .args([
                "--job-type",
                jt,
                "--team",
                team,
                "--params-json",
                params,
                "--idempotency-key",
                &format!("c2-{idx}"),
            ])
            .output()
            .unwrap();
        assert!(!out.status.success(), "case {team} must fail");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_code),
            "case {team} expected {expected_code}, got: {stderr}"
        );
    }

    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(store.list_jobs().unwrap().len(), 0);
    for (_, _, team, expected_code) in cases {
        let audit = store.load_job_admission_audit(team).unwrap();
        assert_eq!(audit.len(), 1, "team {team} must have 1 audit row");
        assert!(matches!(
            &audit[0].decision,
            JobAdmissionDecision::Rejected { reason_code, .. } if reason_code == expected_code
        ));
    }
}

/// Criterion 3: two concurrent processes submitting to a team with `max_concurrent_jobs = 1`
/// admit exactly one job and reject the other with `max_concurrent_jobs_exceeded`.
#[test]
fn cli_two_processes_concurrent_submit_respects_team_limit_one() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    // Pre-migrate DB and activate team with limit 1.
    register_and_start_team(&db, "t-limit-1", "equity", "IDX", "*", &["run_research"], 1);
    let params_json =
        serde_json::to_string(&research_params("2021-02-05", "2021-02-05T09:00:00Z")).unwrap();

    let c1 = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "t-limit-1",
            "--params-json",
            &params_json,
            "--idempotency-key",
            "conc-limit-1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let c2 = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "t-limit-1",
            "--params-json",
            &params_json,
            "--idempotency-key",
            "conc-limit-2",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let o1 = c1.wait_with_output().unwrap();
    let o2 = c2.wait_with_output().unwrap();
    let ok_count = usize::from(o1.status.success()) + usize::from(o2.status.success());
    assert_eq!(
        ok_count,
        1,
        "exactly one process must succeed; o1={:?} err1={} o2={:?} err2={}",
        o1.status,
        String::from_utf8_lossy(&o1.stderr),
        o2.status,
        String::from_utf8_lossy(&o2.stderr)
    );
    let loser_err = if o1.status.success() {
        String::from_utf8_lossy(&o2.stderr)
    } else {
        String::from_utf8_lossy(&o1.stderr)
    };
    assert!(
        loser_err.contains(ADMISSION_REJECT_CONCURRENCY_LIMIT),
        "loser must fail with {ADMISSION_REJECT_CONCURRENCY_LIMIT}, got: {loser_err}"
    );

    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(store.list_jobs().unwrap().len(), 1);
    let audits = store.load_job_admission_audit("t-limit-1").unwrap();
    assert_eq!(audits.len(), 2);
}

/// Criteria 4 & 7 (catches M9, M15, M16): same key + same team returns existing job without new
/// audit; same key + different active team returns `IdempotencyConflict` with 1 rejected audit.
#[test]
fn cli_same_key_two_active_teams_conflicts_while_same_team_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    register_and_start_team(
        &db,
        "team-alpha",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        3,
    );
    register_and_start_team(&db, "team-beta", "equity", "IDX", "*", &["run_research"], 3);
    let params_json =
        serde_json::to_string(&research_params("2021-02-05", "2021-02-05T09:00:00Z")).unwrap();

    let first = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "team-alpha",
            "--params-json",
            &params_json,
            "--input-ref",
            "db:1",
            "--idempotency-key",
            "shared-cli-key",
        ])
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_json: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_json["created"], true);
    assert_eq!(first_json["team_id"], "team-alpha");

    // Same team + same key + same payload/inputs -> existing job, NO new audit row.
    let retry = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "team-alpha",
            "--params-json",
            &params_json,
            "--input-ref",
            "db:1",
            "--idempotency-key",
            "shared-cli-key",
            "--requester",
            "different-operator",
        ])
        .output()
        .unwrap();
    assert!(retry.status.success());
    let retry_json: Value = serde_json::from_slice(&retry.stdout).unwrap();
    assert_eq!(retry_json["created"], false);
    assert_eq!(retry_json["job_id"], first_json["job_id"]);

    // Different active team + same key -> IdempotencyConflict + 1 rejected audit row for team-beta.
    let conflict = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "team-beta",
            "--params-json",
            &params_json,
            "--input-ref",
            "db:1",
            "--idempotency-key",
            "shared-cli-key",
        ])
        .output()
        .unwrap();
    assert!(
        !conflict.status.success(),
        "same key with different --team must fail"
    );
    let conflict_err = String::from_utf8_lossy(&conflict.stderr);
    assert!(
        conflict_err.contains("idempotency conflict"),
        "expected idempotency conflict, got: {conflict_err}"
    );

    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(store.list_jobs().unwrap().len(), 1);
    assert_eq!(
        store.load_job_admission_audit("team-alpha").unwrap().len(),
        1
    );
    let beta_audit = store.load_job_admission_audit("team-beta").unwrap();
    assert_eq!(beta_audit.len(), 1);
    assert!(matches!(
        &beta_audit[0].decision,
        JobAdmissionDecision::Rejected { reason_code, .. }
            if reason_code == ADMISSION_REJECT_IDEMPOTENCY_CONFLICT
    ));
}

/// Criterion 10: two concurrent CLI processes sending the same key (same content -> both succeed
/// with same `job_id`, 1 job; different content -> 1 succeeds, 1 gets `IdempotencyConflict`),
/// for both `submit_job` (non-research) and `submit_research_job` (research).
#[test]
fn cli_two_processes_concurrent_same_key_same_and_different_content() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    register_and_start_team(&db, "t-conc-a", "equity", "IDX", "*", &["run_research"], 4);
    register_and_start_team(&db, "t-conc-b", "equity", "IDX", "*", &["run_research"], 4);

    // 1. Non-research same key, same content.
    let spawn_nonres = |key: &str, dir_arg: &str| {
        Command::new(bin())
            .args(["submit-job", "--db"])
            .arg(&db)
            .args([
                "--job-type",
                "verify_reproducibility",
                "--params-json",
                &format!(r#"{{"dir":"{dir_arg}"}}"#),
                "--idempotency-key",
                key,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let (p1, p2) = (
        spawn_nonres("k-nr-same", "same"),
        spawn_nonres("k-nr-same", "same"),
    );
    let (o1, o2) = (
        p1.wait_with_output().unwrap(),
        p2.wait_with_output().unwrap(),
    );
    assert!(
        o1.status.success(),
        "{}",
        String::from_utf8_lossy(&o1.stderr)
    );
    assert!(
        o2.status.success(),
        "{}",
        String::from_utf8_lossy(&o2.stderr)
    );
    let j1: Value = serde_json::from_slice(&o1.stdout).unwrap();
    let j2: Value = serde_json::from_slice(&o2.stdout).unwrap();
    assert_eq!(j1["job_id"], j2["job_id"]);

    // 2. Non-research same key, different content.
    let (p1, p2) = (
        spawn_nonres("k-nr-diff", "one"),
        spawn_nonres("k-nr-diff", "two"),
    );
    let (o1, o2) = (
        p1.wait_with_output().unwrap(),
        p2.wait_with_output().unwrap(),
    );
    assert_eq!(
        usize::from(o1.status.success()) + usize::from(o2.status.success()),
        1
    );
    let err_nr = if o1.status.success() {
        String::from_utf8_lossy(&o2.stderr)
    } else {
        String::from_utf8_lossy(&o1.stderr)
    };
    assert!(err_nr.contains("idempotency conflict"), "{err_nr}");

    // 3. Research same key, same content.
    let params_json =
        serde_json::to_string(&research_params("2021-02-05", "2021-02-05T09:00:00Z")).unwrap();
    let spawn_res = |key: &str, team: &str| {
        Command::new(bin())
            .args(["submit-job", "--db"])
            .arg(&db)
            .args([
                "--job-type",
                "run_research_baseline",
                "--team",
                team,
                "--params-json",
                &params_json,
                "--idempotency-key",
                key,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let (p1, p2) = (
        spawn_res("k-res-same", "t-conc-a"),
        spawn_res("k-res-same", "t-conc-a"),
    );
    let (o1, o2) = (
        p1.wait_with_output().unwrap(),
        p2.wait_with_output().unwrap(),
    );
    assert!(
        o1.status.success(),
        "{}",
        String::from_utf8_lossy(&o1.stderr)
    );
    assert!(
        o2.status.success(),
        "{}",
        String::from_utf8_lossy(&o2.stderr)
    );
    let j1: Value = serde_json::from_slice(&o1.stdout).unwrap();
    let j2: Value = serde_json::from_slice(&o2.stdout).unwrap();
    assert_eq!(j1["job_id"], j2["job_id"]);

    // 4. Research same key, different team.
    let (p1, p2) = (
        spawn_res("k-res-diff", "t-conc-a"),
        spawn_res("k-res-diff", "t-conc-b"),
    );
    let (o1, o2) = (
        p1.wait_with_output().unwrap(),
        p2.wait_with_output().unwrap(),
    );
    assert_eq!(
        usize::from(o1.status.success()) + usize::from(o2.status.success()),
        1
    );
    let err_res = if o1.status.success() {
        String::from_utf8_lossy(&o2.stderr)
    } else {
        String::from_utf8_lossy(&o1.stderr)
    };
    assert!(err_res.contains("idempotency conflict"), "{err_res}");

    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(store.list_jobs().unwrap().len(), 4);
}

/// Criteria 5 & 14 (catches M18): `scope.market` and `scope.instruments` derivation for BEI,
/// Binance, and Exness symbols; `--team` is rejected on non-research jobs.
#[test]
fn cli_submit_job_derives_scope_market_and_instruments_and_rejects_team_on_non_research() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");

    // Non-research job with --team must be rejected.
    for (jt, params) in [
        ("ingest_bei", r#"{"dir":"x"}"#),
        ("verify_reproducibility", r#"{"dir":"x"}"#),
        (
            "backfill_provider_bars",
            r#"{"provider":"exness","instrument":"EURUSD","timeframe":"H1","from":"2026-12-01T00:00:00Z","to":"2026-12-02T00:00:00Z"}"#,
        ),
    ] {
        let out = Command::new(bin())
            .args(["submit-job", "--db"])
            .arg(&db)
            .args([
                "--job-type",
                jt,
                "--team",
                "some-team",
                "--params-json",
                params,
                "--idempotency-key",
                &format!("bad-team-{jt}"),
            ])
            .output()
            .unwrap();
        assert!(!out.status.success(), "--team must be rejected for {jt}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("--team"), "{stderr}");
    }

    let backfill_json = |provider: &str, instrument: &str| {
        serde_json::to_string(&BackfillProviderBarsParams {
            provider: provider.to_string(),
            instrument: instrument.to_string(),
            timeframe: "H1".to_string(),
            from: "2026-12-01T00:00:00Z".to_string(),
            to: "2026-12-02T00:00:00Z".to_string(),
            count_per_page: 100,
            calendar_config_path: None,
        })
        .unwrap()
    };

    let cases: Vec<(&str, String, &str, Vec<&str>)> = vec![
        (
            "backfill_provider_bars",
            backfill_json("exness", "EURUSD"),
            "forex",
            vec!["EURUSD"],
        ),
        (
            "backfill_provider_bars",
            backfill_json("exness", "EURGBP"),
            "forex",
            vec!["EURGBP"],
        ),
        (
            "backfill_provider_bars",
            backfill_json("exness", "BTCUSD"),
            "crypto",
            vec!["BTCUSD"],
        ),
        (
            "backfill_provider_bars",
            backfill_json("binance", "BTCUSDT"),
            "crypto",
            vec!["BTCUSDT"],
        ),
        (
            "backfill_provider_bars",
            backfill_json("exness", "XAUUSD"),
            "unclassified",
            vec!["XAUUSD"],
        ),
        (
            "backfill_provider_bars",
            backfill_json("exness", "SOLUSD"),
            "unclassified",
            vec!["SOLUSD"],
        ),
        (
            "ingest_bei",
            r#"{"dir":"d"}"#.to_string(),
            "idx_equity",
            vec![],
        ),
        (
            "verify_reproducibility",
            r#"{"dir":"d"}"#.to_string(),
            "idx_equity",
            vec![],
        ),
    ];

    for (idx, (jt, params, expected_market, expected_insts)) in cases.iter().enumerate() {
        let out = Command::new(bin())
            .args(["submit-job", "--db"])
            .arg(&db)
            .args([
                "--job-type",
                jt,
                "--params-json",
                params,
                "--idempotency-key",
                &format!("scope-case-{idx}"),
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "case {idx} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let resp: Value = serde_json::from_slice(&out.stdout).unwrap();
        let job_id = JobId::new(resp["job_id"].as_str().unwrap()).unwrap();
        let store = SqliteMarketStore::open(&db).unwrap();
        let stored = store.get_job(&job_id).unwrap().unwrap();
        assert_eq!(stored.scope.market, *expected_market, "case {idx}");
        assert_eq!(
            stored.scope.instruments,
            expected_insts
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
            "case {idx}"
        );
        assert_eq!(stored.scope.team, "research");
        assert_eq!(stored.team_id, None);
    }
}

/// Criterion 12: real binary path — active `*` team -> `submit-job` -> job has `team_id` + 1
/// `admitted` audit row -> daemon finishes `SUCCEEDED` with expected synthetic result numbers;
/// direct `run-research-baseline` & `run-saksi-shadow` also enforce admission and match numbers.
#[test]
fn cli_full_daemon_and_direct_research_commands_enforce_gate_and_match_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    build_synthetic_bei_source_store(&db);
    let date = synthetic_decision_date().to_string();
    let decision_time = "2026-12-18T00:00:00Z";

    // Register active wildcard team with both RunResearch and EvaluateSaksi.
    register_and_start_team(
        &db,
        "idx-wild-team",
        "equity",
        "IDX",
        "*",
        &["run_research", "evaluate_saksi"],
        4,
    );

    // 1. Direct CLI `run-research-baseline` with unregistered team -> rejected with audit.
    let unreg_res = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "unreg-direct",
        ])
        .output()
        .unwrap();
    assert!(!unreg_res.status.success());
    assert!(String::from_utf8_lossy(&unreg_res.stderr).contains(ADMISSION_REJECT_TEAM_UNREGISTERED));

    // Direct CLI `run-research-baseline` with active team -> succeeds with expected numbers.
    let ok_res = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-wild-team",
        ])
        .output()
        .unwrap();
    assert!(
        ok_res.status.success(),
        "run-research-baseline failed: {}",
        String::from_utf8_lossy(&ok_res.stderr)
    );
    let direct_research: Value = serde_json::from_slice(&ok_res.stdout).unwrap();
    assert_eq!(direct_research["instruments_evaluated"], 5);
    assert_eq!(
        direct_research["counts_by_research_decision"]["SIGNAL_CANDIDATE"],
        3
    );

    // 2. Direct CLI `run-saksi-shadow` with unregistered team -> rejected; active team -> exact counts.
    let unreg_saksi = Command::new(bin())
        .args(["run-saksi-shadow", "--db"])
        .arg(&db)
        .args([
            "--start-date",
            &date,
            "--end-date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "unreg-saksi",
        ])
        .output()
        .unwrap();
    assert!(!unreg_saksi.status.success());
    assert!(
        String::from_utf8_lossy(&unreg_saksi.stderr).contains(ADMISSION_REJECT_TEAM_UNREGISTERED)
    );

    let ok_saksi = Command::new(bin())
        .args(["run-saksi-shadow", "--db"])
        .arg(&db)
        .args([
            "--start-date",
            &date,
            "--end-date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-wild-team",
        ])
        .output()
        .unwrap();
    assert!(
        ok_saksi.status.success(),
        "run-saksi-shadow failed: {}",
        String::from_utf8_lossy(&ok_saksi.stderr)
    );
    let direct_saksi: Value = serde_json::from_slice(&ok_saksi.stdout).unwrap();
    assert_eq!(
        direct_saksi["saksi_report"]["primary_signal_quality_cohort"]["candidates_total"],
        3
    );
    assert_eq!(
        direct_saksi["saksi_report"]["primary_signal_quality_cohort"]["filled_trades"],
        2
    );
    assert_eq!(direct_saksi["evidence_ledger_rows_persisted"], 6);
    assert_eq!(direct_saksi["golden_replay_exact_match"], true);

    // 3. Submit via `submit-job` -> real `daemon` executes it and produces identical findings.
    let audit_before = SqliteMarketStore::open(&db)
        .unwrap()
        .load_job_admission_audit("idx-wild-team")
        .unwrap()
        .len();
    let params_json = serde_json::to_string(&research_params(&date, decision_time)).unwrap();
    let sub = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "idx-wild-team",
            "--params-json",
            &params_json,
            "--input-ref",
            "db:synthetic",
            "--idempotency-key",
            "daemon-e2e-research",
        ])
        .output()
        .unwrap();
    assert!(
        sub.status.success(),
        "{}",
        String::from_utf8_lossy(&sub.stderr)
    );
    let sub_json: Value = serde_json::from_slice(&sub.stdout).unwrap();
    assert_eq!(sub_json["team_id"], "idx-wild-team");
    let job_id = JobId::new(sub_json["job_id"].as_str().unwrap()).unwrap();
    let audit_after = SqliteMarketStore::open(&db)
        .unwrap()
        .load_job_admission_audit("idx-wild-team")
        .unwrap();
    assert_eq!(audit_after.len(), audit_before + 1);
    assert_eq!(
        audit_after.last().unwrap().decision,
        JobAdmissionDecision::Admitted
    );

    let mut daemon = Command::new(bin())
        .args(["daemon", "--data-dir"])
        .arg(dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_until_locked(dir.path(), Duration::from_secs(30)));

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut finished = None;
    while Instant::now() < deadline {
        if let Ok(store) = SqliteMarketStore::open(&db) {
            if let Some(j) = store.get_job(&job_id).unwrap() {
                if j.status.is_terminal() {
                    finished = Some(j);
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let finished = finished.expect("daemon must finish admitted research job");
    assert_eq!(finished.status, JobStatus::Succeeded);
    assert_eq!(finished.team_id.as_deref(), Some("idx-wild-team"));

    let status_out = Command::new(bin())
        .args(["job-status", "--db"])
        .arg(&db)
        .args(["--job-id", job_id.as_str()])
        .output()
        .unwrap();
    assert!(status_out.status.success());
    let status_json: Value = serde_json::from_slice(&status_out.stdout).unwrap();
    assert_eq!(status_json["job"]["status"], "SUCCEEDED");
    assert_eq!(status_json["job"]["team_id"], "idx-wild-team");
    let findings = status_json["reports"][0]["findings"].as_array().unwrap();
    assert!(
        findings.iter().any(|f| f == "instruments_evaluated=5"),
        "daemon findings must match direct run numbers: {findings:?}"
    );
    assert!(
        findings.iter().any(|f| f == "persisted_in_sqlite=5"),
        "daemon findings must match persisted_in_sqlite=5: {findings:?}"
    );
    assert!(
        findings.iter().any(|f| {
            f == r#"counts_by_research_decision={"ABSTAIN_INSUFFICIENT_DATA":2,"SIGNAL_CANDIDATE":3}"#
        }),
        "daemon findings must match SIGNAL_CANDIDATE=3: {findings:?}"
    );
    assert!(
        findings.iter().any(|f| f == "eligible_for_saksi_primary=3"),
        "daemon findings must match eligible_for_saksi_primary=3: {findings:?}"
    );

    let stop = Command::new(bin())
        .args(["stop-daemon", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(stop.status.success());
    assert!(daemon.wait().unwrap().success());
}

/// Criterion 13 via real binary daemon: pre-0010 queued research job (`team_id IS NULL`) is
/// terminated as `FAILED` (`FAILED_PERMANENT`, `job_not_admitted`) without being executed.
#[test]
fn real_daemon_terminates_legacy_pre_0010_research_job_without_executing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    let now = utc_from_text("2026-12-20T00:00:00Z").unwrap();
    let legacy = NewJob {
        job_type: JobType::RunResearchBaseline,
        scope: JobScope {
            market: "idx_equity".to_string(),
            instruments: vec![],
            team: "research".to_string(),
            role: "legacy".to_string(),
            priority: 0,
            priority_reason: "legacy pre-0010".to_string(),
            requester: "legacy-cli".to_string(),
        },
        input_refs: vec!["db:legacy".to_string()],
        idempotency_key: "real-daemon-legacy-null-team".to_string(),
        // Invalid payload JSON on purpose: if the daemon ever tried to execute it, the error
        // would be a payload parse error instead of `job_not_admitted`.
        payload: serde_json::json!({"bogus": true}),
        scheduled_at: None,
        deadline: None,
        timeout_seconds: 60,
        max_attempts: 3,
    };
    let legacy_id =
        SqliteMarketStore::seed_pre_0010_database_with_legacy_job(&db, &legacy, now).unwrap();

    let mut daemon = Command::new(bin())
        .args(["daemon", "--data-dir"])
        .arg(dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_until_locked(dir.path(), Duration::from_secs(30)));

    let deadline = Instant::now() + Duration::from_secs(30);
    let mut finished = None;
    while Instant::now() < deadline {
        if let Ok(store) = SqliteMarketStore::open(&db) {
            if let Some(j) = store.get_job(&legacy_id).unwrap() {
                if j.status.is_terminal() {
                    finished = Some(j);
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let finished = finished.expect("daemon must terminate legacy unadmitted research job");
    assert_eq!(finished.status, JobStatus::Failed);
    assert_eq!(finished.team_id, None);
    assert_eq!(finished.error_class, Some(ErrorClass::Permanent));
    assert!(
        finished
            .error_message
            .as_deref()
            .unwrap_or("")
            .contains("job_not_admitted"),
        "expected job_not_admitted, got {:?}",
        finished.error_message
    );
    let attempts = SqliteMarketStore::open(&db)
        .unwrap()
        .load_job_attempts(&legacy_id)
        .unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].outcome, Some(AttemptOutcome::FailedPermanent));

    let stop = Command::new(bin())
        .args(["stop-daemon", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(stop.status.success());
    assert!(daemon.wait().unwrap().success());
}

fn seed_research_job(
    db: &Path,
    team_id: &str,
    idempotency_key: &str,
    scheduled_at: Option<chrono::DateTime<chrono::Utc>>,
    claim_to_running: bool,
) -> JobId {
    let mut store = SqliteMarketStore::open(db).unwrap();
    let now = utc_from_text("2026-12-20T10:00:00Z").unwrap();
    let date = synthetic_decision_date().to_string();
    let params = research_params(&date, "2026-12-18T00:00:00Z");
    let new_job = NewJob {
        job_type: JobType::RunResearchBaseline,
        scope: JobScope {
            market: "idx_equity".to_string(),
            instruments: vec!["*".to_string()],
            team: team_id.to_string(),
            role: "research-baseline".to_string(),
            priority: 0,
            priority_reason: "seeded for P0B-11-A1 test".to_string(),
            requester: "cli:owner".to_string(),
        },
        input_refs: vec![format!("db:{}", db.display())],
        idempotency_key: idempotency_key.to_string(),
        payload: serde_json::to_value(&params).unwrap(),
        scheduled_at,
        deadline: None,
        timeout_seconds: 3600,
        max_attempts: 1,
    };
    let job_id = match store
        .submit_research_job(
            &new_job,
            team_id,
            aiges_domain::MarketClass::Equity,
            "IDX",
            aiges_domain::InvocationMode::DirectUser,
            now,
        )
        .unwrap()
    {
        aiges_storage::ResearchJobSubmitOutcome::Admitted(sub) => sub.job.job_id,
        other => panic!("expected seeded job admitted, got {other:?}"),
    };
    if claim_to_running {
        store.claim_job(&job_id, now).unwrap().unwrap();
    }
    job_id
}

/// P0B-11-A1: crashed CLI research jobs left in RUNNING or QUEUED must not permanently consume
/// a team's `max_concurrent_jobs` quota; subsequent `run-research-baseline` via real binary must
/// recover leftover RUNNING jobs and cancel leftover `"cli-"` QUEUED jobs before submitting.
#[test]
fn cli_research_recovers_interrupted_cli_running_and_queued_jobs_via_real_binary() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    build_synthetic_bei_source_store(&db);
    let date = synthetic_decision_date().to_string();
    let decision_time = "2026-12-18T00:00:00Z";

    register_and_start_team(
        &db,
        "idx-cap-one",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        1,
    );

    // (a) Leftover crashed CLI job in RUNNING state occupying the sole slot (1/1).
    let stale_running_id = seed_research_job(
        &db,
        "idx-cap-one",
        "cli-run_research_baseline-crashed-running",
        None,
        true,
    );
    assert_eq!(
        SqliteMarketStore::open(&db)
            .unwrap()
            .get_job(&stale_running_id)
            .unwrap()
            .unwrap()
            .status,
        JobStatus::Running
    );

    let after_running = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-cap-one",
        ])
        .output()
        .unwrap();
    assert!(
        after_running.status.success(),
        "run-research-baseline must succeed after recovering stale CLI RUNNING job: {}",
        String::from_utf8_lossy(&after_running.stderr)
    );
    let res_a: Value = serde_json::from_slice(&after_running.stdout).unwrap();
    assert_eq!(res_a["instruments_evaluated"], 5);
    assert_eq!(res_a["counts_by_research_decision"]["SIGNAL_CANDIDATE"], 3);
    assert_eq!(
        SqliteMarketStore::open(&db)
            .unwrap()
            .get_job(&stale_running_id)
            .unwrap()
            .unwrap()
            .status,
        JobStatus::TimedOut,
        "stale CLI RUNNING job (max_attempts=1) must be recovered to TIMED_OUT"
    );

    // (b) Leftover crashed CLI job in QUEUED state occupying the sole slot (1/1).
    let stale_queued_id = seed_research_job(
        &db,
        "idx-cap-one",
        "cli-run_research_baseline-crashed-queued",
        None,
        false,
    );
    assert_eq!(
        SqliteMarketStore::open(&db)
            .unwrap()
            .get_job(&stale_queued_id)
            .unwrap()
            .unwrap()
            .status,
        JobStatus::Queued
    );

    let after_queued = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-cap-one",
        ])
        .output()
        .unwrap();
    assert!(
        after_queued.status.success(),
        "run-research-baseline must succeed after cancelling stale CLI QUEUED job: {}",
        String::from_utf8_lossy(&after_queued.stderr)
    );
    let res_b: Value = serde_json::from_slice(&after_queued.stdout).unwrap();
    assert_eq!(res_b["instruments_evaluated"], 5);
    assert_eq!(res_b["counts_by_research_decision"]["SIGNAL_CANDIDATE"], 3);
    assert_eq!(
        SqliteMarketStore::open(&db)
            .unwrap()
            .get_job(&stale_queued_id)
            .unwrap()
            .unwrap()
            .status,
        JobStatus::Cancelled,
        "stale CLI QUEUED job must be cancelled to free team quota"
    );
}

/// P0B-11-A1: QUEUED jobs created via `submit-job` (non-`"cli-"` keys) must NEVER be cancelled by
/// CLI research recovery, and must continue to count toward team concurrency limits.
#[test]
fn cli_research_does_not_cancel_submit_job_queued_jobs() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    build_synthetic_bei_source_store(&db);
    let date = synthetic_decision_date().to_string();
    let decision_time = "2026-12-18T00:00:00Z";
    let params_json = serde_json::to_string(&research_params(&date, decision_time)).unwrap();

    register_and_start_team(&db, "idx-cap2", "equity", "IDX", "*", &["run_research"], 2);
    register_and_start_team(&db, "idx-cap1", "equity", "IDX", "*", &["run_research"], 1);

    // Operator submit-job QUEUED jobs (non-"cli-" keys).
    let sub_cap2 = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "idx-cap2",
            "--params-json",
            &params_json,
            "--idempotency-key",
            "op-queued-cap2",
        ])
        .output()
        .unwrap();
    assert!(sub_cap2.status.success());
    let op_cap2_id = JobId::new(
        serde_json::from_slice::<Value>(&sub_cap2.stdout).unwrap()["job_id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();

    let sub_cap1 = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "idx-cap1",
            "--params-json",
            &params_json,
            "--idempotency-key",
            "op-queued-cap1",
        ])
        .output()
        .unwrap();
    assert!(sub_cap1.status.success());
    let op_cap1_id = JobId::new(
        serde_json::from_slice::<Value>(&sub_cap1.stdout).unwrap()["job_id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();

    let sub_nonres = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "verify_reproducibility",
            "--params-json",
            r#"{"dir":"d"}"#,
            "--idempotency-key",
            "op-queued-nonres",
        ])
        .output()
        .unwrap();
    assert!(sub_nonres.status.success());
    let op_nonres_id = JobId::new(
        serde_json::from_slice::<Value>(&sub_nonres.stdout).unwrap()["job_id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();

    // Also add 1 stale CLI QUEUED job on idx-cap2 (so idx-cap2 is at 2/2: 1 op + 1 cli).
    let stale_cli_id = seed_research_job(
        &db,
        "idx-cap2",
        "cli-run_research_baseline-stale-cap2",
        None,
        false,
    );

    // Running CLI research on idx-cap2 cancels ONLY the cli- job and succeeds, leaving all
    // submit-job QUEUED rows untouched.
    let run_cap2 = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-cap2",
        ])
        .output()
        .unwrap();
    assert!(
        run_cap2.status.success(),
        "run-research-baseline on idx-cap2 must succeed after cancelling stale cli- job: {}",
        String::from_utf8_lossy(&run_cap2.stderr)
    );

    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(
        store.get_job(&stale_cli_id).unwrap().unwrap().status,
        JobStatus::Cancelled
    );
    assert_eq!(
        store.get_job(&op_cap2_id).unwrap().unwrap().status,
        JobStatus::Queued,
        "submit-job QUEUED row on same team must NOT be cancelled"
    );
    assert_eq!(
        store.get_job(&op_cap1_id).unwrap().unwrap().status,
        JobStatus::Queued,
        "submit-job QUEUED row on other team must NOT be cancelled"
    );
    assert_eq!(
        store.get_job(&op_nonres_id).unwrap().unwrap().status,
        JobStatus::Queued,
        "non-research submit-job QUEUED row must NOT be cancelled"
    );

    // Running CLI research on idx-cap1 must still be rejected because its submit-job QUEUED row
    // was NOT cancelled and still occupies 1/1 slot.
    let run_cap1 = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-cap1",
        ])
        .output()
        .unwrap();
    assert!(
        !run_cap1.status.success(),
        "idx-cap1 with live submit-job QUEUED must reject CLI research"
    );
    let err_cap1 = String::from_utf8_lossy(&run_cap1.stderr);
    assert!(
        err_cap1.contains(ADMISSION_REJECT_CONCURRENCY_LIMIT),
        "expected {ADMISSION_REJECT_CONCURRENCY_LIMIT}, got: {err_cap1}"
    );
    assert_eq!(
        SqliteMarketStore::open(&db)
            .unwrap()
            .get_job(&op_cap1_id)
            .unwrap()
            .unwrap()
            .status,
        JobStatus::Queued
    );
}

/// P0B-11-A1: while the daemon holds the InstanceLock, a CLI research invocation must fail before
/// modifying or cancelling any job in the database.
#[test]
fn cli_research_does_not_modify_any_job_when_daemon_holds_lock() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    build_synthetic_bei_source_store(&db);
    let date = synthetic_decision_date().to_string();
    let decision_time = "2026-12-18T00:00:00Z";

    register_and_start_team(
        &db,
        "idx-locked",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        2,
    );

    // Seed a future-scheduled cli- QUEUED job so the running daemon leaves it QUEUED.
    let future_ts = Some(utc_from_text("2099-01-01T00:00:00Z").unwrap());
    let cli_future_id = seed_research_job(
        &db,
        "idx-locked",
        "cli-run_research_baseline-under-daemon-lock",
        future_ts,
        false,
    );

    let mut daemon = Command::new(bin())
        .args(["daemon", "--data-dir"])
        .arg(dir.path())
        .args(["--poll-ms", "50"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(wait_until_locked(dir.path(), Duration::from_secs(30)));

    let blocked = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &config_path("market_profile.idx_equity_v0_1.toml"),
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-locked",
        ])
        .output()
        .unwrap();
    assert!(
        !blocked.status.success(),
        "run-research-baseline must fail when daemon holds InstanceLock"
    );
    let stderr = String::from_utf8_lossy(&blocked.stderr);
    assert!(
        stderr.contains("submit-job") || stderr.contains("lock"),
        "expected lock error, got: {stderr}"
    );

    // No job may have been modified or cancelled.
    assert_eq!(
        SqliteMarketStore::open(&db)
            .unwrap()
            .get_job(&cli_future_id)
            .unwrap()
            .unwrap()
            .status,
        JobStatus::Queued,
        "CLI invocation blocked by daemon lock must not cancel or modify any job"
    );

    let stop = Command::new(bin())
        .args(["stop-daemon", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(stop.status.success());
    assert!(daemon.wait().unwrap().success());
}

/// P0B-11-A3: `resolve_research_market_class` must read and validate the configured Market
/// Profile TOML rather than hardcoding `Ok(MarketClass::Equity)` — a temporary profile with
/// `market_class = "forex"` must fail closed in the config loader (0 jobs admitted), while
/// `market_class_out_of_scope` is verified via forex team vs equity profile in
/// `cli_rejects_paused_scope_mismatch_and_missing_permission_with_exact_reason_codes`.
#[test]
fn cli_admission_reads_market_class_from_profile_config_and_rejects_mismatch() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("aiges.sqlite");
    build_synthetic_bei_source_store(&db);
    let date = synthetic_decision_date().to_string();
    let decision_time = "2026-12-18T00:00:00Z";

    // Create a temporary Market Profile TOML with market_class = "forex".
    let forex_profile_path = dir.path().join("market_profile.temp_forex.toml");
    let equity_toml =
        std::fs::read_to_string(config_path("market_profile.idx_equity_v0_1.toml")).unwrap();
    let forex_toml = equity_toml.replace("market_class = \"equity\"", "market_class = \"forex\"");
    assert!(
        forex_toml.contains("market_class = \"forex\""),
        "temp profile must set market_class = \"forex\""
    );
    std::fs::write(&forex_profile_path, forex_toml).unwrap();
    let forex_profile_str = forex_profile_path.to_string_lossy().into_owned();

    register_and_start_team(
        &db,
        "idx-equity-only",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        2,
    );

    // 1. submit-job path with temporary forex profile -> must fail closed in config loader
    // (if `resolve_research_market_class` hardcoded Equity, this would be admitted).
    let mut params = research_params(&date, decision_time);
    params.market_profile_config = forex_profile_str.clone();
    let params_json = serde_json::to_string(&params).unwrap();

    let sub = Command::new(bin())
        .args(["submit-job", "--db"])
        .arg(&db)
        .args([
            "--job-type",
            "run_research_baseline",
            "--team",
            "idx-equity-only",
            "--params-json",
            &params_json,
            "--idempotency-key",
            "a3-forex-profile-submit",
        ])
        .output()
        .unwrap();
    assert!(
        !sub.status.success(),
        "temporary forex Market Profile must fail closed via submit-job"
    );
    let sub_err = String::from_utf8_lossy(&sub.stderr);
    assert!(
        sub_err.contains("unsupported market profile market_class 'forex'"),
        "expected loader market_class rejection, got: {sub_err}"
    );

    // 2. Direct CLI `run-research-baseline` path -> must fail closed in config loader.
    let direct = Command::new(bin())
        .args(["run-research-baseline", "--db"])
        .arg(&db)
        .args([
            "--date",
            &date,
            "--decision-time",
            decision_time,
            "--rules-config",
            &config_path("master_rules.idx_exploratory_p0.toml"),
            "--cost-model-config",
            &config_path("cost_model.idx_exploratory_v0_2.toml"),
            "--market-profile-config",
            &forex_profile_str,
            "--event-gate-config",
            &config_path("event_gate.idx_exploratory_v0_1.toml"),
            "--team",
            "idx-equity-only",
        ])
        .output()
        .unwrap();
    assert!(
        !direct.status.success(),
        "temporary forex Market Profile must fail closed via run-research-baseline"
    );
    let direct_err = String::from_utf8_lossy(&direct.stderr);
    assert!(
        direct_err.contains("unsupported market profile market_class 'forex'"),
        "expected loader market_class rejection, got: {direct_err}"
    );

    let store = SqliteMarketStore::open(&db).unwrap();
    assert_eq!(store.list_jobs().unwrap().len(), 0);
    assert_eq!(
        store
            .load_job_admission_audit("idx-equity-only")
            .unwrap()
            .len(),
        0
    );
}
