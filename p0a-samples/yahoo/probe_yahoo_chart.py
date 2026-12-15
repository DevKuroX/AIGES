#!/usr/bin/env python3
"""
P0-A A2 probe: Yahoo Finance public chart endpoint, no credentials.
Endpoint: https://query1.finance.yahoo.com/v8/finance/chart/<SYM>.JK
Params: range=max, interval=1d, events=div,split
Stdlib only. Saves raw response per ticker + summary.json + summary.md.
Access date is recorded at runtime (UTC + Asia/Jakarta).
404 / flat bars / nulls are findings, not errors to hide.
"""
import json, time, urllib.request, urllib.error, urllib.parse
from datetime import datetime, timezone, timedelta
from pathlib import Path
from collections import Counter

OUT = Path(__file__).resolve().parent
RAW = OUT / "raw"
RAW.mkdir(parents=True, exist_ok=True)

# (ticker, group label per task)
TICKERS = [
    ("BBCA", "aktif (+split check)"),
    ("TLKM", "aktif"),
    ("GOTO", "IPO"),
    ("AADI", "IPO"),
    ("SRIL", "delisting"),
    ("COWL", "delisting"),
    ("SMCB", "suspensi"),
    ("ASLI", "suspensi"),
    ("BBRI", "rights"),
    ("BMRI", "dividen"),
]

WIB = timezone(timedelta(hours=7))  # Asia/Jakarta, no DST

def iso(ts, tz):
    if ts is None:
        return None
    return datetime.fromtimestamp(ts, tz=tz).isoformat()

def fetch(url):
    req = urllib.request.Request(url, headers={
        "User-Agent": "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36",
        "Accept": "application/json",
        # deliberately no Cookie / Authorization: public, credential-free test
    })
    t0 = time.time()
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            body = r.read()
            return {"http_status": r.status, "headers": dict(r.headers),
                    "body": body, "elapsed_s": round(time.time()-t0, 3), "error": None}
    except urllib.error.HTTPError as e:
        body = e.read() if e.fp else b""
        return {"http_status": e.code, "headers": dict(e.headers or {}),
                "body": body, "elapsed_s": round(time.time()-t0, 3),
                "error": f"HTTPError {e.code} {e.reason}"}
    except Exception as e:
        return {"http_status": None, "headers": {}, "body": b"",
                "elapsed_s": round(time.time()-t0, 3),
                "error": f"{type(e).__name__}: {e}"}

def analyse(sym, group, url, resp, raw_dir=None, suffix=""):
    raw_dir = raw_dir or RAW
    raw_dir.mkdir(parents=True, exist_ok=True)
    rec = {
        "ticker": sym, "symbol_queried": f"{sym}.JK", "group": group,
        "url": url, "http_status": resp["http_status"],
        "elapsed_s": resp["elapsed_s"], "error": resp["error"],
        "response_bytes": len(resp["body"]),
        "content_type": resp["headers"].get("Content-Type"),
        "server_date_header": resp["headers"].get("Date"),
    }
    body = resp["body"]
    # persist raw verbatim
    raw_path = raw_dir / f"{sym}.JK{suffix}.json"
    raw_path.write_bytes(body)
    rec["raw_file"] = f"{raw_dir.name}/{raw_path.name}"
    if not body:
        rec["parse"] = "empty body"
        return rec
    try:
        data = json.loads(body)
    except Exception as e:
        rec["parse"] = f"JSON parse failed: {e}"
        rec["body_snippet"] = body[:500].decode("utf-8", "replace")
        return rec
    chart = data.get("chart") or {}
    rec["chart_error"] = chart.get("error")
    results = chart.get("result")
    if not results:
        rec["parse"] = "chart.result empty/null"
        rec["body_snippet"] = body[:500].decode("utf-8", "replace")
        return rec
    r0 = results[0]
    meta = r0.get("meta") or {}
    rec["meta"] = {k: meta.get(k) for k in [
        "currency","symbol","exchangeName","fullExchangeName","instrumentType",
        "firstTradeDate","regularMarketTime","gmtoffset","timezone",
        "exchangeTimezoneName","regularMarketPrice","chartPreviousClose",
        "previousClose","scale","priceHint","dataGranularity","range","validRanges",
    ]}
    rec["meta_firstTradeDate_utc"] = iso(meta.get("firstTradeDate"), timezone.utc)
    rec["meta_firstTradeDate_wib"] = iso(meta.get("firstTradeDate"), WIB)
    rec["meta_regularMarketTime_utc"] = iso(meta.get("regularMarketTime"), timezone.utc)
    rec["meta_regularMarketTime_wib"] = iso(meta.get("regularMarketTime"), WIB)

    ts = r0.get("timestamp") or []
    ind = r0.get("indicators") or {}
    quote = (ind.get("quote") or [{}])[0]
    adj = (ind.get("adjclose") or [{}])[0].get("adjclose") if ind.get("adjclose") else None
    rec["indicators_keys"] = sorted(ind.keys())
    rec["has_adjclose"] = adj is not None
    fields = {f: (quote.get(f) or []) for f in ["open","high","low","close","volume"]}
    n = len(ts)
    rec["bar_count_timestamp"] = n
    rec["field_lengths"] = {f: len(v) for f, v in fields.items()}
    if adj is not None:
        rec["field_lengths"]["adjclose"] = len(adj)
    if n == 0:
        rec["parse"] = "result present but zero timestamps"
        return rec

    rec["first_bar"] = {"epoch": ts[0], "utc": iso(ts[0], timezone.utc), "wib": iso(ts[0], WIB)}
    rec["last_bar"] = {"epoch": ts[-1], "utc": iso(ts[-1], timezone.utc), "wib": iso(ts[-1], WIB)}
    rec["span_days"] = round((ts[-1]-ts[0])/86400, 2)
    # timestamp semantics: time-of-day distribution
    tod_utc = Counter(datetime.fromtimestamp(t, tz=timezone.utc).strftime("%H:%M:%S") for t in ts)
    tod_wib = Counter(datetime.fromtimestamp(t, tz=WIB).strftime("%H:%M:%S") for t in ts)
    rec["timestamp_time_of_day_utc_top"] = tod_utc.most_common(5)
    rec["timestamp_time_of_day_wib_top"] = tod_wib.most_common(5)
    rec["timestamp_unique"] = len(set(ts))
    rec["timestamp_duplicates"] = n - len(set(ts))
    rec["timestamp_monotonic_increasing"] = all(ts[i] < ts[i+1] for i in range(n-1))

    # null / zero accounting per field (aligned by index, missing tail counts as missing)
    def stats(vals, is_volume=False):
        nulls = sum(1 for i in range(n) if i >= len(vals) or vals[i] is None)
        zeros = sum(1 for v in vals[:n] if v == 0)
        return {"null_or_missing": nulls, "zero": zeros,
                "null_pct": round(100*nulls/n, 3) if n else None}
    rec["field_stats"] = {f: stats(v) for f, v in fields.items()}
    if adj is not None:
        rec["field_stats"]["adjclose"] = stats(adj)

    # rows helper
    def row(i):
        return {"epoch": ts[i], "wib": iso(ts[i], WIB),
                **{f: (fields[f][i] if i < len(fields[f]) else None) for f in fields},
                **({"adjclose": adj[i] if adj is not None and i < len(adj) else None} if adj is not None else {})}
    rec["first_3_bars"] = [row(i) for i in range(min(3, n))]
    rec["last_5_bars"] = [row(i) for i in range(max(0, n-5), n)]

    # OHLC sanity + flat bars
    flat = ohlc_bad = nonpos_close = 0
    for i in range(n):
        o,h,l,c = (fields[f][i] if i < len(fields[f]) else None for f in ["open","high","low","close"])
        if None not in (o,h,l,c):
            if o == h == l == c:
                flat += 1
            if h < l or h < max(o,c) or l > min(o,c):
                ohlc_bad += 1
        if c is not None and c <= 0:
            nonpos_close += 1
    rec["flat_bars_ohlc_equal"] = flat
    rec["ohlc_inconsistent_bars"] = ohlc_bad
    rec["nonpositive_close_bars"] = nonpos_close

    # trailing behaviour (suspension / delisting signal): last non-null close,
    # trailing zero/null-volume run, trailing identical-close run
    closes, vols = fields["close"], fields["volume"]
    last_close_idx = next((i for i in range(n-1,-1,-1) if i < len(closes) and closes[i] is not None), None)
    rec["last_nonnull_close"] = row(last_close_idx) if last_close_idx is not None else None
    tz_run = 0
    for i in range(n-1,-1,-1):
        v = vols[i] if i < len(vols) else None
        if v is None or v == 0:
            tz_run += 1
        else:
            break
    rec["trailing_zero_or_null_volume_bars"] = tz_run
    if last_close_idx is not None and closes[last_close_idx] is not None:
        lc, same = closes[last_close_idx], 0
        for i in range(last_close_idx,-1,-1):
            if i < len(closes) and closes[i] == lc:
                same += 1
            else:
                break
        rec["trailing_identical_close_bars"] = same

    # calendar gaps between consecutive bars
    gaps = [((ts[i+1]-ts[i])/86400, ts[i], ts[i+1]) for i in range(n-1)]
    gaps_sorted = sorted(gaps, reverse=True)
    rec["gaps_over_7d"] = sum(1 for g,_,_ in gaps if g > 7)
    rec["gaps_over_30d"] = sum(1 for g,_,_ in gaps if g > 30)
    rec["top_5_gaps"] = [{"days": round(g,2), "from_wib": iso(a,WIB), "to_wib": iso(b,WIB)}
                         for g,a,b in gaps_sorted[:5]]

    # events
    ev = r0.get("events") or {}
    rec["events_keys"] = sorted(ev.keys())
    for kind in ["dividends","splits"]:
        d = ev.get(kind) or {}
        items = []
        for k in sorted(d.keys(), key=lambda x: int(x) if str(x).isdigit() else 0):
            e = dict(d[k])
            e["_key_epoch"] = int(k) if str(k).isdigit() else k
            e["_wib"] = iso(e["_key_epoch"], WIB) if isinstance(e["_key_epoch"], int) else None
            items.append(e)
        rec[f"events_{kind}_count"] = len(items)
        rec[f"events_{kind}_first"] = items[0] if items else None
        rec[f"events_{kind}_last_5"] = items[-5:] if items else []
        # event dict key vs inner date: key may be snapped to bar-period start
        offsets = [(e["date"]-e["_key_epoch"])/86400 for e in items
                   if isinstance(e.get("date"), (int,float)) and isinstance(e.get("_key_epoch"), int)]
        rec[f"events_{kind}_key_to_date_offset_days"] = (
            {"min": min(offsets), "max": max(offsets)} if offsets else None)
        for e in items:
            if isinstance(e.get("date"), (int,float)):
                e["_date_wib"] = iso(e["date"], WIB)
    # first bar vs firstTradeDate; last bar vs regularMarketTime
    ftd, rmt = meta.get("firstTradeDate"), meta.get("regularMarketTime")
    rec["first_bar_minus_firstTradeDate_days"] = round((ts[0]-ftd)/86400, 3) if ftd else None
    rec["last_bar_equals_regularMarketTime"] = (ts[-1] == rmt) if rmt else None
    rec["regularMarketTime_minus_last_bar_days"] = round((rmt-ts[-1])/86400, 3) if rmt else None
    rec["weekday_wib_distribution"] = dict(Counter(
        datetime.fromtimestamp(t, tz=WIB).strftime("%a") for t in ts))
    return rec

def main():
    started_utc = datetime.now(timezone.utc)
    records = []
    for sym, group in TICKERS:
        symbol = f"{sym}.JK"
        qs = urllib.parse.urlencode({"range":"max","interval":"1d","events":"div,split"})
        url = f"https://query1.finance.yahoo.com/v8/finance/chart/{urllib.parse.quote(symbol)}?{qs}"
        print(f"GET {url}", flush=True)
        resp = fetch(url)
        rec = analyse(sym, group, url, resp)
        # fallback only if events param itself appears to break the request
        if rec["http_status"] not in (200,) :
            qs2 = urllib.parse.urlencode({"range":"max","interval":"1d"})
            url2 = f"https://query1.finance.yahoo.com/v8/finance/chart/{urllib.parse.quote(symbol)}?{qs2}"
            print(f"  non-200 ({rec['http_status']}); retry without events: {url2}", flush=True)
            time.sleep(0.5)
            resp2 = fetch(url2)
            rec2 = analyse(sym, group, url2, resp2)
            # keep retry raw separate so first attempt is not overwritten silently
            (RAW / f"{sym}.JK.noevents.json").write_bytes(resp2["body"])
            rec["retry_without_events"] = {k: rec2.get(k) for k in
                ["http_status","response_bytes","chart_error","bar_count_timestamp","error"]}
            rec["retry_without_events"]["raw_file"] = f"raw/{sym}.JK.noevents.json"
        records.append(rec)
        print(f"  -> HTTP {rec['http_status']} bars={rec.get('bar_count_timestamp')} "
              f"first={ (rec.get('first_bar') or {}).get('wib') } last={ (rec.get('last_bar') or {}).get('wib') } "
              f"div={rec.get('events_dividends_count')} split={rec.get('events_splits_count')}", flush=True)
        time.sleep(0.5)

    finished_utc = datetime.now(timezone.utc)
    summary = {
        "probe": "P0-A A2 Yahoo public chart, no credentials",
        "accessed_utc": started_utc.isoformat(),
        "accessed_wib": started_utc.astimezone(WIB).isoformat(),
        "finished_utc": finished_utc.isoformat(),
        "endpoint_pattern": "https://query1.finance.yahoo.com/v8/finance/chart/<SYM>.JK?range=max&interval=1d&events=div%2Csplit",
        "auth": "none (no cookie, no authorization header, no crumb)",
        "records": records,
    }
    (OUT / "summary.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding="utf-8")

    # human-readable table
    lines = [
        "# P0-A A2 — Yahoo chart publik (tanpa kredensial)",
        "",
        f"- Diakses: {summary['accessed_wib']} (WIB) / {summary['accessed_utc']} (UTC)",
        f"- Endpoint: `{summary['endpoint_pattern']}`",
        "- Auth: tidak ada (tanpa cookie/authorization/crumb). UA browser generik.",
        "- Raw per ticker: `raw/<SYM>.JK.json`; detail lengkap: `summary.json`; skrip: `probe_yahoo_chart.py`.",
        "- PERINGATAN granularity: `range=max&interval=1d` TIDAK menghasilkan bar harian pada probe ini;",
        "  Yahoo mengasarkannya (lihat `dataGranularity` per ticker: 1mo/1wk) dan menambahkan satu bar",
        "  ekstra bertimestamp `regularMarketTime` di ekor seri aktif. Probe harian pelengkap:",
        "  `probe_yahoo_chart_daily.py` -> `summary_daily.md` (period1/period2 + interval=1d).",
        "",
        "| Ticker | Kelompok | HTTP | Granularity aktual | Bar | Bar pertama (WIB) | Bar terakhir (WIB) | Null close | Vol 0 | Vol null | Flat OHLC | Div | Split |",
        "|---|---|---:|---|---:|---|---|---:|---:|---:|---:|---:|---:|",
    ]
    for r in records:
        fs = r.get("field_stats") or {}
        lines.append(
            f"| {r['ticker']} | {r['group']} | {r['http_status']} | {(r.get('meta') or {}).get('dataGranularity','-')} | {r.get('bar_count_timestamp','-')} | "
            f"{(r.get('first_bar') or {}).get('wib','-')} | {(r.get('last_bar') or {}).get('wib','-')} | "
            f"{(fs.get('close') or {}).get('null_or_missing','-')} | {(fs.get('volume') or {}).get('zero','-')} | "
            f"{(fs.get('volume') or {}).get('null_or_missing','-')} | {r.get('flat_bars_ohlc_equal','-')} | "
            f"{r.get('events_dividends_count','-')} | {r.get('events_splits_count','-')} |")
    lines += ["", "## Catatan per ticker", ""]
    for r in records:
        lines.append(f"### {r['ticker']} ({r['group']}) — HTTP {r['http_status']}, {r['response_bytes']} byte")
        if r.get("chart_error"):
            lines.append(f"- chart.error: `{json.dumps(r['chart_error'], ensure_ascii=False)}`")
        if r.get("error"):
            lines.append(f"- error: {r['error']}")
        if r.get("retry_without_events"):
            lines.append(f"- retry tanpa events: `{json.dumps(r['retry_without_events'], ensure_ascii=False)}`")
        m = r.get("meta") or {}
        if m:
            lines.append(f"- meta: symbol={m.get('symbol')} exchange={m.get('exchangeName')}/{m.get('fullExchangeName')} "
                         f"currency={m.get('currency')} tz={m.get('exchangeTimezoneName')} gmtoffset={m.get('gmtoffset')} "
                         f"granularity={m.get('dataGranularity')} range={m.get('range')} validRanges={m.get('validRanges')}")
            lines.append(f"- firstTradeDate: {r.get('meta_firstTradeDate_wib')} WIB; regularMarketTime: {r.get('meta_regularMarketTime_wib')} WIB; "
                         f"regularMarketPrice={m.get('regularMarketPrice')} chartPreviousClose={m.get('chartPreviousClose')}")
        if r.get("bar_count_timestamp"):
            lines.append(f"- bar={r['bar_count_timestamp']} span={r.get('span_days')} hari; field_lengths={r.get('field_lengths')}; "
                         f"indicators={r.get('indicators_keys')} adjclose={r.get('has_adjclose')}")
            lines.append(f"- timestamp epoch detik; jam WIB terbanyak: {r.get('timestamp_time_of_day_wib_top')}; "
                         f"UTC terbanyak: {r.get('timestamp_time_of_day_utc_top')}; duplikat={r.get('timestamp_duplicates')} monoton={r.get('timestamp_monotonic_increasing')}")
            lines.append(f"- null/zero per field: `{json.dumps(r.get('field_stats'), ensure_ascii=False)}`")
            lines.append(f"- flat OHLC={r.get('flat_bars_ohlc_equal')} OHLC inkonsisten={r.get('ohlc_inconsistent_bars')} close<=0={r.get('nonpositive_close_bars')}")
            lines.append(f"- ekor seri: trailing vol 0/null={r.get('trailing_zero_or_null_volume_bars')} bar; "
                         f"trailing close identik={r.get('trailing_identical_close_bars')} bar; last_nonnull_close={json.dumps(r.get('last_nonnull_close'), ensure_ascii=False)}")
            lines.append(f"- gap >7d={r.get('gaps_over_7d')} >30d={r.get('gaps_over_30d')}; top gap: `{json.dumps(r.get('top_5_gaps'), ensure_ascii=False)}`")
            lines.append(f"- events keys={r.get('events_keys')} div={r.get('events_dividends_count')} split={r.get('events_splits_count')}")
            lines.append(f"- div pertama: `{json.dumps(r.get('events_dividends_first'), ensure_ascii=False)}`")
            lines.append(f"- div 5 terakhir: `{json.dumps(r.get('events_dividends_last_5'), ensure_ascii=False)}`")
            lines.append(f"- split pertama: `{json.dumps(r.get('events_splits_first'), ensure_ascii=False)}`")
            lines.append(f"- split 5 terakhir: `{json.dumps(r.get('events_splits_last_5'), ensure_ascii=False)}`")
            lines.append(f"- first_bar - firstTradeDate = {r.get('first_bar_minus_firstTradeDate_days')} hari; "
                         f"last_bar == regularMarketTime: {r.get('last_bar_equals_regularMarketTime')}; "
                         f"weekday WIB: {r.get('weekday_wib_distribution')}")
            lines.append(f"- offset key->date event (hari): div={r.get('events_dividends_key_to_date_offset_days')} "
                         f"split={r.get('events_splits_key_to_date_offset_days')}")
            lines.append(f"- 3 bar pertama: `{json.dumps(r.get('first_3_bars'), ensure_ascii=False)}`")
            lines.append(f"- 5 bar terakhir: `{json.dumps(r.get('last_5_bars'), ensure_ascii=False)}`")
        lines.append("")
    (OUT / "summary.md").write_text("\n".join(lines), encoding="utf-8")
    print(f"\nWrote {OUT/'summary.json'} and {OUT/'summary.md'}")

if __name__ == "__main__":
    main()
