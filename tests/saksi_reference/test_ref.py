"""Tests for the reference evaluator itself.

Hand derivations are written out in the comments so a reviewer can check the
arithmetic without running code. Run:  python3 -m unittest -v test_ref
"""

import unittest
from decimal import Decimal as D

import ref_core
import ref_market
import ref_risk
import scenarios


def run(sid):
    sc = next(s for s in scenarios.execution() + scenarios.quality() if s["id"] == sid)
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
        self.assertEqual(r.money["side"], "ask")
        self.assertEqual(r.money["total_pnl"], D("32.29"))

    def test_e22_latency_is_inclusive(self):
        self.assertEqual(run("E-22").fill_price, 110041)


    def test_e23_fill_below_zone_is_flagged(self):
        r = run("E-23")
        # O-9: ask 109980 < lower bound 110000; buy limit still fills at the quote, flagged
        self.assertEqual((r.fill_price, r.fill_kind, r.zone_flag), (109980, "marketable_at_activation", "below_zone"))

    def test_r_uses_sizing_budget(self):
        m = run("E-05").money
        self.assertEqual(m["R"], m["R_budget"])  # O-12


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
