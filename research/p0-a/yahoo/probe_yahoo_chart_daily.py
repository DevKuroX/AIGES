#!/usr/bin/env python3
"""
P0-A A2 supplementary probe (labelled as such):
range=max&interval=1d is coarsened by Yahoo to 1mo/1wk (see summary.md),
so daily IPO/delisting/suspension behaviour cannot be judged from it alone.
This probe asks for true daily bars via period1=0&period2=<now+1d>&interval=1d
&events=div,split on the same public endpoint, no credentials.
Saves raw_daily/<SYM>.JK.json + summary_daily.json + summary_daily.md.
"""
import json, time, urllib.parse
from datetime import datetime, timezone, timedelta
from pathlib import Path
from probe_yahoo_chart import TICKERS, fetch, analyse, WIB

OUT = Path(__file__).resolve().parent
RAW_DAILY = OUT / "raw_daily"

def main():
    started = datetime.now(timezone.utc)
    period2 = int(started.timestamp()) + 86400
    records = []
    for sym, group in TICKERS:
        qs = urllib.parse.urlencode({
            "period1": 0, "period2": period2, "interval": "1d", "events": "div,split"})
        url = f"https://query1.finance.yahoo.com/v8/finance/chart/{sym}.JK?{qs}"
        print(f"GET {url}", flush=True)
        resp = fetch(url)
        rec = analyse(sym, group, url, resp, raw_dir=RAW_DAILY)
        records.append(rec)
        print(f"  -> HTTP {rec['http_status']} gran={(rec.get('meta') or {}).get('dataGranularity')} "
              f"bars={rec.get('bar_count_timestamp')} "
              f"first={(rec.get('first_bar') or {}).get('wib')} last={(rec.get('last_bar') or {}).get('wib')} "
              f"div={rec.get('events_dividends_count')} split={rec.get('events_splits_count')}", flush=True)
        time.sleep(0.5)

    summary = {
        "probe": "P0-A A2 supplementary daily (period1/period2), no credentials",
        "why": "range=max&interval=1d coarsened to 1mo/1wk; see summary.md",
        "accessed_utc": started.isoformat(),
        "accessed_wib": started.astimezone(WIB).isoformat(),
        "endpoint_pattern": "https://query1.finance.yahoo.com/v8/finance/chart/<SYM>.JK?period1=0&period2=<now+86400>&interval=1d&events=div%2Csplit",
        "period2_epoch": period2,
        "auth": "none (no cookie, no authorization header, no crumb)",
        "records": records,
    }
    (OUT / "summary_daily.json").write_text(
        json.dumps(summary, indent=2, ensure_ascii=False), encoding="utf-8")

    lines = [
        "# P0-A A2 pelengkap — Yahoo chart harian via period1/period2 (tanpa kredensial)",
        "",
        f"- Diakses: {summary['accessed_wib']} (WIB) / {summary['accessed_utc']} (UTC)",
        f"- Endpoint: `{summary['endpoint_pattern']}` (period2={period2})",
        "- Alasan pelengkap: `range=max&interval=1d` diasarkan Yahoo ke 1mo/1wk (lihat `summary.md`).",
        "- Raw per ticker: `raw_daily/<SYM>.JK.json`; detail: `summary_daily.json`.",
        "",
        "| Ticker | Kelompok | HTTP | Granularity | Bar harian | Bar pertama (WIB) | Bar terakhir (WIB) | Null close | Vol 0 | Vol null | Flat OHLC | Div | Split |",
        "|---|---|---:|---|---:|---|---|---:|---:|---:|---:|---:|---:|",
    ]
    for r in records:
        fs = r.get("field_stats") or {}
        lines.append(
            f"| {r['ticker']} | {r['group']} | {r['http_status']} | {(r.get('meta') or {}).get('dataGranularity','-')} | "
            f"{r.get('bar_count_timestamp','-')} | {(r.get('first_bar') or {}).get('wib','-')} | "
            f"{(r.get('last_bar') or {}).get('wib','-')} | {(fs.get('close') or {}).get('null_or_missing','-')} | "
            f"{(fs.get('volume') or {}).get('zero','-')} | {(fs.get('volume') or {}).get('null_or_missing','-')} | "
            f"{r.get('flat_bars_ohlc_equal','-')} | {r.get('events_dividends_count','-')} | {r.get('events_splits_count','-')} |")
    lines += ["", "## Catatan per ticker", ""]
    for r in records:
        lines.append(f"### {r['ticker']} ({r['group']}) — HTTP {r['http_status']}, {r['response_bytes']} byte")
        if r.get("chart_error"):
            lines.append(f"- chart.error: `{json.dumps(r['chart_error'], ensure_ascii=False)}`")
        if r.get("error"):
            lines.append(f"- error: {r['error']}")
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
            lines.append(f"- weekday WIB: {r.get('weekday_wib_distribution')}")
            lines.append(f"- null/zero per field: `{json.dumps(r.get('field_stats'), ensure_ascii=False)}`")
            lines.append(f"- flat OHLC={r.get('flat_bars_ohlc_equal')} OHLC inkonsisten={r.get('ohlc_inconsistent_bars')} close<=0={r.get('nonpositive_close_bars')}")
            lines.append(f"- ekor seri: trailing vol 0/null={r.get('trailing_zero_or_null_volume_bars')} bar; "
                         f"trailing close identik={r.get('trailing_identical_close_bars')} bar; last_nonnull_close={json.dumps(r.get('last_nonnull_close'), ensure_ascii=False)}")
            lines.append(f"- gap >7d={r.get('gaps_over_7d')} >30d={r.get('gaps_over_30d')}; top gap: `{json.dumps(r.get('top_5_gaps'), ensure_ascii=False)}`")
            lines.append(f"- first_bar - firstTradeDate = {r.get('first_bar_minus_firstTradeDate_days')} hari; "
                         f"last_bar == regularMarketTime: {r.get('last_bar_equals_regularMarketTime')}; "
                         f"regularMarketTime - last_bar = {r.get('regularMarketTime_minus_last_bar_days')} hari")
            lines.append(f"- events keys={r.get('events_keys')} div={r.get('events_dividends_count')} split={r.get('events_splits_count')}; "
                         f"offset key->date (hari): div={r.get('events_dividends_key_to_date_offset_days')} split={r.get('events_splits_key_to_date_offset_days')}")
            lines.append(f"- div pertama: `{json.dumps(r.get('events_dividends_first'), ensure_ascii=False)}`")
            lines.append(f"- div 5 terakhir: `{json.dumps(r.get('events_dividends_last_5'), ensure_ascii=False)}`")
            lines.append(f"- split pertama: `{json.dumps(r.get('events_splits_first'), ensure_ascii=False)}`")
            lines.append(f"- split 5 terakhir: `{json.dumps(r.get('events_splits_last_5'), ensure_ascii=False)}`")
            lines.append(f"- 3 bar pertama: `{json.dumps(r.get('first_3_bars'), ensure_ascii=False)}`")
            lines.append(f"- 5 bar terakhir: `{json.dumps(r.get('last_5_bars'), ensure_ascii=False)}`")
        lines.append("")
    (OUT / "summary_daily.md").write_text("\n".join(lines), encoding="utf-8")
    print(f"\nWrote {OUT/'summary_daily.json'} and {OUT/'summary_daily.md'}")

if __name__ == "__main__":
    main()
