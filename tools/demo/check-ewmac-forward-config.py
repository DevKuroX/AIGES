#!/usr/bin/env python3
"""Check P0B-19 config files against the locked preregistration (K-49).

Fails if any instrument-spec value or pinned config reference differs from
docs/research/preregistration/ewmac-16-64-v1.toml, or if the config does not
match the version/status accepted by the P0B-05 forward loader.
"""

import argparse
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ewmac_forward_util import (  # noqa: E402
    EXPECTED_PAIRS,
    config_sha256,
    load_toml,
)

INSTRUMENT_FIELDS = [
    "canonical_instrument",
    "base_currency",
    "quote_currency",
    "contract_size",
    "tick_size",
    "lot_min",
    "lot_step",
    "margin_requirement_rate",
]

RUN_KEYS = {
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
    "accounts",
}
ACCOUNT_KEYS = {"account_id", "account_currency", "equity", "margin_used"}
INSTRUMENT_KEYS = set(INSTRUMENT_FIELDS)


def is_sha256(text: str) -> bool:
    return bool(re.fullmatch(r"[0-9a-f]{64}", text or ""))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    default_root = Path(__file__).resolve().parents[2]
    parser.add_argument("--config-dir", default=str(default_root / "config"))
    parser.add_argument(
        "--prereg",
        default=str(
            default_root / "docs/research/preregistration/ewmac-16-64-v1.toml"
        ),
    )
    parser.add_argument("--repo-root", default=str(default_root))
    args = parser.parse_args()

    config_dir = Path(args.config_dir)
    repo_root = Path(args.repo_root)
    prereg_path = Path(args.prereg)
    errors: list[str] = []
    warnings: list[str] = []

    if not prereg_path.is_file():
        print(f"PREREG_MISSING: {prereg_path}", file=sys.stderr)
        return 2
    try:
        prereg = load_toml(prereg_path)
    except SystemExit:
        return 1

    if prereg.get("schema_version") != "preregistration-v1":
        errors.append("prereg schema_version is not preregistration-v1")

    # --- Instrument specs: every field must equal the preregistration exactly.
    inst_path = config_dir / "instrument_specs.exness_fx_major_v0_1.toml"
    if not inst_path.is_file():
        print(f"CONFIG_CHECK_FAILED: missing {inst_path}", file=sys.stderr)
        return 1
    try:
        inst = load_toml(inst_path)
    except SystemExit:
        return 1
    if set(inst) - {"version", "status", "instruments"}:
        errors.append(
            f"instrument specs has unknown keys: {sorted(set(inst) - {'version', 'status', 'instruments'})}"
        )
    if inst.get("version") != "instrument-specs-exness-fx-major-v0.1":
        errors.append(
            "instrument specs version must be 'instrument-specs-exness-fx-major-v0.1'"
        )
    if inst.get("status") != "preregistered_forward_v1":
        errors.append("instrument specs status must be 'preregistered_forward_v1'")

    prereg_specs = prereg.get("universe", {}).get("instrument_specs", [])
    if len(prereg_specs) != 7:
        errors.append(f"preregistration has {len(prereg_specs)} instrument_specs, expected 7")
    prereg_by_symbol = {s["canonical_instrument"]: s for s in prereg_specs}
    if prereg.get("universe", {}).get("instruments") != EXPECTED_PAIRS:
        errors.append("preregistration universe.instruments is not the expected 7 pairs")
    config_items = inst.get("instruments", [])
    config_by_symbol = {}
    for idx, item in enumerate(config_items):
        if not isinstance(item, dict):
            errors.append(f"instrument[{idx}] is not a table")
            continue
        extra = set(item) - INSTRUMENT_KEYS
        if extra:
            errors.append(f"instrument[{idx}] has unknown keys: {sorted(extra)}")
        symbol = item.get("canonical_instrument")
        if not isinstance(symbol, str) or not symbol:
            errors.append(f"instrument[{idx}] missing canonical_instrument")
            continue
        if symbol in config_by_symbol:
            errors.append(f"duplicate instrument in config: {symbol}")
        config_by_symbol[symbol] = item
    if list(config_by_symbol) != EXPECTED_PAIRS:
        errors.append(
            f"instrument order/list differs from preregistration: {list(config_by_symbol)}"
        )
    for symbol, expected in prereg_by_symbol.items():
        actual = config_by_symbol.get(symbol)
        if actual is None:
            errors.append(f"instrument {symbol} missing from config")
            continue
        for field in INSTRUMENT_FIELDS:
            if field not in actual:
                errors.append(f"instrument {symbol}: missing field '{field}'")
            elif not isinstance(actual[field], str):
                errors.append(f"instrument {symbol}.{field}: must be a string")
            elif actual[field] != expected.get(field):
                errors.append(
                    f"instrument {symbol}.{field}: config '{actual[field]}' != "
                    f"preregistration '{expected.get(field)}'"
                )

    # --- Run configs: versions, paths, hashes, calendar, accounts.
    prereg_configs = prereg.get("configs", {})
    prereg_calendar = prereg.get("calendar", {})
    expected_accounts = {
        "hypo-usd-100k": "100000",
        "hypo-usd-25k": "25000",
    }

    for filename, expected_swap in (
        ("ewmac_forward_swap_full.toml", "full"),
        ("ewmac_forward_swap_zero.toml", "zero"),
    ):
        path = config_dir / filename
        if not path.is_file():
            errors.append(f"missing {path}")
            continue
        try:
            cfg = load_toml(path)
        except SystemExit:
            continue
        if set(cfg) - RUN_KEYS:
            errors.append(f"{filename}: unknown keys {sorted(set(cfg) - RUN_KEYS)}")
        if cfg.get("version") != "ewmac-run-config-v1":
            errors.append(f"{filename}: version must be 'ewmac-run-config-v1'")
        if cfg.get("status") != "preregistered_forward_v1":
            errors.append(f"{filename}: status must be 'preregistered_forward_v1'")
        if cfg.get("data_purpose") != "forward":
            errors.append(f"{filename}: data_purpose must be 'forward'")
        if cfg.get("swap_mode") != expected_swap:
            errors.append(f"{filename}: swap_mode must be '{expected_swap}'")

        # Calendar v0.4.
        if cfg.get("calendar_path") != "config/venue_calendar.exness_v0_4.toml":
            errors.append(f"{filename}: calendar_path must be the v0.4 calendar")
        cal_file = repo_root / "config/venue_calendar.exness_v0_4.toml"
        if not cal_file.is_file():
            errors.append("missing config/venue_calendar.exness_v0_4.toml")
        else:
            cal_cfg = load_toml(cal_file)
            if cal_cfg.get("version") != prereg_calendar.get("version"):
                errors.append(
                    f"calendar version {cal_cfg.get('version')} != preregistration "
                    f"{prereg_calendar.get('version')}"
                )
            prereg_cal_sha = prereg_calendar.get("sha256", "")
            cal_sha = config_sha256(cal_file.read_text(encoding="utf-8"))
            if is_sha256(prereg_cal_sha):
                if cal_sha != prereg_cal_sha:
                    errors.append(
                        f"calendar canonical sha256 {cal_sha} != preregistration "
                        f"{prereg_cal_sha}"
                    )
            elif prereg_cal_sha == "PENDING_P0A_25_MERGE":
                warning = (
                    "preregistration [calendar].sha256 is PENDING_P0A_25_MERGE "
                    f"(calendar file canonical sha256 is {cal_sha}); forward gate "
                    "remains fail-closed until P0A-25 is merged and the hash is locked"
                )
                if warning not in warnings:
                    warnings.append(warning)
            else:
                errors.append(f"preregistration calendar sha256 is invalid: {prereg_cal_sha!r}")

        for cfg_key, prereg_key in (
            ("forecast_config_path", "forecast_combination"),
            ("cost_model_path", "cost_model"),
            ("master_rules_path", "master_rules"),
            ("gap_profile_path", "gap_profile"),
        ):
            expected = prereg_configs.get(prereg_key, {})
            if cfg.get(cfg_key) != expected.get("path"):
                errors.append(
                    f"{filename}: {cfg_key} '{cfg.get(cfg_key)}' != preregistration "
                    f"'{expected.get('path')}'"
                )
                continue
            ref_path = repo_root / expected["path"]
            if not ref_path.is_file():
                errors.append(f"referenced config missing: {expected['path']}")
                continue
            ref_cfg = load_toml(ref_path)
            if ref_cfg.get("version") != expected.get("version"):
                errors.append(
                    f"{expected['path']}: version '{ref_cfg.get('version')}' != "
                    f"preregistration '{expected.get('version')}'"
                )
            ref_sha = config_sha256(ref_path.read_text(encoding="utf-8"))
            if ref_sha != expected.get("sha256"):
                errors.append(
                    f"{expected['path']}: canonical sha256 {ref_sha} != "
                    f"preregistration {expected.get('sha256')}"
                )
            if prereg_key == "gap_profile":
                for field in ("status", "data_cutoff", "valid_from", "valid_to", "recorded_at"):
                    if ref_cfg.get(field) != expected.get(field):
                        errors.append(
                            f"{expected['path']}.{field} '{ref_cfg.get(field)}' != "
                            f"preregistration '{expected.get(field)}'"
                        )
                cutoff = ref_cfg.get("data_cutoff")
                forward_start = prereg.get("periods", {}).get("forward_start")
                if cutoff and forward_start and cutoff >= forward_start:
                    errors.append(
                        f"gap_profile data_cutoff {cutoff} must be before forward_start {forward_start}"
                    )

        if cfg.get("instrument_config_path") != (
            "config/instrument_specs.exness_fx_major_v0_1.toml"
        ):
            errors.append(
                f"{filename}: instrument_config_path must point to the new v0.1 config"
            )

        accounts = cfg.get("accounts", [])
        if not isinstance(accounts, list) or len(accounts) != 2:
            errors.append(f"{filename}: expected exactly 2 hypothetical accounts")
        else:
            seen_ids = set()
            for idx, acct in enumerate(accounts):
                if not isinstance(acct, dict):
                    errors.append(f"{filename} accounts[{idx}] is not a table")
                    continue
                extra = set(acct) - ACCOUNT_KEYS
                if extra:
                    errors.append(f"{filename} accounts[{idx}] unknown keys: {sorted(extra)}")
                account_id = acct.get("account_id")
                if not isinstance(account_id, str) or account_id not in expected_accounts:
                    errors.append(
                        f"{filename} accounts[{idx}]: account_id must be one of "
                        f"{sorted(expected_accounts)}"
                    )
                    continue
                if account_id in seen_ids:
                    errors.append(f"{filename}: duplicate account_id {account_id}")
                seen_ids.add(account_id)
                if any(ch.isdigit() for ch in account_id) and sum(
                    ch.isdigit() for ch in account_id
                ) >= 6:
                    errors.append(f"{filename}: account_id {account_id} looks like a real account number")
                if acct.get("account_currency") != "USD":
                    errors.append(f"{filename} {account_id}: account_currency must be USD")
                if acct.get("equity") != expected_accounts[account_id]:
                    errors.append(
                        f"{filename} {account_id}: equity must be "
                        f"'{expected_accounts[account_id]}'"
                    )
                if acct.get("margin_used") != "0":
                    errors.append(f"{filename} {account_id}: margin_used must be '0'")
            if seen_ids != set(expected_accounts):
                errors.append(
                    f"{filename}: accounts must be exactly {sorted(expected_accounts)}"
                )

    for warning in warnings:
        print(f"CONFIG_WARNING: {warning}", file=sys.stderr)
    if errors:
        for error in errors:
            print(f"CONFIG_ERROR: {error}", file=sys.stderr)
        print(f"CONFIG_CHECK_FAILED errors={len(errors)}", file=sys.stderr)
        return 1
    print("CONFIG_CHECK_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
