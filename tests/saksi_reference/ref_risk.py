"""Independent reference for portfolio/risk scenarios (P-01..P-12).

Written from RK-01..RK-09 and O-2/O-7 (docs/dev-notes). Limits in fixtures are
test values, not policy (suite design, principle 3).
"""

from __future__ import annotations

from datetime import datetime, time, timedelta, timezone
from decimal import Decimal, ROUND_FLOOR
from zoneinfo import ZoneInfo

from ref_core import D, Undecided, iso, ts

ALLOW, REDUCE, REJECT, HALT = "ALLOW", "REDUCE", "REJECT", "HALT"


def floor_to(x: Decimal, step: Decimal) -> Decimal:
    return (x / step).to_integral_value(rounding=ROUND_FLOOR) * step


# ------------------------------------------------------------ RK-02 / O-2

def forward_exposure(pos: dict, vpp: Decimal) -> Decimal:
    """Additional loss from the current executable price to SL (RK-02).

    Measured from the current exit-side price, not from entry. Includes the
    expected exit slippage and the exit-side commission (consistent with O-2),
    because those are still to be paid. Floating loss is NOT included: it is
    already inside current loss (equity).
    """
    lots = D(pos["lots"])
    sign = 1 if pos["direction"] == "long" else -1
    cur = pos["current_bid"] if sign == 1 else pos["current_ask"]
    pts = max((cur - pos["sl"]) * sign, 0) + pos["exit_slippage_points"]
    return D(pts) * lots * vpp + D(pos["commission_per_lot_side"]) * lots


def capacity_check(equity_start: Decimal, equity_now: Decimal, hard_limit: Decimal,
                   open_forward: list[Decimal], planned_new: Decimal) -> dict:
    current_loss = max(equity_start - equity_now, D(0))
    remaining = hard_limit - current_loss
    need = sum(open_forward, D(0)) + planned_new
    return {
        "current_loss": current_loss,
        "remaining_capacity": remaining,
        "forward_plus_planned": need,
        "decision": ALLOW if need <= remaining else REJECT,
    }


# ----------------------------------------------------------------- sizing

def per_lot_planned_risk(entry_worst: int, sl: int, direction: str, exit_slip: int,
                         vpp: Decimal, comm_side: Decimal) -> Decimal:
    sign = 1 if direction == "long" else -1
    pts = (entry_worst - sl) * sign + exit_slip
    return D(pts) * vpp + 2 * comm_side


def size_by_risk(budget: Decimal, per_lot: Decimal, step: Decimal, lot_min: Decimal) -> dict:
    lots = floor_to(budget / per_lot, step)
    if lots < lot_min:
        return {"lots": D(0), "decision": REJECT, "reason": "below minimum lot"}
    return {"lots": lots, "decision": ALLOW}


def apply_cap(requested: Decimal, allowed: Decimal, step: Decimal, lot_min: Decimal) -> dict:
    """O-7: ALLOW if fits; REDUCE if a valid smaller size fits; REJECT otherwise."""
    if requested <= allowed:
        return {"lots": requested, "decision": ALLOW}
    lots = floor_to(allowed, step)
    if lots < lot_min:
        return {"lots": D(0), "decision": REJECT, "reason": "reduced size below minimum lot"}
    return {"lots": lots, "decision": REDUCE}


# ---------------------------------------------------------------- RK-03

def effective_leverage_cap(equity: Decimal, cap: Decimal, contract: Decimal, price: Decimal,
                           requested: Decimal, step: Decimal, lot_min: Decimal,
                           broker_leverage: Decimal, margin_cap_pct: Decimal) -> dict:
    notional_per_lot = contract * price
    margin = requested * notional_per_lot / broker_leverage
    allowed = cap * equity / notional_per_lot
    out = apply_cap(requested, allowed, step, lot_min)
    out.update({
        "margin": margin,
        "margin_pct_of_equity": (margin / equity * 100),
        "margin_cap_passes": margin <= margin_cap_pct / 100 * equity,
        "effective_leverage_requested": requested * notional_per_lot / equity,
    })
    return out


# ---------------------------------------------------------------- RK-06

def currency_exposure(positions: list[dict]) -> dict:
    """Signed notional per currency. Long base/quote at price P, L lots of size C:
    +L*C base, -L*C*P quote. Short is the opposite."""
    exp: dict[str, Decimal] = {}
    for p in positions:
        sign = D(1) if p["direction"] == "long" else D(-1)
        size = D(p["lots"]) * D(p["contract"])
        exp[p["base"]] = exp.get(p["base"], D(0)) + sign * size
        exp[p["quote"]] = exp.get(p["quote"], D(0)) - sign * size * D(p["price"])
    return exp


def cluster_cap(open_positions: list[dict], new: dict, ccy: str, side: str, cap: Decimal,
                step: Decimal, lot_min: Decimal) -> dict:
    """Cap on one side of one currency, in notional of that currency (RK-06).
    side='short' caps the magnitude of negative exposure."""
    cur = currency_exposure(open_positions).get(ccy, D(0))
    one_lot = currency_exposure([dict(new, lots="1")]).get(ccy, D(0))
    sgn = -1 if side == "short" else 1
    used = max(cur * sgn, D(0))
    per_lot = one_lot * sgn
    if per_lot <= 0:
        return {"lots": D(new["lots"]), "decision": ALLOW, "reason": "new position does not add to this side"}
    allowed = (cap - used) / per_lot
    out = apply_cap(D(new["lots"]), max(allowed, D(0)), step, lot_min)
    out.update({"used_before": used, "added_per_lot": per_lot,
                "total_if_full": used + per_lot * D(new["lots"])})
    return out


# ------------------------------------------------------------ RK-01 / RK-04

def day_boundaries(start_ms: int, end_ms: int, tz: str, local_time: str) -> list[int]:
    """Trading-day boundaries as UTC ms, defined in local time of tz (DST-aware)."""
    zone = ZoneInfo(tz)
    hh, mm = (int(x) for x in local_time.split(":"))
    start = datetime.fromtimestamp(start_ms / 1000, tz=timezone.utc).astimezone(zone).date() - timedelta(days=1)
    end = datetime.fromtimestamp(end_ms / 1000, tz=timezone.utc).astimezone(zone).date() + timedelta(days=1)
    out = []
    d = start
    while d <= end:
        local = datetime.combine(d, time(hh, mm), tzinfo=zone)
        out.append(ts(local.astimezone(timezone.utc).isoformat()))
        d += timedelta(days=1)
    return out


def daily_loss_path(equity_points: list[tuple[int, Decimal]], boundaries: list[int],
                    soft: Decimal, hard: Decimal) -> dict:
    """equity_points: (t, equity incl. floating) in time order.
    Equity_start of a trading day = last equity at or before the boundary."""
    events = []
    state = "NORMAL"
    day_start_equity = equity_points[0][1]
    current_boundary = max([b for b in boundaries if b <= equity_points[0][0]], default=None)
    for t, eq in equity_points:
        b = max([x for x in boundaries if x <= t], default=None)
        if b != current_boundary:
            # equity at the boundary = last observation before it
            prior = [e for (tt, e) in equity_points if tt <= b]
            day_start_equity = prior[-1] if prior else eq
            current_boundary = b
            if state in ("SOFT_STOP", "HARD_STOP"):
                events.append({"t": iso(b), "event": "RESET", "equity_start": str(day_start_equity)})
            state = "NORMAL"
        loss = day_start_equity - eq
        if state == "NORMAL" and loss >= soft:
            state = "SOFT_STOP"
            events.append({"t": iso(t), "event": "SOFT_STOP", "loss": str(loss)})
        if state in ("NORMAL", "SOFT_STOP") and loss >= hard:
            state = "HARD_STOP"
            events.append({"t": iso(t), "event": "HARD_STOP", "loss": str(loss)})
    return {"events": events, "final_state": state}


def decision_for_account_state(state: dict) -> str | None:
    """O-7 corrected with RK-08: account-wide invalid state -> HALT."""
    if state.get("kill_switch"):
        return HALT
    if state.get("equity_valid") is False or state.get("exposure_valid") is False:
        return HALT
    return None


# ------------------------------------------------------------- P-10 / P-12

def order_signals(signals: list[dict]) -> list[str]:
    return [s["signal_id"] for s in sorted(signals, key=lambda s: (ts(s["t"]), s["signal_id"]))]


def cohorts(candidates: list[dict]) -> dict:
    """SAKSI-C10: same fills for everyone; Portfolio-Constrained excludes Tier-2 rejects;
    rejects are reported separately as counterfactual. Results are not merged."""
    sq = [c for c in candidates]
    pc = [c for c in candidates if c["tier2"] == ALLOW]
    cf = [c for c in candidates if c["tier2"] != ALLOW]
    tot = lambda xs: sum((D(c["pnl"]) for c in xs), D(0))
    return {
        "signal_quality": {"n": len(sq), "total_pnl": str(tot(sq))},
        "portfolio_constrained": {"n": len(pc), "total_pnl": str(tot(pc))},
        "counterfactual_rejected": {"n": len(cf), "total_pnl": str(tot(cf))},
    }


# ------------------------------------------- D-04a / RK-02 stress (suite v1.1, proposed)
# Contract text: docs/dev-notes/2026-12-18-saksi-suite-v1.1-change.md

def stress_profile(profiles: list[dict], instrument: str, at_ms: int):
    """Versioned gap profile valid at at_ms: valid_from <= at < valid_until.
    Returns the profile or None (missing or expired -> caller fails closed)."""
    hits = [p for p in profiles if p["instrument"] == instrument
            and ts(p["valid_from"]) <= at_ms < ts(p["valid_until"])]
    if len(hits) > 1:
        raise Undecided("D-04a: overlapping stress profiles for one instrument")
    return hits[0] if hits else None


def stressed_per_lot(entry_worst: int, sl: int, direction: str, gap_points: int,
                     exit_slip: int, vpp: Decimal, comm_side: Decimal) -> Decimal:
    """Long: exit at SL - G - slip; short: SL + G + slip. Round-trip commission."""
    sign = 1 if direction == "long" else -1
    pts = (entry_worst - sl) * sign + gap_points + exit_slip
    return D(pts) * vpp + 2 * comm_side


def stressed_forward(pos: dict, gap_points: int, vpp: Decimal) -> Decimal:
    """Open position: from the current exit-side price to the stressed exit,
    plus exit-side commission. Floating loss is excluded (already in current loss)."""
    lots = D(pos["lots"])
    sign = 1 if pos["direction"] == "long" else -1
    cur = pos["current_bid"] if sign == 1 else pos["current_ask"]
    pts = max((cur - pos["sl"]) * sign, 0) + gap_points + pos["exit_slippage_points"]
    return D(pts) * lots * vpp + D(pos["commission_per_lot_side"]) * lots


def size_with_stress(sc: dict, vpp: Decimal) -> dict:
    """Lot_final = min(planned, stressed, aggregate). REJECT below minimum lot.
    Missing/expired profile: new instrument -> REJECT; open position -> HALT."""
    now = ts(sc["decision_time"])
    new = sc["new"]
    step, lot_min = D(sc["lot_step"]), D(sc["lot_min"])
    out = {}
    open_total = D(0)
    for pos in sc.get("open", []):
        prof = stress_profile(sc["profiles"], pos["instrument"], now)
        if prof is None:
            return {"decision": HALT, "lots": D(0),
                    "reason": f"stress profile unavailable for open position {pos['id']}"}
        open_total += stressed_forward(pos, prof["gap_points"], vpp)
    prof = stress_profile(sc["profiles"], new["instrument"], now)
    if prof is None:
        return {"decision": REJECT, "lots": D(0),
                "reason": f"stress profile unavailable for {new['instrument']}"}
    budget = D(sc["equity"]) * D(sc["risk_pct"]) / 100
    p_lot = per_lot_planned_risk(new["entry_worst"], new["sl"], new["direction"], new["exit_slip"],
                                 vpp, D(new["commission_per_lot_side"]))
    s_lot = stressed_per_lot(new["entry_worst"], new["sl"], new["direction"], prof["gap_points"],
                             new["exit_slip"], vpp, D(new["commission_per_lot_side"]))
    limits = {"planned": budget / p_lot, "stressed": D(sc["M"]) * budget / s_lot}
    if "stress_portfolio_budget" in sc:
        current_loss = max(D(sc["equity_start"]) - D(sc["equity"]), D(0))
        remaining = D(sc["stress_portfolio_budget"]) - current_loss - open_total
        limits["aggregate"] = max(remaining, D(0)) / s_lot
        out.update(current_loss=current_loss, open_stressed_forward=open_total,
                   remaining_stress_budget=remaining)
    binding = min(limits, key=lambda k: limits[k])
    lots = floor_to(limits[binding], step)
    out.update(planned_per_lot=p_lot, stressed_per_lot=s_lot, gap_points=prof["gap_points"],
               profile_version=prof["version"],
               limits={k: floor_to(v, step) for k, v in limits.items()}, binding=binding)
    if lots < lot_min:
        out.update(decision=REJECT, lots=D(0), reason="below minimum lot")
    else:
        out.update(decision=ALLOW, lots=lots)
    return out
