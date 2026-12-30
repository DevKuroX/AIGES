//! Match against the locked synthetic suite (`tests/saksi_reference`), every field.

mod common;

use aiges_saksi_stats::fill::{simulate_fill, FILL_SIMULATOR_VERSION};
use common::{load, reference_dir, to_reference_json};
use serde_json::Value;

/// v1 values that the owner decision O-13 (K-58, `AUD-P0-SAKSI-14`) makes wrong.
/// Each entry: file, JSON pointer, v1 value, value required by the decided rule.
const O13_V1_DEVIATIONS: &[(&str, &str, &str, &str)] = &[(
    "E-21",
    "/money/spread_cost_entry",
    "0.50",
    // 0.50 CHF half spread converted at the filling quote's bid 0.90020 = 0.5554 USD.
    "0.56",
)];

fn check(id: &str) -> Result<(), String> {
    let (fx, mut expected) = load(id);
    let outcome = simulate_fill(&fx.input()).map_err(|e| format!("{id}: error {e}"))?;
    if outcome.simulator_version != FILL_SIMULATOR_VERSION
        || outcome.params_version != fx.params.version
    {
        return Err(format!("{id}: missing simulator or parameter version"));
    }
    for (file, ptr, v1, decided) in O13_V1_DEVIATIONS {
        if *file == id {
            let slot = expected
                .pointer_mut(ptr)
                .ok_or_else(|| format!("{id}: {ptr} absent from expected"))?;
            if slot != &Value::from(*v1) {
                return Err(format!(
                    "{id}: {ptr} no longer the v1 value {v1}; update O13_V1_DEVIATIONS"
                ));
            }
            *slot = Value::from(*decided);
        }
    }
    let actual = to_reference_json(&outcome, fx.has_exit_events);
    if actual != expected {
        return Err(format!(
            "{id}: mismatch\n  expected {expected}\n  actual   {actual}"
        ));
    }
    Ok(())
}

#[test]
fn poc_e01_e06_e11_q01_match_all_fields() {
    let failures: Vec<String> = ["E-01", "E-06", "E-11", "Q-01"]
        .iter()
        .filter_map(|id| check(id).err())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_execution_and_quality_scenario_matches_all_fields() {
    let dir = reference_dir().join("fixtures");
    let mut ids: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            n.ends_with(".json")
                && (n.starts_with("E-") || n.starts_with("Q-") || n.starts_with("K-"))
        })
        .map(|n| n.trim_end_matches(".json").to_string())
        .collect();
    ids.sort();
    assert!(
        ids.len() >= 30,
        "expected at least 30 E/Q fixtures, found {}",
        ids.len()
    );
    let failures: Vec<String> = ids.iter().filter_map(|id| check(id).err()).collect();
    assert!(
        failures.is_empty(),
        "{} of {} scenarios failed:\n{}",
        failures.len(),
        ids.len(),
        failures.join("\n")
    );
}

#[test]
fn unknown_fixture_key_fails_instead_of_being_skipped() {
    let (_, _) = load("E-01");
    let path = reference_dir().join("fixtures/E-01.json");
    let text = std::fs::read_to_string(path).expect("read E-01");
    let mut v: Value = serde_json::from_str(&text).expect("parse E-01");
    v.as_object_mut()
        .expect("object")
        .insert("trailing_stop".into(), Value::from(5));
    let err = common::parse_fixture(&v).expect_err("unknown key must fail");
    assert!(err.contains("trailing_stop"), "{err}");
}
