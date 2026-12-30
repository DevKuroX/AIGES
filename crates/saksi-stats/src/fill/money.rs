use rust_decimal::{Decimal, RoundingStrategy};

use super::engine::Levels;
use super::{
    ConversionSource, ConversionUsed, ExitRecord, FillDirection, FillInput, FillRecord,
    MoneyBreakdown, Quote, QuoteSide, SwapDetail, TimeMs,
};

const DAY_MS: i64 = 86_400_000;

/// Report rounding: banker's rounding (decision recorded in `docs/reports/P0C-01.md`).
pub(crate) fn round_report(d: Decimal, dp: u32) -> Decimal {
    let mut r = d.round_dp_with_strategy(dp, RoundingStrategy::MidpointNearestEven);
    r.rescale(dp);
    if r.is_zero() {
        r.set_sign_positive(true);
    }
    r
}

/// Quote-currency amount to account currency (`SAKSI-C08`). Gains are converted at the
/// ask, losses and costs at the bid of the account-base pair, so the result never flatters.
struct Converter<'a> {
    own_pair: Option<(&'a [Quote], u32)>,
}

struct Converted {
    amount: Decimal,
    used: ConversionUsed,
}

impl Converter<'_> {
    fn convert_with(&self, amount: Decimal, q: Option<&Quote>) -> Option<Converted> {
        let Some((_, digits)) = self.own_pair else {
            return Some(Converted {
                amount,
                used: ConversionUsed::None,
            });
        };
        let q = q?;
        let (side, price) = if amount >= Decimal::ZERO {
            (QuoteSide::Ask, q.ask)
        } else {
            (QuoteSide::Bid, q.bid)
        };
        let rate = Decimal::new(price, digits);
        Some(Converted {
            amount: amount.checked_div(rate)?,
            used: ConversionUsed::OwnPair {
                quote_t: q.t,
                side,
                rate,
            },
        })
    }

    /// Latest usable quote at or before `(t, seq)`; never a later one, not even a later
    /// sequence number in the same millisecond. `seq = None` accepts all of `t`.
    fn at(&self, amount: Decimal, t: TimeMs, seq: Option<u64>) -> Option<Converted> {
        let q = self.own_pair.and_then(|(quotes, _)| {
            quotes
                .iter()
                .filter(|q| q.t < t || (q.t == t && seq.is_none_or(|s| q.seq <= s)))
                .max_by_key(|q| (q.t, q.seq))
        });
        self.convert_with(amount, q)
    }
}

pub(crate) fn compute_money(
    input: &FillInput<'_>,
    levels: &Levels,
    fill: &FillRecord,
    fill_quote: &Quote,
    exit: &ExitRecord,
    usable: &[Quote],
) -> Option<MoneyBreakdown> {
    let ins = input.instrument;
    let p = input.params;
    let converter = if ins.quote_ccy == input.account_ccy {
        Converter { own_pair: None }
    } else if input.conversion == Some(ConversionSource::OwnPair)
        && ins.base_ccy == input.account_ccy
    {
        Converter {
            own_pair: Some((usable, ins.digits)),
        }
    } else {
        return None;
    };

    let pv = ins
        .contract_size
        .checked_mul(p.lots)?
        .checked_mul(ins.point_value())?;
    let sign: i64 = match levels.dir {
        FillDirection::Long => 1,
        FillDirection::Short => -1,
    };
    let slip = p.slippage_points;
    let move_points = (i128::from(exit.price) - i128::from(fill.price)) * i128::from(sign);
    let price_q = Decimal::from(move_points).checked_mul(pv)?;
    let commission = -p
        .commission_per_lot_side
        .checked_mul(p.lots)?
        .checked_mul(Decimal::TWO)?;

    let (swap_q, swap_detail) = match &p.swap {
        Some(sw) => {
            let nights = weighted_nights(fill.t, exit.t, sw.rollover_minute_utc, &sw.multipliers);
            let per_lot = match levels.dir {
                FillDirection::Long => sw.long_points_per_lot,
                FillDirection::Short => sw.short_points_per_lot,
            };
            let amount = if sw.swap_free {
                Decimal::ZERO
            } else {
                per_lot
                    .checked_mul(Decimal::from(nights))?
                    .checked_mul(pv)?
            };
            (
                amount,
                Some(SwapDetail {
                    nights,
                    source: sw.source,
                }),
            )
        }
        None => (Decimal::ZERO, None),
    };

    let price_acc = converter.at(price_q, exit.t, exit.seq)?;
    let swap_acc = converter.at(swap_q, exit.t, exit.seq)?.amount;
    let total = price_acc
        .amount
        .checked_add(commission)?
        .checked_add(swap_acc)?;

    // SAKSI-C15: planned risk at sizing time (account evaluation), from the worst entry.
    let sizing_t = input.signal.account_eval_t.unwrap_or(input.signal.t0);
    let risk_cost = |entry: i64| -> Option<Decimal> {
        // Signed distance to SL: negative when the fill already lies beyond the SL.
        let points =
            (i128::from(entry) - i128::from(levels.sl)) * i128::from(sign) + i128::from(slip);
        let q = Decimal::from(points).checked_mul(pv)?;
        (-converter.at(-q, sizing_t, None)?.amount).checked_sub(commission)
    };
    let budget = risk_cost(levels.limit)?;
    let at_fill = risk_cost(fill.price)?;
    let r_budget = total.checked_div(budget)?;
    // Bab 4.3: the diagnostic is empty when the risk at fill is not positive.
    let r_at_fill = if at_fill > Decimal::ZERO {
        Some(round_report(total.checked_div(at_fill)?, 4))
    } else {
        None
    };

    // Half spread of the quote that filled (t and seq), as a cost in account currency.
    let spread_q = Decimal::from(fill_quote.ask.saturating_sub(fill_quote.bid))
        .checked_mul(pv)?
        .checked_div(Decimal::TWO)?;
    let spread_acc = -converter.convert_with(-spread_q, Some(fill_quote))?.amount;

    let actual_risk = if total < Decimal::ZERO {
        -total
    } else {
        Decimal::ZERO
    };
    let exit_slip = match exit.reason {
        super::ExitReason::Tp => 0,
        _ => slip,
    };
    Some(MoneyBreakdown {
        price_pnl: round_report(price_acc.amount, 2),
        commission: round_report(commission, 2),
        swap: round_report(swap_acc, 2),
        total_pnl: round_report(total, 2),
        planned_risk_budget: round_report(budget, 2),
        planned_risk_at_fill: round_report(at_fill, 2),
        r: round_report(r_budget, 4),
        r_budget: round_report(r_budget, 4),
        r_at_fill,
        actual_simulated_risk: round_report(actual_risk, 2),
        spread_cost_entry: round_report(spread_acc, 2),
        slippage_points_entry: 0,
        slippage_points_exit: exit_slip,
        conversion: price_acc.used,
        swap_detail,
    })
}

/// Sum of rollover multipliers for rollovers `r` with `from < r <= to` (Bab 4.3, B-A3).
fn weighted_nights(from: TimeMs, to: TimeMs, minute: u32, mult: &[u32; 7]) -> u32 {
    if to <= from {
        return 0;
    }
    let offset = i64::from(minute) * 60_000;
    let first_day = from.div_euclid(DAY_MS);
    let last_day = to.div_euclid(DAY_MS);
    let week: u32 = mult.iter().sum();
    let mut total: u64 = 0;
    let mut day = first_day;
    // Whole weeks in the middle, counted arithmetically.
    let span = last_day - first_day;
    if span > 14 {
        let weeks = (span - 7) / 7;
        total += u64::try_from(weeks).unwrap_or(0) * u64::from(week);
        // Days before the skipped block are walked, then the block is skipped.
        let skip_from = first_day + 7;
        while day < skip_from {
            total += night(day, from, to, offset, mult);
            day += 1;
        }
        day = skip_from + weeks * 7;
    }
    while day <= last_day {
        total += night(day, from, to, offset, mult);
        day += 1;
    }
    u32::try_from(total).unwrap_or(u32::MAX)
}

fn night(day: i64, from: TimeMs, to: TimeMs, offset: i64, mult: &[u32; 7]) -> u64 {
    let r = day.saturating_mul(DAY_MS).saturating_add(offset);
    if from < r && r <= to {
        // 1970-01-01 was a Thursday; index 0 is Monday.
        let wd = (day + 3).rem_euclid(7) as usize;
        u64::from(mult[wd])
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_nights_week_skip_matches_walk() {
        let mult = [1, 1, 3, 1, 1, 0, 0];
        let from = 1_736_157_600_600; // Mon 2025-01-06 10:00 UTC
        for days in 0..60 {
            let to = from + days * DAY_MS + 3_600_000;
            let mut walk = 0;
            let mut d = from.div_euclid(DAY_MS);
            while d <= to.div_euclid(DAY_MS) {
                walk += night(d, from, to, 21 * 60 * 60_000, &mult);
                d += 1;
            }
            assert_eq!(
                u64::from(weighted_nights(from, to, 21 * 60, &mult)),
                walk,
                "days {days}"
            );
        }
    }

    #[test]
    fn round_report_pads_and_drops_negative_zero() {
        assert_eq!(round_report(Decimal::new(-242, 1), 2).to_string(), "-24.20");
        assert_eq!(round_report(-Decimal::ZERO, 2).to_string(), "0.00");
    }
}
