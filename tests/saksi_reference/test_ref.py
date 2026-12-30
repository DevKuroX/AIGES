"""Tests for the reference evaluator itself.

Hand derivations are written out in the comments so a reviewer can check the
arithmetic without running code. Run:  python3 -m unittest -v test_ref
"""

import copy
import json
import pathlib
import sqlite3
import tempfile
import unittest
from decimal import Decimal as D

import reconstruct
import ref_core
import ref_market
import ref_risk
import scenarios


def run(sid):
    all_sc = scenarios.execution() + scenarios.quality() + scenarios.v12() + scenarios.v13()
    sc = next(s for s in all_sc if s["id"] == sid)
    return ref_core.simulate(sc)


class Execution(unittest.TestCase):
    def test_e01_marketable_limit_fills_at_ask_without_slippage(self):
        r = run("E-01")
        # Quotes at T0 and T0+300 ms are ignored; first quote >= T0+500 is T0+600, ask 110040 <= 110049.
        self.assertEqual((r.fill_price, r.fill_kind), (110040, "marketable_at_activation"))

    def test_e02_trigger_quote_never_fills(self):
        self.assertEqual(run("E-02").status, "EXPIRED_UNFILLED")

    def test_e03_resting_limit_fills_at_limit_not_better(self):
        r = run("E-03")
        self.assertEqual((r.fill_price, r.fill_kind), (110050, "resting_crossed"))

    def test_e04_wick_touch_is_not_a_fill(self):
        self.assertEqual(run("E-04").status, "UNFILLED_NO_QUOTE_EVIDENCE")

    def test_e05_sl_exit_at_bid_minus_slippage_is_minus_one_r_at_fill(self):
        r = run("E-05")
        # exit 109800-2 = 109798; price pnl (109798-110040)*0.1 = -24.20; commission -0.70 -> -24.90
        # planned at fill: (110040-109800+2)*0.1 + 0.70 = 24.90 -> R = -1
        # planned budget (worst 110050): (250+2)*0.1 + 0.70 = 25.90 -> R = -0.9614
        self.assertEqual(r.exit_price, 109798)
        self.assertEqual(r.money["total_pnl"], D("-24.90"))
        self.assertEqual(r.money["R_at_fill"], D("-1.0000"))
        self.assertEqual(r.money["R_budget"], D("-0.9614"))

    def test_e06_gap_through_sl_exits_at_first_price_after_gap(self):
        r = run("E-06")
        # (109498-110040)*0.1 - 0.70 = -54.90
        self.assertEqual((r.exit_price, r.money["total_pnl"]), (109498, D("-54.90")))
        self.assertGreater(r.money["actual_simulated_risk"], r.money["planned_risk_at_fill"])
        self.assertEqual(r.stale_mark, 109900)

    def test_e07_gap_through_tp_is_capped_at_tp(self):
        r = run("E-07")
        # (110500-110040)*0.1 - 0.70 = 45.30
        self.assertEqual((r.exit_price, r.exit_reason, r.money["total_pnl"]), (110500, "TP", D("45.30")))

    def test_e08_bar_only_sl_and_tp_is_sl_first_and_ambiguous(self):
        r = run("E-08")
        self.assertEqual((r.exit_reason, r.exit_price, r.ambiguous), ("SL", 109798, True))

    def test_e09_ticks_decide_order(self):
        r = run("E-09")
        self.assertEqual((r.exit_reason, r.ambiguous), ("TP", False))

    def test_e10_exit_event_is_market_after_latency(self):
        r = run("E-10")
        # quote at T5 ignored (before latency); T5+600 bid 110300 -> 110298; (258*0.1) - 0.70 = 25.10
        self.assertEqual((r.exit_price, r.money["total_pnl"]), (110298, D("25.10")))

    def test_e11_exit_event_idempotency(self):
        log = {(e["event_id"], e["result"]) for e in run("E-11").events}
        self.assertIn(("X1", "executed"), log)
        self.assertIn(("X1", "not_applicable_duplicate"), log)
        self.assertIn(("X2", "not_applicable_closed"), log)
        self.assertIn(("X3", "rejected_out_of_order"), log)
        self.assertIn(("Y1", "ignored_other_signal"), log)

    def test_e12_sl_before_exit_event_on_same_quote(self):
        r = run("E-12")
        self.assertEqual((r.exit_reason, r.exit_price), ("SL", 109788))

    def test_e13_timeout(self):
        r = run("E-13")
        self.assertEqual((r.exit_reason, r.exit_price, r.money["total_pnl"]), ("TIMEOUT", 110098, D("5.10")))

    def test_e14_spread_component(self):
        # ask - mid = (110040-109990)/2 = 25 points * 0.1 lot * $1 = $2.50
        self.assertEqual(run("E-14").money["spread_cost_entry"], D("2.50"))

    def test_e16_triple_swap(self):
        r = run("E-16")
        # rollovers Mon, Tue, Wed(x3) = 5 nights; -7 * 5 * 0.1 = -3.50; 5.80 - 0.70 - 3.50 = 1.60
        self.assertEqual((r.money["swap_nights"], r.money["swap"], r.money["total_pnl"]), (5, D("-3.50"), D("1.60")))
        self.assertEqual(run("E-16b").money["swap"], D("0.00"))
        self.assertEqual(run("E-17").money["swap_cost_source"], "estimated")

    def test_e18_off_grid_level(self):
        self.assertEqual(run("E-18").status, "NOT_EXECUTABLE")

    def test_e19_frozen_then_gap(self):
        r = run("E-19")
        self.assertEqual((r.stale_mark, r.exit_price), (109950, 109698))

    def test_e20_blocked(self):
        self.assertEqual(run("E-20").status, "BLOCKED")

    def test_e21_conversion_sides(self):
        r = run("E-21")
        # +298 pts * 0.1 * 1 CHF = 29.80 CHF; gain sold at ask 0.90340 -> 32.9865 USD; -0.70 -> 32.29
        # AUD-P0-SAKSI-14: entry fill quote at T0+600ms (seq=1) is bid 90020 / ask 90030;
        # half spread = 5 pts * 0.10 * 1 CHF = 0.50 CHF cost converted at bid 0.90020 -> 0.55543 USD -> 0.56
        self.assertEqual(r.money["side"], "ask")
        self.assertEqual(r.money["total_pnl"], D("32.29"))
        self.assertEqual(r.money["spread_cost_entry"], D("0.56"))

    def test_e22_latency_is_inclusive(self):
        self.assertEqual(run("E-22").fill_price, 110041)


    def test_e23_fill_below_zone_is_flagged(self):
        r = run("E-23")
        # O-9: ask 109980 < lower bound 110000; buy limit still fills at the quote, flagged
        self.assertEqual((r.fill_price, r.fill_kind, r.zone_flag), (109980, "marketable_at_activation", "below_zone"))

    def test_r_uses_sizing_budget(self):
        m = run("E-05").money
        self.assertEqual(m["R"], m["R_budget"])  # O-12


class V12Contract(unittest.TestCase):
    """Suite v1.2: K-51 (EWMAC §10), O-13 (K-58 item 1), short symmetry, AUD-P0-SAKSI-14."""

    def test_k01_default_eval_t_and_activation_boundary(self):
        rl = run("K-01L")
        self.assertEqual((rl.fill_t, rl.fill_price, rl.fill_kind), (scenarios.at(500), 110041, "marketable_at_activation"))
        rs = run("K-01S")
        self.assertEqual((rs.fill_t, rs.fill_price, rs.fill_kind), (scenarios.at(500), 109960, "marketable_at_activation"))
        # 3-point activation boundary: 499 ignored, 500 fills, 501 fills.
        for offset, filled in [(-1, False), (0, True), (1, True)]:
            sc = scenarios.base("T", ticks=[[scenarios.at(500 + offset), 0, 110030, 110040]])
            r = ref_core.simulate(sc)
            self.assertEqual(r.fill_t is not None, filled, offset)

    def test_k02_delayed_account_eval_t_and_boundary(self):
        rl = run("K-02L")
        # account_eval_t = T0+700, latency = 500 -> active at T0+1200; quotes at 600 & 1199 ignored.
        self.assertEqual((rl.fill_t, rl.fill_price, rl.fill_kind), (scenarios.at(1200), 110041, "marketable_at_activation"))
        rs = run("K-02S")
        self.assertEqual((rs.fill_t, rs.fill_price, rs.fill_kind), (scenarios.at(1200), 109960, "marketable_at_activation"))
        for offset, filled in [(-1, False), (0, True), (1, True)]:
            sig = copy.deepcopy(scenarios.SIG_L)
            sig["account_eval_t"] = ref_core.iso(scenarios.at(700))
            sc = scenarios.base("T", signal=sig, ticks=[[scenarios.at(1200 + offset), 0, 110030, 110040]])
            r = ref_core.simulate(sc)
            self.assertEqual(r.fill_t is not None, filled, offset)

    def test_k04_expiry_boundaries(self):
        # account_eval_t == expiry: latency 500 -> NOT_CREATED_EXPIRED; latency 0 -> fills at expiry.
        self.assertEqual(run("K-04a").status, "NOT_CREATED_EXPIRED")
        rl = run("K-04b")
        self.assertEqual((rl.status, rl.fill_t, rl.fill_price), ("OPEN_AT_END", scenarios.at(scenarios.DAY), 110040))
        rs = run("K-04bS")
        self.assertEqual((rs.status, rs.fill_t, rs.fill_price), ("OPEN_AT_END", scenarios.at(scenarios.DAY), 109960))
        self.assertEqual(run("K-04c").status, "EXPIRED_UNFILLED")

        # 3-point: account_eval_t + latency vs expiry (-1, 0, +1 ms).
        for delta, expect_status in [(-1, "OPEN_AT_END"), (0, "OPEN_AT_END"), (1, "NOT_CREATED_EXPIRED")]:
            sig = copy.deepcopy(scenarios.SIG_L)
            sig["account_eval_t"] = ref_core.iso(scenarios.at(scenarios.DAY - 500 + delta))
            sc = scenarios.base("T", signal=sig, ticks=[[scenarios.at(scenarios.DAY), 0, 110030, 110040]])
            self.assertEqual(ref_core.simulate(sc).status, expect_status, delta)

        # 3-point: fill quote time vs expiry (-1, 0, +1 ms).
        for delta, expect_status in [(-1, "OPEN_AT_END"), (0, "OPEN_AT_END"), (1, "EXPIRED_UNFILLED")]:
            sc = scenarios.base("T", ticks=[[scenarios.at(scenarios.DAY + delta), 0, 110030, 110040]])
            self.assertEqual(ref_core.simulate(sc).status, expect_status, delta)

    def test_k08_lockout_before_or_at_activation(self):
        self.assertEqual(run("K-08a").status, "NOT_CREATED_LOCKOUT")
        self.assertEqual(run("K-08b").status, "NOT_CREATED_LOCKOUT")
        self.assertEqual(run("K-08c").status, "NOT_CREATED_LOCKOUT")
        # 3-point: LOCKOUT start vs activation=T0+1200 (-1, 0, +1 ms).
        for delta, expect_status in [(-1, "NOT_CREATED_LOCKOUT"), (0, "NOT_CREATED_LOCKOUT"), (1, "OPEN_AT_END")]:
            sig = copy.deepcopy(scenarios.SIG_L)
            sig["account_eval_t"] = ref_core.iso(scenarios.at(700))
            lo = [[ref_core.iso(scenarios.at(1200 + delta)), ref_core.iso(scenarios.at(2000))]]
            sc = scenarios.base("T", signal=sig, lockouts=lo, ticks=[[scenarios.at(1200), 0, 110030, 110040]])
            self.assertEqual(ref_core.simulate(sc).status, expect_status, delta)

    def test_k09_lockout_cancellation_boundaries(self):
        cancel_t = scenarios.at(10_500)
        ra = run("K-09a")
        self.assertEqual((ra.status, ra.fill_t, ra.fill_price, ra.fill_kind, ra.cancel_t),
                         ("OPEN_AT_END", scenarios.at(10_499), 110050, "resting_crossed", None))
        rb = run("K-09b")
        self.assertEqual((rb.status, rb.fill_t, rb.cancel_t), ("CANCELLED", None, cancel_t))
        rc = run("K-09c")
        self.assertEqual((rc.status, rc.fill_t, rc.cancel_t), ("CANCELLED", None, cancel_t))

        ras = run("K-09aS")
        self.assertEqual((ras.status, ras.fill_t, ras.fill_price, ras.fill_kind),
                         ("OPEN_AT_END", scenarios.at(10_499), 109950, "resting_crossed"))
        rbs = run("K-09bS")
        self.assertEqual((rbs.status, rbs.fill_t, rbs.cancel_t), ("CANCELLED", None, cancel_t))

        # cancel_t vs expiry: == expiry -> CANCELLED; > expiry -> EXPIRED_UNFILLED (P0B-04-A16a).
        rd = run("K-09d")
        self.assertEqual((rd.status, rd.cancel_t), ("CANCELLED", scenarios.at(scenarios.DAY)))
        re = run("K-09e")
        self.assertEqual((re.status, re.cancel_t), ("EXPIRED_UNFILLED", None))
        # Short LOCKOUT ending before cancel_t still cancels.
        rf = run("K-09f")
        self.assertEqual((rf.status, rf.cancel_t), ("CANCELLED", cancel_t))

        # 3-point: cancel_t vs expiry (-1, 0, +1 ms) with waiting order and no fill before expiry.
        wait_l = [scenarios.at(600), 0, 110070, 110080]
        for delta, expect_status in [(-1, "CANCELLED"), (0, "CANCELLED"), (1, "EXPIRED_UNFILLED")]:
            lo_start = scenarios.at(scenarios.DAY - 500 + delta)
            lo = [[ref_core.iso(lo_start), ref_core.iso(lo_start + 1000)]]
            sc = scenarios.base("T", lockouts=lo, ticks=[wait_l])
            self.assertEqual(ref_core.simulate(sc).status, expect_status, delta)

    def test_k10_lockout_after_fill_keeps_position(self):
        rl = run("K-10L")
        self.assertEqual((rl.status, rl.exit_reason, rl.exit_price, rl.money["total_pnl"]),
                         ("FILLED_CLOSED", "SL", 109798, D("-24.90")))
        rs = run("K-10S")
        self.assertEqual((rs.status, rs.exit_reason, rs.exit_price, rs.money["total_pnl"]),
                         ("FILLED_CLOSED", "SL", 110202, D("-24.90")))

    def test_k11_and_k12_lockout_at_t0_vs_before_eval_t(self):
        # Active at t0, even if ended before account_eval_t -> NOT_CREATED_LOCKOUT.
        self.assertEqual(run("K-11").status, "NOT_CREATED_LOCKOUT")
        # Started after t0 and ended before account_eval_t -> no effect.
        r12 = run("K-12")
        self.assertEqual((r12.status, r12.fill_t, r12.fill_price), ("OPEN_AT_END", scenarios.at(10_500), 110040))
        # Half-open [start, end) boundary at t0: end == t0 not active, end == t0+1 active.
        for end_off, expect_status in [(0, "OPEN_AT_END"), (1, "NOT_CREATED_LOCKOUT")]:
            sc = scenarios.base(
                "T",
                lockouts=[[ref_core.iso(scenarios.at(-1000)), ref_core.iso(scenarios.at(end_off))]],
                ticks=[[scenarios.at(600), 0, 110030, 110040]],
            )
            self.assertEqual(ref_core.simulate(sc).status, expect_status, end_off)
        # Half-open boundary at account_eval_t: end == eval_t not active, end == eval_t+1 active.
        for end_off, expect_status in [(0, "OPEN_AT_END"), (1, "NOT_CREATED_LOCKOUT")]:
            sig = copy.deepcopy(scenarios.SIG_L)
            sig["account_eval_t"] = ref_core.iso(scenarios.at(10_000))
            lo = [[ref_core.iso(scenarios.at(2_000)), ref_core.iso(scenarios.at(10_000 + end_off))]]
            sc = scenarios.base("T", signal=sig, lockouts=lo, ticks=[[scenarios.at(10_500), 0, 110030, 110040]])
            self.assertEqual(ref_core.simulate(sc).status, expect_status, end_off)

    def test_k13_unconfirmed_cancellation(self):
        ra = run("K-13a")
        self.assertEqual((ra.status, ra.cancel_t), ("CANCEL_UNCONFIRMED", None))
        self.assertNotEqual(ra.status, "CANCELLED")
        rb = run("K-13b")
        # resting_crossed at 110050, SL at 109800-2=109798 -> -252*0.10 - 0.70 = -25.90
        self.assertEqual((rb.status, rb.fill_price, rb.fill_kind, rb.exit_price, rb.money["total_pnl"]),
                         ("FILLED_CLOSED", 110050, "resting_crossed", 109798, D("-25.90")))
        rbs = run("K-13bS")
        # resting_crossed at 109950, SL at 110200+2=110202 -> -252*0.10 - 0.70 = -25.90
        self.assertEqual((rbs.status, rbs.fill_price, rbs.fill_kind, rbs.exit_price, rbs.money["total_pnl"]),
                         ("FILLED_CLOSED", 109950, "resting_crossed", 110202, D("-25.90")))

    def test_k19_exit_event_beats_timeout_on_same_quote(self):
        rl = run("K-19L")
        self.assertEqual((rl.exit_reason, rl.exit_price), ("EXIT_EVENT", 110098))
        self.assertIn({"event_id": "X19L", "result": "executed"}, rl.events)
        rs = run("K-19S")
        self.assertEqual((rs.exit_reason, rs.exit_price), ("EXIT_EVENT", 109902))
        self.assertIn({"event_id": "X19S", "result": "executed"}, rs.events)
        # 3-point: exit_event effective time vs timeout horizon (-1, 0, +1 ms).
        horizon = scenarios.at(20 * scenarios.DAY)
        for delta, expect_reason in [(-1, "EXIT_EVENT"), (0, "EXIT_EVENT"), (1, "TIMEOUT")]:
            ev = [{"event_id": "XT", "signal_id": "SIG-L", "seq": 1, "t": ref_core.iso(horizon - 500 + delta)}]
            sc = scenarios.base("T", exit_events=ev, ticks=scenarios.TK_L + [[horizon, 3, 110100, 110110]])
            self.assertEqual(ref_core.simulate(sc).exit_reason, expect_reason, delta)

    def test_short_symmetry_sl_tp_gap_and_bar_only(self):
        # K-S01: fill 109960 (bid), SL triggered at ask 110200 -> 110202; -242*0.10 - 0.70 = -24.90
        r1 = run("K-S01")
        self.assertEqual((r1.exit_reason, r1.exit_price, r1.money["total_pnl"], r1.money["R_at_fill"], r1.money["R_budget"]),
                         ("SL", 110202, D("-24.90"), D("-1.0000"), D("-0.9614")))
        # K-S02: fill 109960, TP 109500 triggered at ask 109499 -> 109500; +460*0.10 - 0.70 = 45.30
        r2 = run("K-S02")
        self.assertEqual((r2.exit_reason, r2.exit_price, r2.money["total_pnl"]), ("TP", 109500, D("45.30")))
        # K-S03: gap through SL over weekend; prev.ask=110100, reopen ask=110500 -> 110502; -542*0.10 - 0.70 = -54.90
        r3 = run("K-S03")
        self.assertEqual((r3.exit_reason, r3.exit_price, r3.stale_mark, r3.money["total_pnl"]),
                         ("SL", 110502, 110100, D("-54.90")))
        # K-S04: gap through TP over weekend; capped at TP 109500; stale_mark=109700
        r4 = run("K-S04")
        self.assertEqual((r4.exit_reason, r4.exit_price, r4.stale_mark, r4.money["total_pnl"]),
                         ("TP", 109500, 109700, D("45.30")))
        # K-S05: bar-only SL + TP -> SL first, ambiguous=True, exit=110200+2=110202
        r5 = run("K-S05")
        self.assertEqual((r5.exit_reason, r5.exit_price, r5.ambiguous), ("SL", 110202, True))
        # K-S06: bar-only gap-open SL (open=110250 >= 110200), no TP/exit event -> 110252, ambiguous=False
        r6 = run("K-S06")
        self.assertEqual((r6.exit_reason, r6.exit_price, r6.ambiguous), ("SL", 110252, False))
        # Short exact-touch must NOT fill limit, TP, or SL (wrong side).
        sc_no_limit = scenarios.base_s("T", ticks=[[scenarios.at(600), 0, 109950, 109960]])  # bid == lo (not lo+1)
        self.assertEqual(ref_core.simulate(sc_no_limit).status, "EXPIRED_UNFILLED")
        sc_no_tp = scenarios.base_s("T", signal=scenarios.sig_s_tp(),
                                    ticks=scenarios.TK_S + [[scenarios.at(scenarios.H), 3, 109490, 109500]])
        self.assertEqual(ref_core.simulate(sc_no_tp).status, "OPEN_AT_END")
        # Valid quote with bid >= sl? Not possible when ask < sl; test valid bid=110189 ask=110199 (ask < SL)
        sc_no_sl = scenarios.base_s("T", ticks=scenarios.TK_S + [[scenarios.at(scenarios.H), 3, 110189, 110199]])
        self.assertEqual(ref_core.simulate(sc_no_sl).status, "OPEN_AT_END")

    def test_o13_bar_only_ambiguous_rules(self):
        # SL without TP and without exit event -> ambiguous=False
        ra = run("K-O13a")
        self.assertEqual((ra.exit_reason, ra.exit_price, ra.ambiguous), ("SL", 109798, False))
        # SL with TP on same bar (E-08) -> ambiguous=True
        re8 = run("E-08")
        self.assertEqual((re8.exit_reason, re8.exit_price, re8.ambiguous), ("SL", 109798, True))
        # SL without TP, with exit event already effective in that bar -> ambiguous=True
        rb = run("K-O13b")
        self.assertEqual((rb.exit_reason, rb.exit_price, rb.ambiguous), ("SL", 109798, True))
        self.assertIn({"event_id": "XO13", "result": "not_applicable_closed"}, rb.events)
        # 3-point: exit event effective time vs bar close_t (-1, 0 -> ambiguous True; +1 -> False)
        close_t = scenarios.at(2 * scenarios.DAY)
        for delta, expect_amb in [(-1, True), (0, True), (1, False)]:
            ev = [{"event_id": "XBT", "signal_id": "SIG-L", "seq": 1, "t": ref_core.iso(close_t - 500 + delta)}]
            bar = [{"open_t": ref_core.iso(scenarios.at(scenarios.DAY)), "close_t": ref_core.iso(close_t),
                    "open": 110100, "high": 110200, "low": 109700, "close": 110000}]
            sc = scenarios.base("T", exit_events=ev, bars_after_fill=bar)
            self.assertEqual(ref_core.simulate(sc).ambiguous, expect_amb, delta)

    def test_sp01_same_timestamp_uses_filling_seq_and_no_future_seq_conversion(self):
        # seq=1 (outside zone, spread 10 pts) skipped; seq=2 (spread 30 pts) fills -> half spread 15 * 0.10 = 1.50
        r = run("K-SP01")
        self.assertEqual((r.fill_price, r.fill_kind, r.money["spread_cost_entry"]),
                         (110050, "resting_crossed", D("1.50")))
        # SYN_C with two quotes at identical fill timestamp: seq=1 fills (90020/90030), seq=2 has extreme rate 50000/50010.
        # Conversion at fill MUST stop at (fill_t, seq=1) -> 0.50 / 0.90020 = 0.56 USD (NOT 0.50 / 0.50000 = 1.00).
        sig = {"signal_id": "SIG-C2", "direction": "long", "t0": scenarios.T0, "entry_type": "limit",
               "entry_zone": [89950, 90050], "sl": 89750, "tp": None,
               "expiry": ref_core.iso(scenarios.at(scenarios.DAY)), "timeout": ref_core.iso(scenarios.at(20 * scenarios.DAY))}
        sc = scenarios.base("T-C2", instrument=scenarios.SYN_C, signal=sig, conversion={"pair": "SYN.C"}, ticks=[
            [scenarios.at(0), 0, 89990, 90000],
            [scenarios.at(600), 1, 90020, 90030],
            [scenarios.at(600), 2, 50000, 50010],
            [scenarios.at(scenarios.H), 3, 90330, 90340],
        ], exit_events=[{"event_id": "XC2", "signal_id": "SIG-C2", "seq": 1, "t": ref_core.iso(scenarios.at(scenarios.H) - 500)}])
        rc = ref_core.simulate(sc)
        self.assertEqual(rc.money["spread_cost_entry"], D("0.56"))

    def test_invalid_v12_fixtures_raise_fixture_error(self):
        # account_eval_t < t0
        sig_early = copy.deepcopy(scenarios.SIG_L)
        sig_early["account_eval_t"] = ref_core.iso(scenarios.at(-1))
        with self.assertRaises(ref_core.FixtureError):
            ref_core.simulate(scenarios.base("BAD1", signal=sig_early))
        # negative latency
        p_neg = dict(copy.deepcopy(scenarios.PARAMS), latency_ms=-1)
        with self.assertRaises(ref_core.FixtureError):
            ref_core.simulate(scenarios.base("BAD2", params=p_neg))
        # unsorted lockouts
        lo_unsorted = [[ref_core.iso(scenarios.at(2000)), ref_core.iso(scenarios.at(3000))],
                       [ref_core.iso(scenarios.at(1000)), ref_core.iso(scenarios.at(1500))]]
        with self.assertRaises(ref_core.FixtureError):
            ref_core.simulate(scenarios.base("BAD3", lockouts=lo_unsorted))
        # non-positive lockout interval
        with self.assertRaises(ref_core.FixtureError):
            ref_core.simulate(scenarios.base("BAD4", lockouts=[[scenarios.T0, scenarios.T0]]))
        # non-bool cancel_confirmed
        with self.assertRaises(ref_core.FixtureError):
            ref_core.simulate(scenarios.base("BAD5", cancel_confirmed="false"))


class V13Contract(unittest.TestCase):
    """Suite v1.3: Bab 4.3 lead decisions (P0C-01-A-F2, P0C-01-A-F3), long and short."""

    def test_k40_r_at_fill_empty_when_planned_risk_non_positive(self):
        # K-40L: fill 110010 below SL 110020; pr_fill = (110010-110020+2)*0.10 + 0.70 = -0.10 <= 0.
        # exit 109898 -> total_pnl = (109898-110010)*0.10 - 0.70 = -11.90; pr_budget = (50-20+2)*0.10+0.70 = 3.90.
        rl = run("K-40L")
        self.assertEqual(rl.status, "FILLED_CLOSED")
        self.assertEqual(rl.money["planned_risk_at_fill"], D("-0.10"))
        self.assertIn("R_at_fill", rl.money)
        self.assertIsNone(rl.money["R_at_fill"])
        self.assertIn("R_at_fill", rl.as_dict()["money"])
        self.assertIsNone(rl.as_dict()["money"]["R_at_fill"])
        self.assertEqual(rl.money["total_pnl"], D("-11.90"))
        self.assertEqual(rl.money["R"], D("-3.0513"))
        # K-40S: fill 109990 above SL 109980; pr_fill = -0.10 <= 0; total_pnl = -11.90; pr_budget = 3.90.
        rs = run("K-40S")
        self.assertEqual(rs.status, "FILLED_CLOSED")
        self.assertEqual(rs.money["planned_risk_at_fill"], D("-0.10"))
        self.assertIn("R_at_fill", rs.money)
        self.assertIsNone(rs.money["R_at_fill"])
        self.assertIn("R_at_fill", rs.as_dict()["money"])
        self.assertIsNone(rs.as_dict()["money"]["R_at_fill"])
        self.assertEqual(rs.money["total_pnl"], D("-11.90"))
        self.assertEqual(rs.money["R"], D("-3.0513"))

    def test_k41_missing_fx_is_incomplete_and_sizing_uses_account_eval_t(self):
        # Missing conversion quote at account_eval_t -> INCOMPLETE (never raises TypeError).
        self.assertEqual(run("K-41L").status, "INCOMPLETE")
        self.assertEqual(run("K-41S").status, "INCOMPLETE")
        # K-41bL: eval_t=at(1000) rate bid=0.80000 (not t0 bid=0.90000).
        # pr_fill = (280+2)*0.10 / 0.80000 + 0.70 = 35.95; pr_budget = 30.20 / 0.80000 + 0.70 = 38.45.
        # price_pnl = -29.20 / 0.89740 = -32.5384... -> total = -33.24; R = -0.8645; R_at_fill = -0.9246.
        rl = run("K-41bL")
        self.assertEqual(rl.status, "FILLED_CLOSED")
        self.assertEqual(rl.money["planned_risk_at_fill"], D("35.95"))
        self.assertEqual(rl.money["planned_risk_budget"], D("38.45"))
        self.assertEqual(rl.money["total_pnl"], D("-33.24"))
        self.assertEqual((rl.money["R"], rl.money["R_at_fill"]), (D("-0.8645"), D("-0.9246")))
        # K-41bS: eval_t=at(1000) rate bid=0.80000; price_pnl = -29.20 / 0.90250 = -32.3545... -> total = -33.05.
        rs = run("K-41bS")
        self.assertEqual(rs.status, "FILLED_CLOSED")
        self.assertEqual(rs.money["planned_risk_at_fill"], D("35.95"))
        self.assertEqual(rs.money["planned_risk_budget"], D("38.45"))
        self.assertEqual(rs.money["total_pnl"], D("-33.05"))
        self.assertEqual((rs.money["R"], rs.money["R_at_fill"]), (D("-0.8597"), D("-0.9195")))

    def test_k42_no_negative_zero_and_zone_flag_only_on_marketable(self):
        # K-42L/S: 21 nights * -0.0001 * 0.10 = -0.00021 -> 0.00 (no "-0.00" or "-0.0000").
        for sid in ("K-42L", "K-42S"):
            r = run(sid)
            self.assertEqual(r.status, "FILLED_CLOSED")
            for k in ("swap", "total_pnl"):
                self.assertEqual(str(r.money[k]), "0.00", (sid, k))
            for k in ("R", "R_budget", "R_at_fill"):
                self.assertEqual(str(r.money[k]), "0.0000", (sid, k))
        # K-42bL/S: resting_crossed beyond favourable bound fills at limit with empty zone_flag.
        rl = run("K-42bL")
        self.assertEqual((rl.fill_kind, rl.fill_price, rl.zone_flag), ("resting_crossed", 110050, None))
        rs = run("K-42bS")
        self.assertEqual((rs.fill_kind, rs.fill_price, rs.zone_flag), ("resting_crossed", 109950, None))

    def test_k43_stale_mark_last_closure_and_none_on_reopen_fill(self):
        # Two closures while open; second reopen quote must not overwrite stale_mark.
        rl = run("K-43L")
        self.assertEqual((rl.status, rl.stale_mark), ("OPEN_AT_END", 109960))
        rs = run("K-43S")
        self.assertEqual((rs.status, rs.stale_mark), ("OPEN_AT_END", 110040))
        # Filled exactly at reopen boundary -> no closure crossed while open -> stale_mark None.
        self.assertIsNone(run("K-43bL").stale_mark)
        self.assertIsNone(run("K-43bS").stale_mark)

    def test_k44_bar_close_gt_last_tick_and_started_before_fill(self):
        # Bar 1 has close_t == last_tick_t (skipped); bar 2 has open_t < fill_t and hits SL -> ambiguous.
        rl = run("K-44L")
        self.assertEqual((rl.status, rl.exit_reason, rl.ambiguous, rl.exit_t),
                         ("FILLED_CLOSED", "SL", True, scenarios.at(3 * scenarios.H)))
        rs = run("K-44S")
        self.assertEqual((rs.status, rs.exit_reason, rs.ambiguous, rs.exit_t),
                         ("FILLED_CLOSED", "SL", True, scenarios.at(3 * scenarios.H)))
        # Bar starting before fill hitting TP without SL -> INCOMPLETE.
        self.assertEqual(run("K-44bL").status, "INCOMPLETE")
        self.assertEqual(run("K-44bS").status, "INCOMPLETE")

    def test_k45_event_or_timeout_in_bar_without_quote_or_with_tp_is_incomplete(self):
        rl = run("K-45L")
        self.assertEqual(rl.status, "INCOMPLETE")
        self.assertIn({"event_id": "X45L", "result": "pending"}, rl.events)
        self.assertEqual(run("K-45S").status, "INCOMPLETE")
        rbl = run("K-45bL")
        self.assertEqual(rbl.status, "INCOMPLETE")
        self.assertIn({"event_id": "X45bL", "result": "pending"}, rbl.events)
        self.assertEqual(run("K-45bS").status, "INCOMPLETE")

    def test_k46_exit_event_no_position_and_pending(self):
        rl = run("K-46L")
        self.assertEqual(rl.status, "EXPIRED_UNFILLED")
        self.assertEqual(rl.events, [{"event_id": "X46L", "result": "not_applicable_no_position"}])
        rs = run("K-46S")
        self.assertEqual(rs.status, "OPEN_AT_END")
        self.assertEqual(rs.events, [{"event_id": "X46S", "result": "pending"}])


class ReconstructStrict(unittest.TestCase):
    """P0C-03-A1: reconstruct.py has no known-difference exemptions."""

    def _make_ledger(self, tmp: pathlib.Path, sc: dict, *,
                     mutate_input=None, mutate_output=None,
                     extra_after_close=False, drop_result=False,
                     extra_signal=False, tamper_summary=None,
                     closed_zero_results=False) -> tuple[pathlib.Path, pathlib.Path]:
        db = tmp / "ledger.sqlite"
        rec_dir = tmp / "saksi_price_records"
        rec_dir.mkdir(exist_ok=True)
        conn = sqlite3.connect(db)
        conn.executescript("""
            CREATE TABLE saksi_fill_runs (
                run_id TEXT PRIMARY KEY, simulator_version TEXT, ledger_format TEXT,
                params_json TEXT, manifest_json TEXT, manifest_sha256 TEXT,
                dataset_sha256 TEXT, data_origin TEXT, recorded_at TEXT
            );
            CREATE TABLE saksi_fill_run_signals (
                run_id TEXT, signal_id TEXT, cohort TEXT, account_id TEXT,
                decision TEXT, recorded_at TEXT,
                PRIMARY KEY (run_id, signal_id, cohort, account_id)
            );
            CREATE TABLE saksi_fill_results (
                result_seq INTEGER PRIMARY KEY AUTOINCREMENT,
                run_id TEXT, signal_id TEXT, cohort TEXT, account_id TEXT,
                input_json TEXT, input_sha256 TEXT, price_record_sha256 TEXT,
                output_json TEXT, output_sha256 TEXT, status TEXT,
                account_ccy TEXT, total_pnl TEXT, r_multiple TEXT, recorded_at TEXT
            );
            CREATE TABLE saksi_fill_run_closures (
                run_id TEXT PRIMARY KEY, outcome TEXT, expected_count INTEGER,
                result_count INTEGER, abstain_count INTEGER, missing_count INTEGER,
                last_result_seq INTEGER, counts_json TEXT,
                results_digest_sha256 TEXT, reason TEXT, closed_at TEXT
            );
        """)
        run_id = "r1"
        manifest = reconstruct.canonical({"run_id": run_id})
        m_sha = reconstruct.sha256_hex(manifest.encode("utf-8"))
        conn.execute(
            "INSERT INTO saksi_fill_runs VALUES (?,?,?,?,?,?,?,?,?)",
            (run_id, "saksi-fill-v1", reconstruct.LEDGER_FORMAT, "{}",
             manifest, m_sha, "0" * 64, "synthetic", "2025-01-06T00:00:00Z"),
        )
        sc_copy = copy.deepcopy(sc)
        ticks = sc_copy.pop("ticks")
        rec_bytes = reconstruct.canonical({"ticks": ticks}).encode("utf-8")
        rec_sha = reconstruct.sha256_hex(rec_bytes)
        (rec_dir / f"{rec_sha}.json").write_bytes(rec_bytes)

        out = reconstruct._plain(ref_core.simulate(sc).as_dict())
        if mutate_input:
            mutate_input(sc_copy)
        if mutate_output:
            mutate_output(out)
        in_json = reconstruct.canonical(sc_copy)
        out_json = reconstruct.canonical(out)
        in_sha = reconstruct.sha256_hex(in_json.encode("utf-8"))
        out_sha = reconstruct.sha256_hex(out_json.encode("utf-8"))
        money = out.get("money") if isinstance(out.get("money"), dict) else {}
        sig_id = sc["signal"]["signal_id"]
        cohort = "primary_signal_quality"
        acct = "a1"

        conn.execute("INSERT INTO saksi_fill_run_signals VALUES (?,?,?,?,?,?)",
                     (run_id, sig_id, cohort, acct, "TRADE", "2025-01-06T00:00:00Z"))
        if extra_signal:
            conn.execute("INSERT INTO saksi_fill_run_signals VALUES (?,?,?,?,?,?)",
                         (run_id, "SIG-MISS", cohort, acct, "TRADE", "2025-01-06T00:00:00Z"))

        entries = []
        last_seq = None
        if not drop_result and not closed_zero_results:
            total_pnl = tamper_summary if tamper_summary is not None else money.get("total_pnl")
            cur = conn.execute(
                "INSERT INTO saksi_fill_results"
                "(run_id,signal_id,cohort,account_id,input_json,input_sha256,price_record_sha256,"
                "output_json,output_sha256,status,account_ccy,total_pnl,r_multiple,recorded_at)"
                " VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                (run_id, sig_id, cohort, acct, in_json, in_sha, rec_sha,
                 out_json, out_sha, out["status"], sc["account_ccy"],
                 total_pnl, money.get("R"), "2025-01-06T00:00:00Z"),
            )
            last_seq = cur.lastrowid
            entries.append((sig_id, cohort, acct, in_sha, rec_sha, out_sha))

        if extra_after_close:
            conn.execute(
                "INSERT INTO saksi_fill_results"
                "(run_id,signal_id,cohort,account_id,input_json,input_sha256,price_record_sha256,"
                "output_json,output_sha256,status,account_ccy,total_pnl,r_multiple,recorded_at)"
                " VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                (run_id, "SIG-AFTER", cohort, acct, in_json, in_sha, rec_sha,
                 out_json, out_sha, out["status"], sc["account_ccy"],
                 money.get("total_pnl"), money.get("R"), "2025-01-06T00:00:00Z"),
            )

        digest = reconstruct.results_digest(run_id, entries)
        expected_cnt = 1 if not extra_signal else 2
        conn.execute(
            "INSERT INTO saksi_fill_run_closures VALUES (?,?,?,?,?,?,?,?,?,?,?)",
            (run_id, "CLOSED", expected_cnt, len(entries), 0, 0,
             last_seq, "{}", digest, "ok", "2025-01-06T00:00:00Z"),
        )
        conn.commit()
        conn.close()
        return db, rec_dir

    def _sc_e05(self):
        return next(s for s in scenarios.execution() if s["id"] == "E-05")

    def test_clean_ledger_exits_zero(self):
        with tempfile.TemporaryDirectory() as d:
            db, rec = self._make_ledger(pathlib.Path(d), self._sc_e05())
            rep = reconstruct.reconstruct(db, rec)
            self.assertEqual((rep["same"], rep["total"], reconstruct.unexplained(rep)), (1, 1, 0))
            self.assertEqual(reconstruct.main([str(db), "--records", str(rec)]), 0)

    def test_evaluator_error_is_unexplained_exit_1(self):
        with tempfile.TemporaryDirectory() as d:
            db, rec = self._make_ledger(
                pathlib.Path(d), self._sc_e05(),
                mutate_input=lambda s: s["params"].pop("slippage_points"),
            )
            rep = reconstruct.reconstruct(db, rec)
            self.assertGreaterEqual(reconstruct.unexplained(rep), 1)
            self.assertTrue(any(e["error"] == "EvaluatorError" for e in rep["errors"]))
            self.assertEqual(reconstruct.main([str(db), "--records", str(rec)]), 1)

    def test_stale_mark_diff_is_unexplained_exit_1(self):
        with tempfile.TemporaryDirectory() as d:
            db, rec = self._make_ledger(
                pathlib.Path(d), self._sc_e05(),
                mutate_output=lambda o: o.update(stale_mark=123456),
            )
            rep = reconstruct.reconstruct(db, rec)
            self.assertEqual(rep["differ"][0]["fields"], ["stale_mark"])
            self.assertEqual(reconstruct.unexplained(rep), 1)
            self.assertEqual(reconstruct.main([str(db), "--records", str(rec)]), 1)

    def test_result_after_closure_and_extra_signal_and_summary_and_zero_results(self):
        with tempfile.TemporaryDirectory() as d:
            db, rec = self._make_ledger(pathlib.Path(d), self._sc_e05(), extra_after_close=True)
            rep = reconstruct.reconstruct(db, rec)
            self.assertTrue(any(e["error"] == "ResultAfterClosure" for e in rep["errors"]))
            self.assertTrue(any(e["error"] == "ResultWithoutTradeSignal" for e in rep["errors"]))
            self.assertGreaterEqual(reconstruct.unexplained(rep), 1)
        with tempfile.TemporaryDirectory() as d:
            db, rec = self._make_ledger(pathlib.Path(d), self._sc_e05(), extra_signal=True)
            rep = reconstruct.reconstruct(db, rec)
            self.assertTrue(any(e["error"] == "MissingResultForSignal" for e in rep["errors"]))
        with tempfile.TemporaryDirectory() as d:
            db, rec = self._make_ledger(pathlib.Path(d), self._sc_e05(), tamper_summary="5")
            rep = reconstruct.reconstruct(db, rec)
            self.assertTrue(any(e["error"] == "SummaryColumnMismatch" for e in rep["errors"]))
            self.assertEqual(rep["same"], 0)
        with tempfile.TemporaryDirectory() as d:
            db, rec = self._make_ledger(pathlib.Path(d), self._sc_e05(), closed_zero_results=True)
            rep = reconstruct.reconstruct(db, rec)
            self.assertTrue(any(e["error"] == "ClosedRunWithoutResults" for e in rep["errors"]))
            self.assertEqual(reconstruct.main([str(db), "--records", str(rec)]), 1)


class Quality(unittest.TestCase):
    def test_q01_feed_gap_across_sl_is_incomplete(self):
        self.assertEqual(run("Q-01").status, "INCOMPLETE")

    def test_q02_to_q06_flags(self):
        self.assertIn("out_of_order", run("Q-02").quality)
        self.assertIn("duplicates", run("Q-03").quality)
        self.assertEqual(run("Q-04").quality["invalid"], [3, 4])
        self.assertIn("spread_spikes", run("Q-05").quality)
        self.assertIn("clock_skew", run("Q-06").quality)


class Risk(unittest.TestCase):
    def test_forward_exposure_from_current_price(self):
        p = scenarios.portfolio()["P-04"]["position"]
        # (109800-109500 + 2) * 1 lot * $1 + 3.50 exit commission = 305.50 (not 500 from entry)
        self.assertEqual(ref_risk.forward_exposure(p, D(1)), D("305.50"))

    def test_effective_leverage_reduce(self):
        r = ref_risk.effective_leverage_cap(D(1000), D(10), D(100000), D("1.1"), D(1), D("0.01"), D("0.01"), D(2000), D(30))
        self.assertTrue(r["margin_cap_passes"])
        self.assertEqual((r["decision"], r["lots"]), ("REDUCE", D("0.09")))

    def test_dst_boundary(self):
        b = ref_risk.day_boundaries(ref_core.ts("2025-03-10T00:00:00Z"), ref_core.ts("2025-03-10T23:00:00Z"),
                                    "America/New_York", "17:00")
        self.assertIn(ref_core.ts("2025-03-10T21:00:00Z"), b)   # EDT
        self.assertIn(ref_core.ts("2025-03-07T22:00:00Z"), ref_risk.day_boundaries(
            ref_core.ts("2025-03-07T00:00:00Z"), ref_core.ts("2025-03-07T23:00:00Z"), "America/New_York", "17:00"))

    def test_account_invalid_is_halt(self):
        self.assertEqual(ref_risk.decision_for_account_state({"equity_valid": False}), "HALT")


class StressV11(unittest.TestCase):
    """Suite v1.1 (proposed), D-04a and RK-02 aggregate stress."""

    def p11(self, key):
        return ref_risk.size_with_stress(scenarios.p11()[key], D(1))

    def test_planned_binding(self):
        # budget 1% of 10000 = 100; planned/lot (250+2)+7 = 259 -> 0.386 -> 0.38;
        # G=0: stressed/lot 259, stress budget 2*100 = 200 -> 0.77
        r = self.p11("P-11a planned binding")
        self.assertEqual((r["decision"], r["lots"], r["binding"]), ("ALLOW", D("0.38"), "planned"))

    def test_stressed_binding_long_and_short(self):
        # G=300: stressed/lot 250+300+2+7 = 559 -> 200/559 = 0.357 -> 0.35
        for k in ("P-11b stressed binding", "P-11b' stressed binding short"):
            r = self.p11(k)
            self.assertEqual((r["lots"], r["binding"], r["stressed_per_lot"]), (D("0.35"), "stressed", D("559.00")))

    def test_below_minimum_is_reject(self):
        # G=20000: 200/20259 = 0.0098 -> 0.00 < 0.01
        self.assertEqual(self.p11("P-11c below minimum")["decision"], "REJECT")

    def test_aggregate_binding(self):
        # each open: (109900-109800 + 300 + 2)*0.30 + 0.30*3.50 = 120.60 + 1.05 = 121.65; x3 = 364.95
        # remaining 500 - 0 - 364.95 = 135.05 -> /559 = 0.2416 -> 0.24
        r = self.p11("P-11d aggregate binding")
        self.assertEqual(r["open_stressed_forward"], D("364.95"))
        self.assertEqual((r["lots"], r["binding"]), (D("0.24"), "aggregate"))

    def test_floating_loss_counted_once(self):
        # current loss 90 (equity) + forward from current price 364.95 -> remaining 45.05 -> 0.08.
        # Counting from entry instead would give 3*151.65 = 454.95 -> remaining < 0 -> REJECT.
        r = self.p11("P-11d' aggregate with floating loss")
        self.assertEqual((r["remaining_stress_budget"], r["lots"]), (D("45.05"), D("0.08")))

    def test_fail_closed(self):
        self.assertEqual(self.p11("P-11e new profile expired")["decision"], "REJECT")
        self.assertEqual(self.p11("P-11f open position profile missing")["decision"], "HALT")


class Market(unittest.TestCase):
    def test_splitmix_is_deterministic(self):
        g1, g2 = ref_market.SplitMix64(7), ref_market.SplitMix64(7)
        self.assertEqual([g1.next() for _ in range(5)], [g2.next() for _ in range(5)])

    def test_ewmac_sign(self):
        up = list(range(100000, 100200))
        self.assertTrue(all(d == 1 for d in ref_market.ewmac_direction(up)[1:]))
        down = list(range(100200, 100000, -1))
        self.assertTrue(all(d == -1 for d in ref_market.ewmac_direction(down)[1:]))

    def test_zero_forecast_keeps_direction(self):
        # O-10: flat series gives forecast exactly 0 -> no entry; after an up move, 0 keeps long
        self.assertEqual(ref_market.ewmac_direction([100000] * 5), [0] * 5)
        d = ref_market.ewmac_direction([100000, 100010] + [100010] * 0)
        self.assertEqual(d, [0, 1])
        self.assertEqual(ref_market.reversal_indices([0, 0, 1, 1, -1]), [4])

    def test_expected_cost(self):
        # -(10 + 2*2) * 0.1 * $1 - 2 * 3.50 * 0.1 = -1.40 - 0.70 = -2.10
        self.assertEqual(ref_market.expected_cost_per_round_trip(10, 2, D("0.10"), D(1), D("3.50")), D("-2.10"))


if __name__ == "__main__":
    unittest.main()
