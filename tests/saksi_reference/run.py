"""Compute expected results for every synthetic scenario from the raw fixtures.

Usage (from this folder):  python3 run.py
Writes fixtures/<id>.json (raw input), expected/<id>.json (reference output) and
EXPECTED.md (summary table). Exit code 1 if the reference self-check fails.
"""

from __future__ import annotations

import json
import pathlib
import sys
from decimal import Decimal

import ref_core
import ref_market
import ref_risk
import scenarios
from ref_core import D, iso, ts

HERE = pathlib.Path(__file__).parent


def _dump(obj) -> str:
    def enc(o):
        if isinstance(o, Decimal):
            return str(o)
        raise TypeError(type(o))
    return json.dumps(obj, indent=2, ensure_ascii=False, default=enc) + "\n"


def execution_and_quality() -> dict:
    out = {}
    for sc in scenarios.execution() + scenarios.quality() + scenarios.v12() + scenarios.v13():
        try:
            out[sc["id"]] = ref_core.simulate(sc).as_dict()
        except ref_core.Undecided as e:
            out[sc["id"]] = {"status": "UNDECIDED", "question": str(e)}
        (HERE / "fixtures" / f"{sc['id']}.json").write_text(_dump(sc))
    return out


def portfolio() -> dict:
    f = scenarios.portfolio()
    vpp = D("1")  # SYN.A: 100000 * 0.00001 = $1 per point per lot
    out = {}

    p = f["P-01"]
    eq = [(ts(t), D(p["equity_start"]) + p["positions"] * D(p["lots"]) * (bid - p["entry"]) * vpp)
          for t, bid in p["bid_path"]]
    bnd = ref_risk.day_boundaries(eq[0][0], eq[-1][0], p["boundary"]["tz"], p["boundary"]["local_time"])
    out["P-01"] = ref_risk.daily_loss_path(eq, bnd, D(p["soft"]), D(p["hard"]))

    p = f["P-02"]
    eq = [(ts(t), D(e)) for t, e in p["equity_path"]]
    bnd = ref_risk.day_boundaries(eq[0][0], eq[-1][0], p["boundary"]["tz"], p["boundary"]["local_time"])
    res = ref_risk.daily_loss_path(eq, bnd, D(p["soft"]), D(p["hard"]))
    res["boundaries_utc_in_window"] = [iso(b) for b in bnd if eq[0][0] - 86_400_000 <= b <= eq[-1][0]]
    out["P-02"] = res

    p = f["P-03"]
    out["P-03"] = {f"planned_new={x}": ref_risk.capacity_check(
        D(p["equity_start"]), D(p["equity_now"]), D(p["hard"]), [D(v) for v in p["open_forward"]], D(x))
        for x in p["planned_new"]}

    p = f["P-04"]
    out["P-04"] = {"forward_exposure": ref_risk.forward_exposure(p["position"], vpp),
                   "from_entry_would_be": D((p["position"]["entry"] - p["position"]["sl"])) * vpp}

    p = f["P-05"]
    out["P-05"] = ref_risk.effective_leverage_cap(D(p["equity"]), D(p["cap"]), D(p["contract"]), D(p["price"]),
                                                  D(p["requested"]), D("0.01"), D("0.01"),
                                                  D(p["broker_leverage"]), D(p["margin_cap_pct"]))

    p = f["P-06"]
    notional = D(p["contract"]) * D(p["price"])
    allowed = D(p["margin_cap_pct"]) / 100 * D(p["equity"]) * D(p["broker_leverage"]) / notional
    r = ref_risk.apply_cap(D(p["requested"]), allowed, D("0.01"), D("0.01"))
    r["margin_requested"] = D(p["requested"]) * notional / D(p["broker_leverage"])
    out["P-06"] = r

    p = f["P-07"]
    out["P-07"] = ref_risk.cluster_cap(p["open"], p["new"], p["ccy"], p["side"], D(p["cap"]), D("0.01"), D("0.01"))

    out["P-08"] = {"status": "BEHAVIOURAL", "expected": "HALT persists across engine restart until manual activation",
                   "note": "no numeric output; verified against storage in the SAKSI test"}

    p = f["P-09"]
    per_lot = ref_risk.per_lot_planned_risk(p["entry_worst"], p["sl"], "long", p["exit_slip"], vpp,
                                            D(p["commission_per_lot_side"]))
    out["P-09"] = {"per_lot_planned_risk": per_lot, **{
        acct: ref_risk.size_by_risk(D(eq) * D(p["risk_pct"]) / 100, per_lot, D("0.01"), D("0.01"))
        for acct, eq in p["accounts"].items()}}

    out["P-10"] = ref_risk.cohorts(f["P-10"]["candidates"])
    out["P-11"] = {"suite_version": "1.1-proposed",
                   **{k: ref_risk.size_with_stress(v, vpp) for k, v in f["P-11"].items()}}
    out["P-12"] = {"order": ref_risk.order_signals(f["P-12"]["signals"])}
    return out


def market() -> tuple[dict, bool]:
    f = scenarios.market()
    out = {}
    ok = True

    p = f["M-02"]
    exp = ref_market.expected_cost_per_round_trip(p["spread_points"], p["slippage_points"], D(p["lots"]),
                                                  D("1"), D(p["commission_per_lot_side"]))
    pnls = []
    half = p["spread_points"] // 2
    for i in range(p["mc_trades"]):
        mids = ref_market.random_walk_mid(p["mc_seed_base"] + i, 110000, p["mc_ticks_per_trade"] + 1, p["mc_step_points"])
        long = i % 2 == 0
        base_t = scenarios.T0_MS + 600
        ticks = [[base_t + k * 1000, k, m - half, m + half] for k, m in enumerate(mids)]
        sig = {"signal_id": f"MC{i}", "direction": "long" if long else "short", "t0": scenarios.T0,
               "entry_type": "market", "sl": 100000 if long else 120000, "tp": None,
               "expiry": iso(base_t), "timeout": iso(ticks[-1][0])}
        sc = {"id": f"MC{i}", "instrument": scenarios.SYN_A, "account_ccy": "USD",
              "params": dict(scenarios.PARAMS, slippage_points=p["slippage_points"],
                             commission_per_lot_side=p["commission_per_lot_side"], lots=p["lots"]),
              "signal": sig, "ticks": ticks}
        r = ref_core.simulate(sc)
        assert r.exit_reason == "TIMEOUT", r.as_dict()
        pnls.append(D(r.money["total_pnl"]))
    n = len(pnls)
    mean = sum(pnls) / n
    var = sum((x - mean) ** 2 for x in pnls) / (n - 1)
    se = (var / n).sqrt()
    passed = abs(mean - exp) <= 3 * se
    ok &= bool(passed)
    out["M-02"] = {"expected_pnl_per_trade": exp,
                   "reference_self_check": {"trades": n, "mean": mean.quantize(D("0.0001")),
                                            "se": se.quantize(D("0.0001")), "within_3se": bool(passed)}}

    p = f["M-05"]
    out["M-05"] = {"theoretical_power_simple_test": round(ref_market.one_sided_power(p["d"], p["n"], p["alpha"]), 4),
                   **p, "rule": "statistics module power must not materially exceed this; lower is expected"}

    p = f["M-06"]
    closes = ref_market.regime_series(p["seed"], p["start"], [tuple(r) for r in p["regimes"]], p["noise_step"])
    dirs = ref_market.ewmac_direction(closes)
    out["M-06"] = {"bars": len(closes), "reversal_bar_indices": ref_market.reversal_indices(dirs),
                   "regime_change_at_bar": p["regimes"][0][0]}

    p = f["M-03"]
    lo, hi = ref_market.binomial_band(p["seeds"], p["alpha"])
    out["M-03"] = {"max_pass_rate_accepted": round(hi, 4), "seeds": p["seeds"], "alpha": p["alpha"]}

    out["M-01"] = {"expected_pnl_per_trade": "0", "condition": "zero spread, zero cost, bounded holding (optional stopping)"}
    out["M-09"] = {"expected_pnl_per_trade": "= -(cost per trade) as M-02", "statistics": "FAIL or INCONCLUSIVE; PASS rate <= M-03 bound"}
    out["M-10"] = {"expected_pnl_per_trade": "= -(cost per trade) as M-02", "use": "null distribution for SP-03"}
    for mid in ("M-04", "M-07", "M-08"):
        out[mid] = {"status": "COMPARE_WITH_SAKSI", "note": "reference trade list is produced when SAKSI runs the same series"}
    return out, ok


def summary(ex: dict, pf: dict, mk: dict) -> str:
    rows = ["| ID | Status | Fill | Exit | Alasan | Ambigu | Total PnL | R | R saat fill (diagnostik) | Catatan |",
            "|---|---|---|---|---|---|---|---|---|---|"]
    for k, v in ex.items():
        m = v.get("money", {})
        note = []
        if v.get("fill_kind"):
            note.append(v["fill_kind"])
        if v.get("zone_flag"):
            note.append(v["zone_flag"])
        if v.get("cancel_t"):
            note.append(f"cancel_t {v['cancel_t']}")
        if v.get("stale_mark"):
            note.append(f"stale_mark {v['stale_mark']}")
        if m.get("swap_nights") is not None:
            note.append(f"swap {m['swap']} ({m['swap_nights']} malam, {m.get('swap_cost_source')})")
        if m.get("spread_cost_entry") and k in ("E-14", "E-21", "K-SP01"):
            note.append(f"spread entry ${m['spread_cost_entry']}")
        if m.get("conversion") not in (None, "none"):
            note.append(f"konversi {m['conversion']} {m.get('side')} {m.get('rate')}")
        if v.get("quality"):
            note.append("quality " + ",".join(v["quality"].keys()))
        if v.get("exit_event_log"):
            note.append("; ".join(f"{e['event_id']}:{e['result']}" for e in v["exit_event_log"]))
        if v.get("question"):
            note.append(v["question"])
        r_disp = m["R"] if m.get("R") is not None else "—"
        r_fill_disp = m["R_at_fill"] if m.get("R_at_fill") is not None else "—"
        rows.append(f"| {k} | {v['status']} | {v.get('fill_price') or '—'} | {v.get('exit_price') or '—'} | "
                    f"{v.get('exit_reason') or '—'} | {'ya' if v.get('ambiguous') else '—'} | "
                    f"{m.get('total_pnl', '—')} | {r_disp} | {r_fill_disp} | {'; '.join(note)} |")
    txt = "# Expected result (dihasilkan `run.py`)\n\nJangan diedit manual. Jalankan ulang `python3 run.py`.\n\n"
    txt += "## Execution dan kualitas tick\n\n" + "\n".join(rows) + "\n\n"
    txt += "## Portfolio\n\n```json\n" + _dump(pf) + "```\n\n## Market\n\n```json\n" + _dump(mk) + "```\n"
    return txt


def main() -> int:
    (HERE / "fixtures").mkdir(exist_ok=True)
    (HERE / "expected").mkdir(exist_ok=True)
    ex = execution_and_quality()
    pf = portfolio()
    mk, ok = market()
    for k, v in {**ex, **pf, **mk}.items():
        (HERE / "expected" / f"{k}.json").write_text(_dump(v))
    (HERE / "EXPECTED.md").write_text(summary(ex, pf, mk))
    print("reference self-check:", "OK" if ok else "FAILED")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
