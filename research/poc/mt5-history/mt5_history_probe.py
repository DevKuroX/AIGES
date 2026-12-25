"""PoC: can an Exness MT5 DEMO terminal give usable H1 history for US stock CFDs?

READ-ONLY. Attaches to a terminal the user already logged in. It has no parameter for a login
or a password, refuses anything that is not a demo account around every read, and masks the
account number. Needs only the standard library and the MetaTrader5 package.

Run: python -I mt5_history_probe.py --help
Thresholds below are measurement lines chosen for this PoC. They are NOT owner-approved limits.
"""
import argparse
import datetime as dt
import hashlib
import json
import math
import platform
import statistics
import sys
import time
from collections import Counter, defaultdict
from pathlib import Path

SCHEMA = "aiges-mt5-history-probe/1"
CANONICAL = "time,open,high,low,close,tick_volume,spread;prices at symbol digits;LF"
CONTROL = "EURUSD"
BASES = ("AAPL", "MSFT", "NVDA", "TSLA", "AMZN", CONTROL)
SPLITS = {  # first day traded at the split-adjusted price, and the ratio
    "AAPL": [("2020-08-31", 4)],
    "TSLA": [("2020-08-31", 5), ("2022-08-25", 3)],
    "NVDA": [("2024-06-10", 10)],
    "AMZN": [("2022-06-06", 20)],
}
HOUR = 3600
DAY = 86400

# Measurement lines (see README). Not owner-approved.
MIN_SPAN_DAYS = 730
HOLE_INCONCLUSIVE = 0.01
HOLE_FAIL = 0.05
ZERO_VOLUME_INCONCLUSIVE = 0.01
MAX_MISSING_WEEKDAY_RUN = 3
MAX_LAST_BAR_AGE_DAYS = 7
MAXBARS_NEAR = 0.98

EXIT = {
    "PASS": 0, "USAGE": 2, "PACKAGE_MISSING": 10, "TERMINAL_UNAVAILABLE": 11, "NOT_LOGGED_IN": 12,
    "NOT_DEMO": 13, "ACCOUNT_CHANGED": 14, "SYMBOL_NOT_FOUND": 15, "ZERO_BARS": 16, "FAIL": 17,
    "INCONCLUSIVE": 18, "WRONG_BROKER": 19, "UNEXPECTED": 20,
}


class Stop(Exception):
    """Ends the whole run with a named exit code."""

    def __init__(self, kind, message):
        super().__init__(message)
        self.kind = kind


class SymbolProblem(Exception):
    """Ends one symbol; the other symbols still run."""

    def __init__(self, kind, message, **facts):
        super().__init__(message)
        self.kind = kind
        self.facts = facts


def mask(login):
    s = str(login)
    return "***" + s[-4:] if len(s) > 4 else "****"


def iso(epoch):
    """The terminal's epoch printed as if it were UTC. The offset is evidence, see server_time."""
    return (dt.datetime(1970, 1, 1) + dt.timedelta(seconds=int(epoch))).strftime("%Y-%m-%dT%H:%M:%SZ")


def epoch(y, m=1, d=1):
    return int(dt.datetime(y, m, d, tzinfo=dt.timezone.utc).timestamp())


# --------------------------------------------------------------------------- terminal access

class DemoReader:
    """The only code that touches the MetaTrader5 module. Every read goes through read()."""

    ALLOWED = frozenset({"terminal_info", "version", "symbols_get", "symbol_info",
                         "symbol_info_tick", "symbol_select", "copy_rates_range"})

    def __init__(self, module, terminal_path=None):
        self._m = module
        self._login = None
        args = (terminal_path,) if terminal_path else ()
        if not module.initialize(*args, timeout=60_000):
            code, text = self.error()
            if code == -6:  # RES_E_AUTH_FAILED
                raise Stop("NOT_LOGGED_IN", f"terminal could not authorise its saved account ({code} {text})")
            raise Stop("TERMINAL_UNAVAILABLE", f"cannot attach to an MT5 terminal ({code} {text})")
        try:
            self.account = self._guard()
        except Stop:
            self.shutdown()
            raise

    def error(self):
        e = self._m.last_error()
        try:
            return int(e[0]), str(e[1])
        except (TypeError, IndexError, ValueError):
            return None, str(e)

    def _guard(self):
        info = self._m.account_info()
        if info is None or not info.login:
            raise Stop("NOT_LOGGED_IN", "no account is logged in to this terminal")
        demo = getattr(self._m, "ACCOUNT_TRADE_MODE_DEMO", None)
        if demo is None or info.trade_mode != demo:
            raise Stop("NOT_DEMO", "refused: the terminal is not on a demo account")
        if self._login is None:
            self._login = info.login
        elif info.login != self._login:
            raise Stop("ACCOUNT_CHANGED", "refused: the terminal switched to another account during the run")
        return info

    def read(self, name, *args, **kwargs):
        """Guard, read, guard again: data read while the account was being switched is dropped."""
        if name not in self.ALLOWED:
            raise PermissionError(f"not in the read-only allowlist: {name}")
        self._guard()
        out = getattr(self._m, name)(*args, **kwargs)
        err = self.error() if out is None or out is False else None
        self._guard()
        return out, err

    def constant(self, name):
        return getattr(self._m, name, None)

    def constant_name(self, prefix, value):
        """Name of an enum value as this package version defines it; never a guess."""
        for n in dir(self._m):
            if n.startswith(prefix) and getattr(self._m, n) == value:
                return n
        return f"UNKNOWN({value})"

    def scrub(self, text):
        s = str(self._login or "")
        return text.replace(s, mask(s)) if len(s) > 4 else text

    def shutdown(self):
        self._m.shutdown()


def detect_environment():
    """Wine exports wine_get_version from ntdll; real Windows does not."""
    env = {"kind": "other", "system": platform.system(), "release": platform.release(),
           "version": platform.version(), "machine": platform.machine(),
           "python": platform.python_version(), "wine": None}
    if sys.platform == "win32":
        import ctypes
        env["kind"] = "windows"
        try:
            fn = ctypes.windll.ntdll.wine_get_version
            fn.restype = ctypes.c_char_p
            env["kind"], env["wine"] = "wine", fn().decode("ascii", "replace")
        except AttributeError:
            pass
    return env


# --------------------------------------------------------------------------- symbols

def base_matches(base, name):
    """AAPL matches AAPL, AAPLm, AAPL.US, AAPL_x; it does not match AAPLX or XAAPL."""
    if not name.upper().startswith(base):
        return False
    rest = name[len(base):]
    return rest == "" or not rest[0].isalnum() or (len(rest) <= 3 and rest.isalpha() and rest.islower())


def discover(reader, base, override=None):
    found, err = reader.read("symbols_get", group=f"*{base}*")
    if found is None:
        raise SymbolProblem("INCONCLUSIVE", f"symbols_get failed: {err}")
    real = [s for s in found if not s.custom]  # a custom symbol is user-made data, not the broker's
    if override:
        hits = [s for s in real if s.name == override and base_matches(base, s.name)]
    else:
        hits = [s for s in real if base_matches(base, s.name)]
    if not hits:
        raise SymbolProblem("SYMBOL_NOT_FOUND", f"no broker symbol matches {override or base}",
                            similar_names=sorted(s.name for s in real)[:20])
    if len(hits) > 1:
        names = sorted(s.name for s in hits)
        raise SymbolProblem("INCONCLUSIVE", f"several symbols match {base}: {names}; "
                            f"choose one with --symbol {base}=NAME", candidates=names)
    return hits[0].name


def symbol_spec(reader, name):
    info, err = reader.read("symbol_info", name)
    if info is None:
        raise SymbolProblem("INCONCLUSIVE", f"symbol_info failed: {err}")
    added = False
    if not info.select:
        ok, err = reader.read("symbol_select", name, True)
        if not ok:
            raise SymbolProblem("INCONCLUSIVE", f"symbol_select failed: {err}")
        added = True
    return {
        "name": info.name, "path": info.path, "description": info.description,
        "trade_mode": reader.constant_name("SYMBOL_TRADE_MODE_", info.trade_mode),
        "chart_mode": reader.constant_name("SYMBOL_CHART_MODE_", info.chart_mode),
        "digits": int(info.digits), "contract_size": float(info.trade_contract_size),
        "currency_base": info.currency_base, "currency_profit": info.currency_profit,
        "currency_margin": info.currency_margin, "added_to_market_watch": added,
        "trading_sessions": "NOT AVAILABLE: the MetaTrader5 Python API has no session-schedule function",
    }


# --------------------------------------------------------------------------- history

def to_rows(rates):
    return [(int(b["time"]), float(b["open"]), float(b["high"]), float(b["low"]), float(b["close"]),
             int(b["tick_volume"]), int(b["spread"])) for b in rates]


def fetch_window(reader, name, start, end, tries, wait, sleep):
    """The first request may return early while the terminal still downloads, so repeat until two
    successive answers (three when empty) have the same count and edges. Returns (rows, problem)."""
    h1 = reader.constant("TIMEFRAME_H1")
    last, same, problem = None, 0, None
    for i in range(tries):
        if i:
            sleep(wait)
        rates, err = reader.read("copy_rates_range", name, h1, start, end)
        if rates is None:
            last, problem = None, {"from": iso(start), "to": iso(end), "error": list(err)}
            if err[0] == -4:  # RES_E_NOT_FOUND: "no history found"
                return [], None
            continue
        rows = to_rows(rates)
        shape = (len(rows), rows[0][0], rows[-1][0]) if rows else (0,)
        same = same + 1 if shape == last else 1
        if same >= (2 if rows else 3):
            return rows, None
        last, problem = shape, {"from": iso(start), "to": iso(end), "error": "count still changing"}
    return (rows if last is not None else []), problem


def fetch_history(reader, name, now, first_year, tries, wait, sleep):
    """Walk back one calendar year at a time; stop after two empty years older than known bars."""
    year = dt.datetime.fromtimestamp(now, dt.timezone.utc).year
    parts, problems, empty = [], [], 0
    end = int(now) + 2 * DAY  # server time may be ahead of UTC
    while year >= first_year and empty < 2:
        start = epoch(year)
        rows, problem = fetch_window(reader, name, start, end, tries, wait, sleep)
        if problem:
            problems.append(problem)
        parts.append(rows)
        empty = empty + 1 if (not rows and any(parts)) else 0
        end = start - 1
        year -= 1
    return [r for part in reversed(parts) for r in part], problems, iso(end + 1)


# --------------------------------------------------------------------------- measurements

def line(row, digits):
    t, o, h, l, c, v, s = row
    return f"{t},{o:.{digits}f},{h:.{digits}f},{l:.{digits}f},{c:.{digits}f},{v},{s}\n"


def dump(rows, digits):
    return "".join(line(r, digits) for r in rows).encode("ascii")


def digests(rows, digits):
    text = [line(r, digits) for r in rows]
    full = hashlib.sha256("".join(text).encode("ascii")).hexdigest()
    ohlc = hashlib.sha256("".join(x.rsplit(",", 2)[0] + "\n" for x in text).encode("ascii")).hexdigest()
    return {"count": len(rows), "sha256": full, "sha256_ohlc": ohlc}


def canonical_summary(rows, digits):
    """Same shape in results/ and in prior files, so any earlier result can be used as --prior."""
    months = defaultdict(list)
    for r in rows:
        months[iso(r[0])[:7]].append(r)
    return {"digits": digits, "first_bar": iso(rows[0][0]), "last_closed_bar": iso(rows[-1][0]),
            **digests(rows, digits), "months": {m: digests(v, digits) for m, v in sorted(months.items())}}


def us_dst(epoch_s):
    """US daylight time by date: second Sunday of March to first Sunday of November."""
    d = dt.date(1970, 1, 1) + dt.timedelta(days=epoch_s // DAY)

    def sunday(month, nth):
        first = dt.date(d.year, month, 1)
        return first + dt.timedelta(days=(6 - first.weekday()) % 7 + 7 * (nth - 1))
    return sunday(3, 2) <= d < sunday(11, 1)


def gap_report(times):
    """Weekday gaps. No session table is available, so 'expected' hours are learned from the data:
    an hour is expected when at least half of the active days with the same year, US DST state and
    weekday have it. Early-close holidays therefore show up as holes, and an hour that is missing
    on more than half of the days looks like normal closing time and is NOT reported."""
    present, t_min, t_max = set(times), min(times), max(times)
    days = {t // DAY for t in times}
    weekday = [d for d in range(min(days), max(days) + 1) if (d + 3) % 7 < 5]  # 1970-01-01 was a Thursday
    missing_days = [d for d in weekday if d not in days]
    run = longest = 0
    for d in weekday:
        run = run + 1 if d not in days else 0
        longest = max(longest, run)

    groups = defaultdict(list)
    for d in weekday:
        if d in days:
            groups[(iso(d * DAY)[:4], us_dst(d * DAY), (d + 3) % 7)].append(d)
    expected, holes = 0, []
    for members in groups.values():
        if len(members) < 4:
            continue
        for h in range(24):
            slots = [d * DAY + h * HOUR for d in members]
            slots = [t for t in slots if t_min <= t <= t_max]
            have = sum(t in present for t in slots)
            if slots and have / len(slots) >= 0.5:
                expected += len(slots)
                holes += [t for t in slots if t not in present]
    weekday_hours = len(weekday) * 24
    seen = sum((t // DAY + 3) % 7 < 5 for t in present)
    return {
        "weekday_hours_without_bar": weekday_hours - seen,
        "weekdays_without_any_bar": len(missing_days),
        "weekdays_without_any_bar_dates": [iso(d * DAY)[:10] for d in missing_days[:200]],
        "longest_run_of_missing_weekdays": longest,
        "expected_hours_learned": expected, "holes_in_expected_hours": len(holes),
        "hole_ratio": round(len(holes) / expected, 6) if expected else None,
        "hole_examples": [iso(t) for t in sorted(holes)[:50]],
    }


def bar_ok(r):
    _, o, h, l, c, _, _ = r
    return all(math.isfinite(p) and p > 0 for p in (o, h, l, c)) and l <= min(o, c) and h >= max(o, c)


def split_checks(base, rows):
    out = []
    for date, ratio in SPLITS.get(base, []):
        t0 = epoch(*map(int, date.split("-")))
        before = [r for r in rows if r[0] < t0]
        after = [r for r in rows if r[0] >= t0]
        item = {"date": date, "split_ratio": ratio, "first_bar": iso(rows[0][0])}
        if not before:
            item["status"] = "NOT_TESTABLE_BEFORE_FIRST_BAR"
        elif not after or after[0][0] - before[-1][0] > 5 * DAY:
            item["status"] = "NOT_TESTABLE_NO_BARS_AROUND_DATE"
        elif not (bar_ok(before[-1]) and bar_ok(after[0])):
            item["status"] = "NOT_TESTABLE_INVALID_BAR"
        else:
            jump = before[-1][4] / after[0][1]
            item["observed_ratio"] = round(jump, 3)
            if 0.8 <= jump / ratio <= 1.25:
                item["status"] = "JUMP_OF_SPLIT_SIZE"
            elif 0.8 <= jump <= 1.25:
                item["status"] = "NO_SPLIT_SIZED_JUMP"
            else:
                item["status"] = "OTHER_JUMP"
        out.append(item)
    return out


def measure(base, rows, digits, now):
    """rows: closed bars in the order received."""
    times = [r[0] for r in rows]
    spreads = [r[6] for r in rows]
    n = len(rows)
    return {
        "count": n, "first_bar": iso(min(times)), "last_closed_bar": iso(max(times)),
        "span_days": round((max(times) - min(times)) / DAY, 1),
        "last_bar_age_days": round((now - max(times)) / DAY, 2),
        "duplicate_times": n - len(set(times)),
        "out_of_order": sum(b < a for a, b in zip(times, times[1:])),
        "off_hour_grid": sum(t % HOUR != 0 for t in times),
        "ohlc_invalid": sum(not bar_ok(r) for r in rows),
        "prices_finer_than_digits": sum(any(math.isfinite(p) and abs(p - round(p, digits)) > 1e-7
                                            for p in r[1:5]) for r in rows),
        "zero_volume": sum(r[5] == 0 for r in rows),
        "zero_volume_ratio": round(sum(r[5] == 0 for r in rows) / n, 6),
        "spread_points": {"negative": sum(s < 0 for s in spreads), "zero": sum(s == 0 for s in spreads),
                          "min": min(spreads), "median": statistics.median(spreads), "max": max(spreads)},
        "gaps": gap_report(times),
        "splits": split_checks(base, rows),
    }


def compare_pulls(first, second):
    """Pull 1 without its newest bar against the same range of pull 2."""
    a = {r[0]: r for r in first}
    lo, hi = min(a), max(a)
    b = {r[0]: r for r in second if r[0] <= hi}
    return {
        "identical": a == b,
        "changed": sum(t in b and b[t] != r for t, r in a.items()),
        "removed": sum(t not in b for t in a),
        "added_inside_range": sum(lo <= t and t not in a for t in b),
        "older_bars_appeared": sum(t < lo for t in b),
    }


def compare_prior(rows, digits, prior):
    if not prior:
        return {"status": "NOT_PROVIDED"}
    if prior["digits"] != digits:
        return {"status": "NOT_COMPARABLE", "reason": f"digits {prior['digits']} before, {digits} now"}
    part = [r for r in rows if prior["first_bar"] <= iso(r[0]) <= prior["last_closed_bar"]]
    out = {"range": [prior["first_bar"], prior["last_closed_bar"]], "prior_count": prior["count"],
           "new_count": len(part), "older_bars_now": sum(iso(r[0]) < prior["first_bar"] for r in rows)}
    if not part:
        return {"status": "NO_OVERLAP", **out}
    new = canonical_summary(part, digits)
    if new["sha256"] == prior["sha256"]:
        return {"status": "MATCH", **out}
    same_ohlc = new["sha256_ohlc"] == prior["sha256_ohlc"]
    old_m, new_m = prior.get("months", {}), new["months"]
    key = "sha256" if same_ohlc else "sha256_ohlc"
    out["months_different"] = sorted(m for m in set(old_m) | set(new_m)
                                     if old_m.get(m, {}).get(key) != new_m.get(m, {}).get(key))
    return {"status": "OHLC_MATCH_VOLUME_OR_SPREAD_DIFFERENT" if same_ohlc else "DIFFERENT", **out}


def judge(m, repeat, prior, problems, maxbars):
    """FAIL: the data is wrong. INCONCLUSIVE: not enough evidence. Split facts do not decide."""
    fail, unsure = [], []
    for key in ("duplicate_times", "out_of_order", "off_hour_grid", "ohlc_invalid"):
        if m[key]:
            fail.append(f"{key}={m[key]}")
    if m["spread_points"]["negative"]:
        fail.append(f"negative_spread={m['spread_points']['negative']}")
    for key in ("changed", "removed"):
        if repeat[key]:
            fail.append(f"second_pull_{key}={repeat[key]}")
    for key in ("added_inside_range", "older_bars_appeared"):
        if repeat[key]:
            unsure.append(f"second_pull_{key}={repeat[key]}")
    ratio = m["gaps"]["hole_ratio"]
    if ratio is None:
        unsure.append("no expected hours could be learned")
    elif ratio > HOLE_FAIL:
        fail.append(f"hole_ratio={ratio}")
    elif ratio > HOLE_INCONCLUSIVE:
        unsure.append(f"hole_ratio={ratio}")
    if m["gaps"]["longest_run_of_missing_weekdays"] > MAX_MISSING_WEEKDAY_RUN:
        unsure.append(f"missing_weekday_run={m['gaps']['longest_run_of_missing_weekdays']}")
    if m["zero_volume_ratio"] > ZERO_VOLUME_INCONCLUSIVE:
        unsure.append(f"zero_volume_ratio={m['zero_volume_ratio']}")
    if m["span_days"] < MIN_SPAN_DAYS:
        unsure.append(f"span_days={m['span_days']}")
    if m["last_bar_age_days"] > MAX_LAST_BAR_AGE_DAYS:
        unsure.append(f"last_bar_age_days={m['last_bar_age_days']}")
    if maxbars and m["count"] >= MAXBARS_NEAR * maxbars:
        unsure.append(f"count is at the terminal limit maxbars={maxbars}; raise 'Max bars in chart'")
    if problems:
        unsure.append(f"history_requests_with_problems={len(problems)}")
    if prior["status"] in ("DIFFERENT", "NO_OVERLAP", "NOT_COMPARABLE"):
        unsure.append(f"prior_comparison={prior['status']}")
    return ("FAIL" if fail else "INCONCLUSIVE" if unsure else "PASS"), fail + unsure


# --------------------------------------------------------------------------- server time

def live_offset(reader, name, sleep, clock):
    """Server clock minus this computer's UTC clock, only when a new quote arrives while waiting."""
    first, _ = reader.read("symbol_info_tick", name)
    if first is None:
        return {"status": "NOT_MEASURED", "reason": "no quote"}
    for _ in range(15):
        sleep(2)
        tick, _ = reader.read("symbol_info_tick", name)
        if tick is not None and tick.time_msc > first.time_msc:
            raw = tick.time_msc / 1000 - clock()
            quarter = round(raw / 900) * 900
            return {"status": "MEASURED", "offset_minutes": quarter // 60,
                    "residual_seconds": round(raw - quarter, 1),
                    "note": "valid for now only; relies on this computer's clock"}
    return {"status": "NOT_MEASURED", "reason": "no new quote while waiting; market probably closed"}


def weekly_open(rows):
    """FX reopens at 17:00 New York: 21:00 UTC in US summer, 22:00 UTC in US winter. A server fixed
    to UTC shows that one-hour shift; a server that follows US daylight time does not."""
    hours = {"summer": Counter(), "winter": Counter()}
    for a, b in zip(rows, rows[1:]):
        if b[0] - a[0] > DAY and (b[0] // DAY + 3) % 7 in (6, 0):  # Sunday or Monday
            hours["summer" if us_dst(b[0]) else "winter"][b[0] % DAY // HOUR] += 1
    out = {k: {str(h): n for h, n in sorted(v.items())} for k, v in hours.items()}
    top = {k: v.most_common(1)[0] for k, v in hours.items() if sum(v.values()) >= 10}
    if len(top) < 2 or any(top[k][1] / sum(hours[k].values()) < 0.8 for k in top):
        status = "UNCLEAR"
    elif (top["summer"][0], top["winter"][0]) == (21, 22):
        status = "CONSISTENT_WITH_FIXED_UTC"
    elif top["summer"][0] == top["winter"][0]:
        status = "SERVER_FOLLOWS_US_DST_NOT_FIXED_UTC"
    else:
        status = "NOT_CONSISTENT_WITH_FIXED_UTC"
    return {"status": status, "first_bar_hour_counts": out}


# --------------------------------------------------------------------------- run

def inside_git(path):
    p = Path(path).resolve()
    return any((q / ".git").exists() for q in (p, *p.parents))


def load_prior(path):
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    if data.get("schema") != SCHEMA or data.get("canonical_format") != CANONICAL:
        raise ValueError("--prior is not a summary in this probe's format")
    need = {"digits", "first_bar", "last_closed_bar", "count", "sha256", "sha256_ohlc"}
    out = {}
    for base, item in data["symbols"].items():
        if item.get("canonical"):
            if not need <= set(item["canonical"]):
                raise ValueError(f"--prior is incomplete for {base}")
            out[base] = item["canonical"]
    if not out:
        raise ValueError("--prior has no usable symbol")
    return out


def probe_symbol(reader, base, args, prior, maxbars, raw_dir, sleep, clock):
    spec = symbol_spec(reader, discover(reader, base, args.symbol.get(base)))
    result = {"spec": spec}
    fetch = (args.first_year, args.tries, args.wait, sleep)
    now = clock()
    pull1, problems, checked_to = fetch_history(reader, spec["name"], now, *fetch)
    result["history_checked_back_to"] = checked_to
    result["request_problems"] = problems
    newest = max((r[0] for r in pull1), default=None)
    closed = [r for r in pull1 if r[0] != newest]  # the newest bar may still be open
    if not closed:
        raise SymbolProblem("ZERO_BARS", "no closed H1 bar was returned", **result)

    digits = spec["digits"]
    raw_dir.mkdir(parents=True, exist_ok=True)
    (raw_dir / f"{base}_H1.csv").write_bytes(dump(closed, digits))
    sleep(args.wait)
    pull2, problems2, _ = fetch_history(reader, spec["name"], clock(), *fetch)
    result["request_problems"] = problems + problems2
    result["measurements"] = measure(base, closed, digits, now)
    result["second_pull"] = compare_pulls(closed, pull2)
    result["canonical"] = canonical_summary(closed, digits)
    result["prior_comparison"] = compare_prior(closed, digits, prior.get(base))
    result["verdict"], result["reasons"] = judge(
        result["measurements"], result["second_pull"], result["prior_comparison"],
        result["request_problems"], maxbars)
    if base == CONTROL:
        result["weekly_open"] = weekly_open(closed)
    return result


def run(module, args, prior, env, sleep=time.sleep, clock=time.time):
    """Returns (summary or None, exit kind, message)."""
    reader = None
    stamp = dt.datetime.fromtimestamp(clock(), dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    summary = {
        "schema": SCHEMA, "canonical_format": CANONICAL, "run_utc": stamp, "environment": env,
        "status": "PARTIAL", "orders": "none; the probe has no such code path",
        "thresholds_not_owner_approved": {
            "min_span_days": MIN_SPAN_DAYS, "hole_ratio_inconclusive": HOLE_INCONCLUSIVE,
            "hole_ratio_fail": HOLE_FAIL, "zero_volume_ratio_inconclusive": ZERO_VOLUME_INCONCLUSIVE,
            "max_missing_weekday_run": MAX_MISSING_WEEKDAY_RUN,
            "max_last_bar_age_days": MAX_LAST_BAR_AGE_DAYS},
        "symbols": {},
    }
    try:
        reader = DemoReader(module, args.terminal)
        acc = reader.account
        if "exness" not in f"{acc.server} {acc.company}".lower():
            raise Stop("WRONG_BROKER", f"terminal is on server {acc.server!r}, not Exness; use --terminal")
        term, err = reader.read("terminal_info")
        if term is None:
            raise Stop("TERMINAL_UNAVAILABLE", f"terminal_info failed: {err}")
        if not term.connected:
            raise Stop("NOT_LOGGED_IN", "the terminal is not connected to the trade server")
        version, _ = reader.read("version")
        summary["terminal"] = {"build": term.build, "version": list(version or []), "maxbars": term.maxbars,
                               "package": str(getattr(module, "__version__", "unknown"))}
        summary["account"] = {"login": mask(acc.login), "server": acc.server, "company": acc.company,
                              "currency": acc.currency, "trade_mode": "DEMO"}
        raw_dir = Path(args.raw_dir) / f"{env['kind']}-{stamp}"
        for base in BASES:
            print(f"{base}: reading ...", flush=True)
            try:
                item = probe_symbol(reader, base, args, prior, term.maxbars, raw_dir, sleep, clock)
            except SymbolProblem as e:
                verdict = "INCONCLUSIVE" if e.kind == "INCONCLUSIVE" or e.facts.get("request_problems") else "FAIL"
                item = {**e.facts, "verdict": verdict, "problem": e.kind, "reasons": [str(e)]}
            summary["symbols"][base] = item
            print(reader.scrub(f"{base}: {item['verdict']} {'; '.join(item['reasons'])}"), flush=True)
        control = summary["symbols"][CONTROL]
        summary["server_time"] = {
            "live": live_offset(reader, control["spec"]["name"], sleep, clock) if "spec" in control
            else {"status": "NOT_MEASURED", "reason": "control symbol missing"},
            "weekly_open": control.pop("weekly_open", {"status": "UNCLEAR"}),
            "note": "all times in this file are the terminal's epoch printed as UTC, not converted"}
        items = summary["symbols"].values()
        kinds = {i.get("problem") or i["verdict"] for i in items}
        kind = next(k for k in ("SYMBOL_NOT_FOUND", "ZERO_BARS", "FAIL", "INCONCLUSIVE", "PASS") if k in kinds)
        if not any(i.get("problem") or i.get("request_problems") for i in items):
            summary["status"] = "COMPLETE"
        message = "all symbols PASS" if kind == "PASS" else f"not a pass: {kind}"
    except Stop as e:
        kind, message, summary["status"] = e.kind, str(e), "ABORTED"
    except KeyboardInterrupt:
        kind, message, summary["status"] = "INCONCLUSIVE", "interrupted", "ABORTED"
    except Exception as e:  # reported, never swallowed; the partial summary is still written
        kind, message, summary["status"] = "UNEXPECTED", f"{type(e).__name__}: {e}", "ABORTED"
    finally:
        if reader:
            reader.shutdown()
    summary["exit"] = {"kind": kind, "code": EXIT[kind], "message": message}
    if reader is None:
        return None, kind, message
    return json.loads(reader.scrub(json.dumps(summary))), kind, reader.scrub(message)


def parse_args(argv):
    here = Path(__file__).resolve().parent
    p = argparse.ArgumentParser(description="Read-only MT5 H1 history probe (Exness demo only)")
    p.add_argument("--terminal", help="full path to terminal64.exe when more than one MT5 is installed")
    p.add_argument("--symbol", action="append", default=[], metavar="BASE=NAME",
                   help="only when the probe reports several candidates, e.g. AAPL=AAPLm")
    p.add_argument("--prior", help="earlier summary JSON to compare with (hashes, no prices)")
    p.add_argument("--raw-dir", default=str(Path.home() / "aiges-raw" / "mt5-history"),
                   help="raw bars; must be outside any git repository")
    p.add_argument("--results-dir", default=str(here / "results"))
    p.add_argument("--first-year", type=int, default=2000)
    p.add_argument("--tries", type=int, default=6)
    p.add_argument("--wait", type=float, default=3.0, help="seconds between repeated requests")
    a = p.parse_args(argv)
    pairs = [s.partition("=") for s in a.symbol]
    if any(b not in BASES or not n for b, _, n in pairs):
        p.error(f"--symbol must be BASE=NAME with BASE in {', '.join(BASES)}")
    a.symbol = {b: n for b, _, n in pairs}
    if a.tries < 3:
        p.error("--tries must be at least 3")
    if inside_git(a.raw_dir):
        p.error("--raw-dir is inside a git repository; raw provider data must stay outside")
    return a


def main(argv=None):
    args = parse_args(argv)
    try:
        prior = load_prior(args.prior) if args.prior else {}
    except (OSError, ValueError, KeyError, AttributeError) as e:
        print(f"USAGE: cannot use --prior: {e}", file=sys.stderr)
        return EXIT["USAGE"]
    try:
        import MetaTrader5 as mt5
    except ImportError as e:
        print(f"PACKAGE_MISSING: {e}. The package only has Windows wheels; "
              "run: python -m pip install MetaTrader5", file=sys.stderr)
        return EXIT["PACKAGE_MISSING"]
    env = detect_environment()
    summary, kind, message = run(mt5, args, prior, env)
    if summary:
        out = Path(args.results_dir)
        out.mkdir(parents=True, exist_ok=True)
        path = out / f"{env['kind']}-{summary['run_utc']}.json"
        path.write_text(json.dumps(summary, indent=1, allow_nan=False) + "\n", encoding="utf-8")
        print(f"summary: {path}")
    print(f"{kind}: {message}", file=sys.stdout if kind == "PASS" else sys.stderr)
    return EXIT[kind]


if __name__ == "__main__":
    sys.exit(main())
