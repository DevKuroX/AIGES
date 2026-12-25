"""Runs on Linux without MT5: python3 -I test_mt5_history_probe.py"""
import ast
import contextlib
import datetime as dt
import io
import json
import re
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace as NS
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import mt5_history_probe as p  # noqa: E402

LOGIN = 987650184
NOW = p.epoch(2026, 12, 11) + 15 * 3600  # Friday 15:00
FIRST = {"stock": p.epoch(2024, 1, 2), "fx": p.epoch(2024, 1, 1)}


def is_dst(t):
    return p.us_dst(t)


def make_bars(kind, shift=0):
    """Synthetic closed-market calendar; prices are invented. shift moves the server clock."""
    out, t, i = [], FIRST[kind], 0
    while t <= NOW:
        wd, h = (t // 86400 + 3) % 7, t % 86400 // 3600
        open_h = 21 if is_dst(t) else 22
        if kind == "stock":
            ok = wd < 5 and open_h - 8 <= h < open_h - 1
        else:
            ok = wd < 4 or (wd == 4 and h < open_h) or (wd == 6 and h >= open_h)
        if ok:
            o = 100 + (i % 50) / 100
            out.append({"time": t + shift, "open": o, "high": o + 0.5, "low": o - 0.5, "close": o + 0.1,
                        "tick_volume": 10 + i % 7, "spread": 3, "real_volume": 0})
        t, i = t + 3600, i + 1
    return out


STOCK, FX = make_bars("stock"), make_bars("fx")


class Fake:
    """Minimal MetaTrader5 stand-in. Any function it does not define is an error, not a silent pass."""
    ACCOUNT_TRADE_MODE_DEMO, ACCOUNT_TRADE_MODE_REAL = 0, 2
    SYMBOL_TRADE_MODE_DISABLED, SYMBOL_TRADE_MODE_FULL = 0, 4
    SYMBOL_CHART_MODE_BID, SYMBOL_CHART_MODE_LAST = 0, 1
    TIMEFRAME_H1 = 16385
    __version__ = "fake"

    def __init__(self):
        self.calls, self.init_args, self.closed = [], None, 0
        self.init_ok, self.err = True, (1, "Success")
        self.account = NS(login=LOGIN, trade_mode=0, server="Exness-MT5Trial0", company="Exness", currency="USD")
        self.connected, self.maxbars = True, 1_000_000
        self.names = [b + "m" for b in p.BASES]
        self.custom, self.selected = set(), set()
        self.bars = {b + "m": [dict(x) for x in (FX if b == p.CONTROL else STOCK)] for b in p.BASES}
        self.hooks, self.tick_time, self.live = {}, NOW * 1000, True

    def _did(self, name):
        self.calls.append(name)
        n = self.calls.count(name)
        for hook in (self.hooks.get(name), self.hooks.get("*")):
            if hook:
                hook(n if hook is not self.hooks.get("*") else len(self.calls))

    def initialize(self, *a, **k):
        self.init_args = (a, k)
        return self.init_ok

    def shutdown(self):
        self.closed += 1

    def last_error(self):
        return self.err

    def account_info(self):
        self.calls.append("account_info")
        return self.account

    def terminal_info(self):
        self._did("terminal_info")
        return NS(build=6231, maxbars=self.maxbars, connected=self.connected, name="MetaTrader 5")

    def version(self):
        self._did("version")
        return (500, 6231, "27 Sep 2026")

    def symbols_get(self, group):
        self._did("symbols_get")
        return tuple(NS(name=n, custom=n in self.custom) for n in self.names if group.strip("*") in n)

    def symbol_info(self, name):
        self._did("symbol_info")
        return NS(name=name, path="Standard\\X\\" + name, description="d", trade_mode=4, chart_mode=0, digits=2,
                  trade_contract_size=100.0, currency_base="USD", currency_profit="USD",
                  currency_margin="USD", select=name in self.selected)

    def symbol_select(self, name, enable):
        self._did("symbol_select")
        self.selected.add(name)
        return True

    def symbol_info_tick(self, name):
        self._did("symbol_info_tick")
        self.tick_time += 2000 if self.live else 0
        return NS(time_msc=self.tick_time)

    def copy_rates_range(self, name, tf, start, end):
        assert tf == self.TIMEFRAME_H1
        self._did("copy_rates_range")
        got = self.bars[name]
        return None if got is None else [b for b in got if start <= b["time"] <= end]


class Case(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.m = Fake()
        self.extra = []

    def main(self, module="fake", clock=None):
        out, err = io.StringIO(), io.StringIO()
        argv = ["--raw-dir", self.tmp.name + "/raw", "--results-dir", self.tmp.name + "/res", *self.extra]
        real_run = p.run
        t = clock or (lambda: NOW)

        def fast(mod, args, prior, env):
            return real_run(mod, args, prior, env, sleep=lambda s: None, clock=t)
        with mock.patch.dict(sys.modules, {"MetaTrader5": self.m if module == "fake" else None}), \
                mock.patch.object(p, "run", fast), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = p.main(argv)
        self.text = out.getvalue() + err.getvalue()
        files = list(Path(self.tmp.name, "res").glob("*.json"))
        self.raw_json = files[0].read_text() if files else ""
        self.s = json.loads(self.raw_json) if files else None
        return code

    def sym(self, base="AAPL"):
        return self.s["symbols"][base]


class HappyPath(Case):
    def test_all_pass(self):
        self.assertEqual(self.main(), 0, self.text)
        self.assertEqual(self.s["status"], "COMPLETE")
        self.assertEqual({v["verdict"] for v in self.s["symbols"].values()}, {"PASS"})
        self.assertEqual(self.sym()["measurements"]["count"], len(STOCK) - 1)
        self.assertEqual(self.sym()["spec"]["chart_mode"], "SYMBOL_CHART_MODE_BID")
        self.assertIn("NOT AVAILABLE", self.sym()["spec"]["trading_sessions"])
        self.assertEqual(self.m.closed, 1)

    def test_raw_dump_matches_hash_and_json_has_no_prices(self):
        self.main()
        import hashlib
        raw = next(Path(self.tmp.name, "raw").rglob("AAPL_H1.csv")).read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(), self.sym()["canonical"]["sha256"])
        keys = set(re.findall(r'"(\w+)":', self.raw_json))
        self.assertFalse(keys & {"open", "high", "low", "close", "bid", "ask", "rows", "balance", "equity"})
        self.assertNotIn(raw.decode().split(",")[1], self.raw_json)

    def test_open_bar_is_not_counted(self):
        self.main()
        self.assertEqual(self.sym()["canonical"]["last_closed_bar"], p.iso(STOCK[-2]["time"]))

    def test_numpy_rows(self):
        try:
            import numpy as np
        except ImportError:
            self.skipTest("numpy not installed")
        a = np.array([(1, 1.5, 2.0, 1.0, 1.7, 5, 3, 0)], dtype=[
            ("time", "i8"), ("open", "f8"), ("high", "f8"), ("low", "f8"), ("close", "f8"),
            ("tick_volume", "u8"), ("spread", "i4"), ("real_volume", "u8")])
        self.assertEqual(p.to_rows(a), [(1, 1.5, 2.0, 1.0, 1.7, 5, 3)])


class FailurePaths(Case):
    def test_package_missing(self):
        self.assertEqual(self.main(module=None), p.EXIT["PACKAGE_MISSING"])
        self.assertIn("PACKAGE_MISSING", self.text)

    def test_terminal_not_running(self):
        self.m.init_ok, self.m.err = False, (-10005, "IPC timeout")
        self.assertEqual(self.main(), p.EXIT["TERMINAL_UNAVAILABLE"])
        self.assertIsNone(self.s)

    def test_not_logged_in(self):
        self.m.account = None
        self.assertEqual(self.main(), p.EXIT["NOT_LOGGED_IN"])
        self.assertEqual(self.m.closed, 1)

    def test_auth_failed(self):
        self.m.init_ok, self.m.err = False, (-6, "Authorization failed")
        self.assertEqual(self.main(), p.EXIT["NOT_LOGGED_IN"])

    def test_not_connected(self):
        self.m.connected = False
        self.assertEqual(self.main(), p.EXIT["NOT_LOGGED_IN"])

    def test_real_and_contest_refused_before_any_read(self):
        for mode in (1, 2, None):
            with self.subTest(mode=mode):
                self.m = Fake()
                self.m.account.trade_mode = mode
                self.assertEqual(self.main(), p.EXIT["NOT_DEMO"])
                self.assertEqual(self.m.calls, ["account_info"])
                self.assertEqual(self.m.closed, 1)

    def test_other_broker_refused(self):
        self.m.account.server, self.m.account.company = "OANDA-Demo", "OANDA"
        self.assertEqual(self.main(), p.EXIT["WRONG_BROKER"])
        self.assertNotIn("copy_rates_range", self.m.calls)

    def test_symbol_not_found_does_not_stop_others(self):
        self.m.names.remove("TSLAm")
        self.assertEqual(self.main(), p.EXIT["SYMBOL_NOT_FOUND"])
        self.assertEqual(self.s["status"], "PARTIAL")
        self.assertEqual(self.sym("TSLA")["verdict"], "FAIL")
        self.assertEqual(self.sym("AMZN")["verdict"], "PASS")

    def test_zero_bars(self):
        self.m.bars["NVDAm"] = []
        self.assertEqual(self.main(), p.EXIT["ZERO_BARS"])
        self.assertEqual(self.s["status"], "PARTIAL")

    def test_history_error_is_inconclusive_not_pass(self):
        real = self.m.copy_rates_range

        def broken(name, tf, start, end):
            r = real(name, tf, start, end)
            return None if name == "AAPLm" and start < p.epoch(2025) else r
        self.m.copy_rates_range, self.m.err = broken, (-1, "Terminal: Call failed")
        self.assertEqual(self.main(), p.EXIT["INCONCLUSIVE"])
        self.assertEqual(self.sym()["verdict"], "INCONCLUSIVE")
        self.assertEqual(self.s["status"], "PARTIAL")

    def test_unexpected_error_keeps_partial(self):
        def boom(n):
            if n > 60:
                raise OSError(f"pipe lost for {LOGIN}")
        self.m.hooks["copy_rates_range"] = boom
        self.assertEqual(self.main(), p.EXIT["UNEXPECTED"])
        self.assertEqual(self.s["status"], "ABORTED")
        self.assertIn("AAPL", self.s["symbols"])
        self.assertNotIn(str(LOGIN), self.text + self.raw_json)


    def test_only_pass_exits_zero(self):
        self.assertEqual([k for k, v in p.EXIT.items() if v == 0], ["PASS"])
        self.assertEqual(len(set(p.EXIT.values())), len(p.EXIT))


class DemoGuard(Case):
    def switch_at(self, n, **change):
        def hook(count):
            if count == n:
                self.m.account = NS(**{**vars(self.m.account), **change})
        self.m.hooks["copy_rates_range"] = hook

    def test_switch_to_real_mid_run(self):
        self.switch_at(50, trade_mode=2, login=11223344)
        self.assertEqual(self.main(), p.EXIT["NOT_DEMO"])
        self.assertEqual(self.s["status"], "ABORTED")
        self.assertEqual(self.m.calls.count("copy_rates_range"), 50)  # nothing read afterwards
        self.assertNotIn("11223344", self.text + self.raw_json)

    def test_data_read_during_the_switch_is_dropped(self):
        self.switch_at(1, trade_mode=2)
        self.main()
        self.assertEqual(self.s["symbols"], {})
        self.assertEqual(list(Path(self.tmp.name).rglob("*.csv")), [])

    def test_switch_to_another_demo(self):
        self.switch_at(50, login=11223344)
        self.assertEqual(self.main(), p.EXIT["ACCOUNT_CHANGED"])

    def test_every_read_is_guarded_on_both_sides(self):
        self.main()
        c = self.m.calls
        reads = [i for i, name in enumerate(c) if name != "account_info"]
        self.assertGreater(len(reads), 50)
        for i in reads:
            self.assertEqual(c[i - 2:i] + c[i + 1:i + 2], ["account_info"] * 3, (i, c[i]))

    def test_switch_between_two_reads_stops_the_second(self):
        reader = p.DemoReader(self.m)
        self.m.account.trade_mode = 2
        with self.assertRaises(p.Stop):
            reader.read("symbol_info", "AAPLm")
        self.assertNotIn("symbol_info", self.m.calls)

    def test_switch_inside_one_read_returns_nothing(self):
        reader = p.DemoReader(self.m)
        self.switch_at(1, trade_mode=2)
        with self.assertRaises(p.Stop):
            reader.read("copy_rates_range", "AAPLm", self.m.TIMEFRAME_H1, 0, NOW)

    def test_unlisted_function_is_refused(self):
        with self.assertRaises(PermissionError):
            p.DemoReader(self.m).read("history_deals_get")


class Masking(Case):
    def test_mask(self):
        self.assertEqual(p.mask(LOGIN), "***0184")
        self.assertEqual(p.mask(1234), "****")

    def test_login_never_leaves(self):
        self.m.names.append(f"AAPL.{LOGIN}")  # an echo of the number in terminal text
        self.main()
        self.assertNotIn(str(LOGIN), self.text + self.raw_json)
        self.assertEqual(self.s["account"]["login"], "***0184")

    def test_no_credentials_are_passed_or_accepted(self):
        self.main()
        self.assertEqual(self.m.init_args, ((), {"timeout": 60_000}))
        for flag in ("--login", "--password"):
            with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                p.parse_args([flag, "x"])


class Symbols(Case):
    def test_matching(self):
        for name in ("AAPL", "AAPLm", "AAPL.US", "AAPL_CFD.US"):
            self.assertTrue(p.base_matches("AAPL", name), name)
        for name in ("AAPLX", "XAAPL", "AAPL2", "MSFTm"):
            self.assertFalse(p.base_matches("AAPL", name), name)

    def test_several_candidates_need_a_choice(self):
        self.m.names.append("AAPLz")
        self.assertEqual(self.main(), p.EXIT["INCONCLUSIVE"])
        self.assertEqual(self.sym()["candidates"], ["AAPLm", "AAPLz"])

    def test_choice_is_used(self):
        self.m.names.append("AAPLz")
        self.extra = ["--symbol", "AAPL=AAPLm"]
        self.assertEqual(self.main(), 0, self.text)

    def test_custom_symbol_is_not_broker_data(self):
        self.m.custom.add("AAPLm")
        self.assertEqual(self.main(), p.EXIT["SYMBOL_NOT_FOUND"])


class DataQuality(Case):
    def run_with(self, change, base="AAPL"):
        change(self.m.bars[base + "m"])
        code = self.main()
        return code, self.sym(base)

    def test_duplicate(self):
        code, s = self.run_with(lambda b: b.insert(100, dict(b[100])))
        self.assertEqual((code, s["verdict"]), (p.EXIT["FAIL"], "FAIL"))
        self.assertEqual(s["measurements"]["duplicate_times"], 1)

    def test_out_of_order(self):
        def swap(b):
            b[100], b[101] = b[101], b[100]
        code, s = self.run_with(swap)
        self.assertEqual(code, p.EXIT["FAIL"])
        self.assertEqual(s["measurements"]["out_of_order"], 1)

    def test_bad_ohlc_nan_and_grid(self):
        for change in ({"high": 1.0}, {"low": 1e6}, {"open": float("nan")}, {"close": 0.0}, {"time": 1}, {"spread": -1}):
            with self.subTest(change=change):
                self.setUp()

                def edit(b):
                    b[100].update({k: b[100]["time"] + 60 if k == "time" else v for k, v in change.items()})
                self.assertEqual(self.run_with(edit)[0], p.EXIT["FAIL"])

    def test_small_gap_is_counted(self):
        def cut(b):
            del b[1000:1002]
        code, s = self.run_with(cut)
        self.assertEqual(code, 0)
        self.assertEqual(s["measurements"]["gaps"]["holes_in_expected_hours"], 2)

    def test_many_holes_fail(self):
        for every in (15, 6):  # about 7% and 17% of the bars lost, spread over all hours
            rows = p.to_rows(x for i, x in enumerate(STOCK) if i % every)
            m = p.measure("AAPL", rows, 2, NOW)
            self.assertGreater(m["gaps"]["hole_ratio"], p.HOLE_FAIL)
            same = p.compare_pulls(rows, rows)
            self.assertEqual(p.judge(m, same, {"status": "NOT_PROVIDED"}, [], 10**6)[0], "FAIL")

    def test_missing_weeks_are_inconclusive(self):
        lo, hi = p.epoch(2025, 5, 5), p.epoch(2025, 5, 17)

        def cut(b):
            b[:] = [x for x in b if not lo <= x["time"] < hi]
        code, s = self.run_with(cut)
        self.assertEqual(code, p.EXIT["INCONCLUSIVE"])
        self.assertEqual(s["measurements"]["gaps"]["weekdays_without_any_bar"], 10)
        self.assertEqual(s["measurements"]["gaps"]["longest_run_of_missing_weekdays"], 10)

    def test_zero_volume(self):
        def zero(b):
            for x in b[::20]:
                x["tick_volume"] = 0
        self.assertEqual(self.run_with(zero)[0], p.EXIT["INCONCLUSIVE"])

    def test_short_history(self):
        def short(b):
            b[:] = b[-500:]
        self.assertEqual(self.run_with(short)[0], p.EXIT["INCONCLUSIVE"])
        self.assertIn("span_days", self.sym()["reasons"][0])

    def test_maxbars_limit(self):
        self.m.maxbars = len(STOCK)
        self.assertEqual(self.main(), p.EXIT["INCONCLUSIVE"])
        self.assertIn("maxbars", " ".join(self.sym()["reasons"]))

    def test_second_pull_changed_and_grown(self):
        rows = p.to_rows(STOCK)
        changed = rows[:50] + [rows[50][:4] + (100.2,) + rows[50][5:]] + rows[51:]
        self.assertEqual(p.compare_pulls(rows, changed)["changed"], 1)
        self.assertTrue(p.compare_pulls(rows, rows + [(NOW + 3600,) + rows[0][1:]])["identical"])
        grown = p.compare_pulls(rows[10:], rows)
        self.assertEqual((grown["older_bars_appeared"], grown["identical"]), (10, False))
        self.assertEqual(p.compare_pulls(rows, rows[:-1])["removed"], 1)

    def test_second_pull_change_fails_the_run(self):
        def edit(n):
            if self.m.calls.count("symbols_get") == 1 and list(Path(self.tmp.name).rglob("AAPL_H1.csv")):
                self.m.bars["AAPLm"][100]["close"] = 100.3
        self.m.hooks["*"] = edit
        self.assertEqual(self.main(), p.EXIT["FAIL"])
        self.assertEqual(self.sym()["second_pull"]["changed"], 1)

    def test_slow_download_is_waited_for(self):
        real, seen = self.m.copy_rates_range, {}

        def slow(name, tf, start, end):
            k = (name, start)
            seen[k] = seen.get(k, 0) + 1
            return real(name, tf, start, end)[: 100 * seen[k] if seen[k] < 3 else None]
        self.m.copy_rates_range = slow
        self.assertEqual(self.main(), 0, self.text)


class Splits(unittest.TestCase):
    def rows(self, start, ratio, base_date="2024-06-10"):
        cut = p.epoch(*map(int, base_date.split("-")))
        return [(t, x, x, x, x, 1, 1) for t in range(start, cut + 5 * 86400, 3600)
                for x in [100.0 * (ratio if t < cut else 1)]]

    def status(self, base, rows):
        return [x["status"] for x in p.split_checks(base, rows)]

    def test_unadjusted_adjusted_and_other(self):
        start = p.epoch(2024, 6, 3)
        self.assertEqual(self.status("NVDA", self.rows(start, 10)), ["JUMP_OF_SPLIT_SIZE"])
        self.assertEqual(self.status("NVDA", self.rows(start, 1)), ["NO_SPLIT_SIZED_JUMP"])
        self.assertEqual(self.status("NVDA", self.rows(start, 3)), ["OTHER_JUMP"])

    def test_before_first_bar_is_not_testable(self):
        rows = self.rows(p.epoch(2024, 6, 3), 1)
        self.assertEqual(self.status("AAPL", rows), ["NOT_TESTABLE_BEFORE_FIRST_BAR"])
        self.assertEqual(self.status("AMZN", rows), ["NOT_TESTABLE_BEFORE_FIRST_BAR"])
        on_the_day = [r for r in rows if r[0] >= p.epoch(2024, 6, 10)]
        self.assertEqual(self.status("NVDA", on_the_day), ["NOT_TESTABLE_BEFORE_FIRST_BAR"])

    def test_hole_around_date(self):
        rows = [r for r in self.rows(p.epoch(2024, 5, 1), 1) if not p.epoch(2024, 6, 1) <= r[0] < p.epoch(2024, 6, 11)]
        self.assertEqual(self.status("NVDA", rows), ["NOT_TESTABLE_NO_BARS_AROUND_DATE"])


class Prior(Case):
    def write_prior(self, rows, **change):
        c = {**p.canonical_summary(rows, 2), **change}
        f = Path(self.tmp.name, "prior.json")
        f.write_text(json.dumps({"schema": p.SCHEMA, "canonical_format": p.CANONICAL,
                                 "symbols": {"AAPL": {"canonical": c}}}))
        self.extra = ["--prior", str(f)]

    def test_match_on_overlap(self):
        self.write_prior(p.to_rows(STOCK)[200:3000])
        self.assertEqual(self.main(), 0, self.text)
        c = self.sym()["prior_comparison"]
        self.assertEqual((c["status"], c["older_bars_now"]), ("MATCH", 200))
        self.assertEqual(self.sym("MSFT")["prior_comparison"]["status"], "NOT_PROVIDED")

    def test_revision_is_found_and_dated(self):
        rows = p.to_rows(STOCK)[:3000]
        rows[500] = rows[500][:4] + (100.33,) + rows[500][5:]
        self.write_prior(rows)
        self.assertEqual(self.main(), p.EXIT["INCONCLUSIVE"])
        c = self.sym()["prior_comparison"]
        self.assertEqual((c["status"], c["months_different"]), ("DIFFERENT", [p.iso(rows[500][0])[:7]]))

    def test_spread_only_difference(self):
        rows = p.to_rows(STOCK)[:3000]
        rows[500] = rows[500][:6] + (9,)
        self.write_prior(rows)
        self.assertEqual(self.main(), 0)
        self.assertEqual(self.sym()["prior_comparison"]["status"], "OHLC_MATCH_VOLUME_OR_SPREAD_DIFFERENT")

    def test_digits_changed(self):
        self.write_prior(p.to_rows(STOCK)[:3000], digits=3)
        self.assertEqual(self.main(), p.EXIT["INCONCLUSIVE"])

    def test_bad_prior_file(self):
        self.extra = ["--prior", str(HERE / "README.md")]
        self.assertEqual(self.main(), p.EXIT["USAGE"])
        self.assertEqual(self.m.calls, [])

    def test_shipped_prior_loads(self):
        prior = p.load_prior(HERE / "prior" / "forexengine-2026-12-13.json")
        self.assertEqual({k: v["count"] for k, v in prior.items()}, {"AAPL": 10993, "MSFT": 10990, "NVDA": 10994})


class ServerTime(Case):
    def test_live_offset(self):
        self.m.tick_time = (NOW + 7200) * 1000
        self.main()
        self.assertEqual(self.s["server_time"]["live"]["offset_minutes"], 120)

    def test_closed_market_is_not_measured(self):
        self.m.live = False
        self.main()
        self.assertEqual(self.s["server_time"]["live"]["status"], "NOT_MEASURED")

    def test_weekly_open(self):
        self.assertEqual(p.weekly_open(p.to_rows(FX))["status"], "CONSISTENT_WITH_FIXED_UTC")
        ny = [dict(b, time=b["time"] + (10800 if is_dst(b["time"]) else 7200)) for b in FX]
        self.assertEqual(p.weekly_open(p.to_rows(ny))["status"], "SERVER_FOLLOWS_US_DST_NOT_FIXED_UTC")
        self.assertEqual(p.weekly_open(p.to_rows(make_bars("fx", 7200)))["status"], "NOT_CONSISTENT_WITH_FIXED_UTC")
        self.assertEqual(p.weekly_open(p.to_rows(FX[:200]))["status"], "UNCLEAR")

    def test_us_dst_edges(self):
        for d, want in (((2026, 3, 7), False), ((2026, 3, 8), True), ((2026, 10, 31), True), ((2026, 11, 1), False)):
            self.assertEqual(p.us_dst(p.epoch(*d)), want, d)


class Safety(unittest.TestCase):
    SOURCE = (HERE / "mt5_history_probe.py").read_text(encoding="utf-8")

    def test_no_order_function_is_referenced(self):
        words = (r"order_\w+|orders_\w+|positions?_\w+|history_(orders|deals)\w*|market_book\w*|OrderSend\w*|CTrade"
                 r"|TRADE_ACTION\w*|ORDER_\w+|POSITION_\w+|Buy\w*|Sell\w*|Close\w*|buy|sell")
        self.assertIsNone(re.search(rf"\b({words})\b", self.SOURCE))

    def test_module_is_only_used_through_the_allowlist(self):
        self.assertEqual(p.DemoReader.ALLOWED, {
            "terminal_info", "version", "symbols_get", "symbol_info", "symbol_info_tick",
            "symbol_select", "copy_rates_range"})
        tree = ast.parse(self.SOURCE)
        direct = {n.attr for n in ast.walk(tree) if isinstance(n, ast.Attribute)
                  and isinstance(n.value, ast.Attribute) and n.value.attr == "_m"}
        direct |= {n.attr for n in ast.walk(tree) if isinstance(n, ast.Attribute)
                   and isinstance(n.value, ast.Name) and n.value.id in ("mt5", "module")}
        self.assertEqual(direct, {"initialize", "shutdown", "last_error", "account_info"})

    def test_no_credential_keyword(self):
        kw = {k.arg for n in ast.walk(ast.parse(self.SOURCE)) if isinstance(n, ast.Call) for k in n.keywords}
        self.assertFalse(kw & {"login", "password", "server"})

    def test_raw_dir_inside_a_repo_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            Path(d, ".git").mkdir()
            with self.assertRaises(SystemExit) as e, contextlib.redirect_stderr(io.StringIO()):
                p.parse_args(["--raw-dir", d + "/a/b"])
        self.assertEqual(e.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
