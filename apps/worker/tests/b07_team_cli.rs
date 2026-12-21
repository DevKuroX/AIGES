use std::process::Command;

use serde_json::Value;

#[test]
fn team_cli_register_list_start_limit_stop_and_reject_order_permission() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("teams.sqlite");
    let bin = env!("CARGO_BIN_EXE_aiges-worker");

    // 1. Registering with an order permission must fail closed (FR-BOT-01).
    let bad = Command::new(bin)
        .args([
            "team-register",
            "--db",
            db.to_str().unwrap(),
            "--team-id",
            "fx-bad",
            "--market-class",
            "forex",
            "--venue",
            "EXNESS",
            "--instrument",
            "EURUSD",
            "--permission",
            "place_order",
        ])
        .output()
        .unwrap();
    assert!(
        !bad.status.success(),
        "place_order permission must be rejected"
    );

    // 2. Valid registration -> JSON output with lifecycle = registered.
    let reg = Command::new(bin)
        .args([
            "team-register",
            "--db",
            db.to_str().unwrap(),
            "--team-id",
            "fx-major",
            "--role",
            "research_team",
            "--market-class",
            "forex",
            "--venue",
            "EXNESS",
            "--instrument",
            "EURUSD",
            "--permission",
            "read_market_data",
            "--permission",
            "run_research",
            "--max-concurrent-jobs",
            "2",
        ])
        .output()
        .unwrap();
    assert!(
        reg.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&reg.stderr)
    );
    let reg_json: Value = serde_json::from_slice(&reg.stdout).unwrap();
    assert_eq!(reg_json["team_id"], "fx-major");
    assert_eq!(reg_json["lifecycle"], "registered");
    assert_eq!(reg_json["max_concurrent_jobs"], 2);

    // 3. Start -> active
    let start = Command::new(bin)
        .args([
            "team-start",
            "--db",
            db.to_str().unwrap(),
            "--team-id",
            "fx-major",
        ])
        .output()
        .unwrap();
    assert!(start.status.success());
    let start_json: Value = serde_json::from_slice(&start.stdout).unwrap();
    assert_eq!(start_json["lifecycle"], "active");

    // 4. Limit -> 5
    let lim = Command::new(bin)
        .args([
            "team-limit",
            "--db",
            db.to_str().unwrap(),
            "--team-id",
            "fx-major",
            "--max-concurrent-jobs",
            "5",
        ])
        .output()
        .unwrap();
    assert!(lim.status.success());
    let lim_json: Value = serde_json::from_slice(&lim.stdout).unwrap();
    assert_eq!(lim_json["max_concurrent_jobs"], 5);

    // 5. Stop -> paused
    let stop = Command::new(bin)
        .args([
            "team-stop",
            "--db",
            db.to_str().unwrap(),
            "--team-id",
            "fx-major",
        ])
        .output()
        .unwrap();
    assert!(stop.status.success());
    let stop_json: Value = serde_json::from_slice(&stop.stdout).unwrap();
    assert_eq!(stop_json["lifecycle"], "paused");

    // 6. List -> 1 team
    let list = Command::new(bin)
        .args(["team-list", "--db", db.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(list.status.success());
    let list_json: Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(list_json.as_array().unwrap().len(), 1);
    assert_eq!(list_json[0]["lifecycle"], "paused");
    assert_eq!(list_json[0]["max_concurrent_jobs"], 5);
}
