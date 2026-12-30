use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::error::{DomainError, DomainResult};
use crate::identity::{
    CanonicalInstrumentId, ContractType, CurrencyCode, Isin, Listing, ListingId, MarketClass,
    ProviderId, Symbol, VenueId,
};
use crate::numeric::{round_down_to_increment, round_up_to_increment};

/// Official IDX price tick-size tier (verified empirically from BEI ITCH Type L/M).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TickSizeTier {
    pub min_price_inclusive: Decimal,
    pub max_price_exclusive: Option<Decimal>,
    pub tick_size: Decimal,
}

/// Versioned Market Profile **specification** loaded from TOML configuration
/// (ARCHITECTURE Bab 7.4, ADR-026, ADR-032).
///
/// The specification contains only contract/venue facts: tick tiers, lot size,
/// currency, session timezone, and (when verified) daily price limit. Observed
/// values such as liquidity, volatility, and spread are derived series
/// ([`DerivedMarketMetrics`]) and are never part of the specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketProfileSpec {
    /// Config document version.
    pub version: String,
    /// SHA-256 of the canonical config document content.
    pub sha256: String,
    pub market_class: MarketClass,
    pub currency: String,
    pub lot_size: Decimal,
    pub session_timezone: String,
    pub daily_price_limit_pct: Option<Decimal>,
    pub tick_tiers: Vec<TickSizeTier>,
    /// Config document source identifier.
    pub source: String,
}

/// Shared, versioned, effective-dated Market Profile specification for one listing,
/// consumed across Research Engine, Risk Guard, SAKSI, and portfolio accounting.
/// Historical simulations must check `is_effective_on(date)` rather than
/// retroactively applying current specifications.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketProfile {
    pub profile_version: String,
    /// SHA-256 of the canonical Market Profile specification config document.
    pub profile_sha256: String,
    pub listing_id: ListingId,
    pub market_class: MarketClass,
    pub symbol: Symbol,
    pub isin: Option<Isin>,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    /// Instant this profile record was recorded (UTC).
    pub recorded_at: DateTime<Utc>,
    /// Source of the specification document.
    pub source: String,
    pub lot_size: Decimal,
    pub currency: String,
    pub tick_tiers: Vec<TickSizeTier>,
    pub session_timezone: String,
    pub daily_price_limit_pct: Option<Decimal>,
    pub has_unverified_corporate_action: bool,
}

impl MarketProfile {
    /// Builds a listing-specific effective-dated profile from a versioned spec.
    #[allow(clippy::too_many_arguments)]
    pub fn from_spec(
        spec: &MarketProfileSpec,
        listing_id: ListingId,
        symbol: Symbol,
        isin: Option<Isin>,
        effective_from: NaiveDate,
        effective_to: Option<NaiveDate>,
        recorded_at: DateTime<Utc>,
        has_unverified_corporate_action: bool,
    ) -> Self {
        Self {
            profile_version: spec.version.clone(),
            profile_sha256: spec.sha256.clone(),
            listing_id,
            market_class: spec.market_class,
            symbol,
            isin,
            effective_from,
            effective_to,
            recorded_at,
            source: spec.source.clone(),
            lot_size: spec.lot_size,
            currency: spec.currency.clone(),
            tick_tiers: spec.tick_tiers.clone(),
            session_timezone: spec.session_timezone.clone(),
            daily_price_limit_pct: spec.daily_price_limit_pct,
            has_unverified_corporate_action,
        }
    }

    pub fn is_effective_on(&self, date: NaiveDate) -> bool {
        if date < self.effective_from {
            return false;
        }
        if let Some(end) = self.effective_to {
            if date > end {
                return false;
            }
        }
        true
    }

    pub fn tick_size_for(&self, price: Decimal) -> Decimal {
        for tier in &self.tick_tiers {
            let above_min = price >= tier.min_price_inclusive;
            let below_max = tier
                .max_price_exclusive
                .map(|max| price < max)
                .unwrap_or(true);
            if above_min && below_max {
                return tier.tick_size;
            }
        }
        // Validated specs cover all prices >= 0 contiguously; this is only a
        // defensive fallback for negative prices.
        Decimal::ONE
    }

    pub fn round_down_to_tick(&self, price: Decimal) -> DomainResult<Decimal> {
        round_down_to_increment(price, self.tick_size_for(price))
    }

    pub fn round_up_to_tick(&self, price: Decimal) -> DomainResult<Decimal> {
        round_up_to_increment(price, self.tick_size_for(price))
    }
}

/// How a market profile's validity was established relative to when the
/// provider specification was observed and recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileOriginMode {
    ObservedPointInTime,
    RetrospectiveStaticAssumption,
}

impl ProfileOriginMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ObservedPointInTime => "observed_point_in_time",
            Self::RetrospectiveStaticAssumption => "retrospective_static_assumption",
        }
    }

    pub fn parse(raw: &str) -> DomainResult<Self> {
        match raw.trim() {
            "observed_point_in_time" => Ok(Self::ObservedPointInTime),
            "retrospective_static_assumption" => Ok(Self::RetrospectiveStaticAssumption),
            other => Err(DomainError::ValidationError(format!(
                "unknown profile origin_mode '{other}'"
            ))),
        }
    }
}

/// Policy for resolving a market profile at a decision time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupPolicy {
    StrictPointInTime,
    AllowRetrospective,
}

/// Validity window `[valid_from, valid_to)` for a versioned profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileValidity {
    pub valid_from: DateTime<Utc>,
    pub valid_to: Option<DateTime<Utc>>,
}

/// Mandatory disclosure label when a profile recorded after `decision_time` is used
/// retrospectively (`D1` Opsi A, `FR-EVIDENCE-02`).
pub const RETROSPECTIVE_PROFILE_DISCLOSURE: &str =
    "retrospective simulation using a newly observed market profile";

/// Result of resolving a versioned profile for a `(listing_id, decision_time)` pair.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedMarketProfile {
    pub profile: ListingMarketProfile,
    pub is_retrospective: bool,
    pub disclosure: Option<String>,
}

/// Fail-closed errors from `resolve_profile_at` and storage lookups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileLookupError {
    ListingNotRegistered {
        listing_id: String,
    },
    ListingInactiveAt {
        listing_id: String,
        decision_time: DateTime<Utc>,
        valid_from: Option<NaiveDate>,
        valid_to: Option<NaiveDate>,
    },
    NoProfileForTimestamp {
        listing_id: String,
        decision_time: DateTime<Utc>,
    },
    OnlyRetrospectiveProfileAvailable {
        listing_id: String,
        decision_time: DateTime<Utc>,
        earliest_recorded_at: DateTime<Utc>,
    },
    Storage(String),
}

impl fmt::Display for ProfileLookupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ListingNotRegistered { listing_id } => {
                write!(f, "listing '{listing_id}' is not registered")
            }
            Self::ListingInactiveAt {
                listing_id,
                decision_time,
                valid_from,
                valid_to,
            } => write!(
                f,
                "listing '{listing_id}' is not active at {decision_time} (valid_from={valid_from:?}, valid_to={valid_to:?})"
            ),
            Self::NoProfileForTimestamp {
                listing_id,
                decision_time,
            } => write!(
                f,
                "no market profile for listing '{listing_id}' covers decision_time {decision_time}"
            ),
            Self::OnlyRetrospectiveProfileAvailable {
                listing_id,
                decision_time,
                earliest_recorded_at,
            } => write!(
                f,
                "listing '{listing_id}' at decision_time {decision_time} only has a retrospective profile (earliest recorded_at {earliest_recorded_at})"
            ),
            Self::Storage(message) => write!(f, "profile storage error: {message}"),
        }
    }
}

impl std::error::Error for ProfileLookupError {}

/// Versioned, multi-class market profile specification for one listing
/// (ARCHITECTURE Bab 7.4, ADR-031, ADR-032; P0A-07 D1-D5 Opsi A).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListingMarketProfile {
    pub listing_id: ListingId,
    pub canonical_instrument_id: CanonicalInstrumentId,
    pub market_class: MarketClass,
    pub venue_id: VenueId,
    pub provider_id: ProviderId,
    pub symbol: Symbol,
    pub contract_type: ContractType,
    pub base_currency: CurrencyCode,
    pub quote_currency: CurrencyCode,
    pub price_currency: CurrencyCode,
    pub settlement_currency: CurrencyCode,
    pub contract_size: Decimal,
    pub lot_min: Decimal,
    pub lot_step: Decimal,
    pub lot_max: Option<Decimal>,
    pub min_notional: Option<Decimal>,
    pub point_digits: Option<u8>,
    pub tick_tiers: Vec<TickSizeTier>,
    pub session_timezone: String,
    pub calendar_venue_id: VenueId,
    pub daily_price_limit_pct: Option<Decimal>,
    pub profile_version: String,
    pub spec_sha256: String,
    pub source: String,
    pub origin_mode: ProfileOriginMode,
    pub observed_at: DateTime<Utc>,
    pub recorded_at: DateTime<Utc>,
    pub valid_from: DateTime<Utc>,
    pub valid_to: Option<DateTime<Utc>>,
}

fn valid_session_timezone(tz: &str) -> bool {
    if tz.eq_ignore_ascii_case("UTC") {
        return true;
    }
    let mut parts = tz.split('/');
    let Some(area) = parts.next() else {
        return false;
    };
    let Some(location) = parts.next() else {
        return false;
    };
    if area.is_empty() || location.is_empty() || parts.next().is_some() {
        return false;
    }
    const IANA_AREAS: &[&str] = &[
        "Africa",
        "America",
        "Antarctica",
        "Arctic",
        "Asia",
        "Atlantic",
        "Australia",
        "Brazil",
        "Canada",
        "Chile",
        "Etc",
        "Europe",
        "Indian",
        "Mexico",
        "Pacific",
        "US",
    ];
    if !IANA_AREAS.contains(&area) {
        return false;
    }
    tz.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

impl ListingMarketProfile {
    pub fn tick_size_for(&self, price: Decimal) -> Decimal {
        for tier in &self.tick_tiers {
            let above_min = price >= tier.min_price_inclusive;
            let below_max = tier
                .max_price_exclusive
                .map(|max| price < max)
                .unwrap_or(true);
            if above_min && below_max {
                return tier.tick_size;
            }
        }
        Decimal::ONE
    }

    /// Fail-closed validation of every contract, provenance, and validity invariant.
    pub fn validate(&self) -> DomainResult<()> {
        let listing = self.listing_id.as_str();
        if self.profile_version.trim().is_empty() {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' requires a non-empty profile_version"
            )));
        }
        if self.source.trim().is_empty() {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' requires a non-empty source"
            )));
        }
        if self.spec_sha256.len() != 64 || !self.spec_sha256.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' spec_sha256 must be 64 hex characters"
            )));
        }
        for (field, value) in [
            ("contract_size", self.contract_size),
            ("lot_min", self.lot_min),
            ("lot_step", self.lot_step),
        ] {
            if value <= Decimal::ZERO {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' field '{field}' must be > 0, got {value}"
                )));
            }
        }
        if self.lot_min % self.lot_step != Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' lot_min {} must be a multiple of lot_step {}",
                self.lot_min, self.lot_step
            )));
        }
        if let Some(lot_max) = self.lot_max {
            if lot_max <= Decimal::ZERO {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' field 'lot_max' must be > 0, got {lot_max}"
                )));
            }
            if lot_max < self.lot_min {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' lot_max {lot_max} must be >= lot_min {}",
                    self.lot_min
                )));
            }
            if lot_max % self.lot_step != Decimal::ZERO {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' lot_max {lot_max} must be a multiple of lot_step {}",
                    self.lot_step
                )));
            }
        }
        if let Some(min_notional) = self.min_notional {
            if min_notional <= Decimal::ZERO {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' field 'min_notional' must be > 0, got {min_notional}"
                )));
            }
        }
        if let Some(pct) = self.daily_price_limit_pct {
            if pct <= Decimal::ZERO || pct > Decimal::ONE {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' daily_price_limit_pct must be in (0, 1], got {pct}"
                )));
            }
        }
        if let Some(digits) = self.point_digits {
            if digits > 12 {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' point_digits {digits} must be <= 12"
                )));
            }
        }
        if self.tick_tiers.is_empty() {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' tick_tiers must contain at least one tier"
            )));
        }
        let total = self.tick_tiers.len();
        for (idx, tier) in self.tick_tiers.iter().enumerate() {
            if tier.min_price_inclusive < Decimal::ZERO {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' tick_tiers[{idx}].min_price_inclusive must be >= 0"
                )));
            }
            if tier.tick_size <= Decimal::ZERO {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' tick_tiers[{idx}].tick_size must be > 0, got {}",
                    tier.tick_size
                )));
            }
            if let Some(max) = tier.max_price_exclusive {
                if max <= tier.min_price_inclusive {
                    return Err(DomainError::ValidationError(format!(
                        "market profile '{listing}' tick_tiers[{idx}].max_price_exclusive must be > min_price_inclusive"
                    )));
                }
            }
            let is_last = idx + 1 == total;
            if is_last && tier.max_price_exclusive.is_some() {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' last tick tier must be open-ended"
                )));
            }
            if !is_last && tier.max_price_exclusive.is_none() {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' tick_tiers[{idx}] must have max_price_exclusive"
                )));
            }
        }
        if self.tick_tiers[0].min_price_inclusive != Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' first tick tier must start at 0"
            )));
        }
        for pair in self.tick_tiers.windows(2) {
            if pair[0].max_price_exclusive != Some(pair[1].min_price_inclusive) {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' tick tiers must be contiguous and ascending"
                )));
            }
        }
        if let Some(digits) = self.point_digits {
            let expected = Decimal::new(1, u32::from(digits));
            let tier = &self.tick_tiers[0];
            if self.tick_tiers.len() != 1
                || tier.min_price_inclusive != Decimal::ZERO
                || tier.max_price_exclusive.is_some()
                || tier.tick_size != expected
            {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' tick_tiers must equal 10^-point_digits ({expected}) for point_digits={digits}"
                )));
            }
        }
        if !valid_session_timezone(&self.session_timezone) {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' has invalid session_timezone '{}'",
                self.session_timezone
            )));
        }
        if self.observed_at > self.recorded_at {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' observed_at {} must be <= recorded_at {}",
                self.observed_at, self.recorded_at
            )));
        }
        if let Some(end) = self.valid_to {
            if end <= self.valid_from {
                return Err(DomainError::ValidationError(format!(
                    "market profile '{listing}' valid_to {end} must be > valid_from {}",
                    self.valid_from
                )));
            }
        }
        if self.origin_mode == ProfileOriginMode::ObservedPointInTime
            && self.valid_from < self.observed_at
        {
            return Err(DomainError::ValidationError(format!(
                "market profile '{listing}' claims observed_point_in_time with valid_from {} before observed_at {}",
                self.valid_from, self.observed_at
            )));
        }
        Ok(())
    }

    /// Validates a price lies on the profile's tick grid (`>= 0`, exact multiple).
    pub fn validate_price(&self, price: Decimal) -> DomainResult<()> {
        if price < Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "price {price} must be >= 0 for listing '{}'",
                self.listing_id
            )));
        }
        let tick = self.tick_size_for(price);
        if price % tick != Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "price {price} is off the tick grid {tick} for listing '{}'",
                self.listing_id
            )));
        }
        Ok(())
    }

    /// Validates a lot/quantity lies on the lot grid and within `[lot_min, lot_max]`.
    pub fn validate_quantity(&self, quantity: Decimal) -> DomainResult<()> {
        if quantity <= Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "quantity {quantity} must be > 0 for listing '{}'",
                self.listing_id
            )));
        }
        if quantity < self.lot_min {
            return Err(DomainError::ValidationError(format!(
                "quantity {quantity} is below lot_min {} for listing '{}'",
                self.lot_min, self.listing_id
            )));
        }
        if let Some(lot_max) = self.lot_max {
            if quantity > lot_max {
                return Err(DomainError::ValidationError(format!(
                    "quantity {quantity} is above lot_max {lot_max} for listing '{}'",
                    self.listing_id
                )));
            }
        }
        if quantity % self.lot_step != Decimal::ZERO {
            return Err(DomainError::ValidationError(format!(
                "quantity {quantity} is off the lot grid {} for listing '{}'",
                self.lot_step, self.listing_id
            )));
        }
        Ok(())
    }
}

/// Versioned bundle of per-listing market profiles loaded from one hashed TOML document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryProfileBundle {
    pub version: String,
    pub status: String,
    pub source: String,
    pub sha256: String,
    pub profiles: Vec<ListingMarketProfile>,
}

fn profile_intervals_overlap(a: &ListingMarketProfile, b: &ListingMarketProfile) -> bool {
    let a_before_b_ends = b.valid_to.is_none_or(|b_end| a.valid_from < b_end);
    let b_before_a_ends = a.valid_to.is_none_or(|a_end| b.valid_from < a_end);
    a_before_b_ends && b_before_a_ends
}

impl RegistryProfileBundle {
    pub fn validate(&self) -> DomainResult<()> {
        if self.version.trim().is_empty() || self.status.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "registry profile bundle requires version and status".to_string(),
            ));
        }
        if self.source.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "registry profile bundle requires a non-empty source".to_string(),
            ));
        }
        if self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(DomainError::ValidationError(
                "registry profile bundle sha256 must be 64 hex characters".to_string(),
            ));
        }
        if self.profiles.is_empty() {
            return Err(DomainError::ValidationError(
                "registry profile bundle must contain at least one profile".to_string(),
            ));
        }
        for profile in &self.profiles {
            profile.validate()?;
        }
        for (i, a) in self.profiles.iter().enumerate() {
            for b in self.profiles.iter().skip(i + 1) {
                if a.listing_id == b.listing_id && profile_intervals_overlap(a, b) {
                    return Err(DomainError::ValidationError(format!(
                        "market profile versions for listing '{}' overlap ([{}, {:?}) and [{}, {:?}))",
                        a.listing_id,
                        a.valid_from,
                        a.valid_to,
                        b.valid_from,
                        b.valid_to
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Resolves exactly one versioned profile for `(listing_id, decision_time)`.
///
/// Bitemporal selection: among versions with `valid_from <= decision_time < valid_to`
/// and `recorded_at <= decision_time`, choose the largest `valid_from`, then the largest
/// `recorded_at`. A later-recorded correction over an old range therefore never beats a
/// specification with a newer `valid_from`. The same ordering applies to the
/// retrospective fallback. Fails closed: never falls back to a default or a profile from
/// another date.
pub fn resolve_profile_at(
    profiles: &[ListingMarketProfile],
    listings: &[Listing],
    listing_id: &ListingId,
    decision_time: DateTime<Utc>,
    policy: LookupPolicy,
) -> Result<ResolvedMarketProfile, ProfileLookupError> {
    let Some(listing) = listings.iter().find(|l| &l.listing_id == listing_id) else {
        return Err(ProfileLookupError::ListingNotRegistered {
            listing_id: listing_id.to_string(),
        });
    };
    if !listing.is_valid_on(decision_time.date_naive()) {
        return Err(ProfileLookupError::ListingInactiveAt {
            listing_id: listing_id.to_string(),
            decision_time,
            valid_from: listing.valid_from,
            valid_to: listing.valid_to,
        });
    }
    let candidates: Vec<&ListingMarketProfile> = profiles
        .iter()
        .filter(|p| p.listing_id == *listing_id)
        .filter(|p| p.valid_from <= decision_time)
        .filter(|p| p.valid_to.is_none_or(|end| decision_time < end))
        .collect();
    if candidates.is_empty() {
        return Err(ProfileLookupError::NoProfileForTimestamp {
            listing_id: listing_id.to_string(),
            decision_time,
        });
    }
    let point_in_time: Vec<&ListingMarketProfile> = candidates
        .iter()
        .copied()
        .filter(|p| p.recorded_at <= decision_time)
        .collect();
    let chosen = if let Some(best) = point_in_time.iter().copied().max_by(|a, b| {
        (a.valid_from, a.recorded_at, a.profile_version.as_str()).cmp(&(
            b.valid_from,
            b.recorded_at,
            b.profile_version.as_str(),
        ))
    }) {
        best
    } else if policy == LookupPolicy::StrictPointInTime {
        let earliest = candidates
            .iter()
            .map(|p| p.recorded_at)
            .min()
            .expect("non-empty candidates");
        return Err(ProfileLookupError::OnlyRetrospectiveProfileAvailable {
            listing_id: listing_id.to_string(),
            decision_time,
            earliest_recorded_at: earliest,
        });
    } else {
        candidates
            .iter()
            .copied()
            .max_by(|a, b| {
                (a.valid_from, a.recorded_at, a.profile_version.as_str()).cmp(&(
                    b.valid_from,
                    b.recorded_at,
                    b.profile_version.as_str(),
                ))
            })
            .expect("non-empty candidates")
    };
    let is_retrospective = chosen.recorded_at > decision_time;
    Ok(ResolvedMarketProfile {
        profile: chosen.clone(),
        is_retrospective,
        disclosure: is_retrospective.then(|| RETROSPECTIVE_PROFILE_DISCLOSURE.to_string()),
    })
}

/// Provider health status (`FR-DATA-12` design, P0A-07 D5 Opsi A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderHealthStatus {
    Healthy,
    Degraded,
    Critical,
}

/// Explicit metric availability: `NotApplicable` when the provider capability does
/// not supply `source_published_at` (drift cannot be computed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum ProviderMetricValue {
    Value(Decimal),
    NotApplicable,
}

/// Synthetic/series inputs for `evaluate_provider_health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderHealthMetrics {
    pub gap_rate_1h: Decimal,
    pub gap_rate_6h: Decimal,
    pub gap_rate_24h: Decimal,
    pub staleness_rate: Decimal,
    pub drift_mean_ms: ProviderMetricValue,
    pub drift_p95_ms: ProviderMetricValue,
}

impl ProviderHealthMetrics {
    pub fn validate(&self) -> DomainResult<()> {
        for (field, value) in [
            ("gap_rate_1h", self.gap_rate_1h),
            ("gap_rate_6h", self.gap_rate_6h),
            ("gap_rate_24h", self.gap_rate_24h),
            ("staleness_rate", self.staleness_rate),
        ] {
            if value < Decimal::ZERO || value > Decimal::ONE {
                return Err(DomainError::ValidationError(format!(
                    "provider health metric '{field}' must be in [0, 1], got {value}"
                )));
            }
        }
        for (field, value) in [
            ("drift_mean_ms", &self.drift_mean_ms),
            ("drift_p95_ms", &self.drift_p95_ms),
        ] {
            if let ProviderMetricValue::Value(v) = value {
                if *v < Decimal::ZERO {
                    return Err(DomainError::ValidationError(format!(
                        "provider health metric '{field}' must be >= 0, got {v}"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Degraded/critical threshold pair for one metric.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderHealthThresholdPair {
    pub degraded: Decimal,
    pub critical: Decimal,
}

impl ProviderHealthThresholdPair {
    fn validate(&self, field: &str, is_rate: bool) -> DomainResult<()> {
        if is_rate {
            for (name, value) in [("degraded", self.degraded), ("critical", self.critical)] {
                if value < Decimal::ZERO || value > Decimal::ONE {
                    return Err(DomainError::ValidationError(format!(
                        "provider health threshold '{field}.{name}' must be in [0, 1], got {value}"
                    )));
                }
            }
        } else {
            for (name, value) in [("degraded", self.degraded), ("critical", self.critical)] {
                if value < Decimal::ZERO {
                    return Err(DomainError::ValidationError(format!(
                        "provider health threshold '{field}.{name}' must be >= 0, got {value}"
                    )));
                }
            }
        }
        if self.degraded >= self.critical {
            return Err(DomainError::ValidationError(format!(
                "provider health threshold '{field}' degraded {} must be < critical {}",
                self.degraded, self.critical
            )));
        }
        Ok(())
    }
}

/// Versioned provider health threshold configuration (`config/provider_health.thresholds_v0_1.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderHealthThresholdsSpec {
    pub version: String,
    pub status: String,
    pub sha256: String,
    pub gap_rate_1h: ProviderHealthThresholdPair,
    pub gap_rate_6h: ProviderHealthThresholdPair,
    pub gap_rate_24h: ProviderHealthThresholdPair,
    pub staleness_rate: ProviderHealthThresholdPair,
    pub drift_mean_ms: ProviderHealthThresholdPair,
    pub drift_p95_ms: ProviderHealthThresholdPair,
}

impl ProviderHealthThresholdsSpec {
    pub fn validate(&self) -> DomainResult<()> {
        if self.version.trim().is_empty() || self.status.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "provider health thresholds require version and status".to_string(),
            ));
        }
        if self.sha256.len() != 64 || !self.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(DomainError::ValidationError(
                "provider health thresholds sha256 must be 64 hex characters".to_string(),
            ));
        }
        self.gap_rate_1h.validate("gap_rate_1h", true)?;
        self.gap_rate_6h.validate("gap_rate_6h", true)?;
        self.gap_rate_24h.validate("gap_rate_24h", true)?;
        self.staleness_rate.validate("staleness_rate", true)?;
        self.drift_mean_ms.validate("drift_mean_ms", false)?;
        self.drift_p95_ms.validate("drift_p95_ms", false)?;
        Ok(())
    }
}

fn threshold_status(value: Decimal, pair: &ProviderHealthThresholdPair) -> ProviderHealthStatus {
    if value >= pair.critical {
        ProviderHealthStatus::Critical
    } else if value >= pair.degraded {
        ProviderHealthStatus::Degraded
    } else {
        ProviderHealthStatus::Healthy
    }
}

/// Pure, deterministic, worst-metric health evaluation (`FR-DATA-12` design).
pub fn evaluate_provider_health(
    metrics: &ProviderHealthMetrics,
    thresholds: &ProviderHealthThresholdsSpec,
) -> DomainResult<ProviderHealthStatus> {
    metrics.validate()?;
    thresholds.validate()?;
    let mut status = ProviderHealthStatus::Healthy;
    for (value, pair) in [
        (metrics.gap_rate_1h, &thresholds.gap_rate_1h),
        (metrics.gap_rate_6h, &thresholds.gap_rate_6h),
        (metrics.gap_rate_24h, &thresholds.gap_rate_24h),
        (metrics.staleness_rate, &thresholds.staleness_rate),
    ] {
        status = status.max(threshold_status(value, pair));
    }
    for (value, pair) in [
        (&metrics.drift_mean_ms, &thresholds.drift_mean_ms),
        (&metrics.drift_p95_ms, &thresholds.drift_p95_ms),
    ] {
        if let ProviderMetricValue::Value(v) = value {
            status = status.max(threshold_status(*v, pair));
        }
    }
    Ok(status)
}

/// Formula versions of derived (observed) market metrics. Bumping a formula
/// requires a new version string so stored derived series stay reproducible.
pub const AVG_DAILY_VALUE_IDR_FORMULA_VERSION: &str = "idx-avg-daily-value-idr-v0.1";
pub const ATR_PCT_FORMULA_VERSION: &str = "idx-atr-pct-v0.1";
pub const ESTIMATED_SPREAD_BPS_FORMULA_VERSION: &str = "idx-estimated-spread-bps-v0.1";
/// Label of the assumed 25 bps used when no bid/ask quote exists in the window. The value is
/// an assumption, never an observation, so it must not carry the observed formula version.
pub const ESTIMATED_SPREAD_BPS_ASSUMED_FORMULA_VERSION: &str =
    "idx-estimated-spread-bps-assumed-25-v0.1";

/// Data window over which a derived metric was computed (trade dates, inclusive).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataWindow {
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub bars_considered: usize,
}

/// One observed/derived market value. Observed values are derived series, not
/// Market Profile fields (ARCHITECTURE Bab 7.4, G-15). Every derived value
/// carries its data window, UTC `recorded_at`, and formula version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivedMetric {
    /// `None` when no valid observation was available for the window.
    pub value: Option<Decimal>,
    pub window: DataWindow,
    /// Instant the derived record was recorded (UTC). Required, never defaulted.
    pub recorded_at: DateTime<Utc>,
    pub formula_version: String,
}

impl DerivedMetric {
    /// Fail-closed validation of derived metric metadata.
    pub fn validate(&self) -> DomainResult<()> {
        if self.formula_version.trim().is_empty() {
            return Err(DomainError::ValidationError(
                "derived metric requires a non-empty formula_version".to_string(),
            ));
        }
        if self.window.start_date > self.window.end_date {
            return Err(DomainError::ValidationError(format!(
                "derived metric data window start {} is after end {}",
                self.window.start_date, self.window.end_date
            )));
        }
        Ok(())
    }
}

/// Derived (observed) market metrics for one listing under a profile version:
/// liquidity (`avg_daily_value_idr`), volatility (`atr_pct`), and estimated
/// spread (`estimated_spread_bps`). Stored as derived series, never inside the
/// Market Profile specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DerivedMarketMetrics {
    pub listing_id: ListingId,
    pub symbol: Symbol,
    /// Market Profile spec version under which these values were derived.
    pub profile_version: String,
    pub avg_daily_value_idr: DerivedMetric,
    pub atr_pct: DerivedMetric,
    pub estimated_spread_bps: DerivedMetric,
}

impl DerivedMarketMetrics {
    /// Fail-closed validation of all derived metrics (metadata + formula versions).
    pub fn validate(&self) -> DomainResult<()> {
        self.avg_daily_value_idr.validate()?;
        self.atr_pct.validate()?;
        self.estimated_spread_bps.validate()?;
        let expected = [
            (
                &self.avg_daily_value_idr,
                AVG_DAILY_VALUE_IDR_FORMULA_VERSION,
                "avg_daily_value_idr",
            ),
            (&self.atr_pct, ATR_PCT_FORMULA_VERSION, "atr_pct"),
            (
                &self.estimated_spread_bps,
                ESTIMATED_SPREAD_BPS_FORMULA_VERSION,
                "estimated_spread_bps",
            ),
        ];
        for (metric, expected_version, name) in expected {
            let assumed_spread = name == "estimated_spread_bps"
                && metric.formula_version == ESTIMATED_SPREAD_BPS_ASSUMED_FORMULA_VERSION;
            if metric.formula_version != expected_version && !assumed_spread {
                return Err(DomainError::ValidationError(format!(
                    "derived metric '{name}' has formula_version '{}', expected '{expected_version}'",
                    metric.formula_version
                )));
            }
        }
        Ok(())
    }
}

/// Pair of Market Profile specification and the derived metrics computed for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketProfileDerivation {
    pub profile: MarketProfile,
    pub derived: DerivedMarketMetrics,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    const PROFILE_TOML: &str = include_str!("../../../config/market_profile.idx_equity_v0_1.toml");

    fn test_spec() -> MarketProfileSpec {
        crate::config::load_market_profile_spec_from_str(PROFILE_TOML)
            .expect("repo market profile config must load")
    }

    fn test_recorded_at() -> DateTime<Utc> {
        crate::utc_from_text("2026-12-18T00:00:00Z").unwrap()
    }

    fn test_profile() -> MarketProfile {
        let spec = test_spec();
        MarketProfile::from_spec(
            &spec,
            ListingId::new("bei:IDX:BBCA:RG").unwrap(),
            Symbol::new("BBCA").unwrap(),
            Some(Isin::new("ID1000109507").unwrap()),
            NaiveDate::from_ymd_opt(2021, 1, 1).unwrap(),
            None,
            test_recorded_at(),
            false,
        )
    }

    #[test]
    fn idx_tick_size_and_effective_dates_work_accurately() {
        let p = test_profile();
        assert_eq!(p.profile_version, "idx-profile-v0.1");
        assert_eq!(p.profile_sha256, crate::config::config_sha256(PROFILE_TOML));
        assert_eq!(p.lot_size, dec!(100));
        assert_eq!(p.currency, "IDR");
        assert_eq!(p.session_timezone, "Asia/Jakarta");
        assert_eq!(p.recorded_at, test_recorded_at());
        assert_eq!(p.tick_size_for(dec!(150)), dec!(1));
        assert_eq!(p.tick_size_for(dec!(199)), dec!(1));
        assert_eq!(p.tick_size_for(dec!(200)), dec!(2));
        assert_eq!(p.tick_size_for(dec!(350)), dec!(2));
        assert_eq!(p.tick_size_for(dec!(500)), dec!(5));
        assert_eq!(p.tick_size_for(dec!(1500)), dec!(5));
        assert_eq!(p.tick_size_for(dec!(2000)), dec!(10));
        assert_eq!(p.tick_size_for(dec!(3500)), dec!(10));
        assert_eq!(p.tick_size_for(dec!(5000)), dec!(25));
        assert_eq!(p.tick_size_for(dec!(34500)), dec!(25));
        assert_eq!(p.round_down_to_tick(dec!(34518)).unwrap(), dec!(34500));
        assert_eq!(p.round_up_to_tick(dec!(34501)).unwrap(), dec!(34525));
        assert!(!p.is_effective_on(NaiveDate::from_ymd_opt(2020, 12, 31).unwrap()));
        assert!(p.is_effective_on(NaiveDate::from_ymd_opt(2021, 1, 4).unwrap()));
    }

    #[test]
    fn derived_metric_without_recorded_at_is_rejected() {
        // A derived value missing its UTC recorded_at must never deserialize.
        let json = r#"{
            "value": "200000000000",
            "window": {"start_date": "2021-01-04", "end_date": "2021-01-15", "bars_considered": 10},
            "formula_version": "idx-avg-daily-value-idr-v0.1"
        }"#;
        let err = serde_json::from_str::<DerivedMetric>(json)
            .expect_err("derived metric without recorded_at must be rejected");
        assert!(
            err.to_string().contains("recorded_at"),
            "error must mention recorded_at: {err}"
        );
        // A complete payload round-trips.
        let ok = r#"{
            "value": "200000000000",
            "window": {"start_date": "2021-01-04", "end_date": "2021-01-15", "bars_considered": 10},
            "recorded_at": "2026-12-18T00:00:00Z",
            "formula_version": "idx-avg-daily-value-idr-v0.1"
        }"#;
        let metric: DerivedMetric = serde_json::from_str(ok).unwrap();
        assert_eq!(metric.recorded_at, test_recorded_at());
        metric.validate().unwrap();
    }

    #[test]
    fn derived_metric_validation_rejects_empty_formula_and_inverted_window() {
        let mut metric = DerivedMetric {
            value: Some(dec!(1)),
            window: DataWindow {
                start_date: NaiveDate::from_ymd_opt(2021, 1, 15).unwrap(),
                end_date: NaiveDate::from_ymd_opt(2021, 1, 4).unwrap(),
                bars_considered: 10,
            },
            recorded_at: test_recorded_at(),
            formula_version: AVG_DAILY_VALUE_IDR_FORMULA_VERSION.to_string(),
        };
        assert!(metric.validate().is_err());
        metric.window.start_date = NaiveDate::from_ymd_opt(2021, 1, 4).unwrap();
        metric.formula_version = String::new();
        assert!(metric.validate().is_err());
        metric.formula_version = AVG_DAILY_VALUE_IDR_FORMULA_VERSION.to_string();
        metric.validate().unwrap();
    }
    fn utc(s: &str) -> DateTime<Utc> {
        crate::utc_from_text(s).unwrap()
    }

    fn fx_listing() -> Listing {
        Listing {
            listing_id: ListingId::new("exness:EXNESS_OTC:EURUSD:SPOT").unwrap(),
            canonical_instrument_id: CanonicalInstrumentId::new("EURUSD").unwrap(),
            venue_id: VenueId::new("EXNESS_OTC").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new("EURUSD").unwrap(),
            segment: Some(crate::identity::VenueSegment::new("SPOT").unwrap()),
            price_currency: CurrencyCode::new("USD").unwrap(),
            settlement_currency: CurrencyCode::new("USD").unwrap(),
            contract_type: ContractType::Cfd,
            valid_from: Some(NaiveDate::from_ymd_opt(2019, 1, 1).unwrap()),
            valid_to: None,
        }
    }

    fn fx_profile() -> ListingMarketProfile {
        ListingMarketProfile {
            listing_id: ListingId::new("exness:EXNESS_OTC:EURUSD:SPOT").unwrap(),
            canonical_instrument_id: CanonicalInstrumentId::new("EURUSD").unwrap(),
            market_class: MarketClass::Forex,
            venue_id: VenueId::new("EXNESS_OTC").unwrap(),
            provider_id: ProviderId::new("exness").unwrap(),
            symbol: Symbol::new("EURUSD").unwrap(),
            contract_type: ContractType::Cfd,
            base_currency: CurrencyCode::new("EUR").unwrap(),
            quote_currency: CurrencyCode::new("USD").unwrap(),
            price_currency: CurrencyCode::new("USD").unwrap(),
            settlement_currency: CurrencyCode::new("USD").unwrap(),
            contract_size: dec!(100000),
            lot_min: dec!(0.01),
            lot_step: dec!(0.01),
            lot_max: Some(dec!(200)),
            min_notional: None,
            point_digits: Some(5),
            tick_tiers: vec![TickSizeTier {
                min_price_inclusive: dec!(0),
                max_price_exclusive: None,
                tick_size: dec!(0.00001),
            }],
            session_timezone: "UTC".to_string(),
            calendar_venue_id: VenueId::new("EXNESS_FX").unwrap(),
            daily_price_limit_pct: None,
            profile_version: "market-profile-exness-fx-v0.1".to_string(),
            spec_sha256: "ab".repeat(32),
            source: "test".to_string(),
            origin_mode: ProfileOriginMode::RetrospectiveStaticAssumption,
            observed_at: utc("2026-12-30T02:05:20.762479037Z"),
            recorded_at: utc("2026-12-30T02:06:00Z"),
            valid_from: utc("2026-01-01T00:00:00Z"),
            valid_to: Some(utc("2026-02-01T00:00:00Z")),
        }
    }

    #[test]
    fn c1_resolve_boundaries_exact_second_and_both_sides() {
        let mut p = fx_profile();
        p.recorded_at = utc("2025-12-31T00:00:00Z");
        p.origin_mode = ProfileOriginMode::ObservedPointInTime;
        p.observed_at = utc("2025-12-01T00:00:00Z");
        let profiles = vec![p];
        let listings = vec![fx_listing()];
        let id = ListingId::new("exness:EXNESS_OTC:EURUSD:SPOT").unwrap();
        let at = |s: &str| {
            resolve_profile_at(
                &profiles,
                &listings,
                &id,
                utc(s),
                LookupPolicy::StrictPointInTime,
            )
        };
        assert!(at("2025-12-31T23:59:59Z").is_err());
        assert!(at("2026-01-01T00:00:00Z").is_ok());
        assert!(at("2026-01-31T23:59:59Z").is_ok());
        match at("2026-02-01T00:00:00Z").unwrap_err() {
            ProfileLookupError::NoProfileForTimestamp { .. } => {}
            other => panic!("expected NoProfileForTimestamp, got {other:?}"),
        }
    }

    #[test]
    fn c1_strict_rejects_retrospective_and_allow_labels_it() {
        let mut open_profile = fx_profile();
        open_profile.valid_from = utc("2019-01-01T00:00:00Z");
        open_profile.valid_to = None;
        let profiles = vec![open_profile];
        let listings = vec![fx_listing()];
        let id = ListingId::new("exness:EXNESS_OTC:EURUSD:SPOT").unwrap();
        let decision = utc("2026-07-01T00:00:00Z");
        let err = resolve_profile_at(
            &profiles,
            &listings,
            &id,
            decision,
            LookupPolicy::StrictPointInTime,
        )
        .unwrap_err();
        assert_eq!(
            err,
            ProfileLookupError::OnlyRetrospectiveProfileAvailable {
                listing_id: id.to_string(),
                decision_time: decision,
                earliest_recorded_at: utc("2026-12-30T02:06:00Z"),
            }
        );
        let resolved = resolve_profile_at(
            &profiles,
            &listings,
            &id,
            decision,
            LookupPolicy::AllowRetrospective,
        )
        .unwrap();
        assert!(resolved.is_retrospective);
        assert_eq!(
            resolved.disclosure.as_deref(),
            Some(RETROSPECTIVE_PROFILE_DISCLOSURE)
        );
        let exact = resolve_profile_at(
            &profiles,
            &listings,
            &id,
            utc("2026-12-30T02:06:00Z"),
            LookupPolicy::StrictPointInTime,
        )
        .unwrap();
        assert!(!exact.is_retrospective);
        assert!(exact.disclosure.is_none());
    }

    #[test]
    fn c1_fail_closed_listing_errors_and_no_fallback() {
        let profiles = vec![fx_profile()];
        let listings = vec![fx_listing()];
        let missing = ListingId::new("exness:EXNESS_OTC:GBPUSD:SPOT").unwrap();
        assert!(matches!(
            resolve_profile_at(
                &profiles,
                &listings,
                &missing,
                utc("2026-01-15T00:00:00Z"),
                LookupPolicy::AllowRetrospective
            )
            .unwrap_err(),
            ProfileLookupError::ListingNotRegistered { .. }
        ));
        let mut inactive = fx_listing();
        inactive.valid_from = Some(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap());
        inactive.valid_to = Some(NaiveDate::from_ymd_opt(2026, 3, 1).unwrap());
        let id = fx_listing().listing_id;
        assert!(matches!(
            resolve_profile_at(
                &profiles,
                &[inactive],
                &id,
                utc("2026-01-15T00:00:00Z"),
                LookupPolicy::AllowRetrospective
            )
            .unwrap_err(),
            ProfileLookupError::ListingInactiveAt { .. }
        ));
        let mut other_date = fx_profile();
        other_date.valid_from = utc("2026-03-01T00:00:00Z");
        other_date.valid_to = Some(utc("2026-04-01T00:00:00Z"));
        other_date.recorded_at = utc("2026-02-01T00:00:00Z");
        other_date.origin_mode = ProfileOriginMode::ObservedPointInTime;
        other_date.observed_at = utc("2026-01-01T00:00:00Z");
        assert!(matches!(
            resolve_profile_at(
                &[other_date],
                &listings,
                &id,
                utc("2026-01-15T00:00:00Z"),
                LookupPolicy::AllowRetrospective
            )
            .unwrap_err(),
            ProfileLookupError::NoProfileForTimestamp { .. }
        ));
    }

    #[test]
    fn c1_validate_rejects_lot_and_tick_grid_mismatch() {
        let p = fx_profile();
        p.validate().unwrap();
        let mut bad_lot = p.clone();
        bad_lot.lot_min = dec!(0.015);
        assert!(bad_lot.validate().is_err());
        let mut bad_tick = p.clone();
        bad_tick.tick_tiers[0].tick_size = dec!(0.0001);
        assert!(bad_tick.validate().is_err());
        let mut bad_max = p.clone();
        bad_max.lot_max = Some(dec!(0.005));
        assert!(bad_max.validate().is_err());
        let mut bad_tz = p.clone();
        bad_tz.session_timezone = "Mars/Olympus".to_string();
        assert!(bad_tz.validate().is_err());
        let mut observed_claim = p;
        observed_claim.origin_mode = ProfileOriginMode::ObservedPointInTime;
        assert!(observed_claim.validate().is_err());
    }

    #[test]
    fn c1_price_and_quantity_grid_are_enforced() {
        let p = fx_profile();
        assert!(p.validate_price(dec!(1.23456)).is_ok());
        assert!(p.validate_price(dec!(1.234565)).is_err());
        assert!(p.validate_price(dec!(-1)).is_err());
        assert!(p.validate_quantity(dec!(0.01)).is_ok());
        assert!(p.validate_quantity(dec!(0.015)).is_err());
        assert!(p.validate_quantity(dec!(0.001)).is_err());
        assert!(p.validate_quantity(dec!(200.01)).is_err());
    }

    #[test]
    fn c1_bundle_rejects_overlapping_intervals_same_listing() {
        let a = fx_profile();
        let mut b = fx_profile();
        b.profile_version = "market-profile-exness-fx-v0.2".to_string();
        b.valid_from = utc("2026-01-15T00:00:00Z");
        let bundle = RegistryProfileBundle {
            version: "registry-profile-v1".to_string(),
            status: "p0a07_registry_market_profile_v1".to_string(),
            source: "test".to_string(),
            sha256: "cd".repeat(32),
            profiles: vec![a.clone(), b.clone()],
        };
        assert!(bundle.validate().is_err());
        b.valid_from = utc("2026-02-01T00:00:00Z");
        b.valid_to = None;
        let ok = RegistryProfileBundle {
            profiles: vec![a, b],
            ..bundle
        };
        ok.validate().unwrap();
    }

    #[test]
    fn bitemporal_property_adding_later_recorded_version_keeps_prior_decisions() {
        let listings = vec![fx_listing()];
        let id = ListingId::new("exness:EXNESS_OTC:EURUSD:SPOT").unwrap();
        let mut v1 = fx_profile();
        v1.profile_version = "v1".to_string();
        v1.origin_mode = ProfileOriginMode::ObservedPointInTime;
        v1.observed_at = utc("2026-12-01T00:00:00Z");
        v1.recorded_at = utc("2026-12-30T02:06:00Z");
        v1.valid_from = utc("2019-01-01T00:00:00Z");
        v1.valid_to = None;
        let mut v2 = v1.clone();
        v2.profile_version = "v2".to_string();
        v2.observed_at = utc("2027-02-19T00:00:00Z");
        v2.recorded_at = utc("2027-02-20T00:00:00Z");
        v2.valid_from = utc("2027-03-01T00:00:00Z");
        v2.lot_max = Some(dec!(300));
        let base = vec![v1, v2];
        let decisions = [
            "2026-12-30T02:06:00Z",
            "2027-02-28T23:59:59Z",
            "2027-03-01T00:00:00Z",
            "2027-06-15T12:00:00Z",
            "2028-01-01T00:00:00Z",
        ];
        let valid_froms = [
            "2019-01-01T00:00:00Z",
            "2026-06-01T00:00:00Z",
            "2027-03-01T00:00:00Z",
            "2027-07-01T00:00:00Z",
        ];
        let recorded_ats = [
            "2027-07-01T00:00:00Z",
            "2027-12-31T00:00:00Z",
            "2028-06-01T00:00:00Z",
        ];
        for decision in decisions {
            let t = utc(decision);
            for policy in [
                LookupPolicy::StrictPointInTime,
                LookupPolicy::AllowRetrospective,
            ] {
                let before = resolve_profile_at(&base, &listings, &id, t, policy).unwrap();
                for (i, valid_from) in valid_froms.iter().enumerate() {
                    for (j, recorded_at) in recorded_ats.iter().enumerate() {
                        let recorded = utc(recorded_at);
                        if recorded <= t {
                            continue;
                        }
                        let mut added = fx_profile();
                        added.profile_version = format!("added-{i}-{j}");
                        added.origin_mode = ProfileOriginMode::RetrospectiveStaticAssumption;
                        added.observed_at = utc("2026-12-01T00:00:00Z");
                        added.recorded_at = recorded;
                        added.valid_from = utc(valid_from);
                        added.valid_to = None;
                        added.lot_max = Some(dec!(999));
                        let mut extended = base.clone();
                        extended.push(added);
                        let after =
                            resolve_profile_at(&extended, &listings, &id, t, policy).unwrap();
                        assert_eq!(
                            before.profile.profile_version, after.profile.profile_version,
                            "adding a version recorded after decision_time must not change it (decision={decision}, policy={policy:?}, valid_from={valid_from}, recorded_at={recorded_at})"
                        );
                        assert_eq!(before.is_retrospective, after.is_retrospective);
                    }
                }
            }
        }
    }

    fn health_thresholds() -> ProviderHealthThresholdsSpec {
        let pair = |d: &str, c: &str| ProviderHealthThresholdPair {
            degraded: d.parse().unwrap(),
            critical: c.parse().unwrap(),
        };
        ProviderHealthThresholdsSpec {
            version: "provider-health-thresholds-v0.1".to_string(),
            status: "exploratory_p0_design".to_string(),
            sha256: "ef".repeat(32),
            gap_rate_1h: pair("0.02", "0.05"),
            gap_rate_6h: pair("0.03", "0.08"),
            gap_rate_24h: pair("0.05", "0.10"),
            staleness_rate: pair("0.02", "0.05"),
            drift_mean_ms: pair("500", "2000"),
            drift_p95_ms: pair("1000", "5000"),
        }
    }

    #[test]
    fn c1_provider_health_thresholds_and_boundaries() {
        let t = health_thresholds();
        let base = ProviderHealthMetrics {
            gap_rate_1h: dec!(0.01),
            gap_rate_6h: dec!(0.01),
            gap_rate_24h: dec!(0.01),
            staleness_rate: dec!(0.01),
            drift_mean_ms: ProviderMetricValue::Value(dec!(100)),
            drift_p95_ms: ProviderMetricValue::Value(dec!(100)),
        };
        assert_eq!(
            evaluate_provider_health(&base, &t).unwrap(),
            ProviderHealthStatus::Healthy
        );
        let mut exact_degraded = base.clone();
        exact_degraded.gap_rate_1h = dec!(0.02);
        assert_eq!(
            evaluate_provider_health(&exact_degraded, &t).unwrap(),
            ProviderHealthStatus::Degraded
        );
        let mut exact_critical = base.clone();
        exact_critical.staleness_rate = dec!(0.05);
        assert_eq!(
            evaluate_provider_health(&exact_critical, &t).unwrap(),
            ProviderHealthStatus::Critical
        );
        let mut one_critical = base.clone();
        one_critical.drift_p95_ms = ProviderMetricValue::Value(dec!(5000));
        assert_eq!(
            evaluate_provider_health(&one_critical, &t).unwrap(),
            ProviderHealthStatus::Critical
        );
        let mut not_applicable = base;
        not_applicable.drift_mean_ms = ProviderMetricValue::NotApplicable;
        not_applicable.drift_p95_ms = ProviderMetricValue::NotApplicable;
        assert_eq!(
            evaluate_provider_health(&not_applicable, &t).unwrap(),
            ProviderHealthStatus::Healthy
        );
    }
}
