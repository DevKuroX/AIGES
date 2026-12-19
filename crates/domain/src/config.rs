//! Versioned TOML configuration loader (ADR-032, G-10).
//!
//! Master rules and the legacy IDX cost model are data, not code: they are read
//! from versioned TOML files under `config/` and every loaded value carries the
//! document `version` and the SHA-256 of the canonical file content. Parsing is
//! fail-closed: missing fields, wrong types, out-of-range values, unknown fields,
//! unknown versions, and missing files are all errors — there are no silent
//! defaults.

use std::path::Path;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::decision::{CostModel, RiskMasterRules};
use crate::error::{DomainError, DomainResult};
use crate::identity::MarketClass;
use crate::profile::{MarketProfileSpec, TickSizeTier};

pub const MASTER_RULES_EXPLORATORY_P0_VERSION: &str = "master-rules-exploratory-p0-v0.1";
pub const COST_MODEL_IDX_EXPLORATORY_VERSION: &str = "idx-cost-exploratory-v0.1";
/// Exploratory/test label required on every config document while OD-03 is open.
pub const CONFIG_STATUS_EXPLORATORY_OD03: &str = "exploratory_assumption_od03_open";
/// Market Profile specification (G-15, ARCHITECTURE Bab 7.4). The version string
/// is kept identical to the legacy `profile_version` so Research outputs do not change.
pub const MARKET_PROFILE_IDX_EQUITY_VERSION: &str = "idx-profile-v0.1";
pub const MARKET_PROFILE_IDX_EQUITY_STATUS: &str = "exploratory_p0_idx_equity_spec";
pub const MARKET_PROFILE_IDX_EQUITY_SOURCE: &str = "config/market_profile.idx_equity_v0_1.toml";

/// Canonical text of a config document: LF line endings, no trailing whitespace,
/// exactly one trailing newline. Hashing this form keeps the SHA-256 identical
/// across platforms and git autocrlf settings.
pub fn canonical_config_text(content: &str) -> String {
    let lf = content.replace("\r\n", "\n").replace('\r', "\n");
    format!("{}\n", lf.trim_end())
}

/// SHA-256 (lowercase hex) of the canonical config content.
pub fn config_sha256(content: &str) -> String {
    hex::encode(Sha256::digest(canonical_config_text(content).as_bytes()))
}

fn read_config_file(path: &Path) -> DomainResult<String> {
    std::fs::read_to_string(path).map_err(|err| {
        DomainError::IoError(format!(
            "failed to read config file '{}': {err}",
            path.display()
        ))
    })
}

fn required<T>(value: Option<T>, field: &str) -> DomainResult<T> {
    value.ok_or_else(|| {
        DomainError::ValidationError(format!("missing required config field '{field}'"))
    })
}

fn parse_decimal(field: &str, raw: &str) -> DomainResult<Decimal> {
    Decimal::from_str(raw.trim()).map_err(|err| {
        DomainError::ValidationError(format!(
            "config field '{field}' must be a decimal string, got '{raw}': {err}"
        ))
    })
}

fn require_fraction(field: &str, value: Decimal) -> DomainResult<()> {
    if value <= Decimal::ZERO || value > Decimal::ONE {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be > 0 and <= 1, got {value}"
        )));
    }
    Ok(())
}

fn require_non_negative(field: &str, value: Decimal) -> DomainResult<()> {
    if value < Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be >= 0, got {value}"
        )));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMasterRules {
    version: Option<String>,
    status: Option<String>,
    max_margin_utilization_pct: Option<String>,
    max_trade_risk_pct: Option<String>,
    gap_stress_multiplier: Option<String>,
    min_net_rr: Option<String>,
    soft_daily_loss_pct: Option<String>,
    hard_daily_loss_pct: Option<String>,
    max_concurrent_positions: Option<i64>,
}

/// Parses and validates a master rules TOML document fail-closed.
pub fn load_master_rules_from_str(content: &str) -> DomainResult<RiskMasterRules> {
    let raw: RawMasterRules = toml::from_str(content)
        .map_err(|err| DomainError::ValidationError(format!("invalid master rules TOML: {err}")))?;

    let version = required(raw.version, "version")?;
    if version != MASTER_RULES_EXPLORATORY_P0_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown master rules config version '{version}' (known: {MASTER_RULES_EXPLORATORY_P0_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != CONFIG_STATUS_EXPLORATORY_OD03 {
        return Err(DomainError::ValidationError(format!(
            "master rules config status must be '{CONFIG_STATUS_EXPLORATORY_OD03}', got '{status}'"
        )));
    }

    let max_margin_utilization_pct = parse_decimal(
        "max_margin_utilization_pct",
        &required(raw.max_margin_utilization_pct, "max_margin_utilization_pct")?,
    )?;
    require_fraction("max_margin_utilization_pct", max_margin_utilization_pct)?;

    let max_trade_risk_pct = parse_decimal(
        "max_trade_risk_pct",
        &required(raw.max_trade_risk_pct, "max_trade_risk_pct")?,
    )?;
    require_fraction("max_trade_risk_pct", max_trade_risk_pct)?;

    let gap_stress_multiplier = parse_decimal(
        "gap_stress_multiplier",
        &required(raw.gap_stress_multiplier, "gap_stress_multiplier")?,
    )?;
    if gap_stress_multiplier < Decimal::ONE {
        return Err(DomainError::ValidationError(format!(
            "config field 'gap_stress_multiplier' must be >= 1, got {gap_stress_multiplier}"
        )));
    }

    let min_net_rr = parse_decimal("min_net_rr", &required(raw.min_net_rr, "min_net_rr")?)?;
    if min_net_rr <= Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field 'min_net_rr' must be > 0, got {min_net_rr}"
        )));
    }

    let soft_daily_loss_pct = parse_decimal(
        "soft_daily_loss_pct",
        &required(raw.soft_daily_loss_pct, "soft_daily_loss_pct")?,
    )?;
    require_fraction("soft_daily_loss_pct", soft_daily_loss_pct)?;

    let hard_daily_loss_pct = parse_decimal(
        "hard_daily_loss_pct",
        &required(raw.hard_daily_loss_pct, "hard_daily_loss_pct")?,
    )?;
    require_fraction("hard_daily_loss_pct", hard_daily_loss_pct)?;
    if hard_daily_loss_pct < soft_daily_loss_pct {
        return Err(DomainError::ValidationError(format!(
            "config field 'hard_daily_loss_pct' ({hard_daily_loss_pct}) must be >= 'soft_daily_loss_pct' ({soft_daily_loss_pct})"
        )));
    }

    let max_concurrent_positions =
        required(raw.max_concurrent_positions, "max_concurrent_positions")?;
    if max_concurrent_positions < 1 {
        return Err(DomainError::ValidationError(format!(
            "config field 'max_concurrent_positions' must be >= 1, got {max_concurrent_positions}"
        )));
    }

    Ok(RiskMasterRules {
        rules_version: version,
        rules_sha256: config_sha256(content),
        max_margin_utilization_pct,
        max_trade_risk_pct,
        gap_stress_multiplier,
        min_net_rr,
        soft_daily_loss_pct,
        hard_daily_loss_pct,
        max_concurrent_positions: max_concurrent_positions as usize,
    })
}

/// Loads a master rules TOML file fail-closed.
pub fn load_master_rules(path: &Path) -> DomainResult<RiskMasterRules> {
    load_master_rules_from_str(&read_config_file(path)?)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCostModel {
    version: Option<String>,
    status: Option<String>,
    buy_fee_bps: Option<String>,
    sell_fee_and_tax_bps: Option<String>,
    slippage_bps_per_side: Option<String>,
}

/// Parses and validates a cost model TOML document fail-closed.
pub fn load_cost_model_from_str(content: &str) -> DomainResult<CostModel> {
    let raw: RawCostModel = toml::from_str(content)
        .map_err(|err| DomainError::ValidationError(format!("invalid cost model TOML: {err}")))?;

    let version = required(raw.version, "version")?;
    if version != COST_MODEL_IDX_EXPLORATORY_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown cost model config version '{version}' (known: {COST_MODEL_IDX_EXPLORATORY_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != CONFIG_STATUS_EXPLORATORY_OD03 {
        return Err(DomainError::ValidationError(format!(
            "cost model config status must be '{CONFIG_STATUS_EXPLORATORY_OD03}', got '{status}'"
        )));
    }

    let buy_fee_bps = parse_decimal("buy_fee_bps", &required(raw.buy_fee_bps, "buy_fee_bps")?)?;
    require_non_negative("buy_fee_bps", buy_fee_bps)?;

    let sell_fee_and_tax_bps = parse_decimal(
        "sell_fee_and_tax_bps",
        &required(raw.sell_fee_and_tax_bps, "sell_fee_and_tax_bps")?,
    )?;
    require_non_negative("sell_fee_and_tax_bps", sell_fee_and_tax_bps)?;

    let slippage_bps_per_side = parse_decimal(
        "slippage_bps_per_side",
        &required(raw.slippage_bps_per_side, "slippage_bps_per_side")?,
    )?;
    require_non_negative("slippage_bps_per_side", slippage_bps_per_side)?;

    Ok(CostModel {
        version,
        sha256: config_sha256(content),
        buy_fee_bps,
        sell_fee_and_tax_bps,
        slippage_bps_per_side,
    })
}

/// Loads a cost model TOML file fail-closed.
pub fn load_cost_model(path: &Path) -> DomainResult<CostModel> {
    load_cost_model_from_str(&read_config_file(path)?)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMarketProfileSpec {
    version: Option<String>,
    status: Option<String>,
    market_class: Option<String>,
    currency: Option<String>,
    lot_size: Option<String>,
    session_timezone: Option<String>,
    daily_price_limit_pct: Option<String>,
    tick_tiers: Option<Vec<RawTickSizeTier>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTickSizeTier {
    min_price_inclusive: Option<String>,
    max_price_exclusive: Option<String>,
    tick_size: Option<String>,
}

/// Parses and validates a Market Profile specification TOML document fail-closed.
/// Tick tiers, lot size, currency, session timezone, and price limit live in data,
/// never in code; missing/invalid fields are errors.
pub fn load_market_profile_spec_from_str(content: &str) -> DomainResult<MarketProfileSpec> {
    let raw: RawMarketProfileSpec = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid market profile TOML: {err}"))
    })?;

    let version = required(raw.version, "version")?;
    if version != MARKET_PROFILE_IDX_EQUITY_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown market profile config version '{version}' (known: {MARKET_PROFILE_IDX_EQUITY_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != MARKET_PROFILE_IDX_EQUITY_STATUS {
        return Err(DomainError::ValidationError(format!(
            "market profile config status must be '{MARKET_PROFILE_IDX_EQUITY_STATUS}', got '{status}'"
        )));
    }
    let market_class_raw = required(raw.market_class, "market_class")?;
    let market_class = match market_class_raw.as_str() {
        "equity" => MarketClass::Equity,
        other => {
            return Err(DomainError::ValidationError(format!(
                "unsupported market profile market_class '{other}' (supported: equity)"
            )))
        }
    };
    let currency = required(raw.currency, "currency")?;
    if currency.trim().is_empty() {
        return Err(DomainError::ValidationError(
            "config field 'currency' must not be empty".to_string(),
        ));
    }
    let lot_size = parse_decimal("lot_size", &required(raw.lot_size, "lot_size")?)?;
    if lot_size <= Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field 'lot_size' must be > 0, got {lot_size}"
        )));
    }
    let session_timezone = required(raw.session_timezone, "session_timezone")?;
    if session_timezone.trim().is_empty() {
        return Err(DomainError::ValidationError(
            "config field 'session_timezone' must not be empty".to_string(),
        ));
    }
    let daily_price_limit_pct = match raw.daily_price_limit_pct {
        None => None,
        Some(raw_pct) => {
            let pct = parse_decimal("daily_price_limit_pct", &raw_pct)?;
            require_fraction("daily_price_limit_pct", pct)?;
            Some(pct)
        }
    };

    let raw_tiers = required(raw.tick_tiers, "tick_tiers")?;
    if raw_tiers.is_empty() {
        return Err(DomainError::ValidationError(
            "config field 'tick_tiers' must contain at least one tier".to_string(),
        ));
    }
    let mut tick_tiers = Vec::with_capacity(raw_tiers.len());
    let total = raw_tiers.len();
    for (idx, raw_tier) in raw_tiers.into_iter().enumerate() {
        let field = |name: &str| format!("tick_tiers[{idx}].{name}");
        let min_price_inclusive = parse_decimal(
            &field("min_price_inclusive"),
            &required(raw_tier.min_price_inclusive, &field("min_price_inclusive"))?,
        )?;
        let tick_size = parse_decimal(
            &field("tick_size"),
            &required(raw_tier.tick_size, &field("tick_size"))?,
        )?;
        let max_price_exclusive = match raw_tier.max_price_exclusive {
            None => None,
            Some(raw_max) => Some(parse_decimal(&field("max_price_exclusive"), &raw_max)?),
        };
        if min_price_inclusive < Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "{} must be >= 0, got {min_price_inclusive}",
                field("min_price_inclusive")
            )));
        }
        if tick_size <= Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "{} must be > 0, got {tick_size}",
                field("tick_size")
            )));
        }
        if let Some(max) = max_price_exclusive {
            if max <= min_price_inclusive {
                return Err(DomainError::ValidationError(format!(
                    "{} ({max}) must be > {} ({min_price_inclusive})",
                    field("max_price_exclusive"),
                    field("min_price_inclusive")
                )));
            }
        }
        let is_last = idx + 1 == total;
        if is_last && max_price_exclusive.is_some() {
            return Err(DomainError::ValidationError(
                "the last tick tier must be open-ended (max_price_exclusive absent)".to_string(),
            ));
        }
        if !is_last && max_price_exclusive.is_none() {
            return Err(DomainError::ValidationError(format!(
                "{} is missing but only the last tick tier may omit max_price_exclusive",
                field("max_price_exclusive")
            )));
        }
        tick_tiers.push(TickSizeTier {
            min_price_inclusive,
            max_price_exclusive,
            tick_size,
        });
    }
    if tick_tiers[0].min_price_inclusive != Decimal::ZERO {
        return Err(DomainError::ValidationError(
            "the first tick tier must start at min_price_inclusive = 0".to_string(),
        ));
    }
    for pair in tick_tiers.windows(2) {
        if pair[0].max_price_exclusive != Some(pair[1].min_price_inclusive) {
            return Err(DomainError::ValidationError(format!(
                "tick tiers must be contiguous and ascending: tier ending {:?} does not meet next tier starting {}",
                pair[0].max_price_exclusive, pair[1].min_price_inclusive
            )));
        }
    }

    Ok(MarketProfileSpec {
        version,
        sha256: config_sha256(content),
        market_class,
        currency,
        lot_size,
        session_timezone,
        daily_price_limit_pct,
        tick_tiers,
        source: MARKET_PROFILE_IDX_EQUITY_SOURCE.to_string(),
    })
}

/// Loads a Market Profile specification TOML file fail-closed.
pub fn load_market_profile_spec(path: &Path) -> DomainResult<MarketProfileSpec> {
    load_market_profile_spec_from_str(&read_config_file(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    const RULES_TOML: &str = include_str!("../../../config/master_rules.idx_exploratory_p0.toml");
    const COST_TOML: &str = include_str!("../../../config/cost_model.idx_exploratory_v0_1.toml");

    fn without_line(content: &str, prefix: &str) -> String {
        content
            .lines()
            .filter(|line| !line.trim_start().starts_with(prefix))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn repo_config_files_load_with_legacy_values_and_canonical_hash() {
        let rules = load_master_rules_from_str(RULES_TOML).unwrap();
        assert_eq!(rules.rules_version, MASTER_RULES_EXPLORATORY_P0_VERSION);
        // G-10: 30% is the ACCOUNT MARGIN LIMIT, not a per-position allocation cap.
        assert_eq!(rules.max_margin_utilization_pct, dec!(0.30));
        assert_eq!(rules.max_trade_risk_pct, dec!(0.01));
        assert_eq!(rules.gap_stress_multiplier, dec!(1.50));
        assert_eq!(rules.min_net_rr, dec!(1.50));
        assert_eq!(rules.soft_daily_loss_pct, dec!(0.03));
        assert_eq!(rules.hard_daily_loss_pct, dec!(0.05));
        assert_eq!(rules.max_concurrent_positions, 3);
        assert_eq!(rules.rules_sha256, config_sha256(RULES_TOML));
        assert_eq!(rules.rules_sha256.len(), 64);
        assert!(rules.rules_sha256.chars().all(|c| c.is_ascii_hexdigit()));

        let cost = load_cost_model_from_str(COST_TOML).unwrap();
        assert_eq!(cost.version, COST_MODEL_IDX_EXPLORATORY_VERSION);
        assert_eq!(cost.buy_fee_bps, dec!(15));
        assert_eq!(cost.sell_fee_and_tax_bps, dec!(25));
        assert_eq!(cost.slippage_bps_per_side, dec!(10));
        assert_eq!(cost.sha256, config_sha256(COST_TOML));
        assert_eq!(cost.sha256.len(), 64);
    }

    #[test]
    fn canonical_hash_ignores_line_endings_and_trailing_whitespace() {
        let lf = "version = \"x\"\nvalue = \"1\"\n";
        let crlf = "version = \"x\"\r\nvalue = \"1\"\r\n\r\n  \r\n";
        assert_eq!(config_sha256(lf), config_sha256(crlf));
        assert_ne!(
            config_sha256(lf),
            config_sha256("version = \"x\"\nvalue = \"2\"\n")
        );
    }

    #[test]
    fn missing_required_field_is_rejected_fail_closed() {
        for field in [
            "version",
            "status",
            "max_margin_utilization_pct",
            "max_trade_risk_pct",
            "gap_stress_multiplier",
            "min_net_rr",
            "soft_daily_loss_pct",
            "hard_daily_loss_pct",
            "max_concurrent_positions",
        ] {
            let err = load_master_rules_from_str(&without_line(RULES_TOML, field))
                .expect_err("missing master rules field must be rejected");
            assert!(
                err.to_string().contains("missing required config field")
                    || err.to_string().contains("invalid master rules TOML"),
                "field {field}: {err}"
            );
        }
        for field in [
            "version",
            "status",
            "buy_fee_bps",
            "sell_fee_and_tax_bps",
            "slippage_bps_per_side",
        ] {
            let err = load_cost_model_from_str(&without_line(COST_TOML, field))
                .expect_err("missing cost model field must be rejected");
            assert!(
                err.to_string().contains("missing required config field")
                    || err.to_string().contains("invalid cost model TOML"),
                "field {field}: {err}"
            );
        }
    }

    #[test]
    fn wrong_type_is_rejected_fail_closed() {
        // Unquoted TOML float instead of a decimal string.
        let wrong =
            RULES_TOML.replace("max_trade_risk_pct = \"0.01\"", "max_trade_risk_pct = 0.01");
        assert!(load_master_rules_from_str(&wrong).is_err());
        // String instead of integer.
        let wrong = RULES_TOML.replace(
            "max_concurrent_positions = 3",
            "max_concurrent_positions = \"3\"",
        );
        assert!(load_master_rules_from_str(&wrong).is_err());
        // Unparseable decimal string.
        let wrong = COST_TOML.replace("buy_fee_bps = \"15\"", "buy_fee_bps = \"fifteen\"");
        assert!(load_cost_model_from_str(&wrong).is_err());
    }

    #[test]
    fn out_of_range_values_are_rejected_fail_closed() {
        let cases = [
            (
                "max_margin_utilization_pct = \"0.30\"",
                "max_margin_utilization_pct = \"0\"",
            ),
            (
                "max_margin_utilization_pct = \"0.30\"",
                "max_margin_utilization_pct = \"1.01\"",
            ),
            (
                "max_trade_risk_pct = \"0.01\"",
                "max_trade_risk_pct = \"-0.01\"",
            ),
            (
                "gap_stress_multiplier = \"1.50\"",
                "gap_stress_multiplier = \"0.50\"",
            ),
            ("min_net_rr = \"1.50\"", "min_net_rr = \"0\""),
            (
                "soft_daily_loss_pct = \"0.03\"",
                "soft_daily_loss_pct = \"0\"",
            ),
            (
                "hard_daily_loss_pct = \"0.05\"",
                "hard_daily_loss_pct = \"0.02\"",
            ),
            (
                "max_concurrent_positions = 3",
                "max_concurrent_positions = 0",
            ),
        ];
        for (from, to) in cases {
            let mutated = RULES_TOML.replace(from, to);
            assert_ne!(mutated, RULES_TOML, "case {to} did not replace");
            assert!(
                load_master_rules_from_str(&mutated).is_err(),
                "out-of-range master rules must be rejected: {to}"
            );
        }
        for (from, to) in [
            ("buy_fee_bps = \"15\"", "buy_fee_bps = \"-1\""),
            (
                "sell_fee_and_tax_bps = \"25\"",
                "sell_fee_and_tax_bps = \"-1\"",
            ),
            (
                "slippage_bps_per_side = \"10\"",
                "slippage_bps_per_side = \"-1\"",
            ),
        ] {
            let mutated = COST_TOML.replace(from, to);
            assert_ne!(mutated, COST_TOML, "case {to} did not replace");
            assert!(load_cost_model_from_str(&mutated).is_err());
        }
    }

    #[test]
    fn unknown_version_status_or_field_is_rejected() {
        let unknown_version = RULES_TOML.replace(
            MASTER_RULES_EXPLORATORY_P0_VERSION,
            "master-rules-exploratory-p0-v9.9",
        );
        let err = load_master_rules_from_str(&unknown_version).unwrap_err();
        assert!(err
            .to_string()
            .contains("unknown master rules config version"));

        let wrong_status = RULES_TOML.replace(CONFIG_STATUS_EXPLORATORY_OD03, "final");
        assert!(load_master_rules_from_str(&wrong_status).is_err());

        let unknown_field = format!("{RULES_TOML}\nunknown_field = \"x\"\n");
        assert!(load_master_rules_from_str(&unknown_field).is_err());

        let unknown_cost_version = COST_TOML.replace(
            COST_MODEL_IDX_EXPLORATORY_VERSION,
            "idx-cost-exploratory-v9.9",
        );
        let err = load_cost_model_from_str(&unknown_cost_version).unwrap_err();
        assert!(err
            .to_string()
            .contains("unknown cost model config version"));
    }

    const PROFILE_TOML: &str = include_str!("../../../config/market_profile.idx_equity_v0_1.toml");

    #[test]
    fn repo_market_profile_config_loads_with_tick_tiers_and_canonical_hash() {
        let spec = load_market_profile_spec_from_str(PROFILE_TOML).unwrap();
        assert_eq!(spec.version, MARKET_PROFILE_IDX_EQUITY_VERSION);
        assert_eq!(spec.market_class, MarketClass::Equity);
        assert_eq!(spec.currency, "IDR");
        assert_eq!(spec.lot_size, dec!(100));
        assert_eq!(spec.session_timezone, "Asia/Jakarta");
        assert_eq!(spec.daily_price_limit_pct, None);
        assert_eq!(spec.source, MARKET_PROFILE_IDX_EQUITY_SOURCE);
        assert_eq!(spec.sha256, config_sha256(PROFILE_TOML));
        assert_eq!(spec.sha256.len(), 64);
        assert_eq!(spec.tick_tiers.len(), 5);
        let expected = [
            (dec!(0), Some(dec!(200)), dec!(1)),
            (dec!(200), Some(dec!(500)), dec!(2)),
            (dec!(500), Some(dec!(2000)), dec!(5)),
            (dec!(2000), Some(dec!(5000)), dec!(10)),
            (dec!(5000), None, dec!(25)),
        ];
        for (tier, (min, max, tick)) in spec.tick_tiers.iter().zip(expected) {
            assert_eq!(tier.min_price_inclusive, min);
            assert_eq!(tier.max_price_exclusive, max);
            assert_eq!(tier.tick_size, tick);
        }
    }

    #[test]
    fn market_profile_missing_or_invalid_fields_are_rejected_fail_closed() {
        for prefix in [
            "version",
            "status",
            "market_class",
            "currency",
            "lot_size",
            "session_timezone",
            "[[tick_tiers]]",
        ] {
            let mutated = if prefix == "[[tick_tiers]]" {
                PROFILE_TOML
                    .split("[[tick_tiers]]")
                    .next()
                    .unwrap()
                    .to_string()
            } else {
                without_line(PROFILE_TOML, prefix)
            };
            assert!(
                load_market_profile_spec_from_str(&mutated).is_err(),
                "missing market profile field must be rejected: {prefix}"
            );
        }
        // Missing tier sub-field (line-ending agnostic: checkout may use LF or CRLF).
        let missing_tick = without_line(PROFILE_TOML, "tick_size = \"1\"");
        assert_ne!(missing_tick, PROFILE_TOML);
        assert!(load_market_profile_spec_from_str(&missing_tick).is_err());
        // Wrong type: numeric instead of decimal string.
        let wrong_type = PROFILE_TOML.replace("lot_size = \"100\"", "lot_size = 100");
        assert!(load_market_profile_spec_from_str(&wrong_type).is_err());
        // Unknown version / status / field / market class.
        let unknown_version =
            PROFILE_TOML.replace(MARKET_PROFILE_IDX_EQUITY_VERSION, "idx-profile-v9.9");
        assert!(load_market_profile_spec_from_str(&unknown_version).is_err());
        let wrong_status = PROFILE_TOML.replace(MARKET_PROFILE_IDX_EQUITY_STATUS, "final");
        assert!(load_market_profile_spec_from_str(&wrong_status).is_err());
        let unknown_field = format!("{PROFILE_TOML}\nunknown = \"x\"\n");
        assert!(load_market_profile_spec_from_str(&unknown_field).is_err());
        let unknown_class =
            PROFILE_TOML.replace("market_class = \"equity\"", "market_class = \"crypto\"");
        assert!(load_market_profile_spec_from_str(&unknown_class).is_err());
        // Out-of-range and malformed tick tiers.
        let zero_lot = PROFILE_TOML.replace("lot_size = \"100\"", "lot_size = \"0\"");
        assert!(load_market_profile_spec_from_str(&zero_lot).is_err());
        let zero_tick = PROFILE_TOML.replace("tick_size = \"25\"", "tick_size = \"0\"");
        assert!(load_market_profile_spec_from_str(&zero_tick).is_err());
        let gap_tier = PROFILE_TOML.replace(
            "max_price_exclusive = \"500\"",
            "max_price_exclusive = \"600\"",
        );
        assert!(load_market_profile_spec_from_str(&gap_tier).is_err());
        let closed_last = format!("{PROFILE_TOML}\nmax_price_exclusive = \"10000\"\n");
        assert!(load_market_profile_spec_from_str(&closed_last).is_err());
        let zero_start = PROFILE_TOML.replace(
            "min_price_inclusive = \"0\"",
            "min_price_inclusive = \"10\"",
        );
        assert!(load_market_profile_spec_from_str(&zero_start).is_err());
        assert!(
            load_market_profile_spec(Path::new("definitely-missing-market-profile.toml")).is_err()
        );
    }

    #[test]
    fn loading_a_missing_file_is_an_error() {
        assert!(load_master_rules(Path::new("definitely-missing-master-rules.toml")).is_err());
        assert!(load_cost_model(Path::new("definitely-missing-cost-model.toml")).is_err());
    }
}
