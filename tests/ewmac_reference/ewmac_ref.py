"""Independent pure-Python reference oracle for EWMAC 16/64 daily v1 (P0B-06).

Zero imports from or calls to Rust code. Uses decimal.Decimal exclusively (no float).
"""

from __future__ import annotations

import datetime as dt
import decimal
from decimal import Decimal, ROUND_CEILING, ROUND_FLOOR
import json
import sys
from typing import Any

decimal.getcontext().prec = 28

ALPHA_16 = Decimal(2) / Decimal(17)
ONE_MINUS_ALPHA_16 = Decimal(1) - ALPHA_16
ALPHA_64 = Decimal(2) / Decimal(65)
ONE_MINUS_ALPHA_64 = Decimal(1) - ALPHA_64
ALPHA_VOL = Decimal(2) / Decimal(33)
ONE_MINUS_ALPHA_VOL = Decimal(1) - ALPHA_VOL
FORECAST_SCALAR = Decimal("4.1")
FORECAST_CAP = Decimal("20")
ABSTAIN_THRESHOLD = Decimal("0.000001")
ATR_PERIOD = Decimal(20)
ENTRY_ATR_MULT = Decimal("0.25")
SL_ATR_MULT = Decimal("4")
COST_ATR_MAX_RATIO = Decimal("0.2")
SWAP_EXPECTED_NIGHTS = Decimal(70)
WARMUP_BARS = 300
TIMEOUT_TRADING_DAYS = 250
MAX_QUOTE_AGE_SECONDS = 3600


def D(value: str | int | Decimal) -> Decimal:
    if isinstance(value, Decimal):
        return value
    if isinstance(value, float):
        raise TypeError("float is forbidden in EWMAC reference oracle; pass str or Decimal")
    return Decimal(value)


def floor_to_tick(value: Decimal, tick: Decimal) -> Decimal:
    if tick <= 0:
        raise ValueError(f"tick must be positive, got {tick}")
    return (value / tick).to_integral_value(rounding=ROUND_FLOOR) * tick


def ceil_to_tick(value: Decimal, tick: Decimal) -> Decimal:
    if tick <= 0:
        raise ValueError(f"tick must be positive, got {tick}")
    return (value / tick).to_integral_value(rounding=ROUND_CEILING) * tick


def build_mid_daily_bar(bid_hours: list[dict[str, Any]], ask_hours: list[dict[str, Any]]) -> dict[str, Decimal] | None:
    """Builds one eligible mid daily OHLC bar from H1 bid/ask bars (L-05, P-03).

    Returns None when either side is empty, any bar is not FRESH, or hour sets differ.
    """
    if not bid_hours or not ask_hours:
        return None
    bid_map = {h["period_start"]: h for h in bid_hours}
    ask_map = {h["period_start"]: h for h in ask_hours}
    if set(bid_map.keys()) != set(ask_map.keys()):
        return None
    if len(bid_map) != len(bid_hours) or len(ask_map) != len(ask_hours):
        return None

    mids = []
    for ts in sorted(bid_map.keys()):
        b = bid_map[ts]
        a = ask_map[ts]
        if b["data_quality"] != "FRESH" or a["data_quality"] != "FRESH":
            return None
        for k in ("open", "high", "low", "close"):
            if b.get(k) is None or a.get(k) is None:
                return None
        mids.append({
            "open": (D(b["open"]) + D(a["open"])) / Decimal(2),
            "high": (D(b["high"]) + D(a["high"])) / Decimal(2),
            "low": (D(b["low"]) + D(a["low"])) / Decimal(2),
            "close": (D(b["close"]) + D(a["close"])) / Decimal(2),
        })

    return {
        "open": mids[0]["open"],
        "high": max(m["high"] for m in mids),
        "low": min(m["low"] for m in mids),
        "close": mids[-1]["close"],
    }


def compute_indicators(daily_bars: list[dict[str, Any]]) -> dict[str, Any]:
    """Computes exact EWMAC 16/64 indicators over eligible mid daily bars (L-06, L-07, L-18, P-01, P-02)."""
    if not daily_bars:
        return {
            "bar_count": 0,
            "ema16": None,
            "ema64": None,
            "vol": None,
            "forecast": None,
            "atr20": None,
        }

    c0 = D(daily_bars[0]["close"])
    ema16 = c0
    ema64 = c0
    prev_close = c0
    var: Decimal | None = None
    tr_init: list[Decimal] = []
    atr20: Decimal | None = None

    for i in range(1, len(daily_bars)):
        h = D(daily_bars[i]["high"])
        l = D(daily_bars[i]["low"])
        c = D(daily_bars[i]["close"])

        ema16 = ALPHA_16 * c + ONE_MINUS_ALPHA_16 * ema16
        ema64 = ALPHA_64 * c + ONE_MINUS_ALPHA_64 * ema64

        diff = c - prev_close
        sq = diff * diff
        if var is None:
            var = sq
        else:
            var = ALPHA_VOL * sq + ONE_MINUS_ALPHA_VOL * var

        tr = max(h, prev_close) - min(l, prev_close)
        if atr20 is None:
            tr_init.append(tr)
            if len(tr_init) == 20:
                atr20 = sum(tr_init, Decimal(0)) / ATR_PERIOD
        else:
            atr20 = atr20 + (tr - atr20) / ATR_PERIOD

        prev_close = c

    vol = var.sqrt() if var is not None else None
    forecast: Decimal | None = None
    if vol is not None and vol > 0:
        raw_fc = (ema16 - ema64) / vol * FORECAST_SCALAR
        if raw_fc > FORECAST_CAP:
            forecast = FORECAST_CAP
        elif raw_fc < -FORECAST_CAP:
            forecast = -FORECAST_CAP
        else:
            forecast = raw_fc

    return {
        "bar_count": len(daily_bars),
        "ema16": ema16,
        "ema64": ema64,
        "vol": vol,
        "forecast": forecast,
        "atr20": atr20,
    }


def select_quote(h1_bars: list[dict[str, Any]], ref_time_utc: dt.datetime) -> dict[str, Any] | None:
    """Selects valid H1 close bid/ask quote <= 1 hour old inclusive with quote_fallback (P-04)."""
    grouped: dict[dt.datetime, dict[str, dict[str, Any]]] = {}
    for bar in h1_bars:
        pe = dt.datetime.fromisoformat(bar["period_end"].replace("Z", "+00:00"))
        if pe > ref_time_utc:
            continue
        grouped.setdefault(pe, {})[bar["price_basis"]] = bar

    skipped_newer = False
    for pe in sorted(grouped.keys(), reverse=True):
        age = (ref_time_utc - pe).total_seconds()
        if age < 0 or age > MAX_QUOTE_AGE_SECONDS:
            break
        pair = grouped[pe]
        b = pair.get("bid")
        a = pair.get("ask")
        if b is None or a is None:
            skipped_newer = True
            continue
        if b["data_quality"] not in ("FRESH", "GAP") or a["data_quality"] not in ("FRESH", "GAP"):
            skipped_newer = True
            continue
        bid = D(b["close"])
        ask = D(a["close"])
        if bid <= 0 or ask <= 0 or bid >= ask:
            skipped_newer = True
            continue
        return {
            "bid": bid,
            "ask": ask,
            "mid": (bid + ask) / Decimal(2),
            "quote_time": pe.isoformat().replace("+00:00", "Z"),
            "age_seconds": int(age),
            "quote_fallback": skipped_newer,
            "bid_quality": b["data_quality"],
            "ask_quality": a["data_quality"],
        }
    return None


def compute_entry_and_sl(direction: str, mid_signal: Decimal, atr: Decimal, tick: Decimal) -> dict[str, Decimal]:
    if direction == "long":
        entry = floor_to_tick(mid_signal + ENTRY_ATR_MULT * atr, tick)
        sl = floor_to_tick(mid_signal - SL_ATR_MULT * atr, tick)
        return {
            "entry_limit": entry,
            "stop_loss": sl,
            "entry_zone_low": min(mid_signal, entry),
            "entry_zone_high": max(mid_signal, entry),
        }
    if direction == "short":
        entry = ceil_to_tick(mid_signal - ENTRY_ATR_MULT * atr, tick)
        sl = ceil_to_tick(mid_signal + SL_ATR_MULT * atr, tick)
        return {
            "entry_limit": entry,
            "stop_loss": sl,
            "entry_zone_low": min(mid_signal, entry),
            "entry_zone_high": max(mid_signal, entry),
        }
    raise ValueError(f"unknown direction {direction}")


def is_trading_day(date: dt.date, full_day_holidays: set[dt.date]) -> bool:
    return date.weekday() < 5 and date not in full_day_holidays


def compute_timeout_date(
    decision_date: dt.date,
    valid_from: dt.date,
    valid_to: dt.date,
    full_day_holidays: set[dt.date],
) -> dt.date | None:
    """Returns 250th trading day strictly after decision_date iff every calendar date is covered."""
    if not (valid_from <= decision_date <= valid_to):
        return None
    cur = decision_date
    count = 0
    while count < TIMEOUT_TRADING_DAYS:
        cur += dt.timedelta(days=1)
        if not (valid_from <= cur <= valid_to):
            return None
        if is_trading_day(cur, full_day_holidays):
            count += 1
    return cur


def evaluate_cost_gate(
    *,
    spread: Decimal,
    mid_signal: Decimal,
    atr: Decimal,
    slippage_bps_per_side: Decimal,
    commission_per_lot_per_side: Decimal,
    contract_size: Decimal,
    commission_fx_to_quote: Decimal,
    swap_mode: str,
    swap_price_per_night: Decimal | None = None,
    swap_unit_verified: bool = False,
) -> dict[str, Any]:
    slippage = Decimal(2) * slippage_bps_per_side / Decimal(10000) * mid_signal
    commission = (
        Decimal(2) * commission_per_lot_per_side / contract_size * commission_fx_to_quote
    )
    if swap_mode == "zero":
        swap_cost = Decimal(0)
    elif swap_mode == "full":
        if not swap_unit_verified or swap_price_per_night is None:
            return {"accepted": False, "reason": "swap_unit_unverified"}
        if swap_price_per_night < 0:
            swap_cost = (-swap_price_per_night) * SWAP_EXPECTED_NIGHTS
        else:
            swap_cost = Decimal(0)
    else:
        raise ValueError(f"unknown swap_mode {swap_mode}")

    total = spread + slippage + commission + swap_cost
    ratio = total / atr
    return {
        "accepted": total <= COST_ATR_MAX_RATIO * atr,
        "spread": spread,
        "slippage": slippage,
        "commission": commission,
        "swap": swap_cost,
        "total": total,
        "ratio": ratio,
    }


def evaluate_series(payload: dict[str, Any]) -> list[dict[str, Any]]:
    """Evaluates a chronological list of decision dates against eligible mid daily bars."""
    tick = D(payload["tick_size"])
    valid_from = dt.date.fromisoformat(payload["calendar_valid_from"])
    valid_to = dt.date.fromisoformat(payload["calendar_valid_to"])
    holidays = {dt.date.fromisoformat(d) for d in payload.get("full_day_holidays", [])}

    daily_by_date: dict[str, dict[str, Any]] = {}
    for row in payload["eligible_daily_bars"]:
        daily_by_date[row["trade_date"]] = row

    sorted_dates = sorted(daily_by_date.keys())
    direction: str | None = None
    out: list[dict[str, Any]] = []

    for dec in payload["decisions"]:
        dec_date = dt.date.fromisoformat(dec["decision_date"])
        prev_day = dec_date - dt.timedelta(days=1)
        while not is_trading_day(prev_day, holidays):
            prev_day -= dt.timedelta(days=1)
        prev_str = prev_day.isoformat()

        bars_up_to = [daily_by_date[d] for d in sorted_dates if d <= prev_str]
        prev_ok = prev_str in daily_by_date
        ind = compute_indicators(bars_up_to)
        quote = dec.get("quote")
        warm_up = bool(dec.get("warm_up", False))

        if not prev_ok:
            rec = _abstain(dec["decision_date"], "ABSTAIN_INSUFFICIENT_DATA", "previous_bar_not_fresh", direction, ind)
        elif warm_up:
            rec = _abstain(dec["decision_date"], "ABSTAIN_INSUFFICIENT_DATA", "warm_up", direction, ind)
        elif tick <= 0:
            rec = _abstain(dec["decision_date"], "ABSTAIN_INSUFFICIENT_DATA", "tick_invalid", direction, ind)
        elif quote is None:
            rec = _abstain(dec["decision_date"], "ABSTAIN_INSUFFICIENT_DATA", "quote_unavailable", direction, ind)
        elif len(bars_up_to) < WARMUP_BARS:
            rec = _abstain(dec["decision_date"], "ABSTAIN_INSUFFICIENT_DATA", "bars_below_300", direction, ind)
        elif ind["vol"] is None or ind["vol"] == 0 or ind["forecast"] is None or ind["atr20"] is None:
            rec = _abstain(dec["decision_date"], "ABSTAIN_INSUFFICIENT_DATA", "volatility_zero", direction, ind)
        else:
            fc = ind["forecast"]
            if abs(fc) < ABSTAIN_THRESHOLD:
                rec = _abstain(dec["decision_date"], "ABSTAIN_NO_SETUP", "below_threshold", direction, ind)
            else:
                new_dir = "long" if fc > 0 else "short"
                if direction is None:
                    direction = new_dir
                    rec = _abstain(dec["decision_date"], "ABSTAIN_NO_SETUP", "initial_direction", direction, ind)
                elif new_dir == direction:
                    rec = _abstain(dec["decision_date"], "ABSTAIN_NO_SETUP", "direction_unchanged", direction, ind)
                else:
                    timeout_date = compute_timeout_date(dec_date, valid_from, valid_to, holidays)
                    if timeout_date is None:
                        rec = _abstain(dec["decision_date"], "ABSTAIN_INSUFFICIENT_DATA", "timeout_calendar_not_covered", direction, ind)
                    else:
                        mid = (D(quote["bid"]) + D(quote["ask"])) / Decimal(2)
                        levels = compute_entry_and_sl(new_dir, mid, ind["atr20"], tick)
                        if levels["entry_limit"] <= 0 or levels["stop_loss"] <= 0:
                            rec = _abstain(dec["decision_date"], "ABSTAIN_INSUFFICIENT_DATA", "price_not_positive", direction, ind)
                        else:
                            direction = new_dir
                            rec = {
                                "decision_date": dec["decision_date"],
                                "decision": "SIGNAL_CANDIDATE",
                                "reason": None,
                                "direction": new_dir,
                                "bar_count": ind["bar_count"],
                                "ema16": str(ind["ema16"]),
                                "ema64": str(ind["ema64"]),
                                "vol": str(ind["vol"]),
                                "forecast": str(ind["forecast"]),
                                "atr20": str(ind["atr20"]),
                                "mid_signal": str(mid),
                                "entry_limit": str(levels["entry_limit"]),
                                "stop_loss": str(levels["stop_loss"]),
                                "timeout_date": timeout_date.isoformat(),
                            }
        out.append(rec)
    return out


def _abstain(
    dec_date: str,
    decision: str,
    reason: str,
    direction: str | None,
    ind: dict[str, Any],
) -> dict[str, Any]:
    return {
        "decision_date": dec_date,
        "decision": decision,
        "reason": reason,
        "direction": direction,
        "bar_count": ind["bar_count"],
        "ema16": None if ind["ema16"] is None else str(ind["ema16"]),
        "ema64": None if ind["ema64"] is None else str(ind["ema64"]),
        "vol": None if ind["vol"] is None else str(ind["vol"]),
        "forecast": None if ind["forecast"] is None else str(ind["forecast"]),
        "atr20": None if ind["atr20"] is None else str(ind["atr20"]),
        "mid_signal": None,
        "entry_limit": None,
        "stop_loss": None,
        "timeout_date": None,
    }


def main() -> int:
    data = json.load(sys.stdin)
    json.dump(evaluate_series(data), sys.stdout, indent=2)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
