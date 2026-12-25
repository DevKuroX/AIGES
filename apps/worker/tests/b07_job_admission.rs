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
use aiges_worker::instance_lock::is_held;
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
    start: bool,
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
    if start {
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
}

fn wait_until_locked(data_dir: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if is_held(data_dir) {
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

    register_and_start_team(
        &db,
        "t-paused",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        2,
        true,
    );
    let stop = Command::new(bin())
        .args(["team-stop", "--db"])
        .arg(&db)
        .args(["--team-id", "t-paused"])
        .output()
        .unwrap();
    assert!(stop.status.success());

    register_and_start_team(
        &db,
        "t-forex",
        "forex",
        "IDX",
        "*",
        &["run_research"],
        2,
        true,
    );
    register_and_start_team(
        &db,
        "t-exness-venue",
        "equity",
        "EXNESS",
        "*",
        &["run_research"],
        2,
        true,
    );
    register_and_start_team(
        &db,
        "t-bbca-only",
        "equity",
        "IDX",
        "BBCA",
        &["run_research"],
        2,
        true,
    );
    register_and_start_team(
        &db,
        "t-no-saksi",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        2,
        true,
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
    register_and_start_team(
        &db,
        "t-limit-1",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        1,
        true,
    );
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
        true,
    );
    register_and_start_team(
        &db,
        "team-beta",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        3,
        true,
    );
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
    register_and_start_team(
        &db,
        "t-conc-a",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        4,
        true,
    );
    register_and_start_team(
        &db,
        "t-conc-b",
        "equity",
        "IDX",
        "*",
        &["run_research"],
        4,
        true,
    );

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
        true,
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
