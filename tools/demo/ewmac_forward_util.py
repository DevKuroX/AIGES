#!/usr/bin/env python3
"""Small helpers for tools/demo/ewmac-forward.sh (P0B-19).

Subcommands:
  end-utc         Last trading day D whose decision time (D 00:00 UTC) has been reached.
  backfill-to     Last completed H1 bar end timestamp (UTC).
  check-h1        Verify last H1 bid and ask bar of each pair ends at/after end-utc.
  validate-config Basic structural validation of the three P0B-19 config files.
  counts          Print decision/account-decision/run/trial counts as JSON.
  summary         Print the honest replay/forward/ABSTAIN/REJECT summary.
"""

import argparse
import hashlib
import json
import sqlite3
import sys
import tomllib
from datetime import date, datetime, time, timedelta, timezone
from pathlib import Path

EXPECTED_PAIRS = [
    "EURUSD",
    "GBPUSD",
    "USDJPY",
    "AUDUSD",
    "USDCAD",
    "USDCHF",
    "NZDUSD",
]


def fail(message: str, code: int = 1) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(code)


def parse_utc(raw: str) -> datetime:
    try:
        value = datetime.fromisoformat(raw.replace("Z", "+00:00"))
    except ValueError as exc:
        fail(f"invalid UTC timestamp '{raw}': {exc}")
    if value.tzinfo is None:
        fail(f"timestamp '{raw}' has no timezone")
    return value.astimezone(timezone.utc)


def canonical_config_text(content: str) -> str:
    lf = content.replace("\r\n", "\n").replace("\r", "\n")
    return lf.rstrip() + "\n"


def config_sha256(content: str) -> str:
    return hashlib.sha256(canonical_config_text(content).encode("utf-8")).hexdigest()


def load_toml(path: Path) -> dict:
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        fail(f"cannot read '{path}': {exc}")
    try:
        return tomllib.loads(raw)
    except tomllib.TOMLDecodeError as exc:
        fail(f"invalid TOML '{path}': {exc}")


def is_trading_day(calendar: dict, instrument: str, day: date) -> bool:
    if day.weekday() > 4:  # Sat/Sun
        return False
    for closure in calendar.get("closure", []):
        instruments = closure.get("instruments", [])
        if instrument in instruments and closure.get("kind") == "full_day":
            if closure.get("date") == day.isoformat():
                return False
    weekday_label = ["Mon", "Tue", "Wed", "Thu", "Fri"][day.weekday()]
    matched_regular = False
    for entry in calendar.get("regular_week", []):
        instruments = entry.get("instruments", [])
        if instrument not in instruments:
            continue
        valid_from = date.fromisoformat(entry["valid_from"])
        valid_to_raw = entry.get("valid_to")
        valid_to = date.fromisoformat(valid_to_raw) if valid_to_raw else date.max
        if valid_from <= day <= valid_to:
            matched_regular = True
            sessions = entry.get("sessions", [])
            if any(s.get("weekday") == weekday_label for s in sessions):
                return True
    if matched_regular:
        return False
    return True


def last_completed_trading_day(calendar: dict, instrument: str, now: datetime) -> date:
    # The decision of day D is made at D 00:00 UTC from the previous trading day's
    # bars (P-05), so day D is available as soon as D 00:00 UTC has been reached.
    day = now.date()
    for _ in range(40):
        if is_trading_day(calendar, instrument, day):
            return day
        day -= timedelta(days=1)
    fail(f"cannot find a trading day with 00:00 UTC decision time at or before {now.isoformat()}")


def cmd_end_utc(args: argparse.Namespace) -> None:
    cal_path = Path(args.calendar)
    calendar = load_toml(cal_path)
    version = calendar.get("version")
    if version != "exness_calendar_v0.4":
        fail(f"calendar version must be exness_calendar_v0.4, got {version!r}")
    instrument = args.instrument.upper()
    now = parse_utc(args.now) if args.now else datetime.now(timezone.utc)
    day = last_completed_trading_day(calendar, instrument, now)
    valid_from = date.fromisoformat(calendar["valid_from"])
    valid_to = date.fromisoformat(calendar["valid_to"])
    if not (valid_from <= day <= valid_to):
        fail(
            f"trading day {day} is outside calendar validity "
            f"{valid_from}..={valid_to}"
        )
    end_dt = datetime.combine(day, time(0, 0, 0), tzinfo=timezone.utc)
    if end_dt > now:
        fail(f"computed end-utc {end_dt.isoformat()} is in the future")
    print(end_dt.strftime("%Y-%m-%dT%H:%M:%SZ"))


def cmd_check_h1(args: argparse.Namespace) -> None:
    conn = open_db(Path(args.db))
    end_utc = parse_utc(args.end_utc)
    pairs = [p.upper() for p in (args.pairs or EXPECTED_PAIRS)]
    failures: list[tuple[str, str, datetime | None]] = []
    for sym in pairs:
        for basis in ("bid", "ask"):
            row = conn.execute(
                "SELECT period_end FROM intraday_bars_current "
                "WHERE symbol = ? AND provider_id = 'exness' AND timeframe = 'H1' "
                "AND price_basis = ? ORDER BY period_end DESC LIMIT 1",
                (sym, basis),
            ).fetchone()
            if row is None:
                failures.append((sym, basis, None))
                continue
            last = parse_utc(row["period_end"])
            if last < end_utc:
                failures.append((sym, basis, last))
    if failures:
        end_txt = end_utc.strftime("%Y-%m-%dT%H:%M:%SZ")
        for sym, basis, last in failures:
            if last is None:
                print(f"ERROR: {sym} has no H1 {basis} bar", file=sys.stderr)
            else:
                print(
                    f"ERROR: {sym} last H1 {basis} bar ends at "
                    f"{last.strftime('%Y-%m-%dT%H:%M:%SZ')}, before end-utc {end_txt}",
                    file=sys.stderr,
                )
        print(
            "ERROR: H1 data is not up to end-utc; run 'ambil --data-asli' again "
            "to fetch the missing hours",
            file=sys.stderr,
        )
        raise SystemExit(1)
    print("H1_FRESH_OK")


def cmd_backfill_to(args: argparse.Namespace) -> None:
    now = parse_utc(args.now) if args.now else datetime.now(timezone.utc)
    # A bar whose close is at the current hour boundary has completed.
    to_dt = now.replace(minute=0, second=0, microsecond=0)
    if to_dt > now:
        fail(f"computed backfill-to {to_dt.isoformat()} is in the future")
    print(to_dt.strftime("%Y-%m-%dT%H:%M:%SZ"))


def require_fields(obj: dict, fields: list[str], where: str, errors: list[str]) -> None:
    for field in fields:
        if field not in obj or obj[field] in ("", None):
            errors.append(f"{where}: missing required field '{field}'")


def validate_config_dir(config_dir: Path, repo_root: Path) -> list[str]:
    errors: list[str] = []
    inst_path = config_dir / "instrument_specs.exness_fx_major_v0_1.toml"
    full_path = config_dir / "ewmac_forward_swap_full.toml"
    zero_path = config_dir / "ewmac_forward_swap_zero.toml"
    for path in (inst_path, full_path, zero_path):
        if not path.is_file():
            errors.append(f"missing config file: {path}")
    if errors:
        return errors

    try:
        inst = load_toml(inst_path)
    except SystemExit:
        return [f"invalid TOML: {inst_path}"]
    if inst.get("version") != "instrument-specs-exness-fx-major-v0.1":
        errors.append(
            "instrument specs version must be 'instrument-specs-exness-fx-major-v0.1'"
        )
    if inst.get("status") != "preregistered_forward_v1":
        errors.append("instrument specs status must be 'preregistered_forward_v1'")
    items = inst.get("instruments", [])
    if not isinstance(items, list) or not items:
        errors.append("instrument specs 'instruments' must not be empty")
    else:
        seen = set()
        for idx, item in enumerate(items):
            where = f"instrument[{idx}]"
            require_fields(
                item,
                [
                    "canonical_instrument",
                    "base_currency",
                    "quote_currency",
                    "contract_size",
                    "tick_size",
                    "lot_min",
                    "lot_step",
                    "margin_requirement_rate",
                ],
                where,
                errors,
            )
            symbol = item.get("canonical_instrument")
            if symbol:
                if symbol != symbol.upper():
                    errors.append(f"{where}: canonical_instrument must be uppercase")
                if symbol in seen:
                    errors.append(f"{where}: duplicate instrument {symbol}")
                seen.add(symbol)
        if [i.get("canonical_instrument") for i in items] != EXPECTED_PAIRS:
            errors.append(
                "instrument specs must list exactly the 7 preregistered pairs in order"
            )

    for path, expected_swap in ((full_path, "full"), (zero_path, "zero")):
        try:
            cfg = load_toml(path)
        except SystemExit:
            errors.append(f"invalid TOML: {path}")
            continue
        where = path.name
        require_fields(
            cfg,
            [
                "version",
                "status",
                "data_purpose",
                "swap_mode",
                "calendar_path",
                "forecast_config_path",
                "cost_model_path",
                "master_rules_path",
                "gap_profile_path",
                "instrument_config_path",
            ],
            where,
            errors,
        )
        if cfg.get("version") != "ewmac-run-config-v1":
            errors.append(f"{where}: version must be 'ewmac-run-config-v1'")
        if cfg.get("status") != "preregistered_forward_v1":
            errors.append(f"{where}: status must be 'preregistered_forward_v1'")
        if cfg.get("data_purpose") != "forward":
            errors.append(f"{where}: data_purpose must be 'forward'")
        if cfg.get("swap_mode") != expected_swap:
            errors.append(f"{where}: swap_mode must be '{expected_swap}'")
        for key in (
            "calendar_path",
            "forecast_config_path",
            "cost_model_path",
            "master_rules_path",
            "gap_profile_path",
            "instrument_config_path",
        ):
            ref = cfg.get(key)
            if isinstance(ref, str) and not (repo_root / ref).is_file():
                errors.append(f"{where}: referenced file not found: {ref}")
        accounts = cfg.get("accounts", [])
        if not isinstance(accounts, list) or len(accounts) != 2:
            errors.append(f"{where}: expected exactly 2 hypothetical accounts")
        else:
            for idx, acct in enumerate(accounts):
                aw = f"{where} accounts[{idx}]"
                require_fields(
                    acct,
                    ["account_id", "account_currency", "equity", "margin_used"],
                    aw,
                    errors,
                )
                account_id = str(acct.get("account_id", ""))
                if not account_id.startswith("hypo-"):
                    errors.append(f"{aw}: account_id must use a clear hypothetical alias")
                if any(ch.isdigit() for ch in account_id) and sum(
                    ch.isdigit() for ch in account_id
                ) >= 6:
                    errors.append(f"{aw}: account_id looks like a real account number")
    return errors


def cmd_validate_config(args: argparse.Namespace) -> None:
    errors = validate_config_dir(Path(args.config_dir), Path(args.repo_root))
    if errors:
        for err in errors:
            print(f"CONFIG_ERROR: {err}", file=sys.stderr)
        raise SystemExit(1)
    print("CONFIG_STRUCTURE_OK")


def open_db(path: Path) -> sqlite3.Connection:
    if not path.is_file():
        fail(f"database not found: {path}")
    try:
        conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
        conn.row_factory = sqlite3.Row
        return conn
    except sqlite3.Error as exc:
        fail(f"cannot open database '{path}': {exc}")


def table_exists(conn: sqlite3.Connection, name: str) -> bool:
    row = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (name,)
    ).fetchone()
    return row is not None


def db_counts(conn: sqlite3.Connection) -> dict:
    out = {}
    for table in (
        "strategy_trials",
        "strategy_runs",
        "strategy_decisions",
        "strategy_account_decisions",
    ):
        if table_exists(conn, table):
            out[table] = conn.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
        else:
            out[table] = 0
    return out


def cmd_counts(args: argparse.Namespace) -> None:
    conn = open_db(Path(args.db))
    print(json.dumps(db_counts(conn), sort_keys=True))


def cmd_summary(args: argparse.Namespace) -> None:
    conn = open_db(Path(args.db))
    counts = db_counts(conn)
    print("=== RINGKASAN DEMO EWMAC FORWARD ===")
    print(f"DB: {args.db}")
    print(
        "Tabel strategi: "
        f"trials={counts['strategy_trials']} runs={counts['strategy_runs']} "
        f"decisions={counts['strategy_decisions']} "
        f"account_decisions={counts['strategy_account_decisions']}"
    )
    if not table_exists(conn, "strategy_decisions"):
        print("Belum ada tabel strategi (DB belum menjalankan EWMAC).")
        print("Ini bukan bukti edge. Nol sinyal adalah hasil yang sah.")
        return

    trial_meta = {}
    if table_exists(conn, "strategy_trials"):
        for row in conn.execute(
            "SELECT trial_hash_sha256, identity_json FROM strategy_trials"
        ):
            try:
                identity = json.loads(row["identity_json"])
            except (TypeError, json.JSONDecodeError):
                identity = {}
            trial_meta[row["trial_hash_sha256"]] = {
                "swap_mode": identity.get("swap_mode", "tidak diketahui"),
                "instrument_config_version": identity.get(
                    "instrument_config_version", "tidak diketahui"
                ),
            }

    role_counts: dict[str, int] = {}
    decision_counts: dict[str, int] = {}
    abstain_counts: dict[str, int] = {}
    for row in conn.execute(
        "SELECT decision, reason, data_origin, payload_json FROM strategy_decisions"
    ):
        decision = row["decision"]
        decision_counts[decision] = decision_counts.get(decision, 0) + 1
        if decision.startswith("ABSTAIN"):
            reason = row["reason"] or "(tanpa alasan)"
            abstain_counts[reason] = abstain_counts.get(reason, 0) + 1
        try:
            payload = json.loads(row["payload_json"])
        except (TypeError, json.JSONDecodeError):
            payload = {}
        role = payload.get("activation_role")
        if role:
            role_key = role
        elif row["data_origin"] == "synthetic_fixture":
            role_key = "synthetic_fixture"
        else:
            role_key = "tanpa_label"
        role_counts[role_key] = role_counts.get(role_key, 0) + 1

    print("\nKeputusan unik (replay dan forward dipisah):")
    for role in sorted(role_counts):
        print(f"  - {role}: {role_counts[role]}")
    print("\nJumlah per keputusan:")
    for decision in sorted(decision_counts):
        print(f"  - {decision}: {decision_counts[decision]}")
    print("\nAlasan ABSTAIN:")
    if abstain_counts:
        for reason in sorted(abstain_counts):
            print(f"  - {reason}: {abstain_counts[reason]}")
    else:
        print("  - (tidak ada ABSTAIN)")

    acct_by_trial: dict[str, dict[str, int]] = {}
    acct_reasons: dict[tuple[str, str], int] = {}
    if table_exists(conn, "strategy_account_decisions"):
        for row in conn.execute(
            "SELECT trial_hash_sha256, risk_decision, reason_codes_json "
            "FROM strategy_account_decisions"
        ):
            trial = row["trial_hash_sha256"]
            decision = row["risk_decision"]
            bucket = acct_by_trial.setdefault(trial, {})
            bucket[decision] = bucket.get(decision, 0) + 1
            try:
                codes = json.loads(row["reason_codes_json"])
            except (TypeError, json.JSONDecodeError):
                codes = []
            if not isinstance(codes, list):
                codes = []
            for code in codes or ["(tanpa kode)"]:
                key = (decision, str(code))
                acct_reasons[key] = acct_reasons.get(key, 0) + 1

    print("\nKeputusan akun per trial:")
    if not acct_by_trial:
        print("  - (belum ada penilaian akun; replay pra-aktivasi tidak dinilai per akun)")
    full_reject = 0
    for trial_hash, bucket in sorted(acct_by_trial.items()):
        meta = trial_meta.get(trial_hash, {})
        swap = meta.get("swap_mode", "tidak diketahui")
        label = "swap penuh (utama)" if swap == "full" else (
            "swap nol (eksploratif)" if swap == "zero" else "swap tidak diketahui"
        )
        summary = ", ".join(f"{k}={v}" for k, v in sorted(bucket.items()))
        print(f"  - {label} [{trial_hash[:12]}]: {summary}")
        if swap == "full":
            full_reject += bucket.get("REJECT", 0)
    if acct_reasons:
        print("\nAlasan keputusan akun:")
        for (decision, code), count in sorted(acct_reasons.items()):
            print(f"  - {decision} / {code}: {count}")
    print(f"\nREJECT swap penuh: {full_reject}")
    print("\nCatatan: ini adalah demo mekanisme, BUKAN bukti edge atau profit.")
    print("Nol sinyal adalah hasil yang sah.")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p_end = sub.add_parser(
        "end-utc",
        help="last trading day D whose decision time D 00:00 UTC has been reached",
    )
    p_end.add_argument("--calendar", required=True)
    p_end.add_argument("--instrument", required=True)
    p_end.add_argument("--now", help=argparse.SUPPRESS)
    p_end.set_defaults(func=cmd_end_utc)

    p_to = sub.add_parser("backfill-to", help="last completed H1 end timestamp")
    p_to.add_argument("--now", help=argparse.SUPPRESS)
    p_to.set_defaults(func=cmd_backfill_to)

    p_h1 = sub.add_parser(
        "check-h1", help="verify last H1 bid/ask bar of each pair ends >= end-utc"
    )
    p_h1.add_argument("--db", required=True)
    p_h1.add_argument("--end-utc", required=True)
    p_h1.add_argument("--pairs", nargs="+", default=EXPECTED_PAIRS)
    p_h1.set_defaults(func=cmd_check_h1)

    p_val = sub.add_parser("validate-config", help="structural config validation")
    p_val.add_argument("--config-dir", required=True)
    p_val.add_argument("--repo-root", required=True)
    p_val.set_defaults(func=cmd_validate_config)

    p_counts = sub.add_parser("counts", help="strategy table counts as JSON")
    p_counts.add_argument("--db", required=True)
    p_counts.set_defaults(func=cmd_counts)

    p_sum = sub.add_parser("summary", help="honest demo summary")
    p_sum.add_argument("--db", required=True)
    p_sum.set_defaults(func=cmd_summary)
    return parser


def main() -> None:
    parser = build_parser()
    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
