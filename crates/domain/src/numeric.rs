//! Deterministic decimal helpers (ARCHITECTURE Bab 7.8, ADR-031).
//!
//! Prices, position sizes, and money use `rust_decimal::Decimal`, never `f64`.
//! Rounding to tick/lot increments is centralized here so every crate rounds the
//! same way and never through binary floating-point.

use rust_decimal::Decimal;

use crate::error::{DomainError, DomainResult};

/// Deterministic floor rounding to a positive increment (tick size or lot size).
///
/// The result is `floor(value / increment) * increment`. A non-positive increment
/// leaves the value unchanged rather than inventing a tick/lot.
pub fn round_down_to_increment(value: Decimal, increment: Decimal) -> Decimal {
    if increment <= Decimal::ZERO {
        return value;
    }
    (value / increment).floor() * increment
}

/// Deterministic ceiling rounding to a positive increment. Used for take-profit
/// prices, which existing research behaviour rounds up to the next valid tick.
pub fn round_up_to_increment(value: Decimal, increment: Decimal) -> Decimal {
    if increment <= Decimal::ZERO {
        return value;
    }
    (value / increment).ceil() * increment
}

/// Canonical text form for storage and digests: normalized decimal without
/// trailing zeros or exponent notation (`100.50` -> `100.5`, `0.00` -> `0`).
pub fn decimal_to_canonical_text(value: &Decimal) -> String {
    let normalized = value.normalize();
    if normalized.is_zero() {
        "0".to_string()
    } else {
        normalized.to_string()
    }
}

/// Formats a decimal using the historical floating-point `Debug` shape (integral
/// values keep a `.0` suffix) so canonical digests remain reproducible across the
/// f64 -> Decimal migration while the value itself stays exact.
pub fn decimal_legacy_debug_text(value: &Decimal) -> String {
    let mut text = decimal_to_canonical_text(value);
    if !text.contains('.') {
        text.push_str(".0");
    }
    text
}

/// Fail-closed parse of canonical decimal storage text.
pub fn decimal_from_canonical_text(raw: &str) -> DomainResult<Decimal> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::StorageError(
            "empty decimal value in storage".to_string(),
        ));
    }
    trimmed
        .parse::<Decimal>()
        .map_err(|e| DomainError::StorageError(format!("invalid decimal value '{raw}': {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn rounding_down_to_tick_and_lot_is_deterministic() {
        assert_eq!(round_down_to_increment(dec!(34518), dec!(25)), dec!(34500));
        assert_eq!(round_down_to_increment(dec!(150.9), dec!(1)), dec!(150));
        assert_eq!(
            round_down_to_increment(dec!(100.999), dec!(0.01)),
            dec!(100.99)
        );
        assert_eq!(round_down_to_increment(dec!(7.9), dec!(1)), dec!(7));
        assert_eq!(round_down_to_increment(dec!(7), dec!(1)), dec!(7));
        // Non-positive increments do not invent a rounding step.
        assert_eq!(round_down_to_increment(dec!(34518), dec!(0)), dec!(34518));
        assert_eq!(round_up_to_increment(dec!(34501), dec!(25)), dec!(34525));
    }

    #[test]
    fn canonical_text_round_trips_without_losing_precision() {
        for value in [
            dec!(0),
            dec!(0.00),
            dec!(100.50),
            dec!(1234567890.123456),
            dec!(-0.0001),
        ] {
            let text = decimal_to_canonical_text(&value);
            assert!(!text.contains('e') && !text.contains('E'));
            assert_eq!(decimal_from_canonical_text(&text).unwrap(), value);
        }
        assert_eq!(decimal_to_canonical_text(&dec!(100.50)), "100.5");
        assert_eq!(decimal_to_canonical_text(&dec!(-0.00)), "0");
        assert!(decimal_from_canonical_text("").is_err());
        assert!(decimal_from_canonical_text("not-a-number").is_err());
    }

    #[test]
    fn legacy_debug_text_matches_integral_and_fractional_shape() {
        assert_eq!(decimal_legacy_debug_text(&dec!(34_200)), "34200.0");
        assert_eq!(decimal_legacy_debug_text(&dec!(34_200.50)), "34200.5");
        assert_eq!(decimal_legacy_debug_text(&dec!(0.00)), "0.0");
    }
}
