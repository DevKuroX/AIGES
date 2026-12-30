use super::{FillOutcome, FillStatus};

/// K-58 butir 2 (OD-15): above this share of ambiguous or unfilled results, no conclusion.
pub const INCONCLUSIVE_THRESHOLD_PCT: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Proportion {
    pub count: u64,
    pub denominator: u64,
}

impl Proportion {
    /// `None` when the denominator is zero: no share exists, it is not 0%.
    pub fn exceeds_pct(&self, pct: u64) -> Option<bool> {
        if self.denominator == 0 {
            return None;
        }
        Some(u128::from(self.count) * 100 > u128::from(pct) * u128::from(self.denominator))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProportionConclusion {
    /// Ambiguous and unfilled shares are at or below the threshold.
    WithinThreshold,
    Inconclusive,
    /// Nothing to conclude from (zero orders, or zero fills for the ambiguous share).
    NoData,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProportionReport {
    /// Denominator: orders created (excludes not executable, blocked, not created).
    pub expired_unfilled: Proportion,
    pub cancelled: Proportion,
    pub cancel_unconfirmed: Proportion,
    pub incomplete: Proportion,
    /// Denominator: orders that filled.
    pub ambiguous: Proportion,
    pub conclusion: ProportionConclusion,
}

/// Counts expired, cancelled, ambiguous, and incomplete results separately (batch P0C-01 4.2.5).
pub fn proportion_report(outcomes: &[FillOutcome]) -> ProportionReport {
    let created: Vec<&FillOutcome> = outcomes
        .iter()
        .filter(|o| {
            !matches!(
                o.status,
                FillStatus::NotExecutable
                    | FillStatus::Blocked
                    | FillStatus::NotCreatedLockout
                    | FillStatus::NotCreatedExpired
            )
        })
        .collect();
    let n = created.len() as u64;
    let count = |f: &dyn Fn(&FillOutcome) -> bool| created.iter().filter(|o| f(o)).count() as u64;
    let of = |c: u64, d: u64| Proportion {
        count: c,
        denominator: d,
    };
    let expired = count(&|o| {
        matches!(
            o.status,
            FillStatus::ExpiredUnfilled | FillStatus::UnfilledNoQuoteEvidence
        )
    });
    let filled = count(&|o| o.fill.is_some());
    let report = |conclusion| ProportionReport {
        expired_unfilled: of(expired, n),
        cancelled: of(count(&|o| o.status == FillStatus::Cancelled), n),
        cancel_unconfirmed: of(count(&|o| o.status == FillStatus::CancelUnconfirmed), n),
        incomplete: of(count(&|o| o.status == FillStatus::Incomplete), n),
        ambiguous: of(count(&|o| o.fill.is_some() && o.ambiguous), filled),
        conclusion,
    };
    let base = report(ProportionConclusion::NoData);
    let conclusion = match base
        .expired_unfilled
        .exceeds_pct(INCONCLUSIVE_THRESHOLD_PCT)
    {
        None => ProportionConclusion::NoData,
        Some(true) => ProportionConclusion::Inconclusive,
        Some(false) => match base.ambiguous.exceeds_pct(INCONCLUSIVE_THRESHOLD_PCT) {
            None => ProportionConclusion::NoData,
            Some(true) => ProportionConclusion::Inconclusive,
            Some(false) => ProportionConclusion::WithinThreshold,
        },
    };
    report(conclusion)
}
