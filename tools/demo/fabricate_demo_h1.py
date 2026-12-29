#!/usr/bin/env python3
"""Seed fabricated H1 bid/ask bars into a fresh demo DB (P0B-19 harness only).

WARNING: every price written by this script is fabricated arithmetic, NOT real
market data. It is used only by tools/demo/test-ewmac-forward.sh on a temporary
database to exercise the real `derive-daily-bars` + `run-ewmac --data-purpose
forward` + `serve-api` code paths without network access. The rows are labeled
`reconstructed_historical` only so the locked forward gate can be exercised in
the harness; they must never be used for research, decisions, or evidence.

Modes:
  minimal   one bid + ask H1 bar per pair ending at --end-utc
  history   synthetic H1 bars for every trading day from calendar valid_from
            through --end-utc (slots with period_end <= now)
"""

import argparse
import json
import sqlite3
import sys
import tomllib
from datetime import date, datetime, time, timedelta, timezone
from decimal import Decimal
from pathlib import Path

PAIRS = ["EURUSD", "GBPUSD", "USDJPY", "AUDUSD", "USDCAD", "USDCHF", "NZDUSD"]
BASE_PRICE = {
    "EURUSD": Decimal("1.10000"),
    "GBPUSD": Decimal("1.27000"),
    "USDJPY": Decimal("150.000"),
    "AUDUSD": Decimal("0.65000"),
    "USDCAD": Decimal("1.36000"),
    "USDCHF": Decimal("0.88000"),
    "NZDUSD": Decimal("0.60000"),
}
TICK = {sym: Decimal("0.00001") for sym in PAIRS}
TICK["USDJPY"] = Decimal("0.001")
RUN_ID = "run-fabricated-h1"
ORIGIN = "reconstructed_historical"


def fail(message: str) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(1)


def ts(value: datetime) -> str:
    return value.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def parse_utc(raw: str) -> datetime:
    value = datetime.fromisoformat(raw.replace("Z", "+00:00"))
    if value.tzinfo is None:
        fail(f"timestamp '{raw}' has no timezone")
    return value.astimezone(timezone.utc)


def dec_text(value: Decimal, sym: str) -> str:
    quantum = TICK[sym]
    return format(value.quantize(quantum), "f")


def is_trading_day(calendar: dict, sym: str, day: date) -> bool:
    if day.weekday() > 4:
        return False
    for closure in calendar.get("closure", []):
        if closure.get("kind") != "full_day":
            continue
        if closure.get("date") != day.isoformat():
            continue
        instruments = closure.get("instruments", [])
        if sym in instruments or "*" in instruments:
            return False
    return True


def sunday_slots_for_monday(calendar: dict, sym: str, day: date) -> list[datetime]:
    sun = day - timedelta(days=1)
    for entry in calendar.get("regular_week", []):
        if sym not in entry.get("instruments", []):
            continue
        valid_from = date.fromisoformat(entry["valid_from"])
        valid_to_raw = entry.get("valid_to")
        valid_to = date.fromisoformat(valid_to_raw) if valid_to_raw else date.max
        if not (valid_from <= day <= valid_to):
            continue
        for session in entry.get("sessions", []):
            if session.get("weekday") == "Sun":
                open_hour = int(str(session.get("open_utc", "22:00:00")).split(":")[0])
                return [
                    datetime.combine(sun, time(h, 0), tzinfo=timezone.utc)
                    for h in range(open_hour, 24)
                ]
    return [
        datetime.combine(sun, time(22, 0), tzinfo=timezone.utc),
        datetime.combine(sun, time(23, 0), tzinfo=timezone.utc),
    ]


def slots_for_trading_day(calendar: dict, sym: str, day: date) -> list[datetime]:
    """Hourly H1 slots for one trading day, aligned with calendar v0.4 sessions."""
    out: list[datetime] = []
    wd = day.weekday()
    if wd == 0:  # Monday: Sunday late bars merge into Monday
        out.extend(sunday_slots_for_monday(calendar, sym, day))
        hours = range(0, 24)
    elif wd in (1, 2, 3):
        hours = range(0, 24)
    elif wd == 4:
        hours = range(0, 22)
    else:
        hours = range(0)
    for h in hours:
        out.append(datetime.combine(day, time(h, 0), tzinfo=timezone.utc))
    return out


def make_bars(sym: str, slot: datetime, idx: int) -> list[tuple]:
    tick = TICK[sym]
    phase = idx % 80
    step = phase if phase < 40 else 80 - phase
    close = BASE_PRICE[sym] + tick * Decimal(step) * Decimal(120)
    half_spread = tick * Decimal(5)
    high = close + tick * Decimal(10)
    low = close - tick * Decimal(10)
    start = slot
    end = slot + timedelta(hours=1)
    start_txt, end_txt = ts(start), ts(end)
    rows = []
    for basis, shift in (("bid", -half_spread), ("ask", half_spread)):
        rows.append(
            (
                sym,
                basis,
                start_txt,
                end_txt,
                dec_text(close + shift, sym),
                dec_text(high + shift, sym),
                dec_text(low + shift, sym),
                dec_text(close + shift, sym),
            )
        )
    return rows


def seed(db: Path, calendar_path: Path, end_utc: datetime, now: datetime, mode: str, short_pair: str | None) -> None:
    if not db.is_file():
        fail(f"database not found: {db}")
    calendar = tomllib.loads(calendar_path.read_text(encoding="utf-8"))
    valid_from = date.fromisoformat(calendar["valid_from"])
    valid_to = date.fromisoformat(calendar["valid_to"])

    conn = sqlite3.connect(db)
    conn.execute("PRAGMA foreign_keys = ON")
    try:
        with conn:
            conn.execute("INSERT OR IGNORE INTO venues (venue_id) VALUES ('EXNESS')")
            conn.execute("INSERT OR IGNORE INTO providers (provider_id) VALUES ('exness')")
            conn.execute(
                "INSERT INTO ingestion_runs "
                "(run_id, pipeline_version, origin_class, started_at, artifact_count, "
                "canonical_digest_sha256, limitations_json) VALUES (?,?,?,?,?,?,?)",
                (
                    RUN_ID,
                    "fabricated-harness",
                    ORIGIN,
                    ts(now),
                    len(PAIRS),
                    "",
                    json.dumps(
                        [
                            "fabricated synthetic prices for P0B-19 harness only; NOT real market data"
                        ]
                    ),
                ),
            )
            insert_bar = (
                "INSERT INTO intraday_bars "
                "(listing_id, canonical_instrument_id, provider_id, venue_id, symbol, timeframe, "
                "period_start, period_end, price_basis, open, high, low, close, volume, "
                "volume_kind, availability, availability_note, data_quality, raw_run_id, "
                "raw_artifact_id, event_time, source_published_at, received_at, available_at, "
                "source_time_raw, recorded_at, source_product) "
                "VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
            )
            for sym in PAIRS:
                lid = f"exness:EXNESS_OTC:{sym}:SPOT"
                cid = f"forex:{sym}"
                conn.execute(
                    "INSERT OR IGNORE INTO canonical_instruments "
                    "(canonical_instrument_id, market_class, underlying, isin, external_ids_json) "
                    "VALUES (?,?,?,?,?)",
                    (cid, "forex", None, None, "[]"),
                )
                conn.execute(
                    "INSERT OR IGNORE INTO listings "
                    "(listing_id, canonical_instrument_id, venue_id, provider_id, symbol, "
                    "venue_segment, price_currency, settlement_currency, contract_type, "
                    "source_product) VALUES (?,?,?,?,?,?,?,?,?,?)",
                    (lid, cid, "EXNESS", "exness", sym, "", "USD", "USD", "cfd", "bars_h1"),
                )
                artifact_id = f"art-fabricated-{sym}"
                conn.execute(
                    "INSERT INTO raw_artifacts "
                    "(artifact_id, run_id, provider, source_product, file_name, file_size_bytes, "
                    "sha256_hex, origin_class, schema_version, received_at, limitations_json) "
                    "VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                    (
                        artifact_id,
                        RUN_ID,
                        "exness",
                        "bars_h1",
                        f"fabricated_{sym}.json",
                        2,
                        "0" * 64,
                        ORIGIN,
                        "1",
                        ts(now),
                        json.dumps(
                            [
                                "fabricated synthetic prices for P0B-19 harness only; NOT real market data"
                            ]
                        ),
                    ),
                )

                bars: list[tuple] = []
                if mode == "minimal":
                    end = end_utc
                    if short_pair and sym == short_pair.upper():
                        end = end_utc - timedelta(hours=1)
                    slot = end - timedelta(hours=1)
                    for _, basis, start_txt, end_txt, o, h, l, c in make_bars(sym, slot, 0):
                        bars.append(
                            (
                                lid, cid, "exness", "EXNESS", sym, "H1",
                                start_txt, end_txt, basis, o, h, l, c,
                                "10", "tick", None, None, "FRESH",
                                RUN_ID, artifact_id,
                                start_txt, None, end_txt, end_txt, None, ts(now), "bars_h1",
                            )
                        )
                else:
                    day = valid_from
                    idx = 0
                    while day <= end_utc.date():
                        if day > valid_to:
                            break
                        if is_trading_day(calendar, sym, day):
                            for slot in slots_for_trading_day(calendar, sym, day):
                                end = slot + timedelta(hours=1)
                                if end > now:
                                    continue
                                if short_pair and sym == short_pair.upper() and end == end_utc:
                                    continue
                                for _, basis, start_txt, end_txt, o, h, l, c in make_bars(
                                    sym, slot, idx
                                ):
                                    bars.append(
                                        (
                                            lid, cid, "exness", "EXNESS", sym, "H1",
                                            start_txt, end_txt, basis, o, h, l, c,
                                            "10", "tick", None, None, "FRESH",
                                            RUN_ID, artifact_id,
                                            start_txt, None, end_txt, end_txt, None,
                                            ts(now), "bars_h1",
                                        )
                                    )
                            idx += 1
                        day += timedelta(days=1)
                conn.executemany(insert_bar, bars)
    finally:
        conn.close()
    print(f"FABRICATED_H1_OK mode={mode} pairs={len(PAIRS)} db={db}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--db", required=True)
    parser.add_argument("--calendar", required=True)
    parser.add_argument("--end-utc", required=True)
    parser.add_argument("--mode", choices=["minimal", "history"], default="minimal")
    parser.add_argument("--short-pair")
    parser.add_argument("--now", help=argparse.SUPPRESS)
    args = parser.parse_args()
    now = parse_utc(args.now) if args.now else datetime.now(timezone.utc)
    seed(
        Path(args.db),
        Path(args.calendar),
        parse_utc(args.end_utc),
        now,
        args.mode,
        args.short_pair,
    )


if __name__ == "__main__":
    main()
