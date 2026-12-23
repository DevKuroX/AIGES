//! Pure forecast & gate combination engine (PRD Bab 7.6, `FR-RESEARCH-21`, ROADMAP B-09).
//!
//! Enforces every evidence-combination invariant without I/O and without reading the system clock:
//! 1. Every source must declare a valid Forecast (non-empty definition + valid scale) or Gate
//!    (non-empty rule_id) under a registered signal family; undeclared or invalid sources fail closed.
//! 2. One family, one vote: multiple forecast sources in the same family are aggregated into one
//!    family value (`equal_mean`), then combined across participating families with strictly equal
//!    weights (divisor = number of participating families, NOT number of sources).
//! 3. Net forecast -> ABSTAIN when `|net_forecast| < abstain_threshold`; otherwise direction from sign.
//! 4. Deterministic gates (`PASS` / `REDUCE` / `BLOCK`) are applied AFTER net forecast and NEVER
//!    added to `net_forecast`.
//! 5. Candidates blocked by gates preserve `net_forecast`, `candidate_direction`, and blocking/reducing
//!    gates in `GateCounterfactualRecord` so C-09 can measure gate value counterfactually.
//! 6. Regime is carried strictly as a sizing multiplier contract field, never an entry trigger.
//! 7. Deterministic: output is identical regardless of input ordering.

use std::collections::{BTreeMap, BTreeSet};

use aiges_domain::{
    CombinedDecision, Decimal, Direction, DomainError, DomainResult, EvidenceItem,
    FamilyForecastBreakdown, ForecastCombinationConfig, ForecastCombinationOutput, ForecastValue,
    GateCounterfactualRecord, GateOutcome, GateStatus, InterFamilyWeighting,
    IntraFamilyAggregation, RegimeSizingContext, SourceDeclaration, SourceOutputContract,
};
use chrono::{DateTime, Utc};

/// Families whose name ends in `_gate` (`event_gate`, `invalidation_gate`) hold gates only and
/// never vote; every other family holds forecasts only (PRD Bab 7.6).
fn is_gate_family(family: &str) -> bool {
    family.ends_with("_gate")
}

/// Validates a set of source declarations against the versioned combination config (fail-closed).
pub fn validate_source_declarations(
    declarations: &[SourceDeclaration],
    config: &ForecastCombinationConfig,
) -> DomainResult<BTreeMap<String, SourceDeclaration>> {
    let mut map = BTreeMap::new();
    for decl in declarations {
        let id_trim = decl.id.trim();
        if id_trim.is_empty() || id_trim != decl.id {
            return Err(DomainError::ValidationError(
                "source declaration id must be non-empty without leading/trailing whitespace"
                    .to_string(),
            ));
        }
        if decl.version.trim().is_empty() {
            return Err(DomainError::ValidationError(format!(
                "source '{}' must declare a non-empty version",
                decl.id
            )));
        }
        if decl.family.trim().is_empty() || !config.is_family_registered(&decl.family) {
            return Err(DomainError::ValidationError(format!(
                "source '{}' references unregistered signal family '{}'",
                decl.id, decl.family
            )));
        }
        match &decl.output {
            SourceOutputContract::Forecast {
                definition,
                scale_min,
                scale_max,
            } => {
                if is_gate_family(&decl.family) {
                    return Err(DomainError::ValidationError(format!(
                        "source '{}' declares a forecast in gate-only family '{}'",
                        decl.id, decl.family
                    )));
                }
                if definition.trim().is_empty() {
                    return Err(DomainError::ValidationError(format!(
                        "forecast source '{}' must declare a non-empty definition",
                        decl.id
                    )));
                }
                if *scale_min >= Decimal::ZERO
                    || *scale_max <= Decimal::ZERO
                    || scale_min >= scale_max
                {
                    return Err(DomainError::ValidationError(format!(
                        "forecast source '{}' has invalid scale [{scale_min}, {scale_max}]",
                        decl.id
                    )));
                }
                // Equal family weights only mean something when every source uses one scale.
                if *scale_min != config.scale_min || *scale_max != config.scale_max {
                    return Err(DomainError::ValidationError(format!(
                        "forecast source '{}' scale [{scale_min}, {scale_max}] must equal config scale [{}, {}]",
                        decl.id, config.scale_min, config.scale_max
                    )));
                }
            }
            SourceOutputContract::Gate { rule_id } => {
                if !is_gate_family(&decl.family) {
                    return Err(DomainError::ValidationError(format!(
                        "source '{}' declares a gate in forecast family '{}'",
                        decl.id, decl.family
                    )));
                }
                if rule_id.trim().is_empty() {
                    return Err(DomainError::ValidationError(format!(
                        "gate source '{}' must declare a non-empty rule_id",
                        decl.id
                    )));
                }
            }
        }
        if map.insert(decl.id.clone(), decl.clone()).is_some() {
            return Err(DomainError::ValidationError(format!(
                "duplicate source declaration id '{}'",
                decl.id
            )));
        }
    }
    Ok(map)
}

/// Pure, deterministic combination of forecast values and gate outcomes (`FR-RESEARCH-21`).
pub fn combine_forecasts_and_gates(
    declarations: &[SourceDeclaration],
    forecasts: &[ForecastValue],
    gates: &[GateOutcome],
    regime_sizing: Option<RegimeSizingContext>,
    config: &ForecastCombinationConfig,
    decision_time: DateTime<Utc>,
) -> DomainResult<ForecastCombinationOutput> {
    let decl_map = validate_source_declarations(declarations, config)?;

    if let Some(ref regime) = regime_sizing {
        if regime.regime_label.trim().is_empty() || regime.size_multiplier <= Decimal::ZERO {
            return Err(DomainError::ValidationError(
                "regime_sizing requires a non-empty label and size_multiplier > 0".to_string(),
            ));
        }
    }

    // Validate forecast values and group by signal family (BTreeMap for deterministic order).
    let mut seen_forecast_sources = BTreeSet::new();
    let mut by_family: BTreeMap<String, Vec<(&str, Decimal)>> = BTreeMap::new();
    for fv in forecasts {
        let decl = decl_map.get(&fv.source_id).ok_or_else(|| {
            DomainError::ValidationError(format!(
                "forecast value from undeclared source '{}'",
                fv.source_id
            ))
        })?;
        let (scale_min, scale_max) = match &decl.output {
            SourceOutputContract::Forecast {
                scale_min,
                scale_max,
                ..
            } => (*scale_min, *scale_max),
            SourceOutputContract::Gate { .. } => {
                return Err(DomainError::ValidationError(format!(
                    "source '{}' is declared as Gate and cannot emit a ForecastValue",
                    fv.source_id
                )));
            }
        };
        if fv.family != decl.family {
            return Err(DomainError::ValidationError(format!(
                "forecast source '{}' reported family '{}' which does not match declaration '{}'",
                fv.source_id, fv.family, decl.family
            )));
        }
        if fv.decision_time != decision_time {
            return Err(DomainError::ValidationError(format!(
                "forecast source '{}' has decision_time {} but evaluation decision_time is {} (look-ahead or stale)",
                fv.source_id, fv.decision_time, decision_time
            )));
        }
        if fv.value < scale_min || fv.value > scale_max {
            return Err(DomainError::ValidationError(format!(
                "forecast source '{}' value {} is outside declared scale [{scale_min}, {scale_max}]",
                fv.source_id, fv.value
            )));
        }
        if !seen_forecast_sources.insert(fv.source_id.as_str()) {
            return Err(DomainError::ValidationError(format!(
                "duplicate forecast value from source '{}'",
                fv.source_id
            )));
        }
        by_family
            .entry(fv.family.clone())
            .or_default()
            .push((fv.source_id.as_str(), fv.value));
    }

    // Validate gate outcomes and sort deterministically.
    let mut seen_gates = BTreeSet::new();
    let mut sorted_gates = Vec::with_capacity(gates.len());
    for g in gates {
        let decl = decl_map.get(&g.source_id).ok_or_else(|| {
            DomainError::ValidationError(format!(
                "gate outcome from undeclared source '{}'",
                g.source_id
            ))
        })?;
        match &decl.output {
            SourceOutputContract::Gate { rule_id } => {
                if &g.rule_id != rule_id {
                    return Err(DomainError::ValidationError(format!(
                        "gate source '{}' reported rule_id '{}' which does not match declaration '{}'",
                        g.source_id, g.rule_id, rule_id
                    )));
                }
            }
            SourceOutputContract::Forecast { .. } => {
                return Err(DomainError::ValidationError(format!(
                    "source '{}' is declared as Forecast and cannot emit a GateOutcome",
                    g.source_id
                )));
            }
        }
        if g.decision_time != decision_time {
            return Err(DomainError::ValidationError(format!(
                "gate '{}' ({}) has decision_time {} but evaluation decision_time is {} (look-ahead or stale)",
                g.source_id, g.rule_id, g.decision_time, decision_time
            )));
        }
        if g.reason.trim().is_empty() {
            return Err(DomainError::ValidationError(format!(
                "gate '{}' ({}) must include a non-empty reason",
                g.source_id, g.rule_id
            )));
        }
        match g.status {
            GateStatus::Reduce => {
                let Some(m) = g.size_multiplier else {
                    return Err(DomainError::ValidationError(format!(
                        "REDUCE gate '{}' ({}) must specify size_multiplier in (0, 1]",
                        g.source_id, g.rule_id
                    )));
                };
                if m <= Decimal::ZERO || m > Decimal::ONE {
                    return Err(DomainError::ValidationError(format!(
                        "REDUCE gate '{}' ({}) size_multiplier must be in (0, 1], got {m}",
                        g.source_id, g.rule_id
                    )));
                }
            }
            GateStatus::Pass | GateStatus::Block => {
                if g.size_multiplier.is_some() {
                    return Err(DomainError::ValidationError(format!(
                        "{} gate '{}' ({}) must not set size_multiplier",
                        g.status.as_str(),
                        g.source_id,
                        g.rule_id
                    )));
                }
            }
        }
        if !seen_gates.insert((g.source_id.as_str(), g.rule_id.as_str())) {
            return Err(DomainError::ValidationError(format!(
                "duplicate gate outcome for source '{}' rule '{}'",
                g.source_id, g.rule_id
            )));
        }
        sorted_gates.push(g.clone());
    }
    // Every declared gate must report an outcome: a silent gate must never count as PASS
    // (fail-closed, auditor PR #61).
    for decl in decl_map.values() {
        if let SourceOutputContract::Gate { rule_id } = &decl.output {
            if !seen_gates.contains(&(decl.id.as_str(), rule_id.as_str())) {
                return Err(DomainError::ValidationError(format!(
                    "declared gate source '{}' ({}) produced no outcome; refusing to treat it as PASS",
                    decl.id, rule_id
                )));
            }
        }
    }
    sorted_gates.sort_by(|a, b| {
        a.source_id
            .cmp(&b.source_id)
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });

    // Step 1: Intra-family aggregation (one family, one vote).
    let mut family_breakdowns = Vec::with_capacity(by_family.len());
    for (family, mut members) in by_family {
        members.sort_by(|a, b| a.0.cmp(b.0));
        let sum: Decimal = members.iter().map(|(_, v)| *v).sum();
        let family_forecast = match config.intra_family_aggregation {
            IntraFamilyAggregation::EqualMean => sum / Decimal::from(members.len() as u64),
        };
        family_breakdowns.push(FamilyForecastBreakdown {
            family,
            source_ids: members.into_iter().map(|(id, _)| id.to_string()).collect(),
            family_forecast,
        });
    }

    // A declared forecast source without a value must not silently leave the average: no net
    // forecast is computed from a partial set (AUD-P0-RESEARCH-03).
    let silent_sources: Vec<&str> = decl_map
        .values()
        .filter(|d| matches!(d.output, SourceOutputContract::Forecast { .. }))
        .map(|d| d.id.as_str())
        .filter(|id| !seen_forecast_sources.contains(id))
        .collect();

    let family_count = family_breakdowns.len();
    if family_count == 0 || !silent_sources.is_empty() {
        let abstain_reason = if silent_sources.is_empty() {
            "no forecast values supplied".to_string()
        } else {
            format!(
                "insufficient data: no forecast value from declared source(s): {}",
                silent_sources.join(", ")
            )
        };
        return Ok(ForecastCombinationOutput {
            config_version: config.version.clone(),
            config_sha256: config.sha256.clone(),
            config_status: config.status.clone(),
            decision_time,
            decision: CombinedDecision::Abstain,
            direction: None,
            net_forecast: Decimal::ZERO,
            family_count,
            family_breakdowns,
            gate_size_multiplier: Decimal::ONE,
            regime_sizing,
            gate_outcomes: sorted_gates,
            abstain_reason: Some(abstain_reason),
            counterfactual: None,
            supporting_evidence: vec![],
            opposing_evidence: vec![],
        });
    }

    // Step 2: Inter-family equal-weighted combination (divisor = family_count, NOT source count).
    let family_sum: Decimal = family_breakdowns.iter().map(|fb| fb.family_forecast).sum();
    let net_forecast = match config.inter_family_weighting {
        InterFamilyWeighting::Equal => family_sum / Decimal::from(family_count as u64),
    };

    // Step 3: Net forecast vs ABSTAIN threshold (strictly `<` -> ABSTAIN; `>=` -> candidate).
    if net_forecast.abs() < config.abstain_threshold {
        let (supporting_evidence, opposing_evidence) =
            build_explanatory_evidence(&family_breakdowns, None);
        return Ok(ForecastCombinationOutput {
            config_version: config.version.clone(),
            config_sha256: config.sha256.clone(),
            config_status: config.status.clone(),
            decision_time,
            decision: CombinedDecision::Abstain,
            direction: None,
            net_forecast,
            family_count,
            family_breakdowns,
            gate_size_multiplier: Decimal::ONE,
            regime_sizing,
            gate_outcomes: sorted_gates,
            abstain_reason: Some(format!(
                "|net_forecast| ({}) < abstain_threshold ({})",
                net_forecast.abs(),
                config.abstain_threshold
            )),
            counterfactual: None,
            supporting_evidence,
            opposing_evidence,
        });
    }

    let candidate_direction = if net_forecast > Decimal::ZERO {
        Direction::Long
    } else {
        Direction::Short
    };
    let (supporting_evidence, opposing_evidence) =
        build_explanatory_evidence(&family_breakdowns, Some(candidate_direction));

    // Step 4: Apply deterministic gates AFTER net forecast (gates never alter net_forecast).
    let mut blocking_gates = Vec::new();
    let mut reducing_gates = Vec::new();
    let mut gate_size_multiplier = Decimal::ONE;
    for g in &sorted_gates {
        match g.status {
            GateStatus::Block => blocking_gates.push(g.clone()),
            GateStatus::Reduce => {
                if let Some(m) = g.size_multiplier {
                    gate_size_multiplier *= m;
                }
                reducing_gates.push(g.clone());
            }
            GateStatus::Pass => {}
        }
    }

    if !blocking_gates.is_empty() {
        let counterfactual = GateCounterfactualRecord {
            net_forecast,
            candidate_direction,
            blocking_gates,
            reducing_gates,
            decision_time,
        };
        return Ok(ForecastCombinationOutput {
            config_version: config.version.clone(),
            config_sha256: config.sha256.clone(),
            config_status: config.status.clone(),
            decision_time,
            decision: CombinedDecision::BlockedByGate,
            direction: Some(candidate_direction),
            net_forecast,
            family_count,
            family_breakdowns,
            gate_size_multiplier,
            regime_sizing,
            gate_outcomes: sorted_gates,
            abstain_reason: None,
            counterfactual: Some(counterfactual),
            supporting_evidence,
            opposing_evidence,
        });
    }

    Ok(ForecastCombinationOutput {
        config_version: config.version.clone(),
        config_sha256: config.sha256.clone(),
        config_status: config.status.clone(),
        decision_time,
        decision: CombinedDecision::Candidate,
        direction: Some(candidate_direction),
        net_forecast,
        family_count,
        family_breakdowns,
        gate_size_multiplier,
        regime_sizing,
        gate_outcomes: sorted_gates,
        abstain_reason: None,
        counterfactual: None,
        supporting_evidence,
        opposing_evidence,
    })
}

/// Explanatory evidence only (`FR-RESEARCH-06`): describes family contributions without
/// driving decisions and without probability labels.
fn build_explanatory_evidence(
    families: &[FamilyForecastBreakdown],
    direction: Option<Direction>,
) -> (Vec<EvidenceItem>, Vec<EvidenceItem>) {
    let mut supporting = Vec::new();
    let mut opposing = Vec::new();
    let target_sign = direction.map(|d| d.sign()).unwrap_or(Decimal::ONE);
    for fb in families {
        let item = EvidenceItem {
            layer: "forecast_family".to_string(),
            summary: format!(
                "family '{}' aggregated {} source(s) (explanatory only, not a probability)",
                fb.family,
                fb.source_ids.len()
            ),
            observed_value: fb.family_forecast.to_string(),
        };
        if fb.family_forecast * target_sign >= Decimal::ZERO {
            supporting.push(item);
        } else {
            opposing.push(item);
        }
    }
    (supporting, opposing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiges_domain::{load_forecast_combination_config_from_str, utc_from_text};
    use rust_decimal_macros::dec;

    const CFG_TOML: &str =
        include_str!("../../../config/forecast_combination.exploratory_v0_1.toml");

    fn cfg() -> ForecastCombinationConfig {
        load_forecast_combination_config_from_str(CFG_TOML)
            .expect("repo forecast combination config must load")
    }

    fn t0() -> DateTime<Utc> {
        utc_from_text("2026-12-20T12:00:00Z").unwrap()
    }

    fn forecast_decl(id: &str, family: &str) -> SourceDeclaration {
        SourceDeclaration {
            id: id.to_string(),
            version: "1.0.0".to_string(),
            family: family.to_string(),
            output: SourceOutputContract::Forecast {
                definition: format!("unit-test forecast {id} in [-20, 20]"),
                scale_min: dec!(-20),
                scale_max: dec!(20),
            },
        }
    }

    fn gate_decl(id: &str, family: &str, rule_id: &str) -> SourceDeclaration {
        SourceDeclaration {
            id: id.to_string(),
            version: "1.0.0".to_string(),
            family: family.to_string(),
            output: SourceOutputContract::Gate {
                rule_id: rule_id.to_string(),
            },
        }
    }

    fn fv(source_id: &str, family: &str, value: Decimal) -> ForecastValue {
        ForecastValue {
            source_id: source_id.to_string(),
            family: family.to_string(),
            value,
            decision_time: t0(),
        }
    }

    #[test]
    fn invalid_source_declarations_are_rejected_fail_closed() {
        let c = cfg();

        // Missing forecast definition -> Err (catches M4)
        let mut no_def = forecast_decl("ewmac", "trend_following");
        no_def.output = SourceOutputContract::Forecast {
            definition: "   ".to_string(),
            scale_min: dec!(-20),
            scale_max: dec!(20),
        };
        assert!(validate_source_declarations(&[no_def], &c).is_err());

        // Missing gate rule_id -> Err (catches M4)
        let empty_rule = gate_decl("cal", "event_gate", "  ");
        assert!(validate_source_declarations(&[empty_rule], &c).is_err());

        // Invalid scale -> Err
        let mut bad_scale = forecast_decl("ewmac", "trend_following");
        bad_scale.output = SourceOutputContract::Forecast {
            definition: "valid".to_string(),
            scale_min: dec!(-25), // exceeds config [-20, 20]
            scale_max: dec!(20),
        };
        assert!(validate_source_declarations(&[bad_scale], &c).is_err());

        // Unregistered family -> Err
        let bad_fam = forecast_decl("x", "unknown_family");
        assert!(validate_source_declarations(&[bad_fam], &c).is_err());
    }

    #[test]
    fn declared_gate_without_outcome_fails_closed_instead_of_passing() {
        // A declared event gate that reports nothing must not let a strong candidate through.
        let c = cfg();
        let decls = vec![
            forecast_decl("ewmac", "trend_following"),
            gate_decl("calendar", "event_gate", "high_impact_lockout"),
        ];
        let err = combine_forecasts_and_gates(
            &decls,
            &[fv("ewmac", "trend_following", dec!(15))],
            &[],
            None,
            &c,
            t0(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("produced no outcome"), "{err}");
    }

    #[test]
    fn duplicate_forecast_and_short_side_evidence_are_handled() {
        let c = cfg();
        let decls = vec![
            forecast_decl("ewmac", "trend_following"),
            forecast_decl("carry_x", "carry"),
        ];
        // The same source reporting twice is rejected.
        assert!(combine_forecasts_and_gates(
            &decls,
            &[
                fv("ewmac", "trend_following", dec!(-12)),
                fv("ewmac", "trend_following", dec!(-12))
            ],
            &[],
            None,
            &c,
            t0(),
        )
        .is_err());

        // Short candidate: the negative family supports, the positive family opposes.
        let out = combine_forecasts_and_gates(
            &decls,
            &[
                fv("ewmac", "trend_following", dec!(-18)),
                fv("carry_x", "carry", dec!(2)),
            ],
            &[],
            None,
            &c,
            t0(),
        )
        .unwrap();
        assert_eq!(out.direction, Some(Direction::Short));
        assert_eq!(out.supporting_evidence.len(), 1);
        assert_eq!(out.supporting_evidence[0].observed_value, "-18");
        assert_eq!(out.opposing_evidence.len(), 1);
        assert_eq!(out.opposing_evidence[0].observed_value, "2");
    }

    #[test]
    fn two_sources_same_family_have_equal_weight_to_single_source_family() {
        let c = cfg();
        // Family trend_following has 2 sources (+10, +10 -> family mean +10);
        // Family carry has 1 source (-4 -> family mean -4).
        // Equal-weighted across 2 families: (+10 + (-4)) / 2 = +3 (< 5 -> ABSTAIN).
        // (If wrongly divided by 3 sources: (+10 + 10 - 4) / 3 = +5.333... -> Candidate! Catches M1.)
        let decls = vec![
            forecast_decl("ewmac_16_64", "trend_following"),
            forecast_decl("tsmom_60", "trend_following"),
            forecast_decl("fx_carry", "carry"),
        ];
        let fvs = vec![
            fv("ewmac_16_64", "trend_following", dec!(10)),
            fv("tsmom_60", "trend_following", dec!(10)),
            fv("fx_carry", "carry", dec!(-4)),
        ];
        let out = combine_forecasts_and_gates(&decls, &fvs, &[], None, &c, t0()).unwrap();
        assert_eq!(out.family_count, 2);
        assert_eq!(out.net_forecast, dec!(3));
        assert_eq!(out.decision, CombinedDecision::Abstain);
        assert_eq!(out.direction, None);
        assert!(out.abstain_reason.is_some());

        // Compare against single source in trend_following (+10) + single source in carry (-4):
        // Contribution of trend_following is IDENTICAL (+10 -> net +3).
        let decls_single = vec![
            forecast_decl("ewmac_16_64", "trend_following"),
            forecast_decl("fx_carry", "carry"),
        ];
        let fvs_single = vec![
            fv("ewmac_16_64", "trend_following", dec!(10)),
            fv("fx_carry", "carry", dec!(-4)),
        ];
        let out_single =
            combine_forecasts_and_gates(&decls_single, &fvs_single, &[], None, &c, t0()).unwrap();
        assert_eq!(out.net_forecast, out_single.net_forecast);
        assert_eq!(out.decision, out_single.decision);
    }

    #[test]
    fn abstain_threshold_is_strictly_less_than_and_exact_boundary_is_candidate() {
        let c = cfg(); // abstain_threshold = 5
        let decls = vec![forecast_decl("ewmac", "trend_following")];

        // |+4.99| < 5 -> ABSTAIN
        let below = combine_forecasts_and_gates(
            &decls,
            &[fv("ewmac", "trend_following", dec!(4.99))],
            &[],
            None,
            &c,
            t0(),
        )
        .unwrap();
        assert_eq!(below.decision, CombinedDecision::Abstain);
        assert_eq!(below.direction, None);

        // |+5| == 5 -> Candidate Long (catches M3: `<` mutated to `<=`)
        let exact_pos = combine_forecasts_and_gates(
            &decls,
            &[fv("ewmac", "trend_following", dec!(5))],
            &[],
            None,
            &c,
            t0(),
        )
        .unwrap();
        assert_eq!(exact_pos.decision, CombinedDecision::Candidate);
        assert_eq!(exact_pos.direction, Some(Direction::Long));
        assert_eq!(exact_pos.net_forecast, dec!(5));

        // |-5| == 5 -> Candidate Short
        let exact_neg = combine_forecasts_and_gates(
            &decls,
            &[fv("ewmac", "trend_following", dec!(-5))],
            &[],
            None,
            &c,
            t0(),
        )
        .unwrap();
        assert_eq!(exact_neg.decision, CombinedDecision::Candidate);
        assert_eq!(exact_neg.direction, Some(Direction::Short));
        assert_eq!(exact_neg.net_forecast, dec!(-5));
    }

    #[test]
    fn gates_apply_after_net_forecast_without_modifying_net_forecast() {
        let c = cfg();
        let decls = vec![
            forecast_decl("ewmac", "trend_following"),
            forecast_decl("carry_1", "carry"),
            gate_decl("event_cal", "event_gate", "cpi_release"),
            gate_decl("spread_guard", "invalidation_gate", "elevated_spread"),
        ];
        // Family trend = +15, family carry = -5 -> net = (+15 + (-5)) / 2 = +5 (Long Candidate).
        let fvs = vec![
            fv("ewmac", "trend_following", dec!(15)),
            fv("carry_1", "carry", dec!(-5)),
        ];
        let reduce_gate = GateOutcome {
            source_id: "spread_guard".to_string(),
            rule_id: "elevated_spread".to_string(),
            status: GateStatus::Reduce,
            size_multiplier: Some(dec!(0.5)),
            reason: "spread above normal band".to_string(),
            decision_time: t0(),
        };
        let pass_gate = GateOutcome {
            source_id: "event_cal".to_string(),
            rule_id: "cpi_release".to_string(),
            status: GateStatus::Pass,
            size_multiplier: None,
            reason: "no macro event in window".to_string(),
            decision_time: t0(),
        };
        let regime = RegimeSizingContext {
            regime_label: "trending_low_vol".to_string(),
            size_multiplier: dec!(1.0),
        };
        let out = combine_forecasts_and_gates(
            &decls,
            &fvs,
            &[reduce_gate, pass_gate],
            Some(regime.clone()),
            &c,
            t0(),
        )
        .unwrap();
        // Net forecast stays +5 (gates NEVER added into net_forecast; catches M2).
        assert_eq!(out.net_forecast, dec!(5));
        assert_eq!(out.decision, CombinedDecision::Candidate);
        assert_eq!(out.direction, Some(Direction::Long));
        assert_eq!(out.gate_size_multiplier, dec!(0.5));
        assert_eq!(out.regime_sizing, Some(regime));
        assert_eq!(out.config_version, c.version);
        assert_eq!(out.config_sha256, c.sha256);
    }

    #[test]
    fn blocked_candidate_preserves_net_forecast_direction_and_counterfactual() {
        let c = cfg();
        let decls = vec![
            forecast_decl("ewmac", "trend_following"),
            gate_decl("event_cal", "event_gate", "fomc_lockout"),
        ];
        let fvs = vec![fv("ewmac", "trend_following", dec!(12))];
        let block_gate = GateOutcome {
            source_id: "event_cal".to_string(),
            rule_id: "fomc_lockout".to_string(),
            status: GateStatus::Block,
            size_multiplier: None,
            reason: "FOMC announcement within lockout window".to_string(),
            decision_time: t0(),
        };
        let out = combine_forecasts_and_gates(
            &decls,
            &fvs,
            std::slice::from_ref(&block_gate),
            None,
            &c,
            t0(),
        )
        .unwrap();
        assert_eq!(out.decision, CombinedDecision::BlockedByGate);
        // BLOCK does NOT alter net_forecast (catches M2).
        assert_eq!(out.net_forecast, dec!(12));
        assert_eq!(out.direction, Some(Direction::Long));
        // Counterfactual record populated for C-09 (catches M6).
        let cf = out
            .counterfactual
            .expect("blocked candidate must retain counterfactual data for C-09");
        assert_eq!(cf.net_forecast, dec!(12));
        assert_eq!(cf.candidate_direction, Direction::Long);
        assert_eq!(cf.blocking_gates, vec![block_gate]);
        assert_eq!(cf.decision_time, t0());
    }

    #[test]
    fn input_ordering_does_not_affect_output_determinism() {
        let c = cfg();
        let decls_a = vec![
            forecast_decl("ewmac_16_64", "trend_following"),
            forecast_decl("tsmom_60", "trend_following"),
            forecast_decl("fx_carry", "carry"),
            gate_decl("g_b", "event_gate", "r_b"),
            gate_decl("g_a", "invalidation_gate", "r_a"),
        ];
        let decls_b: Vec<_> = decls_a.iter().rev().cloned().collect();

        let fvs_a = vec![
            fv("ewmac_16_64", "trend_following", dec!(14)),
            fv("tsmom_60", "trend_following", dec!(10)),
            fv("fx_carry", "carry", dec!(6)),
        ];
        let fvs_b = vec![
            fv("fx_carry", "carry", dec!(6)),
            fv("tsmom_60", "trend_following", dec!(10)),
            fv("ewmac_16_64", "trend_following", dec!(14)),
        ];

        let gates_a = vec![
            GateOutcome {
                source_id: "g_b".to_string(),
                rule_id: "r_b".to_string(),
                status: GateStatus::Reduce,
                size_multiplier: Some(dec!(0.75)),
                reason: "elevated vol".to_string(),
                decision_time: t0(),
            },
            GateOutcome {
                source_id: "g_a".to_string(),
                rule_id: "r_a".to_string(),
                status: GateStatus::Pass,
                size_multiplier: None,
                reason: "ok".to_string(),
                decision_time: t0(),
            },
        ];
        let gates_b: Vec<_> = gates_a.iter().rev().cloned().collect();

        let out_a =
            combine_forecasts_and_gates(&decls_a, &fvs_a, &gates_a, None, &c, t0()).unwrap();
        let out_b =
            combine_forecasts_and_gates(&decls_b, &fvs_b, &gates_b, None, &c, t0()).unwrap();
        assert_eq!(out_a, out_b);
        // Family trend = (14 + 10) / 2 = 12; family carry = 6; net = (12 + 6) / 2 = 9.
        assert_eq!(out_a.net_forecast, dec!(9));
        assert_eq!(out_a.decision, CombinedDecision::Candidate);
        assert_eq!(out_a.gate_size_multiplier, dec!(0.75));
    }

    #[test]
    fn future_decision_time_and_out_of_scale_forecasts_fail_closed() {
        let c = cfg();
        let decls = vec![forecast_decl("ewmac", "trend_following")];

        // Lookahead decision_time -> Err
        let mut future_fv = fv("ewmac", "trend_following", dec!(10));
        future_fv.decision_time = utc_from_text("2026-12-20T12:00:01Z").unwrap();
        assert!(combine_forecasts_and_gates(&decls, &[future_fv], &[], None, &c, t0()).is_err());

        // Out-of-scale forecast -> Err
        let oos_fv = fv("ewmac", "trend_following", dec!(21));
        assert!(combine_forecasts_and_gates(&decls, &[oos_fv], &[], None, &c, t0()).is_err());
    }

    fn gate(source_id: &str, rule_id: &str, status: GateStatus, m: Option<Decimal>) -> GateOutcome {
        GateOutcome {
            source_id: source_id.to_string(),
            rule_id: rule_id.to_string(),
            status,
            size_multiplier: m,
            reason: "unit test".to_string(),
            decision_time: t0(),
        }
    }

    /// Long candidate (+10) with the given gate declarations and outcomes.
    fn with_gates(
        gate_decls: &[SourceDeclaration],
        gates: &[GateOutcome],
    ) -> DomainResult<ForecastCombinationOutput> {
        let mut decls = vec![forecast_decl("ewmac", "trend_following")];
        decls.extend_from_slice(gate_decls);
        let fvs = [fv("ewmac", "trend_following", dec!(10))];
        combine_forecasts_and_gates(&decls, &fvs, gates, None, &cfg(), t0())
    }

    /// AUD-P0-RESEARCH-03: a silent forecast source abstains instead of leaving the average.
    #[test]
    fn declared_forecast_without_value_abstains_and_names_the_source() {
        let decls = [
            forecast_decl("ewmac", "trend_following"),
            forecast_decl("fx_carry", "carry"),
        ];
        let fvs = [fv("ewmac", "trend_following", dec!(8))];
        let out = combine_forecasts_and_gates(&decls, &fvs, &[], None, &cfg(), t0()).unwrap();
        assert_eq!(out.decision, CombinedDecision::Abstain);
        assert_eq!(out.direction, None);
        assert_eq!(
            out.abstain_reason.as_deref(),
            Some("insufficient data: no forecast value from declared source(s): fx_carry")
        );
        let none = combine_forecasts_and_gates(&decls, &[], &[], None, &cfg(), t0()).unwrap();
        assert_eq!(
            none.abstain_reason.as_deref(),
            Some("insufficient data: no forecast value from declared source(s): ewmac, fx_carry")
        );
    }

    /// AUD-P0-RESEARCH-04: calendar / verified-fact families are gates and never vote.
    #[test]
    fn forecast_declared_in_a_gate_family_is_rejected() {
        for family in ["event_gate", "invalidation_gate"] {
            let err = validate_source_declarations(&[forecast_decl("cal", family)], &cfg())
                .expect_err("gate family must not emit a forecast");
            assert!(err.to_string().contains("gate-only family"), "{err}");
        }
        assert!(
            validate_source_declarations(&[forecast_decl("x", "external_candidate")], &cfg())
                .is_ok()
        );
        let err = validate_source_declarations(&[gate_decl("cal", "carry", "r")], &cfg())
            .expect_err("forecast family must not hold a gate");
        assert!(err.to_string().contains("forecast family"), "{err}");
    }

    /// AUD-P0-RESEARCH-05: equal weights need one scale; both ends are checked.
    #[test]
    fn forecast_scale_must_equal_config_scale() {
        for (min, max) in [
            (dec!(-1), dec!(1)),
            (dec!(-20), dec!(10)),
            (dec!(-10), dec!(20)),
        ] {
            let mut d = forecast_decl("fx_carry", "carry");
            d.output = SourceOutputContract::Forecast {
                definition: "carry".to_string(),
                scale_min: min,
                scale_max: max,
            };
            assert!(
                validate_source_declarations(&[d], &cfg()).is_err(),
                "[{min}, {max}] accepted"
            );
        }
    }

    /// AUD-P0-RESEARCH-06: values and gate outcomes of another instant are not reused.
    #[test]
    fn stale_or_future_forecast_and_gate_are_rejected() {
        let decls = [forecast_decl("ewmac", "trend_following")];
        let gate_decls = [gate_decl("cal", "event_gate", "cpi")];
        assert!(with_gates(&gate_decls, &[gate("cal", "cpi", GateStatus::Pass, None)]).is_ok());
        for other in ["2026-12-20T11:59:59Z", "2026-12-20T12:00:01Z"] {
            let other = utc_from_text(other).unwrap();
            let mut f = fv("ewmac", "trend_following", dec!(10));
            f.decision_time = other;
            assert!(
                combine_forecasts_and_gates(&decls, &[f], &[], None, &cfg(), t0()).is_err(),
                "forecast of {other} accepted"
            );
            let mut g = gate("cal", "cpi", GateStatus::Pass, None);
            g.decision_time = other;
            assert!(
                with_gates(&gate_decls, &[g]).is_err(),
                "gate outcome of {other} accepted"
            );
        }
    }

    /// Mutations M01-M04: REDUCE multipliers compound and malformed gate outcomes are refused.
    #[test]
    fn gate_outcomes_compound_and_malformed_ones_are_rejected() {
        let decls = [
            gate_decl("a", "event_gate", "ra"),
            gate_decl("b", "event_gate", "rb"),
        ];
        let a = gate("a", "ra", GateStatus::Reduce, Some(dec!(0.5)));
        let b = gate("b", "rb", GateStatus::Reduce, Some(dec!(0.4)));
        let out = with_gates(&decls, &[a.clone(), b.clone()]).unwrap();
        assert_eq!(out.gate_size_multiplier, dec!(0.20));

        for m in [dec!(0), dec!(-0.5), dec!(1.5)] {
            let bad = gate("a", "ra", GateStatus::Reduce, Some(m));
            assert!(with_gates(&decls, &[bad, b.clone()]).is_err(), "{m}");
        }
        assert!(with_gates(&decls, &[a.clone(), a.clone(), b.clone()]).is_err());
        // Correct outcomes plus one that reports a rule the source never declared.
        let wrong_rule = gate("a", "other_rule", GateStatus::Pass, None);
        assert!(with_gates(&decls, &[a, b, wrong_rule]).is_err());
    }

    /// Mutations M05-M06: reported family must match, and regime context must be usable.
    #[test]
    fn family_mismatch_and_invalid_regime_are_rejected() {
        let decls = [forecast_decl("ewmac", "trend_following")];
        assert!(combine_forecasts_and_gates(
            &decls,
            &[fv("ewmac", "carry", dec!(10))],
            &[],
            None,
            &cfg(),
            t0()
        )
        .is_err());
        for (label, m) in [("", dec!(1)), ("trend", dec!(0)), ("trend", dec!(-1))] {
            let regime = RegimeSizingContext {
                regime_label: label.to_string(),
                size_multiplier: m,
            };
            let fvs = [fv("ewmac", "trend_following", dec!(10))];
            assert!(
                combine_forecasts_and_gates(&decls, &fvs, &[], Some(regime), &cfg(), t0()).is_err(),
                "regime '{label}' x{m} accepted"
            );
        }
    }
}
