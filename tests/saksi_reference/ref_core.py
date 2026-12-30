"""Independent reference evaluator for SAKSI synthetic scenarios (execution part).

Written from the contract text (PRD SAKSI-C01..C13, decisions O-1..O-8 in
docs/dev-notes/2026-12-18-saksi-synthetic-suite-design.md), not from SAKSI code.
It must never import anything from the AIGES Rust crates.

Representation rules (SM-06, ADR-031):
- prices are integers in instrument points;
- money and lots are decimal.Decimal;
- timestamps are integer milliseconds since the Unix epoch, UTC.

Anything the contract does not decide raises Undecided(<question id>) instead of
guessing. Fixtures must avoid such cases until the owner decides them.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from datetime import datetime, timezone, timedelta
from decimal import Decimal, ROUND_FLOOR
from typing import Optional

D = Decimal


class Undecided(Exception):
    """The contract does not define this case yet. Carries the open-question id."""


class FixtureError(Exception):
    """The fixture itself is malformed."""


# --------------------------------------------------------------------------- time

def ts(iso: str) -> int:
    """ISO-8601 with explicit offset -> epoch ms. Naive strings are rejected."""
    dt = datetime.fromisoformat(iso.replace("Z", "+00:00"))
    if dt.tzinfo is None:
        raise FixtureError(f"timestamp without offset: {iso}")
    return _ms(dt)


def _ms(dt: datetime) -> int:
    epoch = datetime(1970, 1, 1, tzinfo=timezone.utc)
    delta = dt - epoch
    return (delta.days * 86_400 + delta.seconds) * 1000 + delta.microseconds // 1000


def iso(ms: int) -> str:
    dt = datetime.fromtimestamp(ms / 1000, tz=timezone.utc)
    return dt.strftime("%Y-%m-%dT%H:%M:%S.") + f"{ms % 1000:03d}Z"


# ---------------------------------------------------------------------- instrument

@dataclass(frozen=True)
class Instrument:
    symbol: str
    digits: int
    contract_size: Decimal
    lot_step: Decimal
    lot_min: Decimal
    base_ccy: str
    quote_ccy: str

    @property
    def point(self) -> Decimal:
        return D(1).scaleb(-self.digits)

    @property
    def value_per_point_per_lot(self) -> Decimal:
        """In quote currency."""
        return self.contract_size * self.point

    def price_to_points(self, price: str) -> int:
        """Decimal price string -> points. Off-grid prices are not executable (SAKSI-C05)."""
        p = D(price) / self.point
        if p != p.to_integral_value():
            raise NotExecutable(f"price {price} is not on the {self.digits}-digit grid")
        return int(p)


class NotExecutable(Exception):
    pass


def instrument_from(d: dict) -> Instrument:
    return Instrument(
        symbol=d["symbol"],
        digits=int(d["digits"]),
        contract_size=D(d["contract_size"]),
        lot_step=D(d["lot_step"]),
        lot_min=D(d["lot_min"]),
        base_ccy=d["base_ccy"],
        quote_ccy=d["quote_ccy"],
    )


# -------------------------------------------------------------------------- quotes

@dataclass(frozen=True)
class Quote:
    t: int          # source timestamp, ms
    seq: int        # tie-break for identical timestamps (O-5)
    bid: int
    ask: int
    recv: Optional[int] = None  # recorder timestamp, ms

    @property
    def mid2(self) -> int:
        """2 × mid, kept integral."""
        return self.bid + self.ask


@dataclass
class QualityReport:
    out_of_order: list = field(default_factory=list)
    duplicates: list = field(default_factory=list)
    invalid: list = field(default_factory=list)
    spread_spikes: list = field(default_factory=list)
    clock_skew: list = field(default_factory=list)
    feed_gaps: list = field(default_factory=list)

    def as_dict(self) -> dict:
        return {k: v for k, v in self.__dict__.items() if v}


def screen_quotes(raw: list, params: dict) -> tuple[list[Quote], QualityReport]:
    """Tick-quality screening (SM-08, Q-01..Q-06).

    Quotes are kept in file order; a quote whose (t, seq) is not strictly greater
    than the previous accepted one is flagged out-of-order and dropped. Exact
    duplicates are flagged and dropped. Invalid quotes (bid >= ask, non-positive)
    are flagged and dropped. Spread spikes and clock skew are flagged but kept:
    the quote is still what the market showed.
    """
    rep = QualityReport()
    out: list[Quote] = []
    seen = set()
    last_key = None
    spike_mult = params.get("spread_spike_multiple")
    ref_spread = params.get("reference_spread_points")
    max_skew = params.get("max_clock_skew_ms")
    for i, r in enumerate(raw):
        q = Quote(t=r[0], seq=r[1], bid=r[2], ask=r[3], recv=r[4] if len(r) > 4 else None)
        key = (q.t, q.seq, q.bid, q.ask)
        if key in seen:
            rep.duplicates.append(i)
            continue
        seen.add(key)
        if q.bid <= 0 or q.ask <= 0 or q.bid >= q.ask:
            rep.invalid.append(i)
            continue
        if last_key is not None and (q.t, q.seq) <= last_key:
            rep.out_of_order.append(i)
            continue
        last_key = (q.t, q.seq)
        if spike_mult and ref_spread and (q.ask - q.bid) > spike_mult * ref_spread:
            rep.spread_spikes.append(i)
        if max_skew is not None and q.recv is not None and abs(q.recv - q.t) > max_skew:
            rep.clock_skew.append(i)
        out.append(q)
    return out, rep


# ---------------------------------------------------------------- market state

def non_tradable(intervals: list, t: int) -> bool:
    return any(a <= t < b for a, b in intervals)


def lockout_active(intervals: list[tuple[int, int]], t: int) -> bool:
    return any(a <= t < b for a, b in intervals)


# ------------------------------------------------------------------------ swap

WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]


def swap_nights(open_t: int, close_t: int, profile: dict) -> int:
    """Number of charged nights between open and close (O-3).

    A rollover instant is charged when open_t < instant <= close_t. The charged
    multiplier comes from the weekday of the rollover instant in UTC. Rollover
    time and multipliers are profile data, not broker facts.
    """
    hh, mm = (int(x) for x in profile["rollover_time_utc"].split(":"))
    mult = profile["multipliers"]
    start = datetime.fromtimestamp(open_t / 1000, tz=timezone.utc).replace(hour=0, minute=0, second=0, microsecond=0)
    nights = 0
    day = start - timedelta(days=1)
    end = datetime.fromtimestamp(close_t / 1000, tz=timezone.utc) + timedelta(days=1)
    while day <= end:
        inst = day.replace(hour=hh, minute=mm)
        inst_ms = _ms(inst)
        if open_t < inst_ms <= close_t:
            nights += int(mult[WEEKDAYS[inst.weekday()]])
        day += timedelta(days=1)
    return nights


# ------------------------------------------------------------------ conversion

def convert_to_account(amount_quote: Decimal, inst: Instrument, account_ccy: str,
                       conv: Optional[dict], conv_quotes: list[Quote], at: int,
                       at_seq: Optional[int] = None) -> tuple[Decimal, dict]:
    """Quote-currency amount -> account currency (O-6).

    Uses the latest conversion quote with t <= at (and seq <= at_seq when given,
    never a future quote). Converting a positive amount sells the quote currency;
    a negative amount (an obligation) buys it. The side follows from that.
    Supported conversion: the instrument's own pair when the account currency is
    its base currency (e.g. USDCHF for a USD account).
    """
    if inst.quote_ccy == account_ccy:
        return amount_quote, {"conversion": "none"}
    if conv is None:
        raise Undecided("O-6: no conversion rule for this instrument")
    if conv.get("pair") != inst.symbol or inst.base_ccy != account_ccy:
        raise Undecided("O-6: conversion path other than own pair with account=base")
    if at_seq is None:
        avail = [q for q in conv_quotes if q.t <= at]
    else:
        avail = [q for q in conv_quotes if (q.t, q.seq) <= (at, at_seq)]
    if not avail:
        return None, {"conversion": "incomplete", "reason": "no conversion quote at or before valuation time"}
    q = avail[-1]
    # account=base (e.g. USD), quote=CHF. Positive CHF -> buy USD with CHF at ask: usd = chf / ask.
    # Negative CHF (owed) -> obtain CHF by selling USD at bid: usd = chf / bid.
    rate_points = q.ask if amount_quote >= 0 else q.bid
    rate = D(rate_points) * inst.point
    return amount_quote / rate, {"conversion": "own_pair", "quote_t": iso(q.t),
                                 "side": "ask" if amount_quote >= 0 else "bid", "rate": str(rate)}


# ------------------------------------------------------------------- simulation

@dataclass
class Result:
    status: str                       # FILLED_CLOSED, EXPIRED_UNFILLED, UNFILLED_NO_QUOTE_EVIDENCE, BLOCKED,
                                      # NOT_EXECUTABLE, NOT_CREATED_LOCKOUT, NOT_CREATED_EXPIRED, CANCELLED,
                                      # CANCEL_UNCONFIRMED, INCOMPLETE, OPEN_AT_END
    fill_t: Optional[int] = None
    fill_price: Optional[int] = None
    fill_kind: Optional[str] = None   # marketable_at_activation | resting_crossed | market
    zone_flag: Optional[str] = None   # O-9: below_zone | above_zone
    cancel_t: Optional[int] = None    # K-51: lockout_start + latency when CANCELLED
    exit_t: Optional[int] = None
    exit_price: Optional[int] = None
    exit_reason: Optional[str] = None  # SL, TP, EXIT_EVENT, TIMEOUT
    ambiguous: bool = False
    notes: list = field(default_factory=list)
    events: list = field(default_factory=list)
    stale_mark: Optional[int] = None
    money: dict = field(default_factory=dict)
    quality: dict = field(default_factory=dict)

    def as_dict(self) -> dict:
        d = {
            "status": self.status,
            "fill_t": iso(self.fill_t) if self.fill_t is not None else None,
            "fill_price": self.fill_price,
            "fill_kind": self.fill_kind,
            "zone_flag": self.zone_flag,
            "exit_t": iso(self.exit_t) if self.exit_t is not None else None,
            "exit_price": self.exit_price,
            "exit_reason": self.exit_reason,
            "ambiguous": self.ambiguous,
        }
        if self.cancel_t is not None:
            d["cancel_t"] = iso(self.cancel_t)
        if self.stale_mark is not None:
            d["stale_mark"] = self.stale_mark
        if self.events:
            d["exit_event_log"] = self.events
        if self.notes:
            d["notes"] = self.notes
        if self.quality:
            d["quality"] = self.quality
        if self.money:
            d["money"] = {k: (str(v) if isinstance(v, Decimal) else v) for k, v in self.money.items()}
        return d


def _q2(x: Decimal) -> Decimal:
    """Money shown to the cent; computation itself is exact. No negative zero."""
    q = x.quantize(D("0.01"))
    return D("0.00") if q == 0 else q


def _q4(x: Decimal) -> Decimal:
    """R-multiple shown to 4 decimals. No negative zero."""
    q = x.quantize(D("0.0001"))
    return D("0.0000") if q == 0 else q


def _screen_exit_events(sig: dict, raw_events: list) -> tuple[list[dict], list[dict]]:
    """Screen exit events in arrival order (BS-03, O-4).

    - other signal_id               -> ignored_other_signal
    - duplicate event_id            -> not_applicable_duplicate
    - seq not greater than last one -> rejected_out_of_order
    """
    seen_ids: set = set()
    last_seq = None
    log: list[dict] = []
    accepted: list[dict] = []
    for e in raw_events:
        if e["signal_id"] != sig["signal_id"]:
            log.append({"event_id": e["event_id"], "result": "ignored_other_signal"})
            continue
        if e["event_id"] in seen_ids:
            log.append({"event_id": e["event_id"], "result": "not_applicable_duplicate"})
            continue
        seen_ids.add(e["event_id"])
        if last_seq is not None and e["seq"] <= last_seq:
            log.append({"event_id": e["event_id"], "result": "rejected_out_of_order"})
            continue
        last_seq = e["seq"]
        accepted.append(dict(e, t_ms=ts(e["t"])))
    return log, accepted


def _log_no_position_events(res: Result, sig: dict, sc: dict) -> Result:
    log, accepted = _screen_exit_events(sig, sc.get("exit_events", []))
    res.events.extend(log)
    for e in accepted:
        res.events.append({"event_id": e["event_id"], "result": "not_applicable_no_position"})
    return res


def _log_exit_events(res: Result, accepted: list[dict], position_open: bool) -> None:
    for e in accepted:
        if res.exit_reason == "EXIT_EVENT" and e.get("_used"):
            res.events.append({"event_id": e["event_id"], "result": "executed"})
        elif e.get("_used") is None:
            if not position_open:
                res.events.append({"event_id": e["event_id"], "result": "not_applicable_closed"})
            else:
                res.events.append({"event_id": e["event_id"], "result": "pending"})


def simulate(sc: dict) -> Result:
    inst = instrument_from(sc["instrument"])
    p = sc["params"]
    sig = sc["signal"]
    lat = int(p["latency_ms"])
    if lat < 0:
        raise FixtureError("latency_ms cannot be negative")
    slip = int(p["slippage_points"])
    lots = D(p["lots"])
    vpp = inst.value_per_point_per_lot
    closed_intervals = [(ts(a), ts(b)) for a, b in sc.get("non_tradable", [])]

    lockouts: list[tuple[int, int]] = []
    for pair in sc.get("lockouts", []):
        a, b = ts(pair[0]), ts(pair[1])
        if b <= a:
            raise FixtureError(f"invalid lockout interval: {pair}")
        if lockouts and a < lockouts[-1][0]:
            raise FixtureError("lockouts must be sorted by start time")
        lockouts.append((a, b))
    cancel_confirmed = sc.get("cancel_confirmed", True)
    if not isinstance(cancel_confirmed, bool):
        raise FixtureError("cancel_confirmed must be a boolean")

    long = sig["direction"] == "long"
    t0 = ts(sig["t0"])
    eval_t = ts(sig["account_eval_t"]) if sig.get("account_eval_t") is not None else t0
    if eval_t < t0:
        raise FixtureError("signal.account_eval_t cannot be earlier than signal.t0")

    # SAKSI-C05: levels must be on the grid.
    try:
        sl = inst.price_to_points(sig["sl"]) if isinstance(sig["sl"], str) else int(sig["sl"])
        tp = None
        if sig.get("tp") is not None:
            tp = inst.price_to_points(sig["tp"]) if isinstance(sig["tp"], str) else int(sig["tp"])
        zone = [inst.price_to_points(z) if isinstance(z, str) else int(z) for z in sig.get("entry_zone", [])]
    except NotExecutable as e:
        return _log_no_position_events(Result(status="NOT_EXECUTABLE", notes=[str(e)]), sig, sc)

    if non_tradable(closed_intervals, t0):
        return _log_no_position_events(
            Result(status="BLOCKED", notes=["signal issued while instrument not tradable (SAKSI-C06)"]),
            sig, sc)

    activation = eval_t + lat                   # O-5, K-51: inclusive, quote.t >= account_eval_t + latency
    expiry = ts(sig["expiry"])
    horizon = ts(sig["timeout"])
    entry_type = sig.get("entry_type", "limit")

    # K-51 / P0C-01 §4.3: order NOT-CREATED checks in exact sequential order.
    if lockout_active(lockouts, t0):
        return _log_no_position_events(
            Result(status="NOT_CREATED_LOCKOUT", notes=["LOCKOUT active at signal t0 (FR-EVENT-03, K-51)"]),
            sig, sc)
    if lockout_active(lockouts, eval_t):
        return _log_no_position_events(
            Result(status="NOT_CREATED_LOCKOUT", notes=["LOCKOUT active at account_eval_t (FR-EVENT-03, K-51)"]),
            sig, sc)
    if activation > expiry:
        return _log_no_position_events(
            Result(status="NOT_CREATED_EXPIRED", notes=["account_eval_t + latency exceeds expiry (SAKSI-C01, K-51)"]),
            sig, sc)
    if any(a <= activation and b > eval_t for a, b in lockouts):
        return _log_no_position_events(
            Result(status="NOT_CREATED_LOCKOUT", notes=["LOCKOUT active or started before/at order activation (FR-EVENT-03, K-51)"]),
            sig, sc)

    # First LOCKOUT starting strictly after activation schedules cancellation at lockout_start + latency.
    next_lockout = next(((a, b) for a, b in lockouts if a > activation), None)
    raw_cancel_t = (next_lockout[0] + lat) if next_lockout is not None else None
    effective_cancel_t = raw_cancel_t if (raw_cancel_t is not None and raw_cancel_t <= expiry) else None

    quotes, qrep = screen_quotes(sc.get("ticks", []), p)
    res = Result(status="OPEN_AT_END", quality=qrep.as_dict())

    tradable_quotes = [q for q in quotes if not non_tradable(closed_intervals, q.t)]

    # ------------------------------------------------------------------ entry
    worst = None
    if entry_type == "limit":
        if len(zone) != 2:
            raise FixtureError("limit entry needs entry_zone [low, high]")
        lo, hi = zone
        worst = hi if long else lo
    fill_idx = None
    first_eligible = True
    for i, q in enumerate(tradable_quotes):
        if q.t < activation:
            continue
        if effective_cancel_t is not None and cancel_confirmed and q.t >= effective_cancel_t:
            break
        if q.t > expiry:
            break
        if entry_type == "market":
            price = q.ask + slip if long else q.bid - slip
            res.fill_t, res.fill_price, res.fill_kind = q.t, price, "market"
            fill_idx = i
            break
        # O-1: limit must be traded through by at least one point.
        crossed = (q.ask <= worst - 1) if long else (q.bid >= worst + 1)
        if crossed:
            exec_px = q.ask if long else q.bid
            if first_eligible:
                price, kind = exec_px, "marketable_at_activation"
                # O-9 (owner, 18 Dec 2026): a broker limit fills beyond the favourable
                # bound too; the trade is flagged, not refused. Only when filled at
                # exec_px; resting_crossed fills at the limit price (Bab 4.3).
                if (long and exec_px < lo) or ((not long) and exec_px > hi):
                    res.zone_flag = "below_zone" if long else "above_zone"
            else:
                price, kind = worst, "resting_crossed"
            res.fill_t, res.fill_price, res.fill_kind = q.t, price, kind
            fill_idx = i
            break
        first_eligible = False

    if fill_idx is None:
        if effective_cancel_t is not None:
            if cancel_confirmed:
                res.status = "CANCELLED"
                res.cancel_t = effective_cancel_t
                res.notes.append("order cancelled by LOCKOUT at lockout_start + latency (FR-EVENT-03, SAKSI-C02, K-51)")
            else:
                res.status = "CANCEL_UNCONFIRMED"
                res.notes.append("LOCKOUT cancellation unconfirmed before expiry (FR-EVENT-03, SAKSI-C02, C09, K-51)")
            return _log_no_position_events(res, sig, sc)
        if sc.get("bars") and not tradable_quotes:
            res.status = "UNFILLED_NO_QUOTE_EVIDENCE"
            res.notes.append("bar touched the zone but no executable quote proves a fill (SAKSI-C02)")
        else:
            res.status = "EXPIRED_UNFILLED"
        return _log_no_position_events(res, sig, sc)

    # ------------------------------------------------------------------- exit
    max_gap = p.get("max_feed_gap_ms")
    ev_log, accepted = _screen_exit_events(sig, sc.get("exit_events", []))
    res.events.extend(ev_log)

    fill_quote = tradable_quotes[fill_idx]
    prev = fill_quote
    position_open = True
    stale = None
    exit_seq: Optional[int] = None
    for q in tradable_quotes[fill_idx + 1:]:
        # Feed outage while tradable: if a level lies strictly between the last
        # price before the gap and the first after it, the path is unknown (Q-01).
        if max_gap is not None and q.t - prev.t > max_gap and not _gap_is_closure(closed_intervals, prev.t, q.t):
            ref_prev = prev.bid if long else prev.ask
            ref_now = q.bid if long else q.ask
            levels = [sl] + ([tp] if tp is not None else [])
            if any(min(ref_prev, ref_now) < lv < max(ref_prev, ref_now) for lv in levels):
                res.status = "INCOMPLETE"
                res.notes.append(f"feed gap {iso(prev.t)} -> {iso(q.t)} spans a protective level; order of events unknown")
                qrep.feed_gaps.append([iso(prev.t), iso(q.t)])
                res.quality = qrep.as_dict()
                _log_exit_events(res, accepted, position_open)
                return res
        if _gap_is_closure(closed_intervals, prev.t, q.t):
            stale = prev.bid if long else prev.ask
            res.stale_mark = stale
            res.notes.append("position frozen during non-tradable interval; exposure kept (SAKSI-C06)")
        exit_px, reason = _check_exit(q, long, sl, tp, slip, accepted, lat, horizon)
        if exit_px is not None:
            res.exit_t, res.exit_price, res.exit_reason = q.t, exit_px, reason
            exit_seq = q.seq
            position_open = False
            break
        prev = q

    # Bars after the last tick (bar-only interval, SAKSI-C03; O-13 / K-58 item 1; Bab 4.3).
    if position_open and sc.get("bars_after_fill"):
        last_tick_t = quotes[-1].t
        for b in sc["bars_after_fill"]:
            open_ms = ts(b["open_t"])
            close_ms = ts(b["close_t"])
            if close_ms <= last_tick_t:
                continue
            started_before_fill = open_ms < res.fill_t
            o, h, l = b["open"], b["high"], b["low"]
            if long:
                hit_sl = l <= sl
                hit_tp = tp is not None and h >= tp + 1
            else:
                hit_sl = h >= sl
                hit_tp = tp is not None and l <= tp - 1
            hit_exit_event = any(e.get("_used") is None and e["t_ms"] + lat <= close_ms for e in accepted)
            hit_timeout = horizon <= close_ms
            if hit_sl:
                gap_open = (o <= sl) if long else (o >= sl)
                base = o if gap_open else sl
                res.exit_price = base - slip if long else base + slip
                res.exit_reason = "SL"
                res.exit_t = close_ms
                res.ambiguous = hit_tp or hit_exit_event or started_before_fill
                if started_before_fill:
                    res.notes.append("SL inside a bar that started before fill: SL counted and marked ambiguous (Bab 4.3)")
                elif hit_tp and hit_exit_event:
                    res.notes.append("SL, TP, and exit event inside one bar without ticks: SL first (SAKSI-C03)")
                elif hit_tp:
                    res.notes.append("SL and TP inside one bar without ticks: SL first (SAKSI-C03)")
                elif hit_exit_event:
                    res.notes.append("SL and exit event inside one bar without ticks: SL first (SAKSI-C03)")
                position_open = False
                break
            if hit_tp:
                if started_before_fill or hit_exit_event or hit_timeout:
                    res.status = "INCOMPLETE"
                    if started_before_fill:
                        res.notes.append("TP inside a bar that started before fill without SL: INCOMPLETE (Bab 4.3)")
                    else:
                        res.notes.append("TP with exit event or timeout inside one bar without ticks or SL: INCOMPLETE (Bab 4.3)")
                    _log_exit_events(res, accepted, position_open)
                    return res
                res.exit_price, res.exit_reason, res.exit_t = tp, "TP", close_ms
                position_open = False
                break
            if hit_exit_event or hit_timeout:
                res.status = "INCOMPLETE"
                res.notes.append("exit event or timeout inside a bar without ticks: INCOMPLETE (Bab 4.3)")
                _log_exit_events(res, accepted, position_open)
                return res

    # Event bookkeeping: events not consumed by the exit.
    _log_exit_events(res, accepted, position_open)

    if position_open:
        res.status = "OPEN_AT_END"
        return res

    res.status = "FILLED_CLOSED"
    _money(res, sc, inst, lots, vpp, long, sl, slip, worst, quotes, fill_quote, eval_t, exit_seq)
    return res


def _gap_is_closure(intervals, a: int, b: int) -> bool:
    return any(a < x and y <= b for x, y in intervals)


def _check_exit(q: Quote, long: bool, sl: int, tp, slip: int, events: list, lat: int, horizon: int):
    """Per quote, conservative order: SL, TP, exit event, timeout."""
    if long:
        if q.bid <= sl:                         # sell stop-market, triggered at bid (O-1 table)
            return q.bid - slip, "SL"
        if tp is not None and q.bid >= tp + 1:  # sell limit, resting: fills at the limit (O-1 correction)
            return tp, "TP"
    else:
        if q.ask >= sl:
            return q.ask + slip, "SL"
        if tp is not None and q.ask <= tp - 1:
            return tp, "TP"
    for e in events:
        if e.get("_used") is None and q.t >= e["t_ms"] + lat:      # O-4, O-5
            e["_used"] = True
            return (q.bid - slip if long else q.ask + slip), "EXIT_EVENT"
    if q.t >= horizon:                          # SAKSI-C09: first executable quote at/after horizon
        return (q.bid - slip if long else q.ask + slip), "TIMEOUT"
    return None, None


def _money(res: Result, sc: dict, inst: Instrument, lots: Decimal, vpp: Decimal, long: bool,
           sl: int, slip: int, worst, quotes: list[Quote], fill_quote: Quote, eval_t: int,
           exit_seq: Optional[int] = None) -> None:
    p = sc["params"]
    acct = sc["account_ccy"]
    comm_side = D(p["commission_per_lot_side"])   # account currency
    sign = 1 if long else -1
    price_pts = (res.exit_price - res.fill_price) * sign
    price_q = D(price_pts) * lots * vpp

    conv = sc.get("conversion")
    conv_quotes = quotes  # own pair
    price_acct, conv_info = convert_to_account(price_q, inst, acct, conv, conv_quotes, res.exit_t, at_seq=exit_seq)
    if price_acct is None:
        res.status = "INCOMPLETE"
        res.notes.append("valuation incomplete: " + conv_info["reason"])
        return

    commission = -2 * comm_side * lots

    swap_acct = D(0)
    swap_info = {}
    if p.get("swap"):
        sp = p["swap"]
        nights = swap_nights(res.fill_t, res.exit_t, sp)
        pts = D(sp["long_points_per_lot"] if long else sp["short_points_per_lot"])
        swap_q = nights * pts * lots * vpp if not sp.get("swap_free") else D(0)
        swap_acct, swap_conv = convert_to_account(swap_q, inst, acct, conv, conv_quotes, res.exit_t, at_seq=exit_seq)
        if swap_acct is None:
            res.status = "INCOMPLETE"
            res.notes.append("swap valuation incomplete: " + swap_conv["reason"])
            return
        swap_info = {"swap_nights": nights, "swap_cost_source": sp.get("source", "observed")}

    # Decomposition (informational; already inside the fill prices).
    # AUD-P0-SAKSI-14: use the exact filling quote (t, seq) and convert to account currency.
    fq = fill_quote
    spread_entry_half = D((fq.ask * 2 - fq.mid2) if long else (fq.mid2 - fq.bid * 2)) / 2
    spread_q = spread_entry_half * lots * vpp
    spread_acct_neg, spread_conv = convert_to_account(-spread_q, inst, acct, conv, conv_quotes, fq.t, at_seq=fq.seq)
    if spread_acct_neg is None:
        res.status = "INCOMPLETE"
        res.notes.append("spread valuation incomplete: " + spread_conv["reason"])
        return
    spread_cost_acct = -spread_acct_neg
    slip_entry = slip if res.fill_kind == "market" else 0
    slip_exit = slip if res.exit_reason in ("SL", "EXIT_EVENT", "TIMEOUT") else 0

    total = price_acct + commission + swap_acct

    # planned_risk (O-2, Bab 4.3): price loss entry->SL + expected exit slippage + round-trip commission,
    # converted at account_eval_t. Missing rate -> INCOMPLETE.
    def planned(entry_pts: int) -> tuple[Optional[Decimal], Optional[dict]]:
        loss_pts = (entry_pts - sl) * sign + slip
        loss_q = D(loss_pts) * lots * vpp
        loss_acct, loss_conv = convert_to_account(-loss_q, inst, acct, conv, conv_quotes, eval_t)
        if loss_acct is None:
            return None, loss_conv
        return -loss_acct + 2 * comm_side * lots, None

    pr_fill, err = planned(res.fill_price)
    if pr_fill is None:
        res.status = "INCOMPLETE"
        res.notes.append("sizing risk incomplete at account_eval_t: " + err["reason"])
        return
    if worst is not None:
        pr_budget, err = planned(worst)
        if pr_budget is None:
            res.status = "INCOMPLETE"
            res.notes.append("sizing risk incomplete at account_eval_t: " + err["reason"])
            return
    else:
        pr_budget = pr_fill

    money = {
        "price_pnl": _q2(price_acct),
        "commission": _q2(commission),
        "swap": _q2(swap_acct),
        "total_pnl": _q2(total),
        "planned_risk_budget": _q2(pr_budget),
        "planned_risk_at_fill": _q2(pr_fill),
    }
    # O-12 (owner): R is total PnL over the planned risk used for sizing
    # (worst zone price). R_at_fill is kept as a diagnostic only and omitted
    # when planned_risk_at_fill <= 0 (P0C-01-A-F2, Bab 4.3).
    if pr_budget > 0:
        r_budget = _q4(total / pr_budget)
        money["R"] = r_budget
        money["R_budget"] = r_budget
    if pr_fill > 0:
        money["R_at_fill"] = _q4(total / pr_fill)
    money.update({
        "actual_simulated_risk": _q2(-total) if total < 0 else D("0.00"),
        "spread_cost_entry": _q2(spread_cost_acct),
        "slippage_points_entry": slip_entry,
        "slippage_points_exit": slip_exit,
        **{k: v for k, v in conv_info.items()},
        **swap_info,
    })
    res.money = money


def floor_lots(x: Decimal, step: Decimal) -> Decimal:
    return (x / step).to_integral_value(rounding=ROUND_FLOOR) * step
