//! Match against the locked synthetic suite (`tests/saksi_reference`), every field.

mod common;

use aiges_saksi_stats::fill::{simulate_fill, FILL_SIMULATOR_VERSION};
use common::{load, reference_dir, to_reference_json};
use serde_json::Value;

/// Fields where this model and evaluator A (PR #160) still differ, reported to the lead
/// instead of being aligned to A. Each entry: file, JSON pointer, A value, B value.
/// The test fails if a difference disappears or a new one appears.
const OPEN_DIFFERENCES_WITH_A: &[(&str, &str, &str, &str)] = &[(
    "K-13a",
    "/cancel_t",
    "<absent>",
    // Bab 4.3 names `cancel_t` only for CANCELLED; B also reports it for CANCEL_UNCONFIRMED.
    "2025-01-06T00:00:10.500Z",
)];

fn check(id: &str) -> Result<(), String> {
    let (fx, mut expected) = load(id);
    let outcome = simulate_fill(&fx.input()).map_err(|e| format!("{id}: error {e}"))?;
    if outcome.simulator_version != FILL_SIMULATOR_VERSION
        || outcome.params_version != fx.params.version
    {
        return Err(format!("{id}: missing simulator or parameter version"));
    }
    let mut actual = to_reference_json(&outcome, fx.has_exit_events);
    // Bab 4.3: free-text `notes` are not compared for the v1.2 K-* scenarios.
    // The v1 E/Q notes are still compared and match.
    if id.starts_with("K-") {
        for v in [&mut expected, &mut actual] {
            if let Some(o) = v.as_object_mut() {
                o.remove("notes");
            }
        }
    }
    for (file, ptr, a_value, b_value) in OPEN_DIFFERENCES_WITH_A {
        if *file != id {
            continue;
        }
        let shown = |v: &Value| {
            v.pointer(ptr).map_or("<absent>".to_string(), |x| {
                x.as_str().map_or(x.to_string(), str::to_string)
            })
        };
        if shown(&expected) != *a_value || shown(&actual) != *b_value {
            return Err(format!(
                "{id}: open difference at {ptr} changed; update the table"
            ));
        }
        let key = ptr.trim_start_matches('/');
        if let Some(o) = actual.as_object_mut() {
            o.remove(key);
        }
        if let Some(o) = expected.as_object_mut() {
            o.remove(key);
        }
    }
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
