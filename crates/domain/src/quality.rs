/// Market/venue availability state (ARCHITECTURE Bab 7.3).
///
/// Availability is computed by Market Clock (T0-14), not by the data validator.
/// There is deliberately no "unknown" variant: an uncomputed availability is `None`
/// on the observation, never defaulted to `OPEN`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Availability {
    Open,
    Closed,
    Holiday,
    HaltSuspended,
    Maintenance,
    Reopening,
}

impl Availability {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::Closed => "CLOSED",
            Self::Holiday => "HOLIDAY",
            Self::HaltSuspended => "HALT_SUSPENDED",
            Self::Maintenance => "MAINTENANCE",
            Self::Reopening => "REOPENING",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "OPEN" => Some(Self::Open),
            "CLOSED" => Some(Self::Closed),
            "HOLIDAY" => Some(Self::Holiday),
            "HALT_SUSPENDED" => Some(Self::HaltSuspended),
            "MAINTENANCE" => Some(Self::Maintenance),
            "REOPENING" => Some(Self::Reopening),
            _ => None,
        }
    }
}

/// Quality of an observation as determined by the `data` validator (ARCHITECTURE Bab 7.3).
///
/// `FRESH` means "valid for its period", not "recently received".
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DataQuality {
    Fresh,
    Delayed,
    Stale,
    Gap,
    Invalid,
    Quarantined,
    ProviderUnavailable,
}

impl DataQuality {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fresh => "FRESH",
            Self::Delayed => "DELAYED",
            Self::Stale => "STALE",
            Self::Gap => "GAP",
            Self::Invalid => "INVALID",
            Self::Quarantined => "QUARANTINED",
            Self::ProviderUnavailable => "PROVIDER_UNAVAILABLE",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "FRESH" => Some(Self::Fresh),
            "DELAYED" => Some(Self::Delayed),
            "STALE" => Some(Self::Stale),
            "GAP" => Some(Self::Gap),
            "INVALID" => Some(Self::Invalid),
            "QUARANTINED" => Some(Self::Quarantined),
            "PROVIDER_UNAVAILABLE" => Some(Self::ProviderUnavailable),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_and_quality_have_distinct_contract_values() {
        let all_availability = [
            (Availability::Open, "OPEN"),
            (Availability::Closed, "CLOSED"),
            (Availability::Holiday, "HOLIDAY"),
            (Availability::HaltSuspended, "HALT_SUSPENDED"),
            (Availability::Maintenance, "MAINTENANCE"),
            (Availability::Reopening, "REOPENING"),
        ];
        for (value, text) in all_availability {
            assert_eq!(value.as_str(), text);
            assert_eq!(Availability::parse(text), Some(value));
        }

        let all_quality = [
            (DataQuality::Fresh, "FRESH"),
            (DataQuality::Delayed, "DELAYED"),
            (DataQuality::Stale, "STALE"),
            (DataQuality::Gap, "GAP"),
            (DataQuality::Invalid, "INVALID"),
            (DataQuality::Quarantined, "QUARANTINED"),
            (DataQuality::ProviderUnavailable, "PROVIDER_UNAVAILABLE"),
        ];
        for (value, text) in all_quality {
            assert_eq!(value.as_str(), text);
            assert_eq!(DataQuality::parse(text), Some(value));
        }

        assert_eq!(Availability::parse("active"), None);
        assert_eq!(DataQuality::parse("unknown"), None);
    }
}
