#!/usr/bin/env python3
"""Offline extra analysis of raw_daily/*.json (no network).
Answers: zero-volume clustering, null bar dates, suspension runs,
flat runs, split/dividend event detail, fractional (adjusted) OHLC."""
import json
from datetime import datetime, timezone, timedelta
from pathlib import Path
from itertools import groupby

OUT = Path(__file__).resolve().parent
WIB = timezone(timedelta(hours=7))
def d(ts): return datetime.fromtimestamp(ts, tz=WIB).strftime("%Y-%m-%d")
def dt(ts): return datetime.fromtimestamp(ts, tz=WIB).isoformat()

def load(sym):
    data = json.loads((OUT/"raw_daily"/f"{sym}.JK.json").read_text())
    r = (data.get("chart") or {}).get("result")
    return r[0] if r else None

def runs(flags, ts):
    """maximal True runs -> list of (len, start_date, end_date) sorted desc"""
    out, i, n = [], 0, len(flags)
    while i < n:
        if flags[i]:
            j = i
            while j+1 < n and flags[j+1]:
                j += 1
            out.append((j-i+1, d(ts[i]), d(ts[j])))
            i = j+1
        else:
            i += 1
    return sorted(out, reverse=True)

SYMS = ["BBCA","TLKM","GOTO","AADI","SRIL","COWL","SMCB","ASLI","BBRI","BMRI"]
report, zero_dates = {}, {}
for sym in SYMS:
    r = load(sym)
    if r is None:
        report[sym] = {"result": None}
        continue
    ts = r["timestamp"]; q = r["indicators"]["quote"][0]
    adj = r["indicators"]["adjclose"][0]["adjclose"]
    o,h,l,c,v = q["open"],q["high"],q["low"],q["close"],q["volume"]
    n = len(ts)
    null_idx = [i for i in range(n) if c[i] is None]
    zero_idx = [i for i in range(n) if v[i] == 0]
    zero_dates[sym] = {d(ts[i]) for i in zero_idx}
    flat = [None not in (o[i],h[i],l[i],c[i]) and o[i]==h[i]==l[i]==c[i] for i in range(n)]
    flat_volpos = [flat[i] and (v[i] or 0) > 0 for i in range(n)]
    bad = [i for i in range(n) if None not in (o[i],h[i],l[i],c[i])
           and (h[i] < l[i] or h[i] < max(o[i],c[i]) or l[i] > min(o[i],c[i]))]
    frac_close = sum(1 for x in c if x is not None and abs(x-round(x)) > 1e-9)
    # last bar with volume>0
    last_vol = next((i for i in range(n-1,-1,-1) if (v[i] or 0) > 0), None)
    ev = r.get("events") or {}
    def ev_list(kind):
        items = []
        for k in sorted((ev.get(kind) or {}), key=lambda x: int(x)):
            e = dict(ev[kind][k]); e["key_date_wib"] = d(int(k))
            e["date_wib"] = dt(e["date"]) if isinstance(e.get("date"),(int,float)) else None
            items.append(e)
        return items
    divs, splits = ev_list("dividends"), ev_list("splits")
    report[sym] = {
        "bars": n,
        "null_bar_dates": [d(ts[i]) for i in null_idx],
        "zero_volume_count": len(zero_idx),
        "zero_volume_first_5": [d(ts[i]) for i in zero_idx[:5]],
        "zero_volume_last_5": [d(ts[i]) for i in zero_idx[-5:]],
        "zero_volume_longest_runs": runs([v[i]==0 for i in range(n)], ts)[:3],
        "flat_count": sum(flat),
        "flat_with_volume_positive_count": sum(flat_volpos),
        "flat_longest_runs": runs(flat, ts)[:3],
        "ohlc_inconsistent_count": len(bad),
        "ohlc_inconsistent_examples": [
            {"date": d(ts[i]), "o":o[i],"h":h[i],"l":l[i],"c":c[i],"v":v[i]} for i in bad[:3]],
        "fractional_close_bars": frac_close,
        "first_bar": {"date": d(ts[0]), "o":o[0],"h":h[0],"l":l[0],"c":c[0],"v":v[0],"adjclose":adj[0]},
        "last_bar": {"date": d(ts[-1]), "o":o[-1],"h":h[-1],"l":l[-1],"c":c[-1],"v":v[-1],"adjclose":adj[-1]},
        "last_volume_positive_bar": ({"date": d(ts[last_vol]), "c":c[last_vol], "v":v[last_vol]}
                                     if last_vol is not None else None),
        "close_over_adjclose_first": (c[0]/adj[0] if c[0] and adj[0] else None),
        "close_over_adjclose_last": (c[-1]/adj[-1] if c[-1] and adj[-1] else None),
        "dividends_all": divs,
        "splits_all": splits,
    }

# cross-ticker zero-volume overlap (market-wide filled holidays?)
liquid = ["BBCA","TLKM","BBRI","BMRI"]
common = set.intersection(*(zero_dates[s] for s in liquid)) if all(s in zero_dates for s in liquid) else set()
union = set.union(*(zero_dates[s] for s in liquid)) if liquid else set()
report["_cross_ticker_zero_volume"] = {
    "liquid_set": liquid,
    "common_to_all_4_count": len(common),
    "union_count": len(union),
    "common_sample_sorted": sorted(common)[:10],
    "per_ticker_count": {s: len(zero_dates.get(s, [])) for s in SYMS},
}
(OUT/"extra_daily.json").write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")

lines = ["# P0-A A2 — analisis ekstra offline dari raw_daily (tanpa fetch baru)", ""]
ct = report["_cross_ticker_zero_volume"]
lines += [f"- Zero-volume bersama di {ct['liquid_set']}: {ct['common_to_all_4_count']} tanggal sama "
          f"dari union {ct['union_count']}; contoh: {ct['common_sample_sorted']}",
          f"- Zero-volume per ticker: {ct['per_ticker_count']}", ""]
for sym in SYMS:
    r = report[sym]
    lines.append(f"## {sym}")
    if r.get("result") is None and "bars" not in r:
        lines += ["- Tidak ada result (404 delisting).", ""]
        continue
    lines += [
        f"- bar={r['bars']} null_bar_dates={r['null_bar_dates']}",
        f"- volume=0: {r['zero_volume_count']} bar; pertama {r['zero_volume_first_5']}; terakhir {r['zero_volume_last_5']}; run terpanjang {r['zero_volume_longest_runs']}",
        f"- flat OHLC: {r['flat_count']} bar ({r['flat_with_volume_positive_count']} di antaranya volume>0); run terpanjang {r['flat_longest_runs']}",
        f"- OHLC inkonsisten: {r['ohlc_inconsistent_count']}; contoh {json.dumps(r['ohlc_inconsistent_examples'], ensure_ascii=False)}",
        f"- close pecahan (non-integer): {r['fractional_close_bars']} bar",
        f"- bar pertama: {json.dumps(r['first_bar'], ensure_ascii=False)}",
        f"- bar terakhir: {json.dumps(r['last_bar'], ensure_ascii=False)}",
        f"- bar volume>0 terakhir: {json.dumps(r['last_volume_positive_bar'], ensure_ascii=False)}",
        f"- rasio close/adjclose pertama={r['close_over_adjclose_first']} terakhir={r['close_over_adjclose_last']}",
        f"- splits ({len(r['splits_all'])}): {json.dumps(r['splits_all'], ensure_ascii=False)}",
        f"- dividends ({len(r['dividends_all'])}), 5 terakhir: {json.dumps(r['dividends_all'][-5:], ensure_ascii=False)}",
        "",
    ]
(OUT/"extra_daily.md").write_text("\n".join(lines), encoding="utf-8")
print("\n".join(lines))
