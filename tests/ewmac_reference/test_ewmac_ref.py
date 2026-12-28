"""Unit tests for the independent EWMAC 16/64 v1 Python reference oracle."""

from __future__ import annotations

import datetime as dt
from decimal import Decimal
import unittest

import ewmac_ref as ref


class EwmacRefTest(unittest.TestCase):
    def test_bab7_worked_example_levels_and_costs(self) -> None:
        mid = ref.D("1.17000")
        spread = ref.D("0.00010")
        atr = ref.D("0.00750")
        tick = ref.D("0.00001")

        long_lvl = ref.compute_entry_and_sl("long", mid, atr, tick)
        self.assertEqual(long_lvl["entry_limit"], Decimal("1.17187"))
        self.assertEqual(long_lvl["stop_loss"], Decimal("1.14000"))
        self.assertEqual(long_lvl["entry_zone_low"], Decimal("1.17000"))
        self.assertEqual(long_lvl["entry_zone_high"], Decimal("1.17187"))

        short_lvl = ref.compute_entry_and_sl("short", mid, atr, tick)
        self.assertEqual(short_lvl["entry_limit"], Decimal("1.16813"))
        self.assertEqual(short_lvl["stop_loss"], Decimal("1.20000"))
        self.assertEqual(short_lvl["entry_zone_low"], Decimal("1.16813"))
        self.assertEqual(short_lvl["entry_zone_high"], Decimal("1.17000"))

        ok = ref.evaluate_cost_gate(
            spread=spread,
            mid_signal=mid,
            atr=atr,
            slippage_bps_per_side=Decimal("0.5"),
            commission_per_lot_per_side=Decimal("0"),
            contract_size=Decimal("100000"),
            commission_fx_to_quote=Decimal("1"),
            swap_mode="full",
            swap_price_per_night=Decimal("-0.000018"),
            swap_unit_verified=True,
        )
        self.assertTrue(ok["accepted"])
        self.assertEqual(ok["slippage"], Decimal("0.000117"))
        self.assertEqual(ok["swap"], Decimal("0.001260"))
        self.assertEqual(ok["total"], Decimal("0.001477"))

        rej = ref.evaluate_cost_gate(
            spread=spread,
            mid_signal=mid,
            atr=atr,
            slippage_bps_per_side=Decimal("0.5"),
            commission_per_lot_per_side=Decimal("0"),
            contract_size=Decimal("100000"),
            commission_fx_to_quote=Decimal("1"),
            swap_mode="full",
            swap_price_per_night=Decimal("-0.000057"),
            swap_unit_verified=True,
        )
        self.assertFalse(rej["accepted"])
        self.assertEqual(rej["total"], Decimal("0.004207"))

        unverified = ref.evaluate_cost_gate(
            spread=spread,
            mid_signal=mid,
            atr=atr,
            slippage_bps_per_side=Decimal("0.5"),
            commission_per_lot_per_side=Decimal("0"),
            contract_size=Decimal("100000"),
            commission_fx_to_quote=Decimal("1"),
            swap_mode="full",
            swap_price_per_night=Decimal("0.000050"),
            swap_unit_verified=False,
        )
        self.assertFalse(unverified["accepted"])
        self.assertEqual(unverified["reason"], "swap_unit_unverified")

        received = ref.evaluate_cost_gate(
            spread=spread,
            mid_signal=mid,
            atr=atr,
            slippage_bps_per_side=Decimal("0.5"),
            commission_per_lot_per_side=Decimal("0"),
            contract_size=Decimal("100000"),
            commission_fx_to_quote=Decimal("1"),
            swap_mode="full",
            swap_price_per_night=Decimal("0.000050"),
            swap_unit_verified=True,
        )
        self.assertTrue(received["accepted"])
        self.assertEqual(received["swap"], Decimal("0"))

    def test_mid_daily_bar_rejects_gap_and_one_sided_hours(self) -> None:
        bid = [
            {"period_start": "2025-01-02T00:00:00Z", "open": "1.10", "high": "1.12", "low": "1.09", "close": "1.11", "data_quality": "FRESH"},
            {"period_start": "2025-01-02T01:00:00Z", "open": "1.11", "high": "1.13", "low": "1.10", "close": "1.12", "data_quality": "FRESH"},
        ]
        ask = [
            {"period_start": "2025-01-02T00:00:00Z", "open": "1.12", "high": "1.14", "low": "1.11", "close": "1.13", "data_quality": "FRESH"},
            {"period_start": "2025-01-02T01:00:00Z", "open": "1.13", "high": "1.15", "low": "1.12", "close": "1.14", "data_quality": "FRESH"},
        ]
        bar = ref.build_mid_daily_bar(bid, ask)
        self.assertEqual(
            bar,
            {"open": Decimal("1.11"), "high": Decimal("1.14"), "low": Decimal("1.10"), "close": Decimal("1.13")},
        )
        self.assertIsNone(ref.build_mid_daily_bar(bid[:1], ask))
        bad_ask = [dict(ask[0]), dict(ask[1], data_quality="GAP")]
        self.assertIsNone(ref.build_mid_daily_bar(bid, bad_ask))

    def test_quote_fallback_and_exact_one_hour_boundary(self) -> None:
        t = dt.datetime(2025, 1, 2, 0, 0, 0, tzinfo=dt.timezone.utc)
        bars = [
            {"period_end": "2025-01-02T00:00:00Z", "price_basis": "bid", "close": "1.1000", "data_quality": "FRESH"},
            {"period_end": "2025-01-02T00:00:00Z", "price_basis": "ask", "close": "1.1000", "data_quality": "FRESH"},
            {"period_end": "2025-01-01T23:00:00Z", "price_basis": "bid", "close": "1.0999", "data_quality": "GAP"},
            {"period_end": "2025-01-01T23:00:00Z", "price_basis": "ask", "close": "1.1001", "data_quality": "GAP"},
        ]
        q = ref.select_quote(bars, t)
        self.assertIsNotNone(q)
        assert q is not None
        self.assertTrue(q["quote_fallback"])
        self.assertEqual(q["age_seconds"], 3600)
        self.assertEqual(q["mid"], Decimal("1.1000"))

        self.assertIsNone(ref.select_quote(bars, t + dt.timedelta(seconds=1)))

    def test_timeout_trading_day_window_exact_boundary(self) -> None:
        # 2025-01-01..=2026-01-01 (366 days) with holidays 2025-01-01 and 2025-12-25 has 260 trading days.
        vf = dt.date(2025, 1, 1)
        vt = dt.date(2026, 1, 1)
        hols = {dt.date(2025, 1, 1), dt.date(2025, 12, 25)}
        self.assertIsNotNone(ref.compute_timeout_date(dt.date(2025, 1, 2), vf, vt, hols))
        self.assertIsNotNone(ref.compute_timeout_date(dt.date(2025, 1, 15), vf, vt, hols))
        self.assertIsNone(ref.compute_timeout_date(dt.date(2025, 1, 16), vf, vt, hols))


if __name__ == "__main__":
    unittest.main()
