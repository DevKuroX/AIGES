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

use crate::calendar::{VenueHolidayConfig, VenueHolidayEntry, HOLIDAY_OWNER_CONFIG_REASON};
use crate::decision::{
    CommissionCostModel, ComponentRate, CostModel, EventGateConfig, GapProfileConfig,
    GapProfileEntry, RiskMasterRules, RolloverProfile, SpreadCostModel, SwapCostModel,
    Tier1MasterRules,
};
use crate::error::{DomainError, DomainResult};
use crate::identity::MarketClass;
use crate::profile::{MarketProfileSpec, TickSizeTier};

pub const MASTER_RULES_EXPLORATORY_P0_VERSION: &str = "master-rules-exploratory-p0-v0.1";
pub const MASTER_RULES_TIER1_EXPLORATORY_VERSION: &str = "master-rules-tier1-exploratory-v0.1";
pub const GAP_PROFILE_SYNTHETIC_TEST_VERSION: &str = "gap-profile-synthetic-test-v0.1";
pub const GAP_PROFILE_STATUS_SYNTHETIC_TEST: &str = "synthetic_test_only";
pub const GAP_PROFILE_STATUS_EXPLORATORY_OD22: &str = "exploratory_assumption_od22_open";
pub const COST_MODEL_IDX_EXPLORATORY_VERSION: &str = "idx-cost-exploratory-v0.2";
/// Synthetic non-IDX universal-model instance used in unit tests to prove
/// per-lot commission, bid/ask spread, swap/rollover, and leverage components.
/// It is never loaded by the IDX worker path.
pub const COST_MODEL_SYNTHETIC_FOREX_VERSION: &str = "fx-cost-synthetic-v0.1";
const KNOWN_COST_MODEL_VERSIONS: [&str; 2] = [
    COST_MODEL_IDX_EXPLORATORY_VERSION,
    COST_MODEL_SYNTHETIC_FOREX_VERSION,
];
/// Required swap rate unit for per-night swap models.
pub const SWAP_UNIT_ACCOUNT_CURRENCY_PER_LOT_PER_NIGHT: &str = "account_currency_per_lot_per_night";
/// Exploratory/test label required on every config document while OD-03 is open.
pub const CONFIG_STATUS_EXPLORATORY_OD03: &str = "exploratory_assumption_od03_open";
/// Market Profile specification (G-15, ARCHITECTURE Bab 7.4). The version string
/// is kept identical to the legacy `profile_version` so Research outputs do not change.
pub const MARKET_PROFILE_IDX_EQUITY_VERSION: &str = "idx-profile-v0.1";
pub const MARKET_PROFILE_IDX_EQUITY_STATUS: &str = "exploratory_p0_idx_equity_spec";
pub const MARKET_PROFILE_IDX_EQUITY_SOURCE: &str = "config/market_profile.idx_equity_v0_1.toml";
/// Event Gate shock-detection configuration (G-06, T0-14). Values are the legacy
/// in-code constants moved to versioned, hashed data unchanged.
pub const EVENT_GATE_EXPLORATORY_P0_VERSION: &str = "event-gate-exploratory-p0-v0.1";
pub const EVENT_GATE_EXPLORATORY_P0_STATUS: &str = "exploratory_p0_event_gate";
pub const EVENT_GATE_EXPLORATORY_P0_SOURCE: &str = "config/event_gate.idx_exploratory_v0_1.toml";
/// Owner-maintained venue holiday config for venues without provider holiday feeds (`F-34`).
pub const VENUE_HOLIDAYS_EXNESS_FX_VERSION: &str = "exness_fx_holidays_v0.1";
pub const VENUE_HOLIDAYS_OWNER_SOURCE: &str = "owner_config_unverified";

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
    account_currency: Option<String>,
    contract_size: Option<String>,
    spread: Option<RawSpread>,
    commission: Option<RawCommission>,
    swap: Option<RawSwap>,
    slippage_bps_per_side: Option<String>,
    margin: Option<RawMargin>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpread {
    mode: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCommission {
    buy_bps: Option<String>,
    sell_bps: Option<String>,
    per_lot_per_side: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSwap {
    mode: Option<String>,
    long_per_lot_per_night: Option<String>,
    short_per_lot_per_night: Option<String>,
    unit: Option<String>,
    rollover_time: Option<String>,
    rollover_timezone: Option<String>,
    day_multipliers: Option<RawDayMultipliers>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDayMultipliers {
    monday: Option<String>,
    tuesday: Option<String>,
    wednesday: Option<String>,
    thursday: Option<String>,
    friday: Option<String>,
    saturday: Option<String>,
    sunday: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMargin {
    leverage: Option<String>,
}

fn parse_component_rate(
    field: &str,
    raw: &str,
    allow_negative: bool,
) -> DomainResult<ComponentRate> {
    let trimmed = raw.trim();
    if trimmed == "not_applicable" {
        return Ok(ComponentRate::NotApplicable);
    }
    let value = parse_decimal(field, trimmed)?;
    if !allow_negative && value < Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be >= 0 or 'not_applicable', got {value}"
        )));
    }
    Ok(ComponentRate::Rate(value))
}

fn validate_hhmm(field: &str, raw: &str) -> DomainResult<String> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split(':');
    let (Some(h), Some(m), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be HH:MM, got '{raw}'"
        )));
    };
    let hours = h.parse::<u32>().map_err(|_| {
        DomainError::ValidationError(format!("config field '{field}' must be HH:MM, got '{raw}'"))
    })?;
    let minutes = m.parse::<u32>().map_err(|_| {
        DomainError::ValidationError(format!("config field '{field}' must be HH:MM, got '{raw}'"))
    })?;
    if h.len() != 2 || m.len() != 2 || hours > 23 || minutes > 59 {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be HH:MM (00:00..23:59), got '{raw}'"
        )));
    }
    Ok(trimmed.to_string())
}

/// Parses and validates a universal cost & margin model TOML document fail-closed.
/// Every component must be declared explicitly; `not_applicable` is a distinct
/// state, never a fabricated zero.
pub fn load_cost_model_from_str(content: &str) -> DomainResult<CostModel> {
    let raw: RawCostModel = toml::from_str(content)
        .map_err(|err| DomainError::ValidationError(format!("invalid cost model TOML: {err}")))?;

    let version = required(raw.version, "version")?;
    if !KNOWN_COST_MODEL_VERSIONS.contains(&version.as_str()) {
        return Err(DomainError::ValidationError(format!(
            "unknown cost model config version '{version}' (known: {})",
            KNOWN_COST_MODEL_VERSIONS.join(", ")
        )));
    }
    let status = required(raw.status, "status")?;
    if status != CONFIG_STATUS_EXPLORATORY_OD03 {
        return Err(DomainError::ValidationError(format!(
            "cost model config status must be '{CONFIG_STATUS_EXPLORATORY_OD03}', got '{status}'"
        )));
    }

    let account_currency = required(raw.account_currency, "account_currency")?;
    if account_currency.trim().is_empty() {
        return Err(DomainError::ValidationError(
            "config field 'account_currency' must not be empty".to_string(),
        ));
    }

    let contract_size = parse_decimal(
        "contract_size",
        &required(raw.contract_size, "contract_size")?,
    )?;
    if contract_size <= Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field 'contract_size' must be > 0, got {contract_size}"
        )));
    }

    let spread_raw = required(raw.spread, "spread")?;
    let spread_mode = required(spread_raw.mode, "spread.mode")?;
    let spread = match spread_mode.as_str() {
        "not_applicable" => SpreadCostModel::NotApplicable,
        "bid_ask" => SpreadCostModel::BidAsk,
        other => {
            return Err(DomainError::ValidationError(format!(
                "config field 'spread.mode' must be 'not_applicable' or 'bid_ask', got '{other}'"
            )))
        }
    };

    let commission_raw = required(raw.commission, "commission")?;
    let buy_bps = parse_component_rate(
        "commission.buy_bps",
        &required(commission_raw.buy_bps, "commission.buy_bps")?,
        false,
    )?;
    let sell_bps = parse_component_rate(
        "commission.sell_bps",
        &required(commission_raw.sell_bps, "commission.sell_bps")?,
        false,
    )?;
    let per_lot_per_side = parse_component_rate(
        "commission.per_lot_per_side",
        &required(
            commission_raw.per_lot_per_side,
            "commission.per_lot_per_side",
        )?,
        false,
    )?;
    let commission = CommissionCostModel {
        buy_bps,
        sell_bps,
        per_lot_per_side,
    };

    let swap_raw = required(raw.swap, "swap")?;
    let swap_mode = required(swap_raw.mode, "swap.mode")?;
    let swap = match swap_mode.as_str() {
        "not_applicable" => {
            for (field, present) in [
                (
                    "swap.long_per_lot_per_night",
                    swap_raw.long_per_lot_per_night.is_some(),
                ),
                (
                    "swap.short_per_lot_per_night",
                    swap_raw.short_per_lot_per_night.is_some(),
                ),
                ("swap.unit", swap_raw.unit.is_some()),
                ("swap.rollover_time", swap_raw.rollover_time.is_some()),
                (
                    "swap.rollover_timezone",
                    swap_raw.rollover_timezone.is_some(),
                ),
                ("swap.day_multipliers", swap_raw.day_multipliers.is_some()),
            ] {
                if present {
                    return Err(DomainError::ValidationError(format!(
                        "config field '{field}' must not be set when swap.mode = 'not_applicable'"
                    )));
                }
            }
            SwapCostModel::NotApplicable
        }
        "per_night" => {
            let long_per_lot_per_night = parse_decimal(
                "swap.long_per_lot_per_night",
                &required(
                    swap_raw.long_per_lot_per_night,
                    "swap.long_per_lot_per_night",
                )?,
            )?;
            let short_per_lot_per_night = parse_decimal(
                "swap.short_per_lot_per_night",
                &required(
                    swap_raw.short_per_lot_per_night,
                    "swap.short_per_lot_per_night",
                )?,
            )?;
            let unit = required(swap_raw.unit, "swap.unit")?;
            if unit != SWAP_UNIT_ACCOUNT_CURRENCY_PER_LOT_PER_NIGHT {
                return Err(DomainError::ValidationError(format!(
                    "config field 'swap.unit' must be '{SWAP_UNIT_ACCOUNT_CURRENCY_PER_LOT_PER_NIGHT}', got '{unit}'"
                )));
            }
            let rollover_time = validate_hhmm(
                "swap.rollover_time",
                &required(swap_raw.rollover_time, "swap.rollover_time")?,
            )?;
            let rollover_timezone = required(swap_raw.rollover_timezone, "swap.rollover_timezone")?;
            if rollover_timezone.trim().is_empty() {
                return Err(DomainError::ValidationError(
                    "config field 'swap.rollover_timezone' must not be empty".to_string(),
                ));
            }
            let dm = required(swap_raw.day_multipliers, "swap.day_multipliers")?;
            let day_fields = [
                ("monday", dm.monday),
                ("tuesday", dm.tuesday),
                ("wednesday", dm.wednesday),
                ("thursday", dm.thursday),
                ("friday", dm.friday),
                ("saturday", dm.saturday),
                ("sunday", dm.sunday),
            ];
            let mut day_multipliers = [Decimal::ZERO; 7];
            for (idx, (name, value)) in day_fields.into_iter().enumerate() {
                let field = format!("swap.day_multipliers.{name}");
                let multiplier = parse_decimal(&field, &required(value, &field)?)?;
                if multiplier < Decimal::ZERO {
                    return Err(DomainError::ValidationError(format!(
                        "config field '{field}' must be >= 0, got {multiplier}"
                    )));
                }
                day_multipliers[idx] = multiplier;
            }
            SwapCostModel::PerNight {
                long_per_lot_per_night,
                short_per_lot_per_night,
                rollover: Box::new(RolloverProfile {
                    time: rollover_time,
                    timezone: rollover_timezone,
                    unit,
                    day_multipliers,
                }),
            }
        }
        other => {
            return Err(DomainError::ValidationError(format!(
                "config field 'swap.mode' must be 'not_applicable' or 'per_night', got '{other}'"
            )))
        }
    };

    let slippage_bps_per_side = parse_decimal(
        "slippage_bps_per_side",
        &required(raw.slippage_bps_per_side, "slippage_bps_per_side")?,
    )?;
    require_non_negative("slippage_bps_per_side", slippage_bps_per_side)?;

    let margin_raw = required(raw.margin, "margin")?;
    let margin_leverage = parse_decimal(
        "margin.leverage",
        &required(margin_raw.leverage, "margin.leverage")?,
    )?;
    if margin_leverage <= Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field 'margin.leverage' must be > 0, got {margin_leverage}"
        )));
    }

    Ok(CostModel {
        version,
        sha256: config_sha256(content),
        account_currency,
        contract_size,
        spread,
        commission,
        swap,
        slippage_bps_per_side,
        margin_leverage,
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEventGateConfig {
    version: Option<String>,
    status: Option<String>,
    shock_move_lockout_pct: Option<String>,
    shock_range_warning_pct: Option<String>,
}

fn require_percent(field: &str, value: Decimal) -> DomainResult<()> {
    if value <= Decimal::ZERO || value > Decimal::from(100) {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be > 0 and <= 100, got {value}"
        )));
    }
    Ok(())
}

/// Parses and validates an Event Gate configuration TOML document fail-closed.
/// Shock thresholds are data, not code; missing/invalid fields are errors.
pub fn load_event_gate_config_from_str(content: &str) -> DomainResult<EventGateConfig> {
    let raw: RawEventGateConfig = toml::from_str(content)
        .map_err(|err| DomainError::ValidationError(format!("invalid event gate TOML: {err}")))?;

    let version = required(raw.version, "version")?;
    if version != EVENT_GATE_EXPLORATORY_P0_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown event gate config version '{version}' (known: {EVENT_GATE_EXPLORATORY_P0_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != EVENT_GATE_EXPLORATORY_P0_STATUS {
        return Err(DomainError::ValidationError(format!(
            "event gate config status must be '{EVENT_GATE_EXPLORATORY_P0_STATUS}', got '{status}'"
        )));
    }
    let shock_move_lockout_pct = parse_decimal(
        "shock_move_lockout_pct",
        &required(raw.shock_move_lockout_pct, "shock_move_lockout_pct")?,
    )?;
    require_percent("shock_move_lockout_pct", shock_move_lockout_pct)?;
    let shock_range_warning_pct = parse_decimal(
        "shock_range_warning_pct",
        &required(raw.shock_range_warning_pct, "shock_range_warning_pct")?,
    )?;
    require_percent("shock_range_warning_pct", shock_range_warning_pct)?;

    Ok(EventGateConfig {
        version,
        sha256: config_sha256(content),
        shock_move_lockout_pct,
        shock_range_warning_pct,
    })
}

/// Loads an Event Gate configuration TOML file fail-closed.
pub fn load_event_gate_config(path: &Path) -> DomainResult<EventGateConfig> {
    load_event_gate_config_from_str(&read_config_file(path)?)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVenueHolidayEntry {
    date: Option<String>,
    name: Option<String>,
    hours_status: Option<String>,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVenueHolidayConfig {
    version: Option<String>,
    venue_id: Option<String>,
    source: Option<String>,
    source_url: Option<String>,
    accessed_utc: Option<String>,
    holidays: Option<Vec<RawVenueHolidayEntry>>,
}

/// Parses and validates a versioned venue holiday TOML document fail-closed (`F-34`).
pub fn load_venue_holidays_config_from_str(content: &str) -> DomainResult<VenueHolidayConfig> {
    let raw: RawVenueHolidayConfig = toml::from_str(content)
        .map_err(|err| DomainError::ValidationError(format!("invalid holiday TOML: {err}")))?;
    let version = required(raw.version, "version")?;
    if version != VENUE_HOLIDAYS_EXNESS_FX_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unsupported holiday config version '{version}' (expected '{VENUE_HOLIDAYS_EXNESS_FX_VERSION}')"
        )));
    }
    let venue_id = required(raw.venue_id, "venue_id")?;
    if venue_id.trim().is_empty() {
        return Err(DomainError::ValidationError(
            "config field 'venue_id' must be non-empty".to_string(),
        ));
    }
    let source = required(raw.source, "source")?;
    if source != VENUE_HOLIDAYS_OWNER_SOURCE {
        return Err(DomainError::ValidationError(format!(
            "config field 'source' must be '{VENUE_HOLIDAYS_OWNER_SOURCE}', got '{source}'"
        )));
    }
    let source_url = required(raw.source_url, "source_url")?;
    if !source_url.starts_with("https://") {
        return Err(DomainError::ValidationError(
            "config field 'source_url' must be an https:// URL".to_string(),
        ));
    }
    let accessed_utc = required(raw.accessed_utc, "accessed_utc")?;
    if chrono::NaiveDate::parse_from_str(accessed_utc.trim(), "%Y-%m-%d").is_err() {
        return Err(DomainError::ValidationError(format!(
            "config field 'accessed_utc' must be YYYY-MM-DD, got '{accessed_utc}'"
        )));
    }
    let raw_entries = required(raw.holidays, "holidays")?;
    let mut holidays = Vec::with_capacity(raw_entries.len());
    for (idx, item) in raw_entries.into_iter().enumerate() {
        let date_s = required(item.date, &format!("holidays[{idx}].date"))?;
        let date = chrono::NaiveDate::parse_from_str(date_s.trim(), "%Y-%m-%d").map_err(|err| {
            DomainError::ValidationError(format!(
                "invalid holiday date '{date_s}' at holidays[{idx}]: {err}"
            ))
        })?;
        let name = required(item.name, &format!("holidays[{idx}].name"))?;
        let hours_status = required(item.hours_status, &format!("holidays[{idx}].hours_status"))?;
        let reason = required(item.reason, &format!("holidays[{idx}].reason"))?;
        if reason != HOLIDAY_OWNER_CONFIG_REASON {
            return Err(DomainError::ValidationError(format!(
                "holidays[{idx}].reason must be '{HOLIDAY_OWNER_CONFIG_REASON}', got '{reason}'"
            )));
        }
        holidays.push(VenueHolidayEntry {
            date,
            name,
            hours_status,
            reason,
        });
    }
    Ok(VenueHolidayConfig {
        version,
        sha256: config_sha256(content),
        venue_id,
        source,
        source_url,
        accessed_utc,
        holidays,
    })
}

/// Loads a versioned venue holiday TOML file fail-closed (`F-34`).
pub fn load_venue_holidays_config(path: &Path) -> DomainResult<VenueHolidayConfig> {
    load_venue_holidays_config_from_str(&read_config_file(path)?)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTier1MasterRules {
    version: Option<String>,
    status: Option<String>,
    max_trade_risk_pct: Option<String>,
    max_margin_utilization_pct: Option<String>,
    min_net_rr: Option<String>,
    max_effective_leverage: Option<String>,
    stressed_budget_multiplier_m: Option<String>,
    max_gross_exposure_pct: Option<String>,
    max_instrument_exposure_pct: Option<String>,
    max_currency_exposure_pct: Option<String>,
    max_asset_class_exposure_pct: Option<String>,
}

fn require_positive(field: &str, value: Decimal) -> DomainResult<()> {
    if value <= Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be > 0, got {value}"
        )));
    }
    Ok(())
}

/// Parses and validates a universal Tier-1 master rules TOML document fail-closed (B-04a, ADR-032).
pub fn load_tier1_master_rules_from_str(content: &str) -> DomainResult<Tier1MasterRules> {
    let raw: RawTier1MasterRules = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid tier1 master rules TOML: {err}"))
    })?;

    let version = required(raw.version, "version")?;
    if version != MASTER_RULES_TIER1_EXPLORATORY_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown tier1 master rules config version '{version}' (known: {MASTER_RULES_TIER1_EXPLORATORY_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != CONFIG_STATUS_EXPLORATORY_OD03 {
        return Err(DomainError::ValidationError(format!(
            "tier1 master rules config status must be '{CONFIG_STATUS_EXPLORATORY_OD03}', got '{status}'"
        )));
    }

    let max_trade_risk_pct = parse_decimal(
        "max_trade_risk_pct",
        &required(raw.max_trade_risk_pct, "max_trade_risk_pct")?,
    )?;
    require_fraction("max_trade_risk_pct", max_trade_risk_pct)?;

    let max_margin_utilization_pct = parse_decimal(
        "max_margin_utilization_pct",
        &required(raw.max_margin_utilization_pct, "max_margin_utilization_pct")?,
    )?;
    require_fraction("max_margin_utilization_pct", max_margin_utilization_pct)?;

    let min_net_rr = parse_decimal("min_net_rr", &required(raw.min_net_rr, "min_net_rr")?)?;
    require_positive("min_net_rr", min_net_rr)?;

    let max_effective_leverage = parse_decimal(
        "max_effective_leverage",
        &required(raw.max_effective_leverage, "max_effective_leverage")?,
    )?;
    require_positive("max_effective_leverage", max_effective_leverage)?;

    let stressed_budget_multiplier_m = parse_decimal(
        "stressed_budget_multiplier_m",
        &required(
            raw.stressed_budget_multiplier_m,
            "stressed_budget_multiplier_m",
        )?,
    )?;
    if stressed_budget_multiplier_m < Decimal::ONE {
        return Err(DomainError::ValidationError(format!(
            "config field 'stressed_budget_multiplier_m' must be >= 1, got {stressed_budget_multiplier_m}"
        )));
    }

    let max_gross_exposure_pct = parse_decimal(
        "max_gross_exposure_pct",
        &required(raw.max_gross_exposure_pct, "max_gross_exposure_pct")?,
    )?;
    require_positive("max_gross_exposure_pct", max_gross_exposure_pct)?;

    let max_instrument_exposure_pct = parse_decimal(
        "max_instrument_exposure_pct",
        &required(
            raw.max_instrument_exposure_pct,
            "max_instrument_exposure_pct",
        )?,
    )?;
    require_positive("max_instrument_exposure_pct", max_instrument_exposure_pct)?;

    let max_currency_exposure_pct = parse_decimal(
        "max_currency_exposure_pct",
        &required(raw.max_currency_exposure_pct, "max_currency_exposure_pct")?,
    )?;
    require_positive("max_currency_exposure_pct", max_currency_exposure_pct)?;

    let max_asset_class_exposure_pct = parse_decimal(
        "max_asset_class_exposure_pct",
        &required(
            raw.max_asset_class_exposure_pct,
            "max_asset_class_exposure_pct",
        )?,
    )?;
    require_positive("max_asset_class_exposure_pct", max_asset_class_exposure_pct)?;

    Ok(Tier1MasterRules {
        version,
        sha256: config_sha256(content),
        status,
        max_trade_risk_pct,
        max_margin_utilization_pct,
        min_net_rr,
        max_effective_leverage,
        stressed_budget_multiplier_m,
        max_gross_exposure_pct,
        max_instrument_exposure_pct,
        max_currency_exposure_pct,
        max_asset_class_exposure_pct,
    })
}

/// Loads a universal Tier-1 master rules TOML file fail-closed (B-04a).
pub fn load_tier1_master_rules(path: &Path) -> DomainResult<Tier1MasterRules> {
    load_tier1_master_rules_from_str(&read_config_file(path)?)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGapProfileEntry {
    canonical_instrument: Option<String>,
    gap_price: Option<String>,
    methodology: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGapProfileConfig {
    version: Option<String>,
    status: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    recorded_at: Option<String>,
    instruments: Option<Vec<RawGapProfileEntry>>,
}

/// Parses and validates a versioned gap profile TOML document fail-closed (FR-RISK-19, ADR-032).
pub fn load_gap_profile_config_from_str(content: &str) -> DomainResult<GapProfileConfig> {
    let raw: RawGapProfileConfig = toml::from_str(content)
        .map_err(|err| DomainError::ValidationError(format!("invalid gap profile TOML: {err}")))?;

    let version = required(raw.version, "version")?;
    if version != GAP_PROFILE_SYNTHETIC_TEST_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown gap profile config version '{version}' (known: {GAP_PROFILE_SYNTHETIC_TEST_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != GAP_PROFILE_STATUS_SYNTHETIC_TEST && status != GAP_PROFILE_STATUS_EXPLORATORY_OD22
    {
        return Err(DomainError::ValidationError(format!(
            "gap profile config status must be '{GAP_PROFILE_STATUS_SYNTHETIC_TEST}' or '{GAP_PROFILE_STATUS_EXPLORATORY_OD22}', got '{status}'"
        )));
    }

    let valid_from_raw = required(raw.valid_from, "valid_from")?;
    let valid_from = crate::provenance::utc_from_text(&valid_from_raw)?;
    let valid_to_raw = required(raw.valid_to, "valid_to")?;
    let valid_to = crate::provenance::utc_from_text(&valid_to_raw)?;
    if valid_to < valid_from {
        return Err(DomainError::ValidationError(format!(
            "gap profile valid_to ({valid_to}) must be >= valid_from ({valid_from})"
        )));
    }
    let recorded_at_raw = required(raw.recorded_at, "recorded_at")?;
    let recorded_at = crate::provenance::utc_from_text(&recorded_at_raw)?;

    let raw_entries = required(raw.instruments, "instruments")?;
    let mut instruments = Vec::with_capacity(raw_entries.len());
    for (idx, item) in raw_entries.into_iter().enumerate() {
        let canonical_instrument = required(
            item.canonical_instrument,
            &format!("instruments[{idx}].canonical_instrument"),
        )?;
        if canonical_instrument.trim().is_empty() {
            return Err(DomainError::ValidationError(format!(
                "instruments[{idx}].canonical_instrument must be non-empty"
            )));
        }
        let gap_price = parse_decimal(
            &format!("instruments[{idx}].gap_price"),
            &required(item.gap_price, &format!("instruments[{idx}].gap_price"))?,
        )?;
        require_non_negative(&format!("instruments[{idx}].gap_price"), gap_price)?;
        let methodology = required(item.methodology, &format!("instruments[{idx}].methodology"))?;
        if methodology.trim().is_empty() {
            return Err(DomainError::ValidationError(format!(
                "instruments[{idx}].methodology must be non-empty"
            )));
        }
        instruments.push(GapProfileEntry {
            canonical_instrument: canonical_instrument.trim().to_string(),
            gap_price,
            methodology: methodology.trim().to_string(),
        });
    }

    Ok(GapProfileConfig {
        version,
        sha256: config_sha256(content),
        status,
        valid_from,
        valid_to,
        recorded_at,
        instruments,
    })
}

/// Loads a versioned gap profile TOML file fail-closed (FR-RISK-19).
pub fn load_gap_profile_config(path: &Path) -> DomainResult<GapProfileConfig> {
    load_gap_profile_config_from_str(&read_config_file(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    const RULES_TOML: &str = include_str!("../../../config/master_rules.idx_exploratory_p0.toml");
    const COST_TOML: &str = include_str!("../../../config/cost_model.idx_exploratory_v0_2.toml");

    const FX_SYNTHETIC_TOML: &str = r#"
version = "fx-cost-synthetic-v0.1"
status = "exploratory_assumption_od03_open"
account_currency = "USD"
contract_size = "100000"
slippage_bps_per_side = "0"

[spread]
mode = "bid_ask"

[commission]
buy_bps = "not_applicable"
sell_bps = "not_applicable"
per_lot_per_side = "3.50"

[swap]
mode = "per_night"
long_per_lot_per_night = "-7"
short_per_lot_per_night = "2"
unit = "account_currency_per_lot_per_night"
rollover_time = "17:00"
rollover_timezone = "America/New_York"

[swap.day_multipliers]
monday = "1"
tuesday = "1"
wednesday = "3"
thursday = "1"
friday = "1"
saturday = "0"
sunday = "0"

[margin]
leverage = "100"
"#;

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
        assert_eq!(cost.account_currency, "IDR");
        assert_eq!(cost.contract_size, dec!(100));
        assert_eq!(cost.spread, SpreadCostModel::NotApplicable);
        assert_eq!(cost.commission.buy_bps, ComponentRate::Rate(dec!(15)));
        assert_eq!(cost.commission.sell_bps, ComponentRate::Rate(dec!(25)));
        assert_eq!(
            cost.commission.per_lot_per_side,
            ComponentRate::NotApplicable
        );
        assert_eq!(cost.swap, SwapCostModel::NotApplicable);
        assert_eq!(cost.slippage_bps_per_side, dec!(10));
        assert_eq!(cost.margin_leverage, dec!(1));
        assert_eq!(cost.sha256, config_sha256(COST_TOML));
        assert_eq!(cost.sha256.len(), 64);
        assert!(cost.sha256.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn synthetic_forex_universal_model_parses_all_components() {
        let cost = load_cost_model_from_str(FX_SYNTHETIC_TOML).unwrap();
        assert_eq!(cost.version, COST_MODEL_SYNTHETIC_FOREX_VERSION);
        assert_eq!(cost.account_currency, "USD");
        assert_eq!(cost.contract_size, dec!(100_000));
        assert_eq!(cost.spread, SpreadCostModel::BidAsk);
        assert_eq!(cost.commission.buy_bps, ComponentRate::NotApplicable);
        assert_eq!(cost.commission.sell_bps, ComponentRate::NotApplicable);
        assert_eq!(
            cost.commission.per_lot_per_side,
            ComponentRate::Rate(dec!(3.50))
        );
        assert_eq!(cost.slippage_bps_per_side, dec!(0));
        assert_eq!(cost.margin_leverage, dec!(100));
        match &cost.swap {
            SwapCostModel::PerNight {
                long_per_lot_per_night,
                short_per_lot_per_night,
                rollover,
            } => {
                assert_eq!(*long_per_lot_per_night, dec!(-7));
                assert_eq!(*short_per_lot_per_night, dec!(2));
                assert_eq!(rollover.time, "17:00");
                assert_eq!(rollover.timezone, "America/New_York");
                assert_eq!(rollover.unit, SWAP_UNIT_ACCOUNT_CURRENCY_PER_LOT_PER_NIGHT);
                assert_eq!(
                    rollover.day_multipliers,
                    [
                        dec!(1),
                        dec!(1),
                        dec!(3),
                        dec!(1),
                        dec!(1),
                        dec!(0),
                        dec!(0)
                    ]
                );
            }
            other => panic!("expected per_night swap, got {other:?}"),
        }
        assert_eq!(cost.sha256, config_sha256(FX_SYNTHETIC_TOML));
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
            "account_currency",
            "contract_size",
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
        for field in [
            "buy_bps =",
            "sell_bps =",
            "per_lot_per_side =",
            "[spread]",
            "[commission]",
            "[swap]",
            "[margin]",
            "leverage =",
        ] {
            let err = load_cost_model_from_str(&without_line(COST_TOML, field))
                .expect_err("missing cost model component must be rejected");
            assert!(
                err.to_string().contains("missing required config field")
                    || err.to_string().contains("invalid cost model TOML"),
                "field {field}: {err}"
            );
        }
        // Missing swap rollover sub-field on a per-night model.
        let missing_day = without_line(FX_SYNTHETIC_TOML, "monday =");
        assert_ne!(missing_day, FX_SYNTHETIC_TOML);
        assert!(load_cost_model_from_str(&missing_day).is_err());
        let missing_time = without_line(FX_SYNTHETIC_TOML, "rollover_time =");
        assert!(load_cost_model_from_str(&missing_time).is_err());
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
        let wrong = COST_TOML.replace("buy_bps = \"15\"", "buy_bps = \"fifteen\"");
        assert!(load_cost_model_from_str(&wrong).is_err());
        // Unquoted numeric instead of decimal string.
        let wrong = COST_TOML.replace("contract_size = \"100\"", "contract_size = 100");
        assert!(load_cost_model_from_str(&wrong).is_err());
        let wrong = COST_TOML.replace("leverage = \"1\"", "leverage = 1");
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
            ("buy_bps = \"15\"", "buy_bps = \"-1\""),
            ("sell_bps = \"25\"", "sell_bps = \"-1\""),
            (
                "per_lot_per_side = \"not_applicable\"",
                "per_lot_per_side = \"-1\"",
            ),
            (
                "slippage_bps_per_side = \"10\"",
                "slippage_bps_per_side = \"-1\"",
            ),
            ("contract_size = \"100\"", "contract_size = \"0\""),
            ("leverage = \"1\"", "leverage = \"0\""),
        ] {
            let mutated = COST_TOML.replace(from, to);
            assert_ne!(mutated, COST_TOML, "case {to} did not replace");
            assert!(load_cost_model_from_str(&mutated).is_err());
        }
        for (from, to) in [
            ("rollover_time = \"17:00\"", "rollover_time = \"25:00\""),
            ("rollover_time = \"17:00\"", "rollover_time = \"17\""),
            (
                "rollover_timezone = \"America/New_York\"",
                "rollover_timezone = \"\"",
            ),
            ("wednesday = \"3\"", "wednesday = \"-1\""),
            (
                "unit = \"account_currency_per_lot_per_night\"",
                "unit = \"pips\"",
            ),
            ("leverage = \"100\"", "leverage = \"0\""),
        ] {
            let mutated = FX_SYNTHETIC_TOML.replace(from, to);
            assert_ne!(mutated, FX_SYNTHETIC_TOML, "case {to} did not replace");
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

        let wrong_cost_status = COST_TOML.replace(CONFIG_STATUS_EXPLORATORY_OD03, "final");
        assert!(load_cost_model_from_str(&wrong_cost_status).is_err());

        let unknown_cost_field = format!("{COST_TOML}\nunknown_field = \"x\"\n");
        assert!(load_cost_model_from_str(&unknown_cost_field).is_err());

        // "not_applicable" is explicit, not a silent zero, and must not carry
        // contradictory component fields.
        let conflict = COST_TOML.replacen("[swap]", "[swap]\nlong_per_lot_per_night = \"-7\"", 1);
        assert_ne!(conflict, COST_TOML);
        assert!(load_cost_model_from_str(&conflict).is_err());
        let bad_spread_mode = COST_TOML.replace("mode = \"not_applicable\"", "mode = \"zero\"");
        assert!(load_cost_model_from_str(&bad_spread_mode).is_err());
        let bad_swap_mode = FX_SYNTHETIC_TOML.replace("mode = \"per_night\"", "mode = \"zero\"");
        assert!(load_cost_model_from_str(&bad_swap_mode).is_err());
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
        assert!(load_event_gate_config(Path::new("definitely-missing-event-gate.toml")).is_err());
    }

    const EVENT_GATE_TOML: &str =
        include_str!("../../../config/event_gate.idx_exploratory_v0_1.toml");

    #[test]
    fn repo_event_gate_config_loads_legacy_thresholds_with_canonical_hash() {
        let config = load_event_gate_config_from_str(EVENT_GATE_TOML).unwrap();
        assert_eq!(config.version, EVENT_GATE_EXPLORATORY_P0_VERSION);
        assert_eq!(config.shock_move_lockout_pct, dec!(15));
        assert_eq!(config.shock_range_warning_pct, dec!(18));
        assert_eq!(config.sha256, config_sha256(EVENT_GATE_TOML));
        assert_eq!(config.sha256.len(), 64);
        assert!(config.sha256.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn event_gate_config_rejects_missing_invalid_and_unknown_fields_fail_closed() {
        for prefix in [
            "version",
            "status",
            "shock_move_lockout_pct",
            "shock_range_warning_pct",
        ] {
            let mutated = without_line(EVENT_GATE_TOML, prefix);
            assert!(
                load_event_gate_config_from_str(&mutated).is_err(),
                "missing event gate field must be rejected: {prefix}"
            );
        }
        // Wrong type: numeric instead of decimal string.
        let wrong_type = EVENT_GATE_TOML.replace(
            "shock_range_warning_pct = \"18\"",
            "shock_range_warning_pct = 18",
        );
        assert_ne!(wrong_type, EVENT_GATE_TOML);
        assert!(load_event_gate_config_from_str(&wrong_type).is_err());
        // Unparseable decimal string.
        let bad_decimal = EVENT_GATE_TOML.replace(
            "shock_move_lockout_pct = \"15\"",
            "shock_move_lockout_pct = \"fifteen\"",
        );
        assert!(load_event_gate_config_from_str(&bad_decimal).is_err());
        // Out-of-range values.
        for (from, to) in [
            (
                "shock_move_lockout_pct = \"15\"",
                "shock_move_lockout_pct = \"0\"",
            ),
            (
                "shock_move_lockout_pct = \"15\"",
                "shock_move_lockout_pct = \"-1\"",
            ),
            (
                "shock_range_warning_pct = \"18\"",
                "shock_range_warning_pct = \"101\"",
            ),
        ] {
            let mutated = EVENT_GATE_TOML.replace(from, to);
            assert_ne!(mutated, EVENT_GATE_TOML);
            assert!(load_event_gate_config_from_str(&mutated).is_err());
        }
        // Unknown version / status / field.
        let unknown_version = EVENT_GATE_TOML.replace(
            EVENT_GATE_EXPLORATORY_P0_VERSION,
            "event-gate-exploratory-p0-v9.9",
        );
        assert!(load_event_gate_config_from_str(&unknown_version).is_err());
        let wrong_status = EVENT_GATE_TOML.replace(EVENT_GATE_EXPLORATORY_P0_STATUS, "final");
        assert!(load_event_gate_config_from_str(&wrong_status).is_err());
        let unknown_field = format!("{EVENT_GATE_TOML}\nunknown_field = \"x\"\n");
        assert!(load_event_gate_config_from_str(&unknown_field).is_err());
    }

    #[test]
    fn repo_venue_holidays_config_loads_with_hash_and_rejects_unknown_fields() {
        const HOLIDAYS_TOML: &str =
            include_str!("../../../config/venue_holidays.exness_fx_v0_1.toml");
        let cfg = load_venue_holidays_config_from_str(HOLIDAYS_TOML)
            .expect("repo venue holidays config must load");
        assert_eq!(cfg.version, VENUE_HOLIDAYS_EXNESS_FX_VERSION);
        assert_eq!(cfg.source, VENUE_HOLIDAYS_OWNER_SOURCE);
        assert_eq!(cfg.sha256.len(), 64);
        assert_eq!(cfg.holidays.len(), 2);
        assert!(cfg
            .holiday_on(chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap())
            .is_some());
        assert!(cfg
            .holiday_on(chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap())
            .is_some());
        let bad = format!("{HOLIDAYS_TOML}\nextra = 1\n");
        assert!(load_venue_holidays_config_from_str(&bad).is_err());
    }

    #[test]
    fn repo_tier1_master_rules_and_gap_profile_configs_load_and_fail_closed() {
        const TIER1_TOML: &str =
            include_str!("../../../config/master_rules.tier1_exploratory_v0_1.toml");
        const GAP_TOML: &str = include_str!("../../../config/gap_profile.synthetic_test_v0_1.toml");
        const FX_COST_TOML: &str =
            include_str!("../../../config/cost_model.fx_exploratory_v0_1.toml");

        let rules = load_tier1_master_rules_from_str(TIER1_TOML)
            .expect("repo tier1 master rules config must load");
        assert_eq!(rules.version, MASTER_RULES_TIER1_EXPLORATORY_VERSION);
        assert_eq!(rules.status, CONFIG_STATUS_EXPLORATORY_OD03);
        assert_eq!(rules.sha256.len(), 64);
        assert_eq!(rules.max_trade_risk_pct, dec!(0.01));
        assert_eq!(rules.max_margin_utilization_pct, dec!(0.30));
        assert_eq!(rules.min_net_rr, dec!(1.50));
        assert_eq!(rules.max_effective_leverage, dec!(10.0));
        assert_eq!(rules.stressed_budget_multiplier_m, dec!(2.0));

        // Fail-closed on unknown field, wrong status, or invalid multiplier < 1
        assert!(
            load_tier1_master_rules_from_str(&format!("{TIER1_TOML}\nextra = \"1\"\n")).is_err()
        );
        assert!(load_tier1_master_rules_from_str(
            &TIER1_TOML.replace(CONFIG_STATUS_EXPLORATORY_OD03, "final")
        )
        .is_err());
        assert!(load_tier1_master_rules_from_str(&TIER1_TOML.replace(
            "stressed_budget_multiplier_m = \"2.0\"",
            "stressed_budget_multiplier_m = \"0.5\""
        ))
        .is_err());

        let gap = load_gap_profile_config_from_str(GAP_TOML)
            .expect("repo synthetic gap profile config must load");
        assert_eq!(gap.version, GAP_PROFILE_SYNTHETIC_TEST_VERSION);
        assert_eq!(gap.status, GAP_PROFILE_STATUS_SYNTHETIC_TEST);
        assert_eq!(gap.sha256.len(), 64);
        assert_eq!(gap.instruments.len(), 3);
        let t_ok = crate::provenance::utc_from_text("2026-12-20T12:00:00Z").unwrap();
        assert_eq!(
            gap.gap_for("EURUSD", t_ok).map(|e| e.gap_price),
            Some(dec!(0.0020))
        );
        // Before recorded_at -> None (no lookahead)
        let t_early = crate::provenance::utc_from_text("2026-12-19T00:00:00Z").unwrap();
        assert!(gap.gap_for("EURUSD", t_early).is_none());
        // Expired -> None
        let t_late = crate::provenance::utc_from_text("2027-02-01T00:00:00Z").unwrap();
        assert!(gap.gap_for("EURUSD", t_late).is_none());
        // Unknown status or negative gap -> Err
        assert!(load_gap_profile_config_from_str(
            &GAP_TOML.replace(GAP_PROFILE_STATUS_SYNTHETIC_TEST, "production")
        )
        .is_err());
        assert!(load_gap_profile_config_from_str(
            &GAP_TOML.replace("gap_price = \"0.0020\"", "gap_price = \"-0.0010\"")
        )
        .is_err());

        let fx_cost =
            load_cost_model_from_str(FX_COST_TOML).expect("repo fx cost model config must load");
        assert_eq!(fx_cost.version, COST_MODEL_SYNTHETIC_FOREX_VERSION);
        assert_eq!(fx_cost.account_currency, "USD");
    }
}
