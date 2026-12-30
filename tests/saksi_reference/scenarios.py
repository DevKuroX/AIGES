"""Raw fixtures for the SAKSI synthetic suite.

Inputs only. No expected values live here: they are computed by the reference
evaluator (run.py) and, for deterministic scenarios, checked against hand
derivations in test_ref.py. Values are test fixtures, not policy.
"""

from __future__ import annotations

import copy

from ref_core import iso, ts

T0 = "2025-01-06T00:00:00.000Z"          # Monday, daily bar close
T0_MS = ts(T0)
H = 3_600_000
DAY = 24 * H


def at(ms_offset: int) -> int:
    return T0_MS + ms_offset


SYN_A = {"symbol": "SYN.A", "digits": 5, "contract_size": "100000", "lot_step": "0.01",
         "lot_min": "0.01", "base_ccy": "EUR", "quote_ccy": "USD"}
SYN_C = {"symbol": "SYN.C", "digits": 5, "contract_size": "100000", "lot_step": "0.01",
         "lot_min": "0.01", "base_ccy": "USD", "quote_ccy": "CHF"}

PARAMS = {"latency_ms": 500, "slippage_points": 2, "commission_per_lot_side": "3.50", "lots": "0.10"}

SIG_L = {"signal_id": "SIG-L", "direction": "long", "t0": T0, "entry_type": "limit",
         "entry_zone": [110000, 110050], "sl": 109800, "tp": None,
         "expiry": iso(at(DAY)), "timeout": iso(at(20 * DAY))}

TK_L = [
    [at(0), 0, 110020, 110030],      # signal time: must not fill
    [at(300), 1, 110010, 110020],    # before latency: must not fill
    [at(600), 2, 110030, 110040],    # first quote after latency
]

WEEKEND_1 = ["2025-01-10T22:00:00.000Z", "2025-01-12T22:00:00.000Z"]
T5 = "2025-01-08T00:00:00.000Z"
T5_MS = ts(T5)


def base(sid: str, **over) -> dict:
    sc = {"id": sid, "instrument": SYN_A, "account_ccy": "USD", "params": copy.deepcopy(PARAMS),
          "signal": copy.deepcopy(SIG_L), "ticks": copy.deepcopy(TK_L)}
    sc.update(over)
    return sc


def sig_tp(tp: int = 110500) -> dict:
    s = copy.deepcopy(SIG_L)
    s["signal_id"] = "SIG-L-TP"
    s["tp"] = tp
    return s


SIG_S = {"signal_id": "SIG-S", "direction": "short", "t0": T0, "entry_type": "limit",
         "entry_zone": [109950, 110000], "sl": 110200, "tp": None,
         "expiry": iso(at(DAY)), "timeout": iso(at(20 * DAY))}

TK_S = [
    [at(0), 0, 109980, 109990],      # signal time: must not fill
    [at(300), 1, 109990, 110000],    # before latency: must not fill
    [at(600), 2, 109960, 109970],    # first quote after latency
]


def base_s(sid: str, **over) -> dict:
    sc = {"id": sid, "instrument": SYN_A, "account_ccy": "USD", "params": copy.deepcopy(PARAMS),
          "signal": copy.deepcopy(SIG_S), "ticks": copy.deepcopy(TK_S)}
    sc.update(over)
    return sc


def sig_s_tp(tp: int = 109500) -> dict:
    s = copy.deepcopy(SIG_S)
    s["signal_id"] = "SIG-S-TP"
    s["tp"] = tp
    return s


def execution() -> list[dict]:
    out = []
    out.append(base("E-01"))
    out.append(base("E-02", ticks=[[at(0), 0, 110020, 110030]]))
    out.append(base("E-03", ticks=[
        [at(600), 0, 110070, 110080],          # outside the zone
        [at(2 * H), 1, 110035, 110045],        # back inside (resting order crossed)
    ]))
    out.append(base("E-04", ticks=[], bars=[
        {"open_t": T0, "close_t": iso(at(DAY)), "open": 110100, "high": 110120, "low": 110000, "close": 110090}]))
    out.append(base("E-05", ticks=TK_L + [[at(H), 3, 109800, 109810]]))
    out.append(base("E-06", ticks=TK_L + [
        [ts("2025-01-10T20:00:00.000Z"), 3, 109900, 109910],
        [ts("2025-01-12T22:00:01.000Z"), 4, 109500, 109510]], non_tradable=[WEEKEND_1]))
    out.append(base("E-07", signal=sig_tp(), ticks=TK_L + [
        [ts("2025-01-10T20:00:00.000Z"), 3, 110300, 110310],
        [ts("2025-01-12T22:00:01.000Z"), 4, 110700, 110710]], non_tradable=[WEEKEND_1]))
    out.append(base("E-08", signal=sig_tp(), bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 110100, "high": 110600, "low": 109700, "close": 110200}]))
    out.append(base("E-09", signal=sig_tp(), ticks=TK_L + [
        [at(H), 3, 110510, 110520],            # TP traded through first
        [at(2 * H), 4, 109790, 109800]]))      # SL level later
    ev1 = {"event_id": "X1", "signal_id": "SIG-L", "seq": 1, "t": T5}
    out.append(base("E-10", ticks=TK_L + [
        [T5_MS, 3, 110290, 110300],            # at event time: before latency
        [T5_MS + 600, 4, 110300, 110310]], exit_events=[ev1]))
    out.append(base("E-11", ticks=TK_L + [
        [T5_MS + 600, 3, 110300, 110310],
        [T5_MS + 2 * H, 4, 110350, 110360]], exit_events=[
        ev1,
        dict(ev1),                                                        # duplicate id
        {"event_id": "X2", "signal_id": "SIG-L", "seq": 2, "t": iso(T5_MS + H)},   # after close
        {"event_id": "X3", "signal_id": "SIG-L", "seq": 1, "t": iso(T5_MS + H)},   # out of order
        {"event_id": "Y1", "signal_id": "OTHER", "seq": 1, "t": T5}]))
    out.append(base("E-12", ticks=TK_L + [[T5_MS + 600, 3, 109790, 109800]], exit_events=[ev1]))
    out.append(base("E-13", ticks=TK_L + [
        [at(10 * DAY), 3, 110080, 110090],
        [at(20 * DAY) + 1000, 4, 110100, 110110]]))
    out.append(base("E-14", ticks=[[at(600), 0, 109990, 110040], [at(H), 1, 109800, 109810]]))
    out.append(base("E-15", ticks=TK_L + [[at(H), 3, 109800, 109810]]))
    # Swap: open Monday 10:00, close Thursday 10:00 by exit event.
    t16 = "2025-01-06T10:00:00.000Z"
    t16_ms = ts(t16)
    s16 = copy.deepcopy(SIG_L)
    s16["t0"] = t16
    s16["expiry"] = iso(t16_ms + DAY)
    s16["timeout"] = iso(t16_ms + 20 * DAY)
    swap = {"long_points_per_lot": "-7", "short_points_per_lot": "-3", "rollover_time_utc": "21:00",
            "multipliers": {"Mon": 1, "Tue": 1, "Wed": 3, "Thu": 1, "Fri": 1, "Sat": 0, "Sun": 0},
            "source": "observed"}
    ticks16 = [[t16_ms + 600, 0, 110030, 110040], [ts("2025-01-09T10:00:00.600Z"), 1, 110100, 110110]]
    ev16 = [{"event_id": "X16", "signal_id": "SIG-L", "seq": 1, "t": "2025-01-09T10:00:00.000Z"}]
    p16 = dict(copy.deepcopy(PARAMS), swap=swap)
    out.append(base("E-16", signal=s16, ticks=ticks16, exit_events=ev16, params=p16))
    p16f = dict(copy.deepcopy(PARAMS), swap=dict(swap, swap_free=True))
    out.append(base("E-16b", signal=s16, ticks=ticks16, exit_events=ev16, params=p16f))
    p17 = dict(copy.deepcopy(PARAMS), swap=dict(swap, source="estimated"))
    out.append(base("E-17", signal=s16, ticks=ticks16, exit_events=ev16, params=p17))
    s18 = copy.deepcopy(SIG_L)
    s18["sl"] = "1.098005"
    out.append(base("E-18", signal=s18))
    out.append(base("E-19", ticks=TK_L + [
        [at(H), 3, 109950, 109960],
        [ts("2025-01-08T02:00:01.000Z"), 4, 109700, 109710]],
        non_tradable=[["2025-01-06T02:00:00.000Z", "2025-01-08T02:00:00.000Z"]]))
    out.append(base("E-20", non_tradable=[["2025-01-05T22:00:00.000Z", "2025-01-06T02:00:00.000Z"]]))
    s21 = {"signal_id": "SIG-C", "direction": "long", "t0": T0, "entry_type": "limit",
           "entry_zone": [89950, 90050], "sl": 89750, "tp": None,
           "expiry": iso(at(DAY)), "timeout": iso(at(20 * DAY))}
    out.append(base("E-21", instrument=SYN_C, signal=s21,
                    conversion={"pair": "SYN.C"},
                    ticks=[[at(0), 0, 89990, 90000], [at(600), 1, 90020, 90030],
                           [T5_MS + 600, 2, 90330, 90340]],
                    exit_events=[{"event_id": "XC", "signal_id": "SIG-C", "seq": 1, "t": T5}]))
    out.append(base("E-22", ticks=[[at(499), 0, 110030, 110040], [at(500), 1, 110031, 110041]]))
    # O-9: first quote after latency already below the zone's lower bound 110000.
    out.append(base("E-23", ticks=[[at(0), 0, 110020, 110030], [at(600), 1, 109970, 109980]]))
    return out


def v12() -> list[dict]:
    """Suite v1.2 scenarios: K-51 (EWMAC §10), O-13 (K-58 item 1), short symmetry, AUD-P0-SAKSI-14."""
    out = []
    # Case #1: no prior position -> account_eval_t defaults to t0, active at t0+500 (inclusive).
    out.append(base("K-01L", ticks=[
        [at(499), 0, 110030, 110040],
        [at(500), 1, 110031, 110041],
    ]))
    out.append(base_s("K-01S", ticks=[
        [at(499), 0, 109970, 109980],
        [at(500), 1, 109960, 109970],
    ]))

    # Case #2: prior position closed at t0+700 -> active at t0+1200; expiry/SL/zone unchanged.
    s02l = copy.deepcopy(SIG_L)
    s02l["account_eval_t"] = iso(at(700))
    out.append(base("K-02L", signal=s02l, ticks=[
        [at(600), 0, 110020, 110030],
        [at(1199), 1, 110030, 110040],
        [at(1200), 2, 110031, 110041],
    ]))
    s02s = copy.deepcopy(SIG_S)
    s02s["account_eval_t"] = iso(at(700))
    out.append(base_s("K-02S", signal=s02s, ticks=[
        [at(600), 0, 109980, 109990],
        [at(1199), 1, 109970, 109980],
        [at(1200), 2, 109960, 109970],
    ]))

    # Case #4: account_eval_t == expiry with latency 500 vs 0, plus expiry+1 unfilled.
    s04l = copy.deepcopy(SIG_L)
    s04l["account_eval_t"] = s04l["expiry"]
    out.append(base("K-04a", signal=s04l, ticks=[[at(DAY), 0, 110030, 110040]]))
    p_lat0 = dict(copy.deepcopy(PARAMS), latency_ms=0)
    out.append(base("K-04b", signal=s04l, params=p_lat0, ticks=[[at(DAY), 0, 110030, 110040]]))
    s04s = copy.deepcopy(SIG_S)
    s04s["account_eval_t"] = s04s["expiry"]
    out.append(base_s("K-04bS", signal=s04s, params=p_lat0, ticks=[[at(DAY), 0, 109960, 109970]]))
    out.append(base("K-04c", ticks=[[at(DAY) + 1, 0, 110030, 110040]]))

    # Case #8: LOCKOUT active at eval_t, starting between eval_t and activation, or starting at activation.
    out.append(base("K-08a", signal=s02l, lockouts=[[iso(at(900)), iso(at(2000))]],
                    ticks=[[at(1200), 0, 110030, 110040]]))
    out.append(base("K-08b", signal=s02l, lockouts=[[iso(at(1200)), iso(at(2000))]],
                    ticks=[[at(1200), 0, 110030, 110040]]))
    out.append(base("K-08c", signal=s02l, lockouts=[[iso(at(500)), iso(at(1000))]],
                    ticks=[[at(1200), 0, 110030, 110040]]))

    # Case #9: LOCKOUT starts while order waiting; cancel_t = lockout_start + latency = at(10500).
    lo9 = [[iso(at(10_000)), iso(at(20_000))]]
    wait_l = [at(600), 0, 110070, 110080]
    out.append(base("K-09a", lockouts=lo9, ticks=[wait_l, [at(10_499), 1, 110030, 110040]]))
    out.append(base("K-09b", lockouts=lo9, ticks=[wait_l, [at(10_500), 1, 110030, 110040]]))
    out.append(base("K-09c", lockouts=lo9, ticks=[wait_l, [at(10_501), 1, 110030, 110040]]))
    wait_s = [at(600), 0, 109920, 109930]
    out.append(base_s("K-09aS", lockouts=lo9, ticks=[wait_s, [at(10_499), 1, 109960, 109970]]))
    out.append(base_s("K-09bS", lockouts=lo9, ticks=[wait_s, [at(10_500), 1, 109960, 109970]]))
    # cancel_t == expiry -> CANCELLED; cancel_t > expiry -> EXPIRED_UNFILLED (P0B-04-A16a);
    # short LOCKOUT ending before cancel_t still cancels.
    out.append(base("K-09d", lockouts=[[iso(at(DAY - 500)), iso(at(DAY + 500))]],
                    ticks=[wait_l, [at(DAY), 1, 110030, 110040]]))
    out.append(base("K-09e", lockouts=[[iso(at(DAY - 499)), iso(at(DAY + 500))]],
                    ticks=[wait_l, [at(DAY) + 1, 1, 110030, 110040]]))
    out.append(base("K-09f", lockouts=[[iso(at(10_000)), iso(at(10_100))]],
                    ticks=[wait_l, [at(10_500), 1, 110030, 110040]]))

    # Case #10: LOCKOUT starts after order already filled -> position remains and exits normally.
    out.append(base("K-10L", lockouts=lo9, ticks=TK_L + [[at(H), 3, 109800, 109810]]))
    out.append(base_s("K-10S", lockouts=lo9, ticks=TK_S + [[at(H), 3, 110190, 110200]]))

    # Case #11: LOCKOUT active at t0, ended before account_eval_t -> NOT_CREATED_LOCKOUT.
    s11 = copy.deepcopy(SIG_L)
    s11["account_eval_t"] = iso(at(10_000))
    out.append(base("K-11", signal=s11, lockouts=[[T0, iso(at(5_000))]],
                    ticks=[[at(10_500), 0, 110030, 110040]]))

    # Case #12 / Bab 4.3: LOCKOUT started after t0 and ended before account_eval_t -> no effect.
    out.append(base("K-12", signal=s11, lockouts=[[iso(at(2_000)), iso(at(5_000))]],
                    ticks=[[at(10_500), 0, 110030, 110040]]))

    # Case #13: unconfirmed cancellation -> CANCEL_UNCONFIRMED if unfilled, or normal FILLED_CLOSED if filled.
    out.append(base("K-13a", lockouts=lo9, cancel_confirmed=False, ticks=[wait_l]))
    out.append(base("K-13b", lockouts=lo9, cancel_confirmed=False, ticks=[
        wait_l, [at(10_600), 1, 110030, 110040], [at(H), 2, 109800, 109810]]))
    out.append(base_s("K-13bS", lockouts=lo9, cancel_confirmed=False, ticks=[
        wait_s, [at(10_600), 1, 109960, 109970], [at(H), 2, 110190, 110200]]))

    # Case #19: exit event effective on exact timeout quote -> EXIT_EVENT wins over TIMEOUT.
    ev19l = [{"event_id": "X19L", "signal_id": "SIG-L", "seq": 1, "t": iso(at(20 * DAY) - 500)}]
    out.append(base("K-19L", exit_events=ev19l, ticks=TK_L + [[at(20 * DAY), 3, 110100, 110110]]))
    ev19s = [{"event_id": "X19S", "signal_id": "SIG-S", "seq": 1, "t": iso(at(20 * DAY) - 500)}]
    out.append(base_s("K-19S", exit_events=ev19s, ticks=TK_S + [[at(20 * DAY), 3, 109890, 109900]]))

    # Short symmetry scenarios: SL, TP, gap through SL, gap through TP, bar-only SL+TP, bar-only gap-open SL.
    out.append(base_s("K-S01", ticks=TK_S + [[at(H), 3, 110190, 110200]]))
    out.append(base_s("K-S02", signal=sig_s_tp(), ticks=TK_S + [[at(H), 3, 109489, 109499]]))
    out.append(base_s("K-S03", ticks=TK_S + [
        [ts("2025-01-10T20:00:00.000Z"), 3, 110090, 110100],
        [ts("2025-01-12T22:00:01.000Z"), 4, 110490, 110500]], non_tradable=[WEEKEND_1]))
    out.append(base_s("K-S04", signal=sig_s_tp(), ticks=TK_S + [
        [ts("2025-01-10T20:00:00.000Z"), 3, 109690, 109700],
        [ts("2025-01-12T22:00:01.000Z"), 4, 109290, 109300]], non_tradable=[WEEKEND_1]))
    out.append(base_s("K-S05", signal=sig_s_tp(), bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 109900, "high": 110300, "low": 109400, "close": 109800}]))
    out.append(base_s("K-S06", bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 110250, "high": 110300, "low": 110100, "close": 110200}]))

    # O-13 (K-58 item 1): bar-only SL without TP/exit event -> ambiguous=False; with effective exit event -> True.
    out.append(base("K-O13a", bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 110100, "high": 110200, "low": 109700, "close": 110000}]))
    ev_o13 = [{"event_id": "XO13", "signal_id": "SIG-L", "seq": 1, "t": iso(at(2 * DAY) - 500)}]
    out.append(base("K-O13b", exit_events=ev_o13, bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 110100, "high": 110200, "low": 109700, "close": 110000}]))

    # AUD-P0-SAKSI-14: two quotes at same fill timestamp with different seq & spread.
    out.append(base("K-SP01", ticks=[
        [at(600), 1, 110060, 110070],   # outside zone, spread 10 pts
        [at(600), 2, 110010, 110040],   # crosses limit, spread 30 pts -> half spread 15 pts * 0.10 = 1.50
        [at(H), 3, 109800, 109810],
    ]))
    return out


def v13() -> list[dict]:
    """Suite v1.3: Bab 4.3 lead decisions (P0C-01-A-F2, P0C-01-A-F3), long and short."""
    out = []
    # K-40: R_at_fill omitted when planned_risk_at_fill <= 0 (price filled beyond SL).
    sig40l = copy.deepcopy(SIG_L)
    sig40l["signal_id"] = "SIG-40L"
    sig40l["sl"] = 110020
    out.append(base("K-40L", signal=sig40l, ticks=[
        [at(600), 0, 110000, 110010],
        [at(H), 1, 109900, 109910],
    ]))
    sig40s = copy.deepcopy(SIG_S)
    sig40s["signal_id"] = "SIG-40S"
    sig40s["sl"] = 109980
    out.append(base_s("K-40S", signal=sig40s, ticks=[
        [at(600), 0, 109990, 110000],
        [at(H), 1, 110090, 110100],
    ]))

    # K-41: missing conversion rate at account_eval_t -> INCOMPLETE (not exception).
    sig41l = {"signal_id": "SIG-41L", "direction": "long", "t0": T0, "entry_type": "limit",
              "entry_zone": [89950, 90050], "sl": 89750, "tp": None,
              "expiry": iso(at(DAY)), "timeout": iso(at(20 * DAY))}
    out.append(base("K-41L", instrument=SYN_C, signal=sig41l, conversion={"pair": "SYN.C"}, ticks=[
        [at(600), 0, 90020, 90030],
        [at(H), 1, 89740, 89750],
    ]))
    sig41s = {"signal_id": "SIG-41S", "direction": "short", "t0": T0, "entry_type": "limit",
              "entry_zone": [89950, 90050], "sl": 90250, "tp": None,
              "expiry": iso(at(DAY)), "timeout": iso(at(20 * DAY))}
    out.append(base("K-41S", instrument=SYN_C, signal=sig41s, conversion={"pair": "SYN.C"}, ticks=[
        [at(600), 0, 89970, 89980],
        [at(H), 1, 90250, 90260],
    ]))

    # K-41b: sizing risk converted at account_eval_t (not t0).
    sig41bl = copy.deepcopy(sig41l)
    sig41bl["signal_id"] = "SIG-41bL"
    sig41bl["account_eval_t"] = iso(at(1000))
    out.append(base("K-41bL", instrument=SYN_C, signal=sig41bl, conversion={"pair": "SYN.C"}, ticks=[
        [at(0), 0, 90000, 90010],
        [at(1000), 1, 80000, 80010],
        [at(1600), 2, 90020, 90030],
        [at(H), 3, 89740, 89750],
    ]))
    sig41bs = copy.deepcopy(sig41s)
    sig41bs["signal_id"] = "SIG-41bS"
    sig41bs["account_eval_t"] = iso(at(1000))
    out.append(base("K-41bS", instrument=SYN_C, signal=sig41bs, conversion={"pair": "SYN.C"}, ticks=[
        [at(0), 0, 90000, 90010],
        [at(1000), 1, 80000, 80010],
        [at(1600), 2, 89970, 89980],
        [at(H), 3, 90250, 90260],
    ]))

    # K-42: no negative zero in money output (tiny negative swap & flat PnL).
    p_nz = {"latency_ms": 500, "slippage_points": 0, "commission_per_lot_side": "0", "lots": "0.10",
            "swap": {"long_points_per_lot": "-0.0001", "short_points_per_lot": "-0.0001",
                     "rollover_time_utc": "22:00",
                     "multipliers": {"Mon": 1, "Tue": 1, "Wed": 3, "Thu": 1, "Fri": 1, "Sat": 0, "Sun": 0},
                     "source": "observed"}}
    out.append(base("K-42L", params=copy.deepcopy(p_nz), ticks=[
        [at(600), 0, 110030, 110040],
        [at(20 * DAY), 1, 110040, 110050],
    ]))
    out.append(base_s("K-42S", params=copy.deepcopy(p_nz), ticks=[
        [at(600), 0, 109960, 109970],
        [at(20 * DAY), 1, 109950, 109960],
    ]))

    # K-42b: zone_flag omitted when resting_crossed fills at the limit price.
    out.append(base("K-42bL", ticks=[
        [at(600), 0, 110070, 110080],   # outside zone: not filled
        [at(2 * H), 1, 109970, 109980], # below lower bound, resting_crossed at 110050
        [at(3 * H), 2, 109800, 109810],
    ]))
    out.append(base_s("K-42bS", ticks=[
        [at(600), 0, 109920, 109930],   # outside zone: not filled
        [at(2 * H), 1, 110020, 110030], # above upper bound, resting_crossed at 109950
        [at(3 * H), 2, 110190, 110200],
    ]))

    # K-43: stale_mark comes from last closure while open, not overwritten by second reopen quote.
    c1 = ["2025-01-06T02:00:00.000Z", "2025-01-06T04:00:00.000Z"]
    c2 = ["2025-01-06T08:00:00.000Z", "2025-01-06T10:00:00.000Z"]
    out.append(base("K-43L", non_tradable=[c1, c2], ticks=TK_L + [
        [at(1 * H), 3, 109900, 109910],
        [at(4 * H), 4, 109920, 109930],
        [at(5 * H), 5, 109940, 109950],
        [at(7 * H), 6, 109960, 109970],
        [at(10 * H), 7, 109980, 109990],
        [at(11 * H), 8, 110000, 110010],
    ]))
    out.append(base_s("K-43S", non_tradable=[c1, c2], ticks=TK_S + [
        [at(1 * H), 3, 110090, 110100],
        [at(4 * H), 4, 110070, 110080],
        [at(5 * H), 5, 110050, 110060],
        [at(7 * H), 6, 110030, 110040],
        [at(10 * H), 7, 110010, 110020],
        [at(11 * H), 8, 109990, 110000],
    ]))

    # K-43b: stale_mark is empty when position fills right at market reopen.
    c_reopen = ["2025-01-06T00:01:00.000Z", "2025-01-06T01:00:00.000Z"]
    out.append(base("K-43bL", non_tradable=[c_reopen], ticks=[
        [at(H), 0, 110030, 110040],
        [at(2 * H), 1, 110060, 110070],
    ]))
    out.append(base_s("K-43bS", non_tradable=[c_reopen], ticks=[
        [at(H), 0, 109960, 109970],
        [at(2 * H), 1, 109930, 109940],
    ]))

    # K-44: bar with close_t <= last_tick_t skipped; bar starting before fill hitting SL is ambiguous.
    out.append(base("K-44L", ticks=TK_L + [[at(2 * H), 3, 110020, 110030]], bars_after_fill=[
        {"open_t": iso(at(0)), "close_t": iso(at(2 * H)), "open": 110000, "high": 110050, "low": 109700, "close": 109900},
        {"open_t": iso(at(0)), "close_t": iso(at(3 * H)), "open": 110000, "high": 110050, "low": 109750, "close": 109900},
    ]))
    out.append(base_s("K-44S", ticks=TK_S + [[at(2 * H), 3, 109970, 109980]], bars_after_fill=[
        {"open_t": iso(at(0)), "close_t": iso(at(2 * H)), "open": 110000, "high": 110300, "low": 109950, "close": 110100},
        {"open_t": iso(at(0)), "close_t": iso(at(3 * H)), "open": 110000, "high": 110250, "low": 109950, "close": 110100},
    ]))

    # K-44b: bar starting before fill hitting TP (without SL) -> INCOMPLETE.
    out.append(base("K-44bL", signal=sig_tp(), ticks=TK_L, bars_after_fill=[
        {"open_t": iso(at(0)), "close_t": iso(at(3 * H)), "open": 110000, "high": 110600, "low": 109950, "close": 110400},
    ]))
    out.append(base_s("K-44bS", signal=sig_s_tp(), ticks=TK_S, bars_after_fill=[
        {"open_t": iso(at(0)), "close_t": iso(at(3 * H)), "open": 110000, "high": 110050, "low": 109400, "close": 109600},
    ]))

    # K-45: exit event or timeout inside a bar without quote -> INCOMPLETE.
    ev45l = [{"event_id": "X45L", "signal_id": "SIG-L", "seq": 1, "t": iso(at(DAY + H))}]
    out.append(base("K-45L", exit_events=ev45l, bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 110050, "high": 110150, "low": 109950, "close": 110100},
    ]))
    sig45s = copy.deepcopy(SIG_S)
    sig45s["signal_id"] = "SIG-45S"
    sig45s["timeout"] = iso(at(DAY + H))
    out.append(base_s("K-45S", signal=sig45s, bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 109950, "high": 110050, "low": 109850, "close": 109900},
    ]))

    # K-45b: TP + exit event (or timeout) in same bar without SL -> INCOMPLETE.
    ev45bl = [{"event_id": "X45bL", "signal_id": "SIG-L-TP", "seq": 1, "t": iso(at(DAY + H))}]
    out.append(base("K-45bL", signal=sig_tp(), exit_events=ev45bl, bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 110050, "high": 110600, "low": 109950, "close": 110500},
    ]))
    sig45bs = sig_s_tp()
    sig45bs["timeout"] = iso(at(DAY + H))
    out.append(base_s("K-45bS", signal=sig45bs, bars_after_fill=[
        {"open_t": iso(at(DAY)), "close_t": iso(at(2 * DAY)), "open": 109950, "high": 110050, "low": 109400, "close": 109500},
    ]))

    # K-46: exit event with no position -> not_applicable_no_position; unexecuted on OPEN_AT_END -> pending.
    ev46l = [{"event_id": "X46L", "signal_id": "SIG-L", "seq": 1, "t": iso(at(2 * H))}]
    out.append(base("K-46L", exit_events=ev46l, ticks=[[at(0), 0, 110020, 110030]]))
    ev46s = [{"event_id": "X46S", "signal_id": "SIG-S", "seq": 1, "t": iso(at(2 * H))}]
    out.append(base_s("K-46S", exit_events=ev46s, ticks=TK_S))
    return out


def quality() -> list[dict]:
    qp = dict(copy.deepcopy(PARAMS), max_feed_gap_ms=H, reference_spread_points=10,
              spread_spike_multiple=20, max_clock_skew_ms=2000)
    out = []
    out.append(base("Q-01", params=qp, ticks=TK_L + [
        [at(H), 3, 109900, 109910],
        [at(5 * H), 4, 109700, 109710]]))      # 4h outage, SL 109800 lies in between
    out.append(base("Q-02", params=qp, ticks=TK_L + [
        [at(2 * H), 3, 110040, 110050],
        [at(H), 4, 110000, 110010],            # earlier than previous: out of order
        [at(3 * H), 5, 110045, 110055]]))
    out.append(base("Q-03", params=qp, ticks=TK_L + [
        [at(H), 3, 110040, 110050],
        [at(H), 3, 110040, 110050]]))          # exact duplicate
    out.append(base("Q-04", params=qp, ticks=TK_L + [
        [at(H), 3, 110050, 110050],            # bid == ask
        [at(H) + 1, 4, 0, 110050],             # non-positive
        [at(2 * H), 5, 110040, 110050]]))
    out.append(base("Q-05", params=qp, ticks=TK_L + [[at(H), 3, 109900, 110150]]))   # 250-point spread
    out.append(base("Q-06", params=qp, ticks=TK_L + [[at(H), 3, 110040, 110050, at(H) + 5000]]))
    return out


def portfolio() -> dict:
    """Inputs for P-01..P-12. Limits are fixture values, not policy."""
    hourly = lambda h: iso(ts("2025-01-06T10:00:00.000Z") + h * H)
    return {
        "P-01": {   # three long SYN.A positions, 1 lot each, entered at 110000; bid path
            "equity_start": "10000", "soft": "300", "hard": "500",
            "positions": 3, "entry": 110000, "lots": "1",
            "bid_path": [[hourly(0), 110000], [hourly(1), 109950], [hourly(2), 109900],
                         [hourly(3), 109850], [hourly(4), 109830]],
            "boundary": {"tz": "America/New_York", "local_time": "17:00"},
        },
        "P-02": {   # DST: US DST starts 2025-03-09; boundary NY 17:00
            "soft": "300", "hard": "500",
            "equity_path": [["2025-03-10T18:00:00.000Z", "10000"],
                            ["2025-03-10T20:30:00.000Z", "9750"],
                            ["2025-03-10T21:30:00.000Z", "9500"]],
            "boundary": {"tz": "America/New_York", "local_time": "17:00"},
        },
        "P-03": {"equity_start": "10000", "equity_now": "9800", "hard": "500",
                 "open_forward": ["150"], "planned_new": ["200", "140"]},
        "P-04": {"position": {"direction": "long", "lots": "1", "entry": 110000, "current_bid": 109800,
                              "current_ask": 109810, "sl": 109500, "exit_slippage_points": 2,
                              "commission_per_lot_side": "3.50"}},
        "P-05": {"equity": "1000", "cap": "10", "contract": "100000", "price": "1.10000", "requested": "1",
                 "broker_leverage": "2000", "margin_cap_pct": "30"},
        "P-06": {"equity": "1000", "contract": "100000", "price": "1.10000", "requested": "1",
                 "broker_leverage": "100", "margin_cap_pct": "30"},
        "P-07": {"open": [
                    {"direction": "long", "lots": "1", "contract": "100000", "base": "EUR", "quote": "USD", "price": "1.10000"},
                    {"direction": "long", "lots": "1", "contract": "100000", "base": "GBP", "quote": "USD", "price": "1.27000"}],
                 "new": {"direction": "short", "lots": "1", "contract": "100000", "base": "USD", "quote": "CHF", "price": "0.90000"},
                 "ccy": "USD", "side": "short", "cap": "300000"},
        "P-11": p11(),
        "P-09": {"risk_pct": "1", "accounts": {"A": "50", "B": "10000"},
                 "entry_worst": 110050, "sl": 109800, "exit_slip": 2, "commission_per_lot_side": "3.50"},
        "P-10": {"candidates": [
                    {"id": "C1", "pnl": "25.10", "tier2": "ALLOW"},
                    {"id": "C2", "pnl": "-24.90", "tier2": "ALLOW"},
                    {"id": "C3", "pnl": "45.30", "tier2": "REJECT"},
                    {"id": "C4", "pnl": "-24.90", "tier2": "ALLOW"},
                    {"id": "C5", "pnl": "-54.90", "tier2": "REJECT"}]},
        "P-12": {"signals": [{"signal_id": "SIG-B", "t": T0}, {"signal_id": "SIG-A", "t": T0}]},
    }


def market() -> dict:
    return {
        "M-02": {"spread_points": 10, "slippage_points": 2, "lots": "0.10", "commission_per_lot_side": "3.50",
                 "mc_trades": 2000, "mc_ticks_per_trade": 50, "mc_step_points": 5, "mc_seed_base": 20251218},
        "M-05": {"d": 0.05, "n": 2500, "alpha": 0.05},
        "M-06": {"seed": 42, "start": 110000, "regimes": [[200, 20], [200, -20]], "noise_step": 30},
        "M-03": {"seeds": 1000, "alpha": 0.05},
    }


def p11() -> dict:
    """Suite v1.1 (proposed): D-04a stressed sizing and RK-02 aggregate stress.
    All numbers are synthetic test values, not policy (M and budgets are OD-03)."""
    dt = "2025-01-06T12:00:00.000Z"
    prof = lambda ins, g, v="syn-1", f="2025-01-01T00:00:00.000Z", u="2025-02-01T00:00:00.000Z": {
        "instrument": ins, "gap_points": g, "version": v, "valid_from": f, "valid_until": u,
        "source": "synthetic"}
    profiles = [prof("SYN.X", 0), prof("SYN.Y", 300), prof("SYN.Z", 20000),
                prof("SYN.E", 300, "syn-old", "2024-12-01T00:00:00.000Z", "2025-01-01T00:00:00.000Z")]
    new = lambda ins, d="long": {"instrument": ins, "direction": d,
                                 "entry_worst": 110050 if d == "long" else 109750,
                                 "sl": 109800 if d == "long" else 110000,
                                 "exit_slip": 2, "commission_per_lot_side": "3.50"}
    base = {"decision_time": dt, "equity": "10000", "risk_pct": "1", "M": "2",
            "lot_step": "0.01", "lot_min": "0.01", "profiles": profiles}
    opn = lambda i, ins: {"id": i, "instrument": ins, "direction": "long", "lots": "0.30",
                          "entry": 110000, "current_bid": 109900, "current_ask": 109910,
                          "sl": 109800, "exit_slippage_points": 2, "commission_per_lot_side": "3.50"}
    agg = dict(base, equity_start="10000", equity="9910", stress_portfolio_budget="500",
               open=[opn("A", "SYN.Y"), opn("B", "SYN.Y"), opn("C", "SYN.Y")], new=new("SYN.Y"))
    return {
        "P-11a planned binding": dict(base, new=new("SYN.X")),
        "P-11b stressed binding": dict(base, new=new("SYN.Y")),
        "P-11b' stressed binding short": dict(base, new=new("SYN.Y", "short")),
        "P-11c below minimum": dict(base, new=new("SYN.Z")),
        "P-11d aggregate binding": dict(agg, equity="10000",
                                        open=[dict(o, entry=109900) for o in agg["open"]]),
        "P-11d' aggregate with floating loss": agg,
        "P-11e new profile expired": dict(base, new=new("SYN.E")),
        "P-11f open position profile missing": dict(agg, open=agg["open"] + [opn("D", "SYN.Q")]),
    }
