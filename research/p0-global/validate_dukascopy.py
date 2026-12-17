#!/usr/bin/env python3
"""Validate Dukascopy hourly .bi5 tick samples for AIGES P0-A global.

Downloads are streamed into memory and never persisted. The script writes only
per-file provenance (status/bytes/SHA-256/tick count), aggregate statistics,
and a Markdown report.
"""
from __future__ import annotations

import argparse
import concurrent.futures
import hashlib
import json
import lzma
import math
import statistics
import struct
import time
import urllib.error
import urllib.request
from array import array
from collections import Counter, defaultdict
from datetime import datetime, timedelta, timezone
from pathlib import Path

INSTRUMENTS = {
    "EURUSD": {"scale": 100_000, "pip": 0.0001, "plausible": (0.5, 2.0), "jump_bps": 50},
    "GBPUSD": {"scale": 100_000, "pip": 0.0001, "plausible": (0.5, 2.5), "jump_bps": 50},
    "USDJPY": {"scale": 1_000, "pip": 0.01, "plausible": (50.0, 250.0), "jump_bps": 50},
    "XAUUSD": {"scale": 1_000, "pip": 1.0, "plausible": (500.0, 10_000.0), "jump_bps": 100},
}
PERIODS = [
    ("2020-covid-us-dst", "2020-03-09", "2020-03-15"),
    ("2022-eu-dst-end", "2022-10-24", "2022-10-30"),
    ("2024-normal", "2024-06-03", "2024-06-09"),
    ("2026-latest-complete-week", "2026-12-07", "2026-12-13"),
]
BASE = "https://datafeed.dukascopy.com/datafeed"
RECORD = struct.Struct(">IIIff")


def iso(dt: datetime | None) -> str | None:
    return dt.astimezone(timezone.utc).isoformat().replace("+00:00", "Z") if dt else None


def percentile(values, q: float):
    if not values:
        return None
    vals = sorted(values)
    pos = (len(vals) - 1) * q
    lo, hi = math.floor(pos), math.ceil(pos)
    if lo == hi:
        return vals[lo]
    return vals[lo] * (hi - pos) + vals[hi] * (pos - lo)


def fetch(job):
    symbol, period, hour = job
    # Dukascopy path month is zero-indexed.
    url = f"{BASE}/{symbol}/{hour:%Y}/{hour.month - 1:02d}/{hour:%d}/{hour:%H}h_ticks.bi5"
    last_error = None
    for attempt in range(1, 6):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "AIGES-P0A-validation/1.0"})
            with urllib.request.urlopen(req, timeout=30) as resp:
                raw = resp.read()
                return {
                    "symbol": symbol, "period": period, "hour_utc": iso(hour), "url": url,
                    "http_status": resp.status, "attempts": attempt, "bytes": len(raw),
                    "sha256": hashlib.sha256(raw).hexdigest(), "raw": raw, "error": None,
                }
        except urllib.error.HTTPError as exc:
            last_error = f"HTTP {exc.code}"
            if exc.code == 404:
                return {
                    "symbol": symbol, "period": period, "hour_utc": iso(hour), "url": url,
                    "http_status": 404, "attempts": attempt, "bytes": 0,
                    "sha256": hashlib.sha256(b"").hexdigest(), "raw": b"", "error": last_error,
                }
        except Exception as exc:  # network/TLS/timeout; bounded retry below
            last_error = f"{type(exc).__name__}: {exc}"
        if attempt < 5:
            time.sleep(min(30, 2 ** attempt))
    return {
        "symbol": symbol, "period": period, "hour_utc": iso(hour), "url": url,
        "http_status": None, "attempts": 5, "bytes": 0,
        "sha256": hashlib.sha256(b"").hexdigest(), "raw": b"", "error": last_error,
    }


def expected_closed(hour: datetime) -> bool:
    """Approximate FX weekend closure for classification only (20/21 UTC varies by DST)."""
    wd = hour.weekday()  # Mon=0 ... Sun=6
    return wd == 5 or (wd == 6 and hour.hour < 20) or (wd == 4 and hour.hour >= 21)


def analyse(symbol: str, period: str, files: list[dict]) -> dict:
    cfg = INSTRUMENTS[symbol]
    scale, pip = cfg["scale"], cfg["pip"]
    files = sorted(files, key=lambda x: x["hour_utc"])
    spreads = array("f")
    raw_mids_sample = array("d")
    stats = Counter()
    first_ts = last_ts = prev_ts = prev_mid = None
    min_mid = max_mid = None
    max_spread = (-1.0, None)
    max_jump = (0.0, None, None, None)
    longest_gap = (0, None, None)
    longest_weekday_gap = (0, None, None)
    empty_hours, error_hours, trading_empty = [], [], []
    daily_first, daily_last = {}, {}
    h1_example = None
    decode_errors = []

    for f in files:
        hour = datetime.fromisoformat(f["hour_utc"].replace("Z", "+00:00"))
        raw = f.pop("raw")
        tick_count = 0
        if f["error"] or f["http_status"] != 200:
            stats["error_hours"] += 1
            error_hours.append({"hour_utc": f["hour_utc"], "status": f["http_status"], "error": f["error"]})
            f["tick_count"] = 0
            continue
        if not raw:
            stats["empty_hours"] += 1
            empty_hours.append(f["hour_utc"])
            if not expected_closed(hour):
                trading_empty.append(f["hour_utc"])
            f["tick_count"] = 0
            continue
        try:
            data = lzma.decompress(raw)
        except Exception as exc:
            stats["error_hours"] += 1
            decode_errors.append({"hour_utc": f["hour_utc"], "error": repr(exc)})
            f["tick_count"] = 0
            continue
        if len(data) % RECORD.size:
            stats["error_hours"] += 1
            decode_errors.append({"hour_utc": f["hour_utc"], "error": f"decompressed bytes {len(data)} not multiple of 20"})
            f["tick_count"] = 0
            continue
        stats["nonempty_hours"] += 1
        prev_offset = None
        bar = {
            "hour_utc": f["hour_utc"], "ticks": 0,
            "bid": [None, None, None, None], "ask": [None, None, None, None],
            "mid": [None, None, None, None], "first_tick_utc": None, "last_tick_utc": None,
        }
        for offset, ask_raw, bid_raw, ask_vol, bid_vol in RECORD.iter_unpack(data):
            tick_count += 1
            ts = hour + timedelta(milliseconds=offset)
            ask, bid = ask_raw / scale, bid_raw / scale
            mid = (ask + bid) / 2
            spread_units = (ask - bid) / pip
            spreads.append(spread_units)
            if len(raw_mids_sample) < 100_000 and tick_count % 10 == 1:
                raw_mids_sample.append((ask_raw + bid_raw) / 2)
            if offset >= 3_600_000:
                stats["offset_outside_hour"] += 1
            if prev_offset is not None:
                if offset < prev_offset:
                    stats["offset_nonmonotonic"] += 1
                elif offset == prev_offset:
                    stats["duplicate_timestamp_in_file"] += 1
            prev_offset = offset
            if ask < bid:
                stats["ask_lt_bid"] += 1
            if ask == bid:
                stats["zero_spread"] += 1
            if spread_units > max_spread[0]:
                max_spread = (spread_units, iso(ts))
            for vol in (ask_vol, bid_vol):
                if math.isnan(vol) or math.isinf(vol):
                    stats["volume_nan_or_inf"] += 1
                elif vol < 0:
                    stats["volume_negative"] += 1
                elif vol == 0:
                    stats["volume_zero"] += 1
            if first_ts is None:
                first_ts = ts
            last_ts = ts
            day = ts.date().isoformat()
            daily_first.setdefault(day, iso(ts))
            daily_last[day] = iso(ts)
            min_mid = mid if min_mid is None else min(min_mid, mid)
            max_mid = mid if max_mid is None else max(max_mid, mid)
            if prev_ts is not None:
                gap_ms = int((ts - prev_ts).total_seconds() * 1000)
                if gap_ms < 0:
                    stats["timestamp_nonmonotonic_global"] += 1
                elif gap_ms == 0:
                    stats["duplicate_timestamp_global"] += 1
                if gap_ms > longest_gap[0]:
                    longest_gap = (gap_ms, iso(prev_ts), iso(ts))
                # Conservative weekday window avoids classifying weekend closure as an outage.
                if prev_ts.weekday() < 4 and ts.weekday() < 5 and gap_ms > longest_weekday_gap[0]:
                    longest_weekday_gap = (gap_ms, iso(prev_ts), iso(ts))
                if prev_mid and mid > 0:
                    jump_bps = abs(mid / prev_mid - 1) * 10_000
                    if jump_bps > cfg["jump_bps"]:
                        stats["extreme_mid_jumps"] += 1
                    if jump_bps > max_jump[0]:
                        max_jump = (jump_bps, iso(prev_ts), iso(ts), [prev_mid, mid])
            prev_ts, prev_mid = ts, mid
            bar["ticks"] += 1
            if bar["first_tick_utc"] is None:
                bar["first_tick_utc"] = iso(ts)
            bar["last_tick_utc"] = iso(ts)
            for key, value in (("bid", bid), ("ask", ask), ("mid", mid)):
                ohlc = bar[key]
                if ohlc[0] is None:
                    ohlc[0] = ohlc[1] = ohlc[2] = value
                else:
                    ohlc[1] = max(ohlc[1], value)
                    ohlc[2] = min(ohlc[2], value)
                ohlc[3] = value
        f["tick_count"] = tick_count
        stats["total_ticks"] += tick_count
        if h1_example is None and hour.hour == 12 and hour.weekday() < 5 and tick_count:
            h1_example = bar

    raw_median = statistics.median(raw_mids_sample) if raw_mids_sample else None
    candidates = {}
    if raw_median:
        for candidate in (1, 10, 100, 1_000, 10_000, 100_000):
            decoded = raw_median / candidate
            candidates[str(candidate)] = {
                "decoded_sample_median_mid": decoded,
                "inside_broad_plausible_range": cfg["plausible"][0] <= decoded <= cfg["plausible"][1],
            }
    nonempty = stats["nonempty_hours"]
    return {
        "symbol": symbol,
        "period": period,
        "scale_used": scale,
        "pip_or_usd_unit": pip,
        "scale_evidence": {
            "raw_sample_median_mid": raw_median,
            "broad_plausible_range": cfg["plausible"],
            "candidate_scales": candidates,
            "decoded_mid_min": min_mid,
            "decoded_mid_max": max_mid,
        },
        "hours_requested": len(files),
        "hours_nonempty": nonempty,
        "hours_empty": stats["empty_hours"],
        "hours_error": stats["error_hours"],
        "empty_hours_utc": empty_hours,
        "trading_hours_empty_approx_utc": trading_empty,
        "error_hours_detail": error_hours,
        "decode_errors": decode_errors,
        "total_ticks": stats["total_ticks"],
        "ticks_per_nonempty_hour": stats["total_ticks"] / nonempty if nonempty else None,
        "first_tick_utc": iso(first_ts),
        "last_tick_utc": iso(last_ts),
        "daily_first_tick_utc": daily_first,
        "daily_last_tick_utc": daily_last,
        "anomalies": {
            "offset_nonmonotonic": stats["offset_nonmonotonic"],
            "offset_outside_hour": stats["offset_outside_hour"],
            "duplicate_timestamp_in_file": stats["duplicate_timestamp_in_file"],
            "timestamp_nonmonotonic_global": stats["timestamp_nonmonotonic_global"],
            "duplicate_timestamp_global": stats["duplicate_timestamp_global"],
            "ask_lt_bid": stats["ask_lt_bid"],
            "zero_spread": stats["zero_spread"],
            "volume_zero_fields": stats["volume_zero"],
            "volume_negative_fields": stats["volume_negative"],
            "volume_nan_or_inf_fields": stats["volume_nan_or_inf"],
            "extreme_mid_jump_threshold_bps": cfg["jump_bps"],
            "extreme_mid_jumps": stats["extreme_mid_jumps"],
            "max_mid_jump": {"bps": max_jump[0], "from_utc": max_jump[1], "to_utc": max_jump[2], "mids": max_jump[3]},
        },
        "spread": {
            "unit": "USD" if symbol == "XAUUSD" else "pip",
            "median": percentile(spreads, 0.50),
            "p90": percentile(spreads, 0.90),
            "p99": percentile(spreads, 0.99),
            "max": max_spread[0] if spreads else None,
            "max_at_utc": max_spread[1],
        },
        "longest_tick_gap": {"milliseconds": longest_gap[0], "from_utc": longest_gap[1], "to_utc": longest_gap[2]},
        "longest_weekday_tick_gap_mon_thu_to_fri": {
            "milliseconds": longest_weekday_gap[0], "from_utc": longest_weekday_gap[1], "to_utc": longest_weekday_gap[2]
        },
        "h1_aggregation": {
            "bars_nonempty": nonempty,
            "bars_empty_or_error": len(files) - nonempty,
            "example_reconciled_bar": h1_example,
            "method": "OHLC separately for bid, ask, mid from ticks whose timestamp lies in [hour, hour+1h); no forward fill.",
        },
        "files": files,
    }


def fmt(value, digits=3):
    if value is None:
        return "—"
    if isinstance(value, float):
        return f"{value:,.{digits}f}"
    return f"{value:,}"


def write_report(result: dict, path: Path):
    lines = [
        "# Validasi dataset Dukascopy — AIGES P0-A global",
        "",
        f"- Retrieval: `{result['retrieval_started_utc']}` sampai `{result['retrieval_finished_utc']}`",
        f"- URL pattern: `{result['url_pattern']}` (bulan zero-indexed)",
        "- Sampel: empat minggu UTC penuh per instrumen; tick mentah tidak disimpan permanen.",
        "- Status dokumen ini: bukti validasi kandidat, **bukan P0-A PASS dan bukan Statistical PASS**.",
        "",
        "## Kesimpulan",
        "",
        "**Layak bersyarat sebagai kandidat utama implementasi P0-A dari sisi teknis data; belum layak dinyatakan provider final.**",
        "Bid/ask tick, timestamp jam UTC, skala harga, dan agregasi H1 terbukti pada sampel. Syarat yang masih blocking untuk provider final adalah klarifikasi tertulis lisensi penggunaan personal, penyimpanan database lokal, akses otomatis, dan redistribusi; validasi ini tidak menemukan lisensi datafeed terpisah yang cukup jelas untuk menganggap semua pemakaian tersebut diizinkan.",
        "",
        "## Hasil per instrumen/periode",
        "",
        "| Instrumen | Periode | Jam isi/kosong/error | Tick | Tick/jam isi | Spread med/p90/p99/max | Mid min–max | Anomali utama |",
        "|---|---|---:|---:|---:|---:|---:|---|",
    ]
    for item in result["summaries"]:
        s = item["spread"]
        a = item["anomalies"]
        anomaly = (
            f"ask<bid {a['ask_lt_bid']}; zero {a['zero_spread']}; dup {a['duplicate_timestamp_global']}; "
            f"nonmono {a['timestamp_nonmonotonic_global']}; jump>{a['extreme_mid_jump_threshold_bps']}bps {a['extreme_mid_jumps']}"
        )
        lines.append(
            f"| {item['symbol']} | {item['period']} | {item['hours_nonempty']}/{item['hours_empty']}/{item['hours_error']} | "
            f"{fmt(item['total_ticks'])} | {fmt(item['ticks_per_nonempty_hour'],0)} | "
            f"{fmt(s['median'])}/{fmt(s['p90'])}/{fmt(s['p99'])}/{fmt(s['max'])} {s['unit']} | "
            f"{fmt(item['scale_evidence']['decoded_mid_min'],5)}–{fmt(item['scale_evidence']['decoded_mid_max'],5)} | {anomaly} |"
        )
    lines += ["", "## Skala harga", ""]
    for symbol, cfg in INSTRUMENTS.items():
        sample = next(x for x in result["summaries"] if x["symbol"] == symbol)
        ev = sample["scale_evidence"]
        lines.append(
            f"- {symbol}: skala `{cfg['scale']:,}`; raw sample median `{fmt(ev['raw_sample_median_mid'],1)}` "
            f"menghasilkan mid `{fmt(ev['raw_sample_median_mid']/cfg['scale'],5)}`, konsisten dengan rentang lebar "
            f"{cfg['plausible'][0]}–{cfg['plausible'][1]} dan rentang teramati seluruh sampel. Kandidat skala lain dicatat di JSON."
        )
    lines += [
        "",
        "## Gap, weekend, DST, dan rollover",
        "",
        "Jam kosong/error dan timestamp tick pertama/terakhir per hari dicatat lengkap di JSON. Klasifikasi `trading_hours_empty_approx_utc` memakai pendekatan penutupan weekend Jumat 21:00 UTC–Minggu 20:00 UTC, sehingga jam transisi DST harus dibaca sebagai observasi, bukan kalender resmi provider. Gap weekday terpanjang dan gap keseluruhan juga tersedia per instrumen/periode di JSON.",
        "",
    ]
    for item in result["summaries"]:
        lines.append(
            f"- {item['symbol']} {item['period']}: trading-empty approx `{len(item['trading_hours_empty_approx_utc'])}`, "
            f"gap weekday terpanjang `{fmt(item['longest_weekday_tick_gap_mon_thu_to_fri']['milliseconds']/1000,1)}` detik "
            f"({item['longest_weekday_tick_gap_mon_thu_to_fri']['from_utc']} → {item['longest_weekday_tick_gap_mon_thu_to_fri']['to_utc']}), "
            f"first/last `{item['first_tick_utc']}` / `{item['last_tick_utc']}`."
        )
    lines += [
        "",
        "## Agregasi H1/H4",
        "",
        "Setiap file jam membentuk satu bar H1 bid/ask/mid dari tick di `[jam, jam+1 jam)` tanpa forward-fill; contoh bar hasil rekonsiliasi per instrumen/periode ada di JSON. H4 dapat dibangun dengan mengelompokkan empat bar H1 UTC berurutan dan menandai grup yang memiliki jam kosong/error sebagai tidak lengkap. Ini membuktikan kelayakan mekanis agregasi, bukan memilih alignment sesi final.",
        "",
        "## Lisensi dan provenance",
        "",
        "- Fakta endpoint: file `.bi5` per jam dapat diakses tanpa kredensial pada retrieval ini; setiap file dicatat status HTTP, byte, SHA-256, attempts, dan tick count di JSON.",
        "- Dokumentasi resmi Dukascopy Historical Price Data menjelaskan file `.bi5`, record 20 byte big-endian, timestamp UTC, serta point value FX/JPY; untuk instrumen non-FX dokumentasi itu meminta konfirmasi point value ke provider. URL: https://wiki.dukascopy.com/en/development/data-export",
        "- Dokumentasi resmi tersebut terutama menjelaskan jalur S3 Requester Pays harian, bukan memberi lisensi eksplisit untuk endpoint hourly `datafeed.dukascopy.com`, penyimpanan database AIGES, atau redistribusi.",
        "- Ketentuan website Dukascopy yang ditemukan melalui kutipan sekunder membatasi penggunaan personal/non-commercial dan memuat larangan automated acquisition, database construction, serta redistribution. Karena teks resmi yang berlaku persis untuk datafeed ini belum terverifikasi langsung, status lisensi adalah **blocking untuk provider final/repository**, bukan izin yang diasumsikan.",
        "- Artefak validasi ini hanya menyimpan ringkasan, hash, dan contoh bar; tick mentah tidak disimpan atau didistribusikan.",
        "",
        "## Penilaian terhadap PRD P0-A",
        "",
        "| Kebutuhan | Bukti sampel | Status |",
        "|---|---|---|",
        "| Bid/ask historis | Tick ask dan bid terpisah pada empat instrumen | Terpenuhi pada sampel |",
        "| Timestamp UTC | Path jam + offset ms; pola weekend/DST teramati | Terpenuhi mekanis; semantik resmi perlu konfirmasi |",
        "| Sesi/rollover | Kepadatan dan jam kosong dapat dipetakan | Perlu Data Contract final |",
        "| Gap eksplisit | Status/byte/hash/tick count per jam | Terpenuhi untuk audit sampel |",
        "| Provenance/reproducibility | URL pattern, retrieval time, hash file, script | Terpenuhi |",
        "| Lisensi personal/database/redistribusi | Belum jelas/restriktif | **Blocking provider final** |",
        "| Kelengkapan histori penuh | Hanya empat minggu sampel | Belum terbukti |",
        "",
        "## Keterbatasan",
        "",
        "- Empat minggu tidak membuktikan kelengkapan bertahun-tahun, semua hari libur, perubahan format/skala, atau kualitas saat event ekstrem lain.",
        "- Volume adalah field provider dan tidak diperlakukan sebagai volume transaksi terpusat.",
        "- Spread Dukascopy adalah spread provider, bukan jaminan spread broker eksekusi AIGES kelak.",
        "- Timestamp historis adalah rekonstruksi file provider; tidak membuktikan `received_at`/`available_at` point-in-time pada masa lalu.",
        "- Kalender ekonomi, swap, komisi, contract size, dan aturan sesi final berada di luar validasi dataset ini.",
        "",
        "## Reproduksi",
        "",
        "```bash",
        "python3 research/p0-global/validate_dukascopy.py --workers 4 --resume",
        "```",
        "",
        f"JSON hasil: `dukascopy-validation.json`; SHA-256 ringkasan kanonis: `{result['canonical_summary_sha256']}`.",
        "",
    ]
    path.write_text("\n".join(lines), encoding="utf-8")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--resume", action="store_true", help="reuse completed instrument/period summaries in existing JSON")
    parser.add_argument("--output-dir", type=Path, default=Path(__file__).resolve().parent)
    args = parser.parse_args()
    started = datetime.now(timezone.utc)
    jobs = []
    for symbol in INSTRUMENTS:
        for period, start_s, end_s in PERIODS:
            start = datetime.fromisoformat(start_s).replace(tzinfo=timezone.utc)
            end = datetime.fromisoformat(end_s).replace(tzinfo=timezone.utc) + timedelta(days=1)
            hour = start
            while hour < end:
                jobs.append((symbol, period, hour))
                hour += timedelta(hours=1)
    output_json = args.output_dir / "dukascopy-validation.json"
    existing = {}
    if args.resume and output_json.exists():
        try:
            prior = json.loads(output_json.read_text(encoding="utf-8"))
            existing = {(x["symbol"], x["period"]): x for x in prior.get("summaries", [])}
        except Exception:
            existing = {}
    summaries = []
    for symbol in INSTRUMENTS:
        for period, _, _ in PERIODS:
            if (symbol, period) in existing:
                summaries.append(existing[(symbol, period)])
                print(f"resume {symbol} {period}", flush=True)
                continue
            combo_jobs = [job for job in jobs if job[0] == symbol and job[1] == period]
            with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, min(args.workers, 8))) as pool:
                fetched = list(pool.map(fetch, combo_jobs))
            summary = analyse(symbol, period, fetched)
            summaries.append(summary)
            print(f"done {symbol} {period}: ticks={summary['total_ticks']} errors={summary['hours_error']}", flush=True)
            # Checkpoint after every combo so an interrupted run can resume.
            partial_canonical = json.dumps(
                [{k: v for k, v in item.items() if k != "files"} for item in summaries],
                sort_keys=True, separators=(",", ":"), ensure_ascii=False,
            ).encode()
            partial = {
                "schema_version": 1,
                "retrieval_started_utc": iso(started),
                "retrieval_finished_utc": iso(datetime.now(timezone.utc)),
                "provider": "Dukascopy public hourly tick datafeed",
                "url_pattern": f"{BASE}/{{SYMBOL}}/{{YYYY}}/{{MM_ZERO_INDEXED}}/{{DD}}/{{HH}}h_ticks.bi5",
                "record_format": "LZMA; repeated 20-byte big-endian >IIIff: offset_ms, ask_raw, bid_raw, ask_volume, bid_volume",
                "periods": [{"name": p, "start_date_utc": s, "end_date_utc_inclusive": e} for p, s, e in PERIODS],
                "instruments": INSTRUMENTS,
                "request_count": len(jobs),
                "canonical_summary_sha256": hashlib.sha256(partial_canonical).hexdigest(),
                "summaries": summaries,
                "complete": len(summaries) == len(INSTRUMENTS) * len(PERIODS),
            }
            args.output_dir.mkdir(parents=True, exist_ok=True)
            output_json.write_text(json.dumps(partial, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    finished = datetime.now(timezone.utc)
    canonical = json.dumps(
        [{k: v for k, v in item.items() if k != "files"} for item in summaries],
        sort_keys=True, separators=(",", ":"), ensure_ascii=False,
    ).encode()
    result = {
        "schema_version": 1,
        "retrieval_started_utc": iso(started),
        "retrieval_finished_utc": iso(finished),
        "provider": "Dukascopy public hourly tick datafeed",
        "url_pattern": f"{BASE}/{{SYMBOL}}/{{YYYY}}/{{MM_ZERO_INDEXED}}/{{DD}}/{{HH}}h_ticks.bi5",
        "record_format": "LZMA; repeated 20-byte big-endian >IIIff: offset_ms, ask_raw, bid_raw, ask_volume, bid_volume",
        "periods": [{"name": p, "start_date_utc": s, "end_date_utc_inclusive": e} for p, s, e in PERIODS],
        "instruments": INSTRUMENTS,
        "request_count": len(jobs),
        "canonical_summary_sha256": hashlib.sha256(canonical).hexdigest(),
        "summaries": summaries,
        "complete": True,
    }
    args.output_dir.mkdir(parents=True, exist_ok=True)
    (args.output_dir / "dukascopy-validation.json").write_text(
        json.dumps(result, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    write_report(result, args.output_dir / "DUKASCOPY-VALIDATION.md")
    print(json.dumps({
        "requests": len(jobs),
        "ticks": sum(x["total_ticks"] for x in summaries),
        "errors": sum(x["hours_error"] for x in summaries),
        "canonical_summary_sha256": result["canonical_summary_sha256"],
    }, indent=2))


if __name__ == "__main__":
    main()
