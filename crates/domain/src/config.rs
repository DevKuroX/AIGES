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

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::calendar::{
    RegularWeekSession, UnverifiedDateEntry, VenueClosureKind, VenueHolidayConfig,
    VenueHolidayEntry, VenueRegularWeekEntry,
};
use crate::decision::{
    CommissionCostModel, ComponentRate, CostModel, EventGateConfig, GapProfileConfig,
    GapProfileEntry, RiskMasterRules, RolloverProfile, SpreadCostModel, SwapCostModel,
    Tier1MasterRules,
};
use crate::error::{DomainError, DomainResult};
use crate::identity::{
    CanonicalInstrumentId, ContractType, CurrencyCode, ListingId, MarketClass, ProviderId, Symbol,
    VenueId,
};
use crate::profile::{
    ListingMarketProfile, MarketProfileSpec, ProviderHealthThresholdPair,
    ProviderHealthThresholdsSpec, RegistryProfileBundle, TickSizeTier,
};

pub const MASTER_RULES_EXPLORATORY_P0_VERSION: &str = "master-rules-exploratory-p0-v0.1";
pub const MASTER_RULES_TIER1_EXPLORATORY_VERSION: &str = "master-rules-tier1-exploratory-v0.1";
pub const MASTER_RULES_TIER1_EXPLORATORY_V0_2_VERSION: &str = "master-rules-tier1-exploratory-v0.2";
pub const GAP_PROFILE_SYNTHETIC_TEST_VERSION: &str = "gap-profile-synthetic-test-v0.1";
pub const GAP_PROFILE_STATUS_SYNTHETIC_TEST: &str = "synthetic_test_only";
pub const GAP_PROFILE_STATUS_EXPLORATORY_OD22: &str = "exploratory_assumption_od22_open";
/// Calibrated, production-eligible gap profile status (OD-22e, B-04b). `synthetic_test_only`
/// remains accepted by the loader for fixtures but is rejected on the production path (F-75).
pub const GAP_PROFILE_STATUS_CALIBRATED_OD22: &str = "calibrated_exploratory_od22";
/// Version of the conditional gap profile schema calibrated from provider H1 bid/ask bars
/// with an explicit point-in-time `data_cutoff` (OD-22e, K-41, P0B-14).
pub const GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION: &str = "gap-profile-exness-fx-h1-v0.2";
/// Mandatory disclosure label when a gap profile created after `decision_time` is used
/// retrospectively (K-41).
pub const RETROSPECTIVE_GAP_PROFILE_LABEL: &str =
    "retrospective simulation using a newly created risk profile";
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
/// Versioned per-instrument venue calendar config (`K-25`, `F-34`, P0A-17).
pub const VENUE_CALENDAR_EXNESS_VERSION: &str = "exness_calendar_v0.3";
pub const VENUE_CALENDAR_EXNESS_DEFAULT_PATH: &str = "config/venue_calendar.exness_v0_3.toml";
pub const VENUE_CALENDAR_MAX_WINDOW_DAYS: i64 = 366;
pub const VENUE_HOLIDAYS_EXNESS_FX_VENUE_ID: &str = "EXNESS_FX";
pub const VENUE_HOLIDAYS_OWNER_SOURCE: &str = "owner_config_unverified";

/// Extended venue calendar v0.4 (P0A-25, K-54): covers 2025-10-01..=2028-01-31 (853 days).
/// Maximum window is 1100 days; v0.3 loaders still enforce their 366-day limit.
pub const VENUE_CALENDAR_EXNESS_V4_VERSION: &str = "exness_calendar_v0.4";
pub const VENUE_CALENDAR_EXNESS_V4_DEFAULT_PATH: &str = "config/venue_calendar.exness_v0_4.toml";
pub const VENUE_CALENDAR_MAX_WINDOW_DAYS_V4: i64 = 1100;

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
    // Every accepted market profile version is IDX, which trades in Jakarta time by definition.
    if session_timezone != "Asia/Jakarta" {
        return Err(DomainError::ValidationError(format!(
            "config field 'session_timezone' must be 'Asia/Jakarta' for IDX, got '{session_timezone}'"
        )));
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

/// Format version/status accepted by `load_registry_profile_bundle_from_str` (P0A-07).
pub const REGISTRY_PROFILE_BUNDLE_VERSION: &str = "registry-profile-v1";
pub const REGISTRY_PROFILE_BUNDLE_STATUS: &str = "p0a07_registry_market_profile_v1";
/// Format version/status accepted by `load_provider_health_thresholds_from_str` (`FR-DATA-12` design).
pub const PROVIDER_HEALTH_THRESHOLDS_VERSION: &str = "provider-health-thresholds-v0.1";
pub const PROVIDER_HEALTH_THRESHOLDS_STATUS: &str = "exploratory_p0_design";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegistryProfileBundle {
    version: Option<String>,
    status: Option<String>,
    source: Option<String>,
    profiles: Option<Vec<RawListingMarketProfile>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawListingMarketProfile {
    listing_id: Option<String>,
    canonical_instrument_id: Option<String>,
    market_class: Option<String>,
    venue_id: Option<String>,
    provider_id: Option<String>,
    symbol: Option<String>,
    contract_type: Option<String>,
    base_currency: Option<String>,
    quote_currency: Option<String>,
    price_currency: Option<String>,
    settlement_currency: Option<String>,
    contract_size: Option<String>,
    lot_min: Option<String>,
    lot_step: Option<String>,
    lot_max: Option<String>,
    min_notional: Option<String>,
    point_digits: Option<u8>,
    tick_tiers: Option<Vec<RawTickSizeTier>>,
    session_timezone: Option<String>,
    calendar_venue_id: Option<String>,
    daily_price_limit_pct: Option<String>,
    profile_version: Option<String>,
    origin_mode: Option<String>,
    observed_at: Option<String>,
    recorded_at: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
}

fn parse_registry_tick_tiers(
    context: &str,
    raw_tiers: Vec<RawTickSizeTier>,
) -> DomainResult<Vec<TickSizeTier>> {
    if raw_tiers.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "{context}: tick_tiers must contain at least one tier"
        )));
    }
    let mut tick_tiers = Vec::with_capacity(raw_tiers.len());
    let total = raw_tiers.len();
    for (idx, raw_tier) in raw_tiers.into_iter().enumerate() {
        let field = |name: &str| format!("{context}.tick_tiers[{idx}].{name}");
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
            return Err(DomainError::ValidationError(format!(
                "{context}: last tick tier must be open-ended (max_price_exclusive absent)"
            )));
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
        return Err(DomainError::ValidationError(format!(
            "{context}: the first tick tier must start at min_price_inclusive = 0"
        )));
    }
    for pair in tick_tiers.windows(2) {
        if pair[0].max_price_exclusive != Some(pair[1].min_price_inclusive) {
            return Err(DomainError::ValidationError(format!(
                "{context}: tick tiers must be contiguous and ascending: tier ending {:?} does not meet next tier starting {}",
                pair[0].max_price_exclusive, pair[1].min_price_inclusive
            )));
        }
    }
    Ok(tick_tiers)
}

fn parse_contract_type(raw: &str) -> DomainResult<ContractType> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "spot" => Ok(ContractType::Spot),
        "cfd" => Ok(ContractType::Cfd),
        "future" => Ok(ContractType::Future),
        other => Err(DomainError::ValidationError(format!(
            "unknown contract_type '{other}' in registry market profile"
        ))),
    }
}

/// Parses and validates a multi-class registry market profile bundle TOML document.
/// Fail-closed: unknown versions/fields, invalid contract grids, dishonest
/// `observed_point_in_time` claims, and overlapping intervals for one listing are errors.
pub fn load_registry_profile_bundle_from_str(content: &str) -> DomainResult<RegistryProfileBundle> {
    let raw: RawRegistryProfileBundle = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid registry market profile TOML: {err}"))
    })?;
    let version = required(raw.version, "version")?;
    if version != REGISTRY_PROFILE_BUNDLE_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown registry market profile version '{version}' (known: {REGISTRY_PROFILE_BUNDLE_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != REGISTRY_PROFILE_BUNDLE_STATUS {
        return Err(DomainError::ValidationError(format!(
            "registry market profile status must be '{REGISTRY_PROFILE_BUNDLE_STATUS}', got '{status}'"
        )));
    }
    let source = required(raw.source, "source")?;
    let raw_profiles = required(raw.profiles, "profiles")?;
    let mut profiles = Vec::with_capacity(raw_profiles.len());
    for (idx, raw_profile) in raw_profiles.into_iter().enumerate() {
        let ctx = format!("profiles[{idx}]");
        let field = |name: &str| format!("{ctx}.{name}");
        let listing_id = ListingId::new(&required(raw_profile.listing_id, &field("listing_id"))?)?;
        let canonical_instrument_id = CanonicalInstrumentId::new(&required(
            raw_profile.canonical_instrument_id,
            &field("canonical_instrument_id"),
        )?)?;
        let market_class = MarketClass::parse(&required(
            raw_profile.market_class,
            &field("market_class"),
        )?)?;
        let venue_id = VenueId::new(&required(raw_profile.venue_id, &field("venue_id"))?)?;
        let provider_id =
            ProviderId::new(&required(raw_profile.provider_id, &field("provider_id"))?)?;
        let symbol = Symbol::new(&required(raw_profile.symbol, &field("symbol"))?)?;
        let contract_type = parse_contract_type(&required(
            raw_profile.contract_type,
            &field("contract_type"),
        )?)?;
        let base_currency = CurrencyCode::new(&required(
            raw_profile.base_currency,
            &field("base_currency"),
        )?)?;
        let quote_currency = CurrencyCode::new(&required(
            raw_profile.quote_currency,
            &field("quote_currency"),
        )?)?;
        let price_currency = CurrencyCode::new(&required(
            raw_profile.price_currency,
            &field("price_currency"),
        )?)?;
        let settlement_currency = CurrencyCode::new(&required(
            raw_profile.settlement_currency,
            &field("settlement_currency"),
        )?)?;
        let contract_size = parse_decimal(
            &field("contract_size"),
            &required(raw_profile.contract_size, &field("contract_size"))?,
        )?;
        let lot_min = parse_decimal(
            &field("lot_min"),
            &required(raw_profile.lot_min, &field("lot_min"))?,
        )?;
        let lot_step = parse_decimal(
            &field("lot_step"),
            &required(raw_profile.lot_step, &field("lot_step"))?,
        )?;
        let lot_max = raw_profile
            .lot_max
            .map(|v| parse_decimal(&field("lot_max"), &v))
            .transpose()?;
        let min_notional = raw_profile
            .min_notional
            .map(|v| parse_decimal(&field("min_notional"), &v))
            .transpose()?;
        let tick_tiers = parse_registry_tick_tiers(
            &ctx,
            required(raw_profile.tick_tiers, &field("tick_tiers"))?,
        )?;
        let session_timezone = required(
            raw_profile.session_timezone,
            &field("session_timezone"),
        )?;
        let calendar_venue_id = VenueId::new(&required(
            raw_profile.calendar_venue_id,
            &field("calendar_venue_id"),
        )?)?;
        let daily_price_limit_pct = raw_profile
            .daily_price_limit_pct
            .map(|v| parse_decimal(&field("daily_price_limit_pct"), &v))
            .transpose()?;
        let profile_version = required(
            raw_profile.profile_version,
            &field("profile_version"),
        )?;
        let origin_mode = crate::profile::ProfileOriginMode::parse(&required(
            raw_profile.origin_mode,
            &field("origin_mode"),
        )?)?;
        let observed_at = crate::utc_from_text(&required(
            raw_profile.observed_at,
            &field("observed_at"),
        )?)?;
        let recorded_at = crate::utc_from_text(&required(
            raw_profile.recorded_at,
            &field("recorded_at"),
        )?)?;
        let valid_from = crate::utc_from_text(&required(
            raw_profile.valid_from,
            &field("valid_from"),
        )?)?;
        let valid_to = raw_profile
            .valid_to
            .map(|v| crate::utc_from_text(&v))
            .transpose()?;
        profiles.push(ListingMarketProfile {
            listing_id,
            canonical_instrument_id,
            market_class,
            venue_id,
            provider_id,
            symbol,
            contract_type,
            base_currency,
            quote_currency,
            price_currency,
            settlement_currency,
            contract_size,
            lot_min,
            lot_step,
            lot_max,
            min_notional,
            point_digits: raw_profile.point_digits,
            tick_tiers,
            session_timezone,
            calendar_venue_id,
            daily_price_limit_pct,
            profile_version,
            spec_sha256: config_sha256(content),
            source: source.clone(),
            origin_mode,
            observed_at,
            recorded_at,
            valid_from,
            valid_to,
        });
    }
    let bundle = RegistryProfileBundle {
        version,
        status,
        source,
        sha256: config_sha256(content),
        profiles,
    };
    bundle.validate()?;
    Ok(bundle)
}

/// Loads a registry market profile bundle TOML file fail-closed.
pub fn load_registry_profile_bundle(path: &Path) -> DomainResult<RegistryProfileBundle> {
    load_registry_profile_bundle_from_str(&read_config_file(path)?)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProviderHealthThresholdPair {
    degraded: Option<String>,
    critical: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProviderHealthThresholds {
    version: Option<String>,
    status: Option<String>,
    gap_rate_1h: Option<RawProviderHealthThresholdPair>,
    gap_rate_6h: Option<RawProviderHealthThresholdPair>,
    gap_rate_24h: Option<RawProviderHealthThresholdPair>,
    staleness_rate: Option<RawProviderHealthThresholdPair>,
    drift_mean_ms: Option<RawProviderHealthThresholdPair>,
    drift_p95_ms: Option<RawProviderHealthThresholdPair>,
}

fn parse_threshold_pair(
    field: &str,
    raw: Option<RawProviderHealthThresholdPair>,
) -> DomainResult<ProviderHealthThresholdPair> {
    let raw = required(raw, field)?;
    let degraded = parse_decimal(
        &format!("{field}.degraded"),
        &required(raw.degraded, &format!("{field}.degraded"))?,
    )?;
    let critical = parse_decimal(
        &format!("{field}.critical"),
        &required(raw.critical, &format!("{field}.critical"))?,
    )?;
    Ok(ProviderHealthThresholdPair { degraded, critical })
}

/// Parses and validates the versioned provider health thresholds TOML (`FR-DATA-12` design).
pub fn load_provider_health_thresholds_from_str(
    content: &str,
) -> DomainResult<ProviderHealthThresholdsSpec> {
    let raw: RawProviderHealthThresholds = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid provider health thresholds TOML: {err}"))
    })?;
    let version = required(raw.version, "version")?;
    if version != PROVIDER_HEALTH_THRESHOLDS_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown provider health thresholds version '{version}' (known: {PROVIDER_HEALTH_THRESHOLDS_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != PROVIDER_HEALTH_THRESHOLDS_STATUS {
        return Err(DomainError::ValidationError(format!(
            "provider health thresholds status must be '{PROVIDER_HEALTH_THRESHOLDS_STATUS}', got '{status}'"
        )));
    }
    let spec = ProviderHealthThresholdsSpec {
        version,
        status,
        sha256: config_sha256(content),
        gap_rate_1h: parse_threshold_pair("gap_rate_1h", raw.gap_rate_1h)?,
        gap_rate_6h: parse_threshold_pair("gap_rate_6h", raw.gap_rate_6h)?,
        gap_rate_24h: parse_threshold_pair("gap_rate_24h", raw.gap_rate_24h)?,
        staleness_rate: parse_threshold_pair("staleness_rate", raw.staleness_rate)?,
        drift_mean_ms: parse_threshold_pair("drift_mean_ms", raw.drift_mean_ms)?,
        drift_p95_ms: parse_threshold_pair("drift_p95_ms", raw.drift_p95_ms)?,
    };
    spec.validate()?;
    Ok(spec)
}

/// Loads the provider health thresholds TOML file fail-closed.
pub fn load_provider_health_thresholds(
    path: &Path,
) -> DomainResult<ProviderHealthThresholdsSpec> {
    load_provider_health_thresholds_from_str(&read_config_file(path)?)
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
struct RawRegularWeekSession {
    weekday: Option<String>,
    open_utc: Option<String>,
    close_utc: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegularWeekEntry {
    instruments: Option<Vec<String>>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    evidence_from: Option<String>,
    source: Option<String>,
    observed_utc: Option<String>,
    sessions: Option<Vec<RawRegularWeekSession>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVenueClosureEntry {
    instruments: Option<Vec<String>>,
    date: Option<String>,
    kind: Option<String>,
    close_utc: Option<String>,
    name: Option<String>,
    source: Option<String>,
    observed_utc: Option<String>,
    status: Option<String>,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVenueCalendarConfig {
    version: Option<String>,
    venue_id: Option<String>,
    source: Option<String>,
    source_url: Option<String>,
    accessed_utc: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    regular_week: Option<Vec<RawRegularWeekEntry>>,
    closure: Option<Vec<RawVenueClosureEntry>>,
}

fn parse_explicit_instruments(raw: Option<Vec<String>>, field: &str) -> DomainResult<Vec<String>> {
    let list = required(raw, field)?;
    if list.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must list at least one explicit instrument (got empty list)"
        )));
    }
    let mut out = Vec::with_capacity(list.len());
    let mut seen = std::collections::HashSet::new();
    for item in list {
        let trimmed = item.trim().to_ascii_uppercase();
        if trimmed.is_empty()
            || trimmed.contains('*')
            || trimmed.contains('?')
            || !trimmed.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(DomainError::ValidationError(format!(
                "config field '{field}' contains invalid or wildcard instrument '{item}'"
            )));
        }
        if !seen.insert(trimmed.clone()) {
            return Err(DomainError::ValidationError(format!(
                "config field '{field}' contains duplicate instrument '{trimmed}'"
            )));
        }
        out.push(trimmed);
    }
    Ok(out)
}

fn require_non_empty_text(raw: Option<String>, field: &str) -> DomainResult<String> {
    let text = required(raw, field)?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must not be empty (got '{text}')"
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_observed_utc(raw: Option<String>, field: &str) -> DomainResult<String> {
    let text = require_non_empty_text(raw, field)?;
    let valid_rfc3339 = DateTime::parse_from_rfc3339(&text).is_ok();
    let valid_date = chrono::NaiveDate::parse_from_str(&text, "%Y-%m-%d").is_ok();
    if !valid_rfc3339 && !valid_date {
        return Err(DomainError::ValidationError(format!(
            "config field '{field}' must be RFC 3339 UTC or YYYY-MM-DD, got '{text}'"
        )));
    }
    Ok(text)
}

fn validate_hms(raw: &str, field: &str) -> DomainResult<chrono::NaiveTime> {
    chrono::NaiveTime::parse_from_str(raw.trim(), "%H:%M:%S").map_err(|err| {
        DomainError::ValidationError(format!(
            "config field '{field}' must be HH:MM:SS, got '{raw}': {err}"
        ))
    })
}

fn validate_weekday_label(raw: &str, field: &str) -> DomainResult<String> {
    match raw.trim() {
        "Mon" | "Tue" | "Wed" | "Thu" | "Fri" | "Sat" | "Sun" => Ok(raw.trim().to_string()),
        other => Err(DomainError::ValidationError(format!(
            "config field '{field}' must be Mon..Sun, got '{other}'"
        ))),
    }
}

/// Parses and validates a versioned per-instrument venue calendar TOML document fail-closed
/// (`K-25`, `F-34`, P0A-17). Dispatches to the correct inner loader based on `version`.
/// Accepts both `exness_calendar_v0.3` and `exness_calendar_v0.4` (P0A-25-FIX A1, A8).
pub fn load_venue_holidays_config_from_str(content: &str) -> DomainResult<VenueHolidayConfig> {
    // Peek at `version` only; full parsing follows in the version-specific path.
    #[derive(Deserialize)]
    struct RawVersionPeek {
        version: Option<String>,
    }
    let peek: RawVersionPeek = toml::from_str(content)
        .map_err(|err| DomainError::ValidationError(format!("invalid calendar TOML: {err}")))?;
    match peek.version.as_deref() {
        Some(v) if v == VENUE_CALENDAR_EXNESS_V4_VERSION => {
            return load_venue_holidays_config_v4_inner(content);
        }
        _ => {}
    }
    // v0.3 path (original; unchanged).
    let raw: RawVenueCalendarConfig = toml::from_str(content)
        .map_err(|err| DomainError::ValidationError(format!("invalid calendar TOML: {err}")))?;
    let version = required(raw.version, "version")?;
    if version != VENUE_CALENDAR_EXNESS_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unsupported venue calendar config version '{version}' (expected '{VENUE_CALENDAR_EXNESS_VERSION}' or '{VENUE_CALENDAR_EXNESS_V4_VERSION}')"
        )));
    }
    let venue_id = required(raw.venue_id, "venue_id")?;
    if venue_id != VENUE_HOLIDAYS_EXNESS_FX_VENUE_ID {
        return Err(DomainError::ValidationError(format!(
            "config field 'venue_id' must be '{VENUE_HOLIDAYS_EXNESS_FX_VENUE_ID}' for version '{version}', got '{venue_id}'"
        )));
    }
    let source = require_non_empty_text(raw.source, "source")?;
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
    let parse_date = |field: &str, value: Option<String>| -> DomainResult<chrono::NaiveDate> {
        let text = required(value, field)?;
        chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").map_err(|err| {
            DomainError::ValidationError(format!(
                "config field '{field}' must be YYYY-MM-DD, got '{text}': {err}"
            ))
        })
    };
    let valid_from = parse_date("valid_from", raw.valid_from)?;
    let valid_to = parse_date("valid_to", raw.valid_to)?;
    if valid_to < valid_from {
        return Err(DomainError::ValidationError(format!(
            "config field 'valid_to' ({valid_to}) must not be before 'valid_from' ({valid_from})"
        )));
    }
    let window_days = (valid_to - valid_from).num_days() + 1;
    if window_days > VENUE_CALENDAR_MAX_WINDOW_DAYS {
        return Err(DomainError::ValidationError(format!(
            "config window {valid_from}..={valid_to} spans {window_days} days, exceeding maximum {VENUE_CALENDAR_MAX_WINDOW_DAYS} days"
        )));
    }

    // Parse and validate [[regular_week]] entries, rejecting overlapping intervals per instrument.
    let raw_weeks = raw.regular_week.unwrap_or_default();
    let mut regular_weeks = Vec::with_capacity(raw_weeks.len());
    let mut intervals_by_instrument: std::collections::HashMap<
        String,
        Vec<(chrono::NaiveDate, Option<chrono::NaiveDate>)>,
    > = std::collections::HashMap::new();
    for (idx, item) in raw_weeks.into_iter().enumerate() {
        let prefix = format!("regular_week[{idx}]");
        let instruments =
            parse_explicit_instruments(item.instruments, &format!("{prefix}.instruments"))?;
        let rw_valid_from = parse_date(&format!("{prefix}.valid_from"), item.valid_from)?;
        let rw_valid_to = match item.valid_to {
            Some(s) => {
                let d = parse_date(&format!("{prefix}.valid_to"), Some(s))?;
                if d < rw_valid_from {
                    return Err(DomainError::ValidationError(format!(
                        "{prefix}.valid_to ({d}) must not be before {prefix}.valid_from ({rw_valid_from})"
                    )));
                }
                Some(d)
            }
            None => None,
        };
        let evidence_from = parse_date(&format!("{prefix}.evidence_from"), item.evidence_from)?;
        let rw_source = require_non_empty_text(item.source, &format!("{prefix}.source"))?;
        let observed_utc =
            validate_observed_utc(item.observed_utc, &format!("{prefix}.observed_utc"))?;
        let raw_sessions = required(item.sessions, &format!("{prefix}.sessions"))?;
        if raw_sessions.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "{prefix}.sessions must not be empty"
            )));
        }
        let mut sessions = Vec::with_capacity(raw_sessions.len());
        for (s_idx, s) in raw_sessions.into_iter().enumerate() {
            let sp = format!("{prefix}.sessions[{s_idx}]");
            let wd = validate_weekday_label(
                &required(s.weekday, &format!("{sp}.weekday"))?,
                &format!("{sp}.weekday"),
            )?;
            let open_s = require_non_empty_text(s.open_utc, &format!("{sp}.open_utc"))?;
            let close_s = require_non_empty_text(s.close_utc, &format!("{sp}.close_utc"))?;
            let open_t = validate_hms(&open_s, &format!("{sp}.open_utc"))?;
            let close_t = validate_hms(&close_s, &format!("{sp}.close_utc"))?;
            if close_t < open_t {
                return Err(DomainError::ValidationError(format!(
                    "{sp}.close_utc ({close_s}) must not be before open_utc ({open_s})"
                )));
            }
            sessions.push(RegularWeekSession {
                weekday: wd,
                open_utc: open_s,
                close_utc: close_s,
            });
        }

        let new_end = rw_valid_to.unwrap_or(chrono::NaiveDate::MAX);
        for inst in &instruments {
            let existing = intervals_by_instrument.entry(inst.clone()).or_default();
            for &(prev_start, prev_to) in existing.iter() {
                let prev_end = prev_to.unwrap_or(chrono::NaiveDate::MAX);
                if rw_valid_from <= prev_end && prev_start <= new_end {
                    return Err(DomainError::ValidationError(format!(
                        "overlapping regular_week entries for instrument '{inst}': {prev_start}..={:?} overlaps {rw_valid_from}..={rw_valid_to:?}",
                        prev_to
                    )));
                }
            }
            existing.push((rw_valid_from, rw_valid_to));
        }

        regular_weeks.push(VenueRegularWeekEntry {
            instruments,
            valid_from: rw_valid_from,
            valid_to: rw_valid_to,
            evidence_from,
            source: rw_source,
            observed_utc,
            sessions,
        });
    }

    // Parse and validate [[closure]] entries, rejecting duplicate (instrument, date) pairs.
    let raw_closures = required(raw.closure, "closure")?;
    if raw_closures.is_empty() {
        return Err(DomainError::ValidationError(
            "config field 'closure' must list at least one holiday/closure".to_string(),
        ));
    }
    let mut closures = Vec::with_capacity(raw_closures.len());
    let mut seen_closure_pairs: std::collections::HashSet<(String, chrono::NaiveDate)> =
        std::collections::HashSet::new();
    for (idx, item) in raw_closures.into_iter().enumerate() {
        let prefix = format!("closure[{idx}]");
        let instruments =
            parse_explicit_instruments(item.instruments, &format!("{prefix}.instruments"))?;
        let date = parse_date(&format!("{prefix}.date"), item.date)?;
        if date < valid_from || date > valid_to {
            return Err(DomainError::ValidationError(format!(
                "{prefix}.date {date} is outside the config window {valid_from}..={valid_to}"
            )));
        }
        let kind_s = require_non_empty_text(item.kind, &format!("{prefix}.kind"))?;
        let (kind, close_utc) = match kind_s.as_str() {
            "full_day" => {
                if let Some(extra_close) = item.close_utc {
                    return Err(DomainError::ValidationError(format!(
                        "{prefix}.close_utc ('{extra_close}') must not be set when kind = 'full_day'"
                    )));
                }
                (VenueClosureKind::FullDay, None)
            }
            "early_close" => {
                let close_s =
                    require_non_empty_text(item.close_utc, &format!("{prefix}.close_utc"))?;
                validate_hms(&close_s, &format!("{prefix}.close_utc"))?;
                (VenueClosureKind::EarlyClose, Some(close_s))
            }
            other => {
                return Err(DomainError::ValidationError(format!(
                    "{prefix}.kind must be 'full_day' or 'early_close', got '{other}'"
                )));
            }
        };
        let name = require_non_empty_text(item.name, &format!("{prefix}.name"))?;
        let c_source = require_non_empty_text(item.source, &format!("{prefix}.source"))?;
        let observed_utc =
            validate_observed_utc(item.observed_utc, &format!("{prefix}.observed_utc"))?;
        let status = require_non_empty_text(item.status, &format!("{prefix}.status"))?;
        let reason = require_non_empty_text(item.reason, &format!("{prefix}.reason"))?;
        for inst in &instruments {
            if !seen_closure_pairs.insert((inst.clone(), date)) {
                return Err(DomainError::ValidationError(format!(
                    "duplicate closure entry for instrument '{inst}' on date {date}"
                )));
            }
        }
        closures.push(VenueHolidayEntry {
            instruments,
            date,
            kind,
            close_utc,
            name,
            source: c_source,
            observed_utc,
            status,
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
        valid_from,
        valid_to,
        regular_weeks,
        holidays: closures,
        unverified_dates: vec![],
        disable_dst_shift: false,
    })
}

/// Loads a versioned venue holiday TOML file fail-closed (`F-34`).
pub fn load_venue_holidays_config(path: &Path) -> DomainResult<VenueHolidayConfig> {
    load_venue_holidays_config_from_str(&read_config_file(path)?)
}

// ── v0.4 raw types ─────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUnverifiedDateEntry {
    instruments: Option<Vec<String>>,
    date: Option<String>,
    reason: Option<String>,
    source: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVenueCalendarConfigV4 {
    version: Option<String>,
    venue_id: Option<String>,
    source: Option<String>,
    source_url: Option<String>,
    accessed_utc: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    regular_week: Option<Vec<RawRegularWeekEntry>>,
    closure: Option<Vec<RawVenueClosureEntry>>,
    unverified_date: Option<Vec<RawUnverifiedDateEntry>>,
}

/// Private inner loader for v0.4 (P0A-25-FIX A8): called only via `load_venue_holidays_config_from_str`.
/// v0.4 differences: window 1100 days, closure optional, [[unverified_date]] supported,
/// disable_dst_shift = true so explain_gap skips ±1 h tolerance.
fn load_venue_holidays_config_v4_inner(content: &str) -> DomainResult<VenueHolidayConfig> {
    let raw: RawVenueCalendarConfigV4 = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid calendar v0.4 TOML: {err}"))
    })?;
    let version = required(raw.version, "version")?;
    if version != VENUE_CALENDAR_EXNESS_V4_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unsupported venue calendar config version '{version}' (expected '{VENUE_CALENDAR_EXNESS_V4_VERSION}')"
        )));
    }
    let venue_id = required(raw.venue_id, "venue_id")?;
    if venue_id != VENUE_HOLIDAYS_EXNESS_FX_VENUE_ID {
        return Err(DomainError::ValidationError(format!(
            "config field 'venue_id' must be '{VENUE_HOLIDAYS_EXNESS_FX_VENUE_ID}', got '{venue_id}'"
        )));
    }
    let source = require_non_empty_text(raw.source, "source")?;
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
    let parse_date = |field: &str, value: Option<String>| -> DomainResult<chrono::NaiveDate> {
        let text = required(value, field)?;
        chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").map_err(|err| {
            DomainError::ValidationError(format!(
                "config field '{field}' must be YYYY-MM-DD, got '{text}': {err}"
            ))
        })
    };
    let valid_from = parse_date("valid_from", raw.valid_from)?;
    let valid_to = parse_date("valid_to", raw.valid_to)?;
    if valid_to < valid_from {
        return Err(DomainError::ValidationError(format!(
            "config field 'valid_to' ({valid_to}) must not be before 'valid_from' ({valid_from})"
        )));
    }
    let window_days = (valid_to - valid_from).num_days() + 1;
    if window_days > VENUE_CALENDAR_MAX_WINDOW_DAYS_V4 {
        return Err(DomainError::ValidationError(format!(
            "config window {valid_from}..={valid_to} spans {window_days} days, exceeding maximum {VENUE_CALENDAR_MAX_WINDOW_DAYS_V4} days"
        )));
    }

    // Parse [[regular_week]] entries — identical logic to v0.3.
    let raw_weeks = raw.regular_week.unwrap_or_default();
    let mut regular_weeks = Vec::with_capacity(raw_weeks.len());
    let mut intervals_by_instrument: std::collections::HashMap<
        String,
        Vec<(chrono::NaiveDate, Option<chrono::NaiveDate>)>,
    > = std::collections::HashMap::new();
    for (idx, item) in raw_weeks.into_iter().enumerate() {
        let prefix = format!("regular_week[{idx}]");
        let instruments =
            parse_explicit_instruments(item.instruments, &format!("{prefix}.instruments"))?;
        let rw_valid_from = parse_date(&format!("{prefix}.valid_from"), item.valid_from)?;
        let rw_valid_to = match item.valid_to {
            Some(s) => {
                let d = parse_date(&format!("{prefix}.valid_to"), Some(s))?;
                if d < rw_valid_from {
                    return Err(DomainError::ValidationError(format!(
                        "{prefix}.valid_to ({d}) must not be before {prefix}.valid_from ({rw_valid_from})"
                    )));
                }
                Some(d)
            }
            None => None,
        };
        let evidence_from = parse_date(&format!("{prefix}.evidence_from"), item.evidence_from)?;
        let rw_source = require_non_empty_text(item.source, &format!("{prefix}.source"))?;
        let observed_utc =
            validate_observed_utc(item.observed_utc, &format!("{prefix}.observed_utc"))?;
        let raw_sessions = required(item.sessions, &format!("{prefix}.sessions"))?;
        if raw_sessions.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "{prefix}.sessions must not be empty"
            )));
        }
        let mut sessions = Vec::with_capacity(raw_sessions.len());
        for (s_idx, s) in raw_sessions.into_iter().enumerate() {
            let sp = format!("{prefix}.sessions[{s_idx}]");
            let wd = validate_weekday_label(
                &required(s.weekday, &format!("{sp}.weekday"))?,
                &format!("{sp}.weekday"),
            )?;
            let open_s = require_non_empty_text(s.open_utc, &format!("{sp}.open_utc"))?;
            let close_s = require_non_empty_text(s.close_utc, &format!("{sp}.close_utc"))?;
            let open_t = validate_hms(&open_s, &format!("{sp}.open_utc"))?;
            let close_t = validate_hms(&close_s, &format!("{sp}.close_utc"))?;
            if close_t < open_t {
                return Err(DomainError::ValidationError(format!(
                    "{sp}.close_utc ({close_s}) must not be before open_utc ({open_s})"
                )));
            }
            sessions.push(RegularWeekSession {
                weekday: wd,
                open_utc: open_s,
                close_utc: close_s,
            });
        }
        let new_end = rw_valid_to.unwrap_or(chrono::NaiveDate::MAX);
        for inst in &instruments {
            let existing = intervals_by_instrument.entry(inst.clone()).or_default();
            for &(prev_start, prev_to) in existing.iter() {
                let prev_end = prev_to.unwrap_or(chrono::NaiveDate::MAX);
                if rw_valid_from <= prev_end && prev_start <= new_end {
                    return Err(DomainError::ValidationError(format!(
                        "overlapping regular_week entries for instrument '{inst}': \
                         {prev_start}..={prev_to:?} overlaps {rw_valid_from}..={rw_valid_to:?}"
                    )));
                }
            }
            existing.push((rw_valid_from, rw_valid_to));
        }
        regular_weeks.push(VenueRegularWeekEntry {
            instruments,
            valid_from: rw_valid_from,
            valid_to: rw_valid_to,
            evidence_from,
            source: rw_source,
            observed_utc,
            sessions,
        });
    }

    // Parse [[closure]] entries — optional in v0.4; duplicates still rejected.
    let raw_closures = raw.closure.unwrap_or_default();
    let mut closures = Vec::with_capacity(raw_closures.len());
    let mut seen_closure_pairs: std::collections::HashSet<(String, chrono::NaiveDate)> =
        std::collections::HashSet::new();
    for (idx, item) in raw_closures.into_iter().enumerate() {
        let prefix = format!("closure[{idx}]");
        let instruments =
            parse_explicit_instruments(item.instruments, &format!("{prefix}.instruments"))?;
        let date = parse_date(&format!("{prefix}.date"), item.date)?;
        if date < valid_from || date > valid_to {
            return Err(DomainError::ValidationError(format!(
                "{prefix}.date {date} is outside the config window {valid_from}..={valid_to}"
            )));
        }
        let kind_s = require_non_empty_text(item.kind, &format!("{prefix}.kind"))?;
        let (kind, close_utc) = match kind_s.as_str() {
            "full_day" => {
                if let Some(extra_close) = item.close_utc {
                    return Err(DomainError::ValidationError(format!(
                        "{prefix}.close_utc ('{extra_close}') must not be set when kind = 'full_day'"
                    )));
                }
                (VenueClosureKind::FullDay, None)
            }
            "early_close" => {
                let close_s =
                    require_non_empty_text(item.close_utc, &format!("{prefix}.close_utc"))?;
                validate_hms(&close_s, &format!("{prefix}.close_utc"))?;
                (VenueClosureKind::EarlyClose, Some(close_s))
            }
            other => {
                return Err(DomainError::ValidationError(format!(
                    "{prefix}.kind must be 'full_day' or 'early_close', got '{other}'"
                )));
            }
        };
        let name = require_non_empty_text(item.name, &format!("{prefix}.name"))?;
        let c_source = require_non_empty_text(item.source, &format!("{prefix}.source"))?;
        let observed_utc =
            validate_observed_utc(item.observed_utc, &format!("{prefix}.observed_utc"))?;
        let status = require_non_empty_text(item.status, &format!("{prefix}.status"))?;
        let reason = require_non_empty_text(item.reason, &format!("{prefix}.reason"))?;
        for inst in &instruments {
            if !seen_closure_pairs.insert((inst.clone(), date)) {
                return Err(DomainError::ValidationError(format!(
                    "duplicate closure entry for instrument '{inst}' on date {date}"
                )));
            }
        }
        closures.push(VenueHolidayEntry {
            instruments,
            date,
            kind,
            close_utc,
            name,
            source: c_source,
            observed_utc,
            status,
            reason,
        });
    }

    // Parse [[unverified_date]] entries — duplicates rejected.
    let raw_unverified = raw.unverified_date.unwrap_or_default();
    let mut unverified_dates = Vec::with_capacity(raw_unverified.len());
    let mut seen_unverified_pairs: std::collections::HashSet<(String, chrono::NaiveDate)> =
        std::collections::HashSet::new();
    for (idx, item) in raw_unverified.into_iter().enumerate() {
        let prefix = format!("unverified_date[{idx}]");
        let instruments =
            parse_explicit_instruments(item.instruments, &format!("{prefix}.instruments"))?;
        let date = parse_date(&format!("{prefix}.date"), item.date)?;
        if date < valid_from || date > valid_to {
            return Err(DomainError::ValidationError(format!(
                "{prefix}.date {date} is outside the config window {valid_from}..={valid_to}"
            )));
        }
        // A date cannot be both a closure and an unverified_date.
        for inst in &instruments {
            if seen_closure_pairs.contains(&(inst.clone(), date)) {
                return Err(DomainError::ValidationError(format!(
                    "{prefix}: instrument '{inst}' on {date} is already listed as a closure"
                )));
            }
            if !seen_unverified_pairs.insert((inst.clone(), date)) {
                return Err(DomainError::ValidationError(format!(
                    "duplicate unverified_date entry for instrument '{inst}' on date {date}"
                )));
            }
        }
        let reason = require_non_empty_text(item.reason, &format!("{prefix}.reason"))?;
        let ud_source = require_non_empty_text(item.source, &format!("{prefix}.source"))?;
        unverified_dates.push(UnverifiedDateEntry {
            instruments,
            date,
            reason,
            source: ud_source,
        });
    }

    Ok(VenueHolidayConfig {
        version,
        sha256: config_sha256(content),
        venue_id,
        source,
        source_url,
        accessed_utc,
        valid_from,
        valid_to,
        regular_weeks,
        holidays: closures,
        unverified_dates,
        disable_dst_shift: true,
    })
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
        // Missing data is expressed by leaving the instrument out, never by G = 0 (FR-RISK-19).
        require_positive(&format!("instruments[{idx}].gap_price"), gap_price)?;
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

// ---------------------------------------------------------------------------
// B-04b (P0B-03): master rules v0.2 (daily loss / portfolio stress / cluster /
// swap band) and conditional gap profile v0.1 (intra-session vs cross-close).
// ---------------------------------------------------------------------------

/// Proof token that gap-profile evaluation is running in test-only mode (F-75).
/// It has a private field and its constructor only exists under `#[cfg(test)]`, so
/// `GapProfileAccessMode::TestOnly` can only be constructed from `#[cfg(test)]` code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestOnlyGapProfileToken(());

impl TestOnlyGapProfileToken {
    #[cfg(test)]
    pub fn new_for_test() -> Self {
        Self(())
    }
}

/// Evaluation mode passed to the production risk path (F-75, K-55, K-56, P0B-05): production rejects
/// `synthetic_test_only` gap profiles; `TestOnly` is only constructible from `#[cfg(test)]`;
/// `SyntheticFixtureVerified` carries proof that the DB and all read H1 bars are synthetic;
/// `PreregisteredRealForward` carries proof that the run passed the locked forward preregistration
/// and still enforces `F-75` (rejects `synthetic_test_only` gap profiles).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum GapProfileAccessMode {
    Production,
    TestOnly(TestOnlyGapProfileToken),
    SyntheticFixtureVerified(crate::provenance::SyntheticOriginProof),
    PreregisteredRealForward(crate::preregistration::PreregisteredForwardOriginProof),
}

/// Fail-closed mode check for a gap profile status (F-75, AUD-P0-RISK-17, P0B-05).
pub fn validate_gap_profile_mode(
    profile_status: &str,
    mode: GapProfileAccessMode,
) -> DomainResult<()> {
    if profile_status == GAP_PROFILE_STATUS_SYNTHETIC_TEST
        && matches!(
            mode,
            GapProfileAccessMode::Production | GapProfileAccessMode::PreregisteredRealForward(_)
        )
    {
        return Err(DomainError::ValidationError(format!(
            "gap profile status '{GAP_PROFILE_STATUS_SYNTHETIC_TEST}' is rejected on the production path (F-75)"
        )));
    }
    Ok(())
}

/// Universal Risk Tier-1 master rules v0.2 (B-04b, ADR-032): extends B-04a with
/// daily loss soft/hard limits (FR-RISK-04), portfolio stress budget and swap
/// stress band (FR-RISK-19 / OD-22a), cluster limit (OD-23d), and the missing-SL
/// stress factor (OD-23c). All numeric thresholds live in config, never in code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier1MasterRulesV2 {
    pub version: String,
    pub sha256: String,
    pub status: String,
    pub max_trade_risk_pct: Decimal,
    pub max_margin_utilization_pct: Decimal,
    pub min_net_rr: Decimal,
    pub max_effective_leverage: Decimal,
    pub stressed_budget_multiplier_m: Decimal,
    pub max_gross_exposure_pct: Decimal,
    pub max_instrument_exposure_pct: Decimal,
    pub max_currency_exposure_pct: Decimal,
    pub max_asset_class_exposure_pct: Decimal,
    /// Soft daily loss limit as a fraction of the day-start equity (blocks new entries,
    /// reopenable by owner; OD-23b).
    pub soft_daily_loss_pct: Decimal,
    /// Hard daily loss limit as a fraction of the day-start equity (blocks new entries until
    /// the next 00:00 UTC boundary; OD-23b).
    pub hard_daily_loss_pct: Decimal,
    /// Portfolio stress budget as a fraction of current equity (FR-RISK-19).
    pub portfolio_stress_budget_pct: Decimal,
    /// Multiplicative uncertainty band on estimated overnight swap in stressed risk (OD-22a).
    pub swap_stress_band: Decimal,
    /// Maximum exposure per cluster as a multiple of equity (OD-23d; FX per currency,
    /// crypto one cluster).
    pub max_cluster_exposure_pct: Decimal,
    /// Stress factor applied to full notional when an open position's SL is missing (OD-23c).
    pub missing_sl_exposure_stress_factor: Decimal,
}

impl Tier1MasterRulesV2 {
    /// B-04a view (same shared numeric thresholds) used to reuse B-04a primitives and
    /// prove the B-04a regression stays identical.
    pub fn to_v1(&self) -> Tier1MasterRules {
        Tier1MasterRules {
            version: self.version.clone(),
            sha256: self.sha256.clone(),
            status: self.status.clone(),
            max_trade_risk_pct: self.max_trade_risk_pct,
            max_margin_utilization_pct: self.max_margin_utilization_pct,
            min_net_rr: self.min_net_rr,
            max_effective_leverage: self.max_effective_leverage,
            stressed_budget_multiplier_m: self.stressed_budget_multiplier_m,
            max_gross_exposure_pct: self.max_gross_exposure_pct,
            max_instrument_exposure_pct: self.max_instrument_exposure_pct,
            max_currency_exposure_pct: self.max_currency_exposure_pct,
            max_asset_class_exposure_pct: self.max_asset_class_exposure_pct,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTier1MasterRulesV2 {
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
    soft_daily_loss_pct: Option<String>,
    hard_daily_loss_pct: Option<String>,
    portfolio_stress_budget_pct: Option<String>,
    swap_stress_band: Option<String>,
    max_cluster_exposure_pct: Option<String>,
    missing_sl_exposure_stress_factor: Option<String>,
}

/// Parses and validates master rules v0.2 TOML fail-closed (B-04b, ADR-032).
pub fn load_tier1_master_rules_v2_from_str(content: &str) -> DomainResult<Tier1MasterRulesV2> {
    let raw: RawTier1MasterRulesV2 = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid tier1 master rules v0.2 TOML: {err}"))
    })?;

    let version = required(raw.version, "version")?;
    if version != MASTER_RULES_TIER1_EXPLORATORY_V0_2_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown tier1 master rules v0.2 config version '{version}' (known: {MASTER_RULES_TIER1_EXPLORATORY_V0_2_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != CONFIG_STATUS_EXPLORATORY_OD03 {
        return Err(DomainError::ValidationError(format!(
            "tier1 master rules v0.2 config status must be '{CONFIG_STATUS_EXPLORATORY_OD03}', got '{status}'"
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
    if soft_daily_loss_pct >= hard_daily_loss_pct {
        return Err(DomainError::ValidationError(format!(
            "config field 'soft_daily_loss_pct' ({soft_daily_loss_pct}) must be < 'hard_daily_loss_pct' ({hard_daily_loss_pct})"
        )));
    }

    let portfolio_stress_budget_pct = parse_decimal(
        "portfolio_stress_budget_pct",
        &required(
            raw.portfolio_stress_budget_pct,
            "portfolio_stress_budget_pct",
        )?,
    )?;
    require_fraction("portfolio_stress_budget_pct", portfolio_stress_budget_pct)?;

    let swap_stress_band = parse_decimal(
        "swap_stress_band",
        &required(raw.swap_stress_band, "swap_stress_band")?,
    )?;
    if swap_stress_band < Decimal::ZERO {
        return Err(DomainError::ValidationError(format!(
            "config field 'swap_stress_band' must be >= 0, got {swap_stress_band}"
        )));
    }

    let max_cluster_exposure_pct = parse_decimal(
        "max_cluster_exposure_pct",
        &required(raw.max_cluster_exposure_pct, "max_cluster_exposure_pct")?,
    )?;
    require_positive("max_cluster_exposure_pct", max_cluster_exposure_pct)?;

    let missing_sl_exposure_stress_factor = parse_decimal(
        "missing_sl_exposure_stress_factor",
        &required(
            raw.missing_sl_exposure_stress_factor,
            "missing_sl_exposure_stress_factor",
        )?,
    )?;
    if missing_sl_exposure_stress_factor < Decimal::ONE {
        return Err(DomainError::ValidationError(format!(
            "config field 'missing_sl_exposure_stress_factor' must be >= 1 (full notional), got {missing_sl_exposure_stress_factor}"
        )));
    }

    Ok(Tier1MasterRulesV2 {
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
        soft_daily_loss_pct,
        hard_daily_loss_pct,
        portfolio_stress_budget_pct,
        swap_stress_band,
        max_cluster_exposure_pct,
        missing_sl_exposure_stress_factor,
    })
}

/// Loads a master rules v0.2 TOML file fail-closed (B-04b).
pub fn load_tier1_master_rules_v2(path: &Path) -> DomainResult<Tier1MasterRulesV2> {
    load_tier1_master_rules_v2_from_str(&read_config_file(path)?)
}

/// Calibrated gap quantiles for one instrument and one gap group (OD-22e). `G` is `p99_price`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapQuantiles {
    pub observations: u64,
    pub p50_price: Decimal,
    pub p95_price: Decimal,
    pub p99_price: Decimal,
    pub max_price: Decimal,
}

impl GapQuantiles {
    /// `G` used by the risk engine: the 99% quantile (OD-22e).
    pub fn gap(&self) -> Decimal {
        self.p99_price
    }
}

/// One instrument's conditional gap profile (OD-22d): intra-session and cross-close groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapProfileInstrumentV2 {
    pub canonical_instrument: String,
    pub point_digits: u32,
    pub bars_used: u64,
    pub data_period_start: DateTime<Utc>,
    pub data_period_end: DateTime<Utc>,
    pub intra_session: Option<GapQuantiles>,
    pub cross_close: Option<GapQuantiles>,
}

/// Versioned, hashed, conditional gap profile calibrated from provider H1 bars (OD-22e, K-41).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapProfileConfigV2 {
    pub version: String,
    pub sha256: String,
    pub status: String,
    pub source: String,
    pub data_version: String,
    pub quantile: Decimal,
    pub min_observations: u64,
    pub methodology: String,
    /// Upper bound (inclusive) of data allowed inside this profile (prevents data leakage).
    pub data_cutoff: DateTime<Utc>,
    pub valid_from: DateTime<Utc>,
    pub valid_to: DateTime<Utc>,
    pub recorded_at: DateTime<Utc>,
    pub instruments: Vec<GapProfileInstrumentV2>,
}

impl GapProfileConfigV2 {
    /// Profile entry for `canonical_instrument` iff `data_cutoff <= valid_from <= decision_time < valid_to`
    /// (fail-closed against data leakage and expired windows). Profiles created after `decision_time`
    /// are permitted under K-41 and must carry [`RETROSPECTIVE_GAP_PROFILE_LABEL`].
    pub fn entry_for(
        &self,
        canonical_instrument: &str,
        decision_time: DateTime<Utc>,
    ) -> Option<&GapProfileInstrumentV2> {
        if self.data_cutoff > self.valid_from
            || decision_time < self.valid_from
            || decision_time >= self.valid_to
        {
            return None;
        }
        self.instruments.iter().find(|e| {
            e.canonical_instrument
                .eq_ignore_ascii_case(canonical_instrument)
        })
    }

    /// True iff this profile was recorded after `decision_time` (retrospective use, K-41).
    pub fn is_retrospective_at(&self, decision_time: DateTime<Utc>) -> bool {
        self.recorded_at > decision_time
    }

    /// Exact K-41 disclosure label when [`Self::is_retrospective_at`] is true.
    pub fn retrospective_label_at(&self, decision_time: DateTime<Utc>) -> Option<&'static str> {
        if self.is_retrospective_at(decision_time) {
            Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
        } else {
            None
        }
    }

    /// Converts this conditional gap profile v0.2 into a conservative flat [`GapProfileConfig`]
    /// for Tier-1 single-trade screening (`G = max(cross_close.p99, intra_session.p99)`), preserving
    /// `version`, `sha256`, `status`, `data_cutoff`, `valid_from`, `valid_to`, and `recorded_at`
    /// (`P0B-05`, `F-75`, `K-41`).
    pub fn to_conservative_tier1_gap_profile(&self) -> DomainResult<GapProfileConfig> {
        let mut instruments = Vec::with_capacity(self.instruments.len());
        for inst in &self.instruments {
            let g_cross = inst.cross_close.as_ref().map(|q| q.p99_price);
            let g_intra = inst.intra_session.as_ref().map(|q| q.p99_price);
            let Some(gap_price) = g_cross.into_iter().chain(g_intra).max() else {
                continue;
            };
            instruments.push(GapProfileEntry {
                canonical_instrument: inst.canonical_instrument.clone(),
                gap_price,
                methodology: format!(
                    "conservative max(cross_close_p99, intra_session_p99) from {} (data_cutoff={})",
                    self.version, self.data_cutoff
                ),
            });
        }
        if instruments.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "gap profile v2 '{}' contains no usable p99 gap entries",
                self.version
            )));
        }
        Ok(GapProfileConfig {
            version: self.version.clone(),
            sha256: self.sha256.clone(),
            status: self.status.clone(),
            valid_from: self.valid_from,
            valid_to: self.valid_to,
            recorded_at: self.recorded_at,
            instruments,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGapQuantiles {
    observations: Option<u64>,
    p50_price: Option<String>,
    p95_price: Option<String>,
    p99_price: Option<String>,
    max_price: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGapProfileInstrumentV2 {
    canonical_instrument: Option<String>,
    point_digits: Option<i64>,
    bars_used: Option<u64>,
    data_period_start: Option<String>,
    data_period_end: Option<String>,
    intra_session: Option<RawGapQuantiles>,
    cross_close: Option<RawGapQuantiles>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGapProfileConfigV2 {
    version: Option<String>,
    status: Option<String>,
    source: Option<String>,
    data_version: Option<String>,
    quantile: Option<String>,
    min_observations: Option<u64>,
    methodology: Option<String>,
    data_cutoff: Option<String>,
    valid_from: Option<String>,
    valid_to: Option<String>,
    recorded_at: Option<String>,
    instruments: Option<Vec<RawGapProfileInstrumentV2>>,
}

fn parse_gap_quantiles(
    label: &str,
    raw: Option<RawGapQuantiles>,
    min_observations: u64,
    point_digits: u32,
) -> DomainResult<Option<GapQuantiles>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let observations = required(raw.observations, &format!("{label}.observations"))?;
    if observations < min_observations {
        return Err(DomainError::ValidationError(format!(
            "{label}.observations ({observations}) is below min_observations ({min_observations}); insufficient observations must be omitted from the profile"
        )));
    }
    let p50_price = parse_decimal(
        &format!("{label}.p50_price"),
        &required(raw.p50_price, &format!("{label}.p50_price"))?,
    )?;
    let p95_price = parse_decimal(
        &format!("{label}.p95_price"),
        &required(raw.p95_price, &format!("{label}.p95_price"))?,
    )?;
    let p99_price = parse_decimal(
        &format!("{label}.p99_price"),
        &required(raw.p99_price, &format!("{label}.p99_price"))?,
    )?;
    let max_price = parse_decimal(
        &format!("{label}.max_price"),
        &required(raw.max_price, &format!("{label}.max_price"))?,
    )?;
    for (name, value) in [
        ("p50_price", p50_price),
        ("p95_price", p95_price),
        ("p99_price", p99_price),
        ("max_price", max_price),
    ] {
        require_non_negative(&format!("{label}.{name}"), value)?;
        let scale = value.normalize().scale();
        if scale > point_digits {
            return Err(DomainError::ValidationError(format!(
                "{label}.{name} ({value}) is off the point_digits grid ({point_digits} digits; got scale {scale})"
            )));
        }
    }
    if !(p50_price <= p95_price && p95_price <= p99_price && p99_price <= max_price) {
        return Err(DomainError::ValidationError(format!(
            "{label}: quantiles must be monotonic p50 <= p95 <= p99 <= max"
        )));
    }
    // G is the p99 price; G = 0 would silently remove the gap stress (FR-RISK-19).
    require_positive(&format!("{label}.p99_price"), p99_price)?;
    Ok(Some(GapQuantiles {
        observations,
        p50_price,
        p95_price,
        p99_price,
        max_price,
    }))
}

/// Parses and validates a conditional gap profile v0.2 TOML fail-closed (OD-22e, K-41, ADR-032).
pub fn load_gap_profile_v2_from_str(content: &str) -> DomainResult<GapProfileConfigV2> {
    let raw: RawGapProfileConfigV2 = toml::from_str(content).map_err(|err| {
        DomainError::ValidationError(format!("invalid gap profile v2 TOML: {err}"))
    })?;

    let version = required(raw.version, "version")?;
    if version != GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION {
        return Err(DomainError::ValidationError(format!(
            "unknown gap profile v2 config version '{version}' (known: {GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION})"
        )));
    }
    let status = required(raw.status, "status")?;
    if status != GAP_PROFILE_STATUS_SYNTHETIC_TEST && status != GAP_PROFILE_STATUS_CALIBRATED_OD22 {
        return Err(DomainError::ValidationError(format!(
            "gap profile v2 status must be '{GAP_PROFILE_STATUS_SYNTHETIC_TEST}' or '{GAP_PROFILE_STATUS_CALIBRATED_OD22}', got '{status}'"
        )));
    }
    let source = required(raw.source, "source")?;
    if source.trim().is_empty() {
        return Err(DomainError::ValidationError(
            "gap profile v2 'source' must be non-empty".to_string(),
        ));
    }
    let data_version = required(raw.data_version, "data_version")?;
    if data_version.trim().is_empty() {
        return Err(DomainError::ValidationError(
            "gap profile v2 'data_version' must be non-empty".to_string(),
        ));
    }
    let quantile = parse_decimal("quantile", &required(raw.quantile, "quantile")?)?;
    // `GapQuantiles::gap` always returns the p99 price, so any other label would be false.
    if quantile != dec!(0.99) {
        return Err(DomainError::ValidationError(format!(
            "gap profile v2 'quantile' must be 0.99 (G = p99), got {quantile}"
        )));
    }
    let min_observations = required(raw.min_observations, "min_observations")?;
    if min_observations < 1 {
        return Err(DomainError::ValidationError(
            "gap profile v2 'min_observations' must be >= 1".to_string(),
        ));
    }
    // OD-22e (ROADMAP K-10): a calibrated profile is the 99% quantile of >= 100 observations.
    if status == GAP_PROFILE_STATUS_CALIBRATED_OD22 && min_observations < 100 {
        return Err(DomainError::ValidationError(format!(
            "gap profile v2 status '{status}' requires min_observations >= 100, got {min_observations}"
        )));
    }
    let methodology = required(raw.methodology, "methodology")?;
    if methodology.trim().is_empty() {
        return Err(DomainError::ValidationError(
            "gap profile v2 'methodology' must be non-empty".to_string(),
        ));
    }
    let data_cutoff = crate::provenance::utc_from_text(&required(raw.data_cutoff, "data_cutoff")?)?;
    let valid_from = crate::provenance::utc_from_text(&required(raw.valid_from, "valid_from")?)?;
    let valid_to = crate::provenance::utc_from_text(&required(raw.valid_to, "valid_to")?)?;
    if valid_to < valid_from {
        return Err(DomainError::ValidationError(format!(
            "gap profile v2 valid_to ({valid_to}) must be >= valid_from ({valid_from})"
        )));
    }
    let recorded_at = crate::provenance::utc_from_text(&required(raw.recorded_at, "recorded_at")?)?;
    if data_cutoff > valid_from {
        return Err(DomainError::ValidationError(format!(
            "gap profile v2 data_cutoff ({data_cutoff}) must be <= valid_from ({valid_from})"
        )));
    }
    if data_cutoff > recorded_at {
        return Err(DomainError::ValidationError(format!(
            "gap profile v2 data_cutoff ({data_cutoff}) must be <= recorded_at ({recorded_at})"
        )));
    }

    let raw_entries = required(raw.instruments, "instruments")?;
    if raw_entries.is_empty() {
        return Err(DomainError::ValidationError(
            "gap profile v2 must list at least one instrument".to_string(),
        ));
    }
    let mut instruments = Vec::with_capacity(raw_entries.len());
    for (idx, item) in raw_entries.into_iter().enumerate() {
        let label = format!("instruments[{idx}]");
        let canonical_instrument = required(
            item.canonical_instrument,
            &format!("{label}.canonical_instrument"),
        )?;
        if canonical_instrument.trim().is_empty() {
            return Err(DomainError::ValidationError(format!(
                "{label}.canonical_instrument must be non-empty"
            )));
        }
        let point_digits_raw = required(item.point_digits, &format!("{label}.point_digits"))?;
        if !(0..=10).contains(&point_digits_raw) {
            return Err(DomainError::ValidationError(format!(
                "{label}.point_digits must be in 0..=10, got {point_digits_raw}"
            )));
        }
        let bars_used = required(item.bars_used, &format!("{label}.bars_used"))?;
        if bars_used == 0 {
            return Err(DomainError::ValidationError(format!(
                "{label}.bars_used must be > 0"
            )));
        }
        let data_period_start = crate::provenance::utc_from_text(&required(
            item.data_period_start,
            &format!("{label}.data_period_start"),
        )?)?;
        let data_period_end = crate::provenance::utc_from_text(&required(
            item.data_period_end,
            &format!("{label}.data_period_end"),
        )?)?;
        if data_period_end < data_period_start {
            return Err(DomainError::ValidationError(format!(
                "{label}: data_period_end must be >= data_period_start"
            )));
        }
        if data_period_end > recorded_at {
            return Err(DomainError::ValidationError(format!(
                "{label}: data_period_end ({data_period_end}) must be <= recorded_at ({recorded_at})"
            )));
        }
        if data_period_end > data_cutoff {
            return Err(DomainError::ValidationError(format!(
                "{label}: data_period_end ({data_period_end}) must be <= data_cutoff ({data_cutoff})"
            )));
        }
        let point_digits = point_digits_raw as u32;
        let intra_session = parse_gap_quantiles(
            &format!("{label}.intra_session"),
            item.intra_session,
            min_observations,
            point_digits,
        )?;
        let cross_close = parse_gap_quantiles(
            &format!("{label}.cross_close"),
            item.cross_close,
            min_observations,
            point_digits,
        )?;
        if intra_session.is_none() && cross_close.is_none() {
            return Err(DomainError::ValidationError(format!(
                "{label} ({canonical_instrument}) has neither intra_session nor cross_close group with >= {min_observations} observations"
            )));
        }
        if instruments.iter().any(|e: &GapProfileInstrumentV2| {
            e.canonical_instrument
                .eq_ignore_ascii_case(canonical_instrument.trim())
        }) {
            return Err(DomainError::ValidationError(format!(
                "gap profile v2 lists instrument '{canonical_instrument}' more than once"
            )));
        }
        instruments.push(GapProfileInstrumentV2 {
            canonical_instrument: canonical_instrument.trim().to_string(),
            point_digits: point_digits_raw as u32,
            bars_used,
            data_period_start,
            data_period_end,
            intra_session,
            cross_close,
        });
    }

    Ok(GapProfileConfigV2 {
        version,
        sha256: config_sha256(content),
        status,
        source,
        data_version,
        quantile,
        min_observations,
        methodology,
        data_cutoff,
        valid_from,
        valid_to,
        recorded_at,
        instruments,
    })
}

/// Loads a conditional gap profile v0.2 TOML file fail-closed (OD-22e, K-41).
pub fn load_gap_profile_v2(path: &Path) -> DomainResult<GapProfileConfigV2> {
    load_gap_profile_v2_from_str(&read_config_file(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        const CALENDAR_TOML: &str = include_str!("../../../config/venue_calendar.exness_v0_3.toml");
        let cfg = load_venue_holidays_config_from_str(CALENDAR_TOML)
            .expect("repo venue calendar config must load");
        assert_eq!(cfg.version, VENUE_CALENDAR_EXNESS_VERSION);
        assert_eq!(cfg.source, VENUE_HOLIDAYS_OWNER_SOURCE);
        assert_eq!(cfg.sha256.len(), 64);
        assert_eq!(cfg.regular_weeks.len(), 2);
        assert_eq!(cfg.holidays.len(), 3);
        assert_eq!(
            cfg.holiday_on(
                "EURUSD",
                chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()
            )
            .unwrap()
            .kind,
            VenueClosureKind::EarlyClose
        );
        assert_eq!(
            cfg.holiday_on(
                "EURUSD",
                chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
            )
            .unwrap()
            .kind,
            VenueClosureKind::FullDay
        );
        assert!(cfg
            .holiday_on(
                "EURUSD",
                chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
            )
            .is_some());
        assert!(cfg
            .holiday_on(
                "EURGBP",
                chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
            )
            .is_none());
        let bad = format!("{CALENDAR_TOML}\nextra = 1\n");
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

    const RULES_V2_TOML: &str =
        include_str!("../../../config/master_rules.tier1_exploratory_v0_2.toml");
    const GAP_V2_SYNTHETIC_TOML: &str = r#"
version = "gap-profile-exness-fx-h1-v0.2"
status = "synthetic_test_only"
source = "test_fixture"
data_version = "test-h1-v1"
quantile = "0.99"
min_observations = 100
methodology = "synthetic test fixture"
data_cutoff = "2026-12-01T00:00:00Z"
valid_from = "2026-12-01T00:00:00Z"
valid_to = "2027-12-01T00:00:00Z"
recorded_at = "2026-12-01T00:00:00Z"

[[instruments]]
canonical_instrument = "EURUSD"
point_digits = 5
bars_used = 1000
data_period_start = "2019-03-25T09:00:00Z"
data_period_end = "2026-11-30T21:00:00Z"

[instruments.intra_session]
observations = 900
p50_price = "0.00020"
p95_price = "0.00080"
p99_price = "0.00200"
max_price = "0.00400"

[instruments.cross_close]
observations = 100
p50_price = "0.00050"
p95_price = "0.00150"
p99_price = "0.00300"
max_price = "0.00600"
"#;

    #[test]
    fn tier1_master_rules_v2_loads_and_rejects_invalid_daily_or_stress_config() {
        let rules = load_tier1_master_rules_v2_from_str(RULES_V2_TOML)
            .expect("repo v0.2 master rules must load");
        assert_eq!(rules.version, MASTER_RULES_TIER1_EXPLORATORY_V0_2_VERSION);
        assert_eq!(rules.status, CONFIG_STATUS_EXPLORATORY_OD03);
        assert_eq!(rules.sha256.len(), 64);
        assert_eq!(rules.soft_daily_loss_pct, dec!(0.03));
        assert_eq!(rules.hard_daily_loss_pct, dec!(0.05));
        assert_eq!(rules.portfolio_stress_budget_pct, dec!(0.06));
        assert_eq!(rules.swap_stress_band, dec!(0.50));
        assert_eq!(rules.max_cluster_exposure_pct, dec!(4.0));
        assert_eq!(rules.missing_sl_exposure_stress_factor, dec!(1.0));
        // B-04a view keeps the shared thresholds identical.
        let v1 = rules.to_v1();
        assert_eq!(v1.max_trade_risk_pct, rules.max_trade_risk_pct);
        assert_eq!(v1.stressed_budget_multiplier_m, dec!(2.0));

        assert!(
            load_tier1_master_rules_v2_from_str(&format!("{RULES_V2_TOML}\nextra = \"1\"\n"))
                .is_err()
        );
        assert!(load_tier1_master_rules_v2_from_str(
            &RULES_V2_TOML.replace(CONFIG_STATUS_EXPLORATORY_OD03, "final")
        )
        .is_err());
        // soft must be < hard
        assert!(load_tier1_master_rules_v2_from_str(&RULES_V2_TOML.replace(
            "soft_daily_loss_pct = \"0.03\"",
            "soft_daily_loss_pct = \"0.06\""
        ))
        .is_err());
        // missing-SL stress factor must be >= 1 (full notional)
        assert!(load_tier1_master_rules_v2_from_str(&RULES_V2_TOML.replace(
            "missing_sl_exposure_stress_factor = \"1.0\"",
            "missing_sl_exposure_stress_factor = \"0.5\""
        ))
        .is_err());
    }

    #[test]
    fn gap_profile_v2_loads_conditional_groups_and_validates_fail_closed() {
        let gap = load_gap_profile_v2_from_str(GAP_V2_SYNTHETIC_TOML).unwrap();
        assert_eq!(gap.version, GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION);
        assert_eq!(gap.status, GAP_PROFILE_STATUS_SYNTHETIC_TEST);
        assert_eq!(gap.quantile, dec!(0.99));
        assert_eq!(gap.min_observations, 100);
        assert_eq!(gap.instruments.len(), 1);
        let inst = &gap.instruments[0];
        assert_eq!(inst.intra_session.as_ref().unwrap().gap(), dec!(0.00200));
        assert_eq!(inst.cross_close.as_ref().unwrap().gap(), dec!(0.00300));
        let t_ok = crate::provenance::utc_from_text("2026-12-20T12:00:00Z").unwrap();
        assert!(gap.entry_for("EURUSD", t_ok).is_some());
        assert!(!gap.is_retrospective_at(t_ok));
        assert_eq!(gap.retrospective_label_at(t_ok), None);
        // before valid_from and at/after valid_to -> None
        let t_early = crate::provenance::utc_from_text("2026-11-30T00:00:00Z").unwrap();
        assert!(gap.entry_for("EURUSD", t_early).is_none());
        let t_late = crate::provenance::utc_from_text("2027-12-02T00:00:00Z").unwrap();
        assert!(gap.entry_for("EURUSD", t_late).is_none());
        let t_exact_end = crate::provenance::utc_from_text("2027-12-01T00:00:00Z").unwrap();
        assert!(gap.entry_for("EURUSD", t_exact_end).is_none());
        // data_cutoff > valid_from is rejected even on an already-constructed struct
        let mut bad_cutoff = gap.clone();
        bad_cutoff.data_cutoff = crate::provenance::utc_from_text("2026-12-02T00:00:00Z").unwrap();
        assert!(bad_cutoff.entry_for("EURUSD", t_ok).is_none());
        // K-41: recorded_at > decision_time stays valid when inside [valid_from, valid_to)
        let mut retro = gap.clone();
        retro.recorded_at = crate::provenance::utc_from_text("2026-12-25T00:00:00Z").unwrap();
        assert!(retro.entry_for("EURUSD", t_ok).is_some());
        assert!(retro.is_retrospective_at(t_ok));
        assert_eq!(
            retro.retrospective_label_at(t_ok),
            Some(RETROSPECTIVE_GAP_PROFILE_LABEL)
        );
        // recorded_at == decision_time is contemporaneous (not retrospective)
        let mut exact_rec = gap.clone();
        exact_rec.recorded_at = t_ok;
        assert!(!exact_rec.is_retrospective_at(t_ok));
        assert_eq!(exact_rec.retrospective_label_at(t_ok), None);

        // v0.1 version is no longer accepted.
        let v01 = GAP_V2_SYNTHETIC_TOML.replace(
            GAP_PROFILE_EXNESS_FX_H1_V0_2_VERSION,
            "gap-profile-exness-fx-h1-v0.1",
        );
        assert!(load_gap_profile_v2_from_str(&v01).is_err());

        // Group below min_observations -> loader rejects fail-closed.
        assert!(load_gap_profile_v2_from_str(&GAP_V2_SYNTHETIC_TOML.replace(
            "[instruments.cross_close]\nobservations = 100",
            "[instruments.cross_close]\nobservations = 99"
        ))
        .is_err());
        // Non-monotonic quantiles -> reject.
        assert!(load_gap_profile_v2_from_str(
            &GAP_V2_SYNTHETIC_TOML.replace("p99_price = \"0.00200\"", "p99_price = \"0.00010\"")
        )
        .is_err());
        // Unknown status -> reject.
        assert!(load_gap_profile_v2_from_str(
            &GAP_V2_SYNTHETIC_TOML.replace(GAP_PROFILE_STATUS_SYNTHETIC_TEST, "production")
        )
        .is_err());
    }

    /// F-75: production rejects `synthetic_test_only`; test mode is only constructible from
    /// `#[cfg(test)]` code via `TestOnlyGapProfileToken::new_for_test()`.
    #[test]
    fn f75_synthetic_gap_profile_mode_is_production_rejected_and_test_token_is_cfg_test_only() {
        let synthetic = load_gap_profile_v2_from_str(GAP_V2_SYNTHETIC_TOML).unwrap();
        assert!(
            validate_gap_profile_mode(&synthetic.status, GapProfileAccessMode::Production).is_err()
        );
        let token = TestOnlyGapProfileToken::new_for_test();
        assert!(validate_gap_profile_mode(
            &synthetic.status,
            GapProfileAccessMode::TestOnly(token)
        )
        .is_ok());

        let calibrated_toml = GAP_V2_SYNTHETIC_TOML.replace(
            GAP_PROFILE_STATUS_SYNTHETIC_TEST,
            GAP_PROFILE_STATUS_CALIBRATED_OD22,
        );
        let calibrated = load_gap_profile_v2_from_str(&calibrated_toml).unwrap();
        assert!(
            validate_gap_profile_mode(&calibrated.status, GapProfileAccessMode::Production).is_ok()
        );
    }

    /// AUD-P0-RESEARCH-02 & AUD-P0-RESEARCH-24: a loaded calendar config must validate venue,
    /// window bounds (<= 366 days, valid_to >= valid_from), explicit non-empty instruments,
    /// non-empty source, no duplicate (instrument, date) closures, and no overlapping regular_week.
    #[test]
    fn venue_holidays_config_rejects_empty_list_and_other_venue() {
        const CALENDAR_TOML: &str = include_str!("../../../config/venue_calendar.exness_v0_3.toml");
        let head = CALENDAR_TOML.split("[[regular_week]]").next().unwrap();
        let empty = format!("{head}\nclosure = []\n");
        let err = load_venue_holidays_config_from_str(&empty).unwrap_err();
        assert!(err.to_string().contains("at least one holiday"), "{err}");
        let other = CALENDAR_TOML.replace("\"EXNESS_FX\"", "\"NYSE\"");
        assert_ne!(other, CALENDAR_TOML);
        let err = load_venue_holidays_config_from_str(&other).unwrap_err();
        assert!(err.to_string().contains("venue_id"), "{err}");

        // The window is explicit, required, and holds every listed closure.
        let cfg = load_venue_holidays_config_from_str(CALENDAR_TOML).unwrap();
        let day = |s: &str| s.parse::<chrono::NaiveDate>().unwrap();
        assert!(cfg.covers_date(day("2026-12-20")) && cfg.covers_date(day("2027-03-25")));
        assert!(!cfg.covers_date(day("2026-12-19")) && !cfg.covers_date(day("2027-03-26")));
        for (from, to) in [
            ("valid_to = \"2027-03-25\"\n", ""),
            ("valid_from = \"2026-12-20\"\n", ""),
            ("valid_to = \"2027-03-25\"", "valid_to = \"2026-12-31\""),
            ("valid_from = \"2026-12-20\"", "valid_from = \"2026-12-26\""),
            // valid_to before valid_from
            ("valid_to = \"2027-03-25\"", "valid_to = \"2026-12-19\""),
            // window > 366 days (M13)
            ("valid_to = \"2027-03-25\"", "valid_to = \"2027-12-21\""),
            // empty instruments list
            ("instruments = [\"AUDUSD\"]", "instruments = []"),
            // wildcard instrument
            ("instruments = [\"AUDUSD\"]", "instruments = [\"*\"]"),
            // empty source
            (
                "source = \"exness_provider_trade_sessions\"",
                "source = \"\"",
            ),
        ] {
            let bad = CALENDAR_TOML.replace(from, to);
            assert_ne!(bad, CALENDAR_TOML);
            assert!(load_venue_holidays_config_from_str(&bad).is_err(), "{to}");
        }

        // Exactly 366 inclusive days is allowed (2026-12-20..=2027-12-20 = 366 days).
        let exact_366 =
            CALENDAR_TOML.replace("valid_to = \"2027-03-25\"", "valid_to = \"2027-12-20\"");
        assert!(load_venue_holidays_config_from_str(&exact_366).is_ok());

        // Duplicate (instrument, date) closure is rejected and names the pair (M13).
        let dup_closure = format!(
            "{CALENDAR_TOML}\n[[closure]]\ninstruments = [\"EURUSD\"]\ndate = \"2026-12-25\"\nkind = \"full_day\"\nname = \"Dup\"\nsource = \"owner_config_unverified\"\nobserved_utc = \"2026-12-25T00:00:00Z\"\nstatus = \"unverified\"\nreason = \"dup\"\n"
        );
        let err = load_venue_holidays_config_from_str(&dup_closure)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("EURUSD") && err.contains("2026-12-25"),
            "{err}"
        );

        // Overlapping regular_week for the same instrument is rejected and names the instrument.
        let overlap_rw = format!(
            "{CALENDAR_TOML}\n[[regular_week]]\ninstruments = [\"AUDUSD\"]\nvalid_from = \"2026-01-01\"\nevidence_from = \"2026-12-20\"\nsource = \"exness_provider_trade_sessions\"\nobserved_utc = \"2026-12-20T03:41:04Z\"\nsessions = [{{ weekday = \"Mon\", open_utc = \"00:00:00\", close_utc = \"23:59:59\" }}]\n"
        );
        let err = load_venue_holidays_config_from_str(&overlap_rw)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("AUDUSD") && err.contains("overlapping"),
            "{err}"
        );
    }

    /// AUD-P0-RESEARCH-07: a calibrated profile never yields G = 0 and never claims data from
    /// after it was recorded. Also mutation M12 (duplicate instrument).
    #[test]
    fn gap_profile_v2_rejects_zero_gap_future_data_and_duplicates() {
        let calibrated = GAP_V2_SYNTHETIC_TOML.replace(
            GAP_PROFILE_STATUS_SYNTHETIC_TEST,
            GAP_PROFILE_STATUS_CALIBRATED_OD22,
        );
        load_gap_profile_v2_from_str(&calibrated).unwrap();

        // The label must match what `gap()` returns (p99), whatever the status.
        for toml in [GAP_V2_SYNTHETIC_TOML, &calibrated] {
            let mislabelled = toml.replace("quantile = \"0.99\"", "quantile = \"0.50\"");
            assert_ne!(mislabelled, toml);
            let err = load_gap_profile_v2_from_str(&mislabelled).unwrap_err();
            assert!(err.to_string().contains("quantile"), "{err}");
        }

        let mut zero = calibrated.clone();
        for p in ["0.00020", "0.00080", "0.00200"] {
            zero = zero.replace(&format!("\"{p}\""), "\"0\"");
        }
        let err = load_gap_profile_v2_from_str(&zero).unwrap_err();
        assert!(err.to_string().contains("p99_price"), "{err}");

        let boundary = calibrated.replace("2026-11-30T21:00:00Z", "2026-12-01T00:00:00Z");
        load_gap_profile_v2_from_str(&boundary).unwrap();
        let future = calibrated.replace("2026-11-30T21:00:00Z", "2026-12-01T00:00:01Z");
        let err = load_gap_profile_v2_from_str(&future).unwrap_err();
        assert!(err.to_string().contains("recorded_at"), "{err}");

        let entry = &calibrated[calibrated.find("[[instruments]]").unwrap()..];
        let twice = format!("{calibrated}\n{}", entry.replace("EURUSD", "eurusd"));
        let err = load_gap_profile_v2_from_str(&twice).unwrap_err();
        assert!(err.to_string().contains("more than once"), "{err}");
    }

    /// AUD-P0-RESEARCH-07: "missing" is the only way to say no gap data; zero is not a gap.
    #[test]
    fn gap_profile_v1_rejects_zero_gap_price() {
        const GAP_TOML: &str = include_str!("../../../config/gap_profile.synthetic_test_v0_1.toml");
        let zero = GAP_TOML.replace("gap_price = \"0.0020\"", "gap_price = \"0\"");
        assert_ne!(zero, GAP_TOML);
        assert!(load_gap_profile_config_from_str(&zero).is_err());
    }

    /// Mutation M13: every v0.2 limit lands in its own field (all values distinct).
    #[test]
    fn tier1_master_rules_v2_maps_every_limit_to_its_own_field() {
        let toml = RULES_V2_TOML
            .replace(
                "max_effective_leverage = \"10.0\"",
                "max_effective_leverage = \"11\"",
            )
            .replace(
                "max_gross_exposure_pct = \"10.0\"",
                "max_gross_exposure_pct = \"12\"",
            )
            .replace(
                "max_asset_class_exposure_pct = \"10.0\"",
                "max_asset_class_exposure_pct = \"13\"",
            );
        let r = load_tier1_master_rules_v2_from_str(&toml).unwrap();
        assert_eq!(r.max_trade_risk_pct, dec!(0.01));
        assert_eq!(r.max_margin_utilization_pct, dec!(0.30));
        assert_eq!(r.min_net_rr, dec!(1.50));
        assert_eq!(r.max_effective_leverage, dec!(11));
        assert_eq!(r.stressed_budget_multiplier_m, dec!(2));
        assert_eq!(r.max_gross_exposure_pct, dec!(12));
        assert_eq!(r.max_instrument_exposure_pct, dec!(5));
        assert_eq!(r.max_currency_exposure_pct, dec!(6));
        assert_eq!(r.max_asset_class_exposure_pct, dec!(13));
        assert_eq!(r.max_cluster_exposure_pct, dec!(4));
        let v1 = r.to_v1();
        assert_eq!(v1.max_instrument_exposure_pct, dec!(5));
        assert_eq!(v1.max_currency_exposure_pct, dec!(6));
        assert_eq!(v1.max_gross_exposure_pct, dec!(12));
        assert_eq!(v1.max_asset_class_exposure_pct, dec!(13));
    }

    /// AUD-P0-RESEARCH-18: IDX trades in Jakarta time by definition.
    #[test]
    fn idx_market_profile_rejects_foreign_or_fictional_timezone() {
        for tz in ["Mars/Phobos", "America/New_York"] {
            let bad = PROFILE_TOML.replace("Asia/Jakarta", tz);
            assert!(load_market_profile_spec_from_str(&bad).is_err(), "{tz}");
        }
    }

    /// P0B-14 (Kriteria 4, 5, 8; M7, M8, M15; AUD-P0-RESEARCH-17): cutoff ordering,
    /// point_digits grid validation on every price, and non-empty metadata fields.
    #[test]
    fn gap_profile_v2_enforces_cutoff_grid_and_required_metadata() {
        // Kriteria 4 (M7): data_cutoff > valid_from (with recorded_at well after),
        // data_cutoff > recorded_at, and data_period_end > data_cutoff must all be rejected.
        let cutoff_after_valid_from = GAP_V2_SYNTHETIC_TOML
            .replace(
                "data_cutoff = \"2026-12-01T00:00:00Z\"",
                "data_cutoff = \"2026-12-01T00:00:01Z\"",
            )
            .replace(
                "recorded_at = \"2026-12-01T00:00:00Z\"",
                "recorded_at = \"2026-12-02T00:00:00Z\"",
            );
        let err = load_gap_profile_v2_from_str(&cutoff_after_valid_from).unwrap_err();
        assert!(
            err.to_string().contains("data_cutoff") && err.to_string().contains("valid_from"),
            "{err}"
        );

        let cutoff_after_recorded = GAP_V2_SYNTHETIC_TOML
            .replace(
                "data_cutoff = \"2026-12-01T00:00:00Z\"",
                "data_cutoff = \"2026-12-01T00:00:01Z\"",
            )
            .replace(
                "valid_from = \"2026-12-01T00:00:00Z\"",
                "valid_from = \"2026-12-01T00:00:01Z\"",
            );
        let err = load_gap_profile_v2_from_str(&cutoff_after_recorded).unwrap_err();
        assert!(
            err.to_string().contains("data_cutoff") && err.to_string().contains("recorded_at"),
            "{err}"
        );

        let data_past_cutoff = GAP_V2_SYNTHETIC_TOML
            .replace(
                "data_period_end = \"2026-11-30T21:00:00Z\"",
                "data_period_end = \"2026-11-30T22:00:00Z\"",
            )
            .replace(
                "data_cutoff = \"2026-12-01T00:00:00Z\"",
                "data_cutoff = \"2026-11-30T21:00:00Z\"",
            );
        let err = load_gap_profile_v2_from_str(&data_past_cutoff).unwrap_err();
        assert!(
            err.to_string().contains("data_period_end") && err.to_string().contains("data_cutoff"),
            "{err}"
        );

        // Kriteria 5 (M8): every quantile price in both groups must lie on the point_digits grid.
        for (from, to) in [
            (
                "p50_price = \"0.00020\"",
                "p50_price = \"0.0000100000000002\"",
            ),
            ("p95_price = \"0.00080\"", "p95_price = \"0.000801\""),
            ("p99_price = \"0.00200\"", "p99_price = \"0.002001\""),
            ("max_price = \"0.00400\"", "max_price = \"0.004001\""),
            ("p50_price = \"0.00050\"", "p50_price = \"0.000501\""),
            ("p95_price = \"0.00150\"", "p95_price = \"0.001501\""),
            ("p99_price = \"0.00300\"", "p99_price = \"0.003001\""),
            ("max_price = \"0.00600\"", "max_price = \"0.006001\""),
        ] {
            let bad = GAP_V2_SYNTHETIC_TOML.replace(from, to);
            assert_ne!(bad, GAP_V2_SYNTHETIC_TOML);
            let err = load_gap_profile_v2_from_str(&bad).unwrap_err();
            assert!(err.to_string().contains("grid"), "{from} -> {to}: {err}");
        }
        // Trailing zeros within grid precision are allowed.
        let trailing =
            GAP_V2_SYNTHETIC_TOML.replace("p50_price = \"0.00020\"", "p50_price = \"0.0002000\"");
        assert!(load_gap_profile_v2_from_str(&trailing).is_ok());

        // 3-digit JPY instrument rejects 4th decimal digit.
        let jpy_bad = GAP_V2_SYNTHETIC_TOML
            .replace("EURUSD", "USDJPY")
            .replace("point_digits = 5", "point_digits = 3")
            .replace("p50_price = \"0.00020\"", "p50_price = \"0.0002\"");
        let err = load_gap_profile_v2_from_str(&jpy_bad).unwrap_err();
        assert!(err.to_string().contains("grid"), "{err}");

        // Kriteria 8 (M15): version, source, data_cutoff, recorded_at cannot be missing or empty.
        for key in ["version", "source", "data_cutoff", "recorded_at"] {
            let missing = without_line(GAP_V2_SYNTHETIC_TOML, key);
            assert_ne!(missing, GAP_V2_SYNTHETIC_TOML);
            assert!(
                load_gap_profile_v2_from_str(&missing).is_err(),
                "missing {key} must fail"
            );
            let line = GAP_V2_SYNTHETIC_TOML
                .lines()
                .find(|l| l.starts_with(&format!("{key} =")))
                .unwrap();
            let empty = GAP_V2_SYNTHETIC_TOML.replace(line, &format!("{key} = \"\""));
            assert_ne!(empty, GAP_V2_SYNTHETIC_TOML);
            assert!(
                load_gap_profile_v2_from_str(&empty).is_err(),
                "empty {key} must fail"
            );
        }
    }
}
