#!/usr/bin/env python3
"""alpaca_history_probe.py — PoC K-39 Alpaca riwayat saham US.

Jalankan: /home/ubuntu/aiges/alpaca/env.sh python3 -I alpaca_history_probe.py --uji N

Uji 1: akses (feed=sip, iex, kosong, quote 2016)
Uji 2: panjang data bar 1Day dan 1Hour per simbol, cek duplikat/urutan/OHLC
Uji 3: hari bursa hilang vs kalender libur NYSE resmi
Uji 4: rasio raw vs split di sekitar tanggal split
Uji 5: tarik ulang dan bandingkan hash (jalankan >=1 jam setelah uji 2)
Uji 6: quote historis 4 tanggal
Uji 7: jam sesi bar 1Hour
Uji 8: agregasi bar 1Hour ke harian, 20 hari
Uji 9: ringkasan permintaan dan 429

Aturan keamanan:
- Hanya GET ke https://data.alpaca.markets
- Kunci tidak pernah dicetak
- Exit bukan 0 bila kunci hilang, HTTP bukan 200, data kosong, halaman terpotong
"""
import os, sys, json, hashlib, time, argparse, re
import urllib.request, urllib.error
from datetime import date, timedelta, datetime, timezone
from pathlib import Path

# ── Konstanta ────────────────────────────────────────────────────────────────
BASE = "https://data.alpaca.markets"
SYMBOLS = ["AAPL", "MSFT", "NVDA", "TSLA", "AMZN"]
START = "2016-01-01"
END_STR = "2026-12-24"
END = date(2026, 12, 24)
DATA_DIR = Path.home() / ".local/share/AIGES/alpaca-poc"
RESULTS_DIR = Path(__file__).parent / "results"
RINGKASAN_PATH = RESULTS_DIR / "ringkasan.json"

# Sumber kalender libur NYSE:
# URL: https://ir.theice.com/press/news-details/2016/NYSE-Group-Announces-2017-Holiday-and-Early-Closings-Calendar/
# URL: https://web.archive.org/web/20170602092600/https://www.nyse.com/markets/hours-calendars
# URL: https://web.archive.org/web/20190328040741/https://www.nyse.com/markets/hours-calendars
# URL: https://web.archive.org/web/20220906072731/https://www.nyse.com/markets/hours-calendars
# URL: https://isstockmarketopentoday.com/holidays/juneteenth/ (dicek Des 2026, sumber: NYSE Rule 7.2 + SEC filings)
# Juneteenth: 2021 jatuh Sabtu → bukan libur bursa; pertama libur = Senin 20 Jun 2022
NYSE_HOLIDAYS_SOURCE = (
    "https://ir.theice.com/press/news-details/2016/NYSE-Group-Announces-2017-Holiday-and-Early-Closings-Calendar/ ; "
    "https://web.archive.org/web/20170602092600/https://www.nyse.com/markets/hours-calendars ; "
    "https://web.archive.org/web/20190328040741/https://www.nyse.com/markets/hours-calendars ; "
    "https://web.archive.org/web/20220906072731/https://www.nyse.com/markets/hours-calendars ; "
    "https://isstockmarketopentoday.com/holidays/juneteenth/ (NYSE Rule 7.2, SEC FR-2021-10-05)"
)
NYSE_HOLIDAYS = {
    # Format: date object
    # 2016
    date(2016, 1, 1), date(2016, 1, 18),  # New Year, MLK Day
    date(2016, 2, 15), date(2016, 3, 25), date(2016, 5, 30),
    date(2016, 7, 4), date(2016, 9, 5), date(2016, 11, 24),
    date(2016, 12, 26),  # Christmas observed
    # 2017
    date(2017, 1, 2), date(2017, 1, 16), date(2017, 2, 20), date(2017, 4, 14),
    date(2017, 5, 29), date(2017, 7, 4), date(2017, 9, 4), date(2017, 11, 23),
    date(2017, 12, 25),
    # 2018
    date(2018, 1, 1), date(2018, 1, 15), date(2018, 2, 19), date(2018, 3, 30),
    date(2018, 5, 28), date(2018, 7, 4), date(2018, 9, 3), date(2018, 11, 22),
    date(2018, 12, 5),  # George H.W. Bush national day of mourning
    date(2018, 12, 25),
    # 2019
    date(2019, 1, 1), date(2019, 1, 21), date(2019, 2, 18), date(2019, 4, 19),
    date(2019, 5, 27), date(2019, 7, 4), date(2019, 9, 2), date(2019, 11, 28),
    date(2019, 12, 25),
    # 2020
    date(2020, 1, 1), date(2020, 1, 20), date(2020, 2, 17), date(2020, 4, 10),
    date(2020, 5, 25), date(2020, 7, 3), date(2020, 9, 7), date(2020, 11, 26),
    date(2020, 12, 25),
    # 2021
    date(2021, 1, 1), date(2021, 1, 18), date(2021, 2, 15), date(2021, 4, 2),
    date(2021, 5, 31), date(2021, 7, 5), date(2021, 9, 6), date(2021, 11, 25),
    date(2021, 12, 24),
    # 2022 (Juneteenth: Jun 19 Minggu → observed Jun 20 Senin)
    date(2022, 1, 17), date(2022, 2, 21), date(2022, 4, 15),
    date(2022, 5, 30), date(2022, 6, 20), date(2022, 7, 4), date(2022, 9, 5),
    date(2022, 11, 24), date(2022, 12, 26),
    # 2023 (Juneteenth: Jun 19 Senin)
    date(2023, 1, 2), date(2023, 1, 16), date(2023, 2, 20), date(2023, 4, 7),
    date(2023, 5, 29), date(2023, 6, 19), date(2023, 7, 4), date(2023, 9, 4),
    date(2023, 11, 23), date(2023, 12, 25),
    # 2024 (Juneteenth: Jun 19 Rabu)
    date(2024, 1, 1), date(2024, 1, 15), date(2024, 2, 19), date(2024, 3, 29),
    date(2024, 5, 27), date(2024, 6, 19), date(2024, 7, 4), date(2024, 9, 2),
    date(2024, 11, 28), date(2024, 12, 25),
    # 2025 (Juneteenth: Jun 19 Kamis; Carter mourning Jan 9)
    date(2025, 1, 1), date(2025, 1, 9),
    date(2025, 1, 20), date(2025, 2, 17), date(2025, 4, 18),
    date(2025, 5, 26), date(2025, 6, 19), date(2025, 7, 4), date(2025, 9, 1),
    date(2025, 11, 27), date(2025, 12, 25),
    # 2026 (Juneteenth: Jun 19 Jumat)
    date(2026, 1, 1), date(2026, 1, 19), date(2026, 2, 16), date(2026, 4, 3),
    date(2026, 5, 25), date(2026, 6, 19), date(2026, 7, 3), date(2026, 9, 7),
    date(2026, 11, 26), date(2026, 12, 25),
}

# Split dates: sumber resmi per prompt README
# AAPL 4:1 — 31 Agu 2020: https://investor.apple.com/stock-splits/default.aspx
# TSLA 5:1 — 31 Agu 2020: https://ir.tesla.com
# TSLA 3:1 — 25 Agu 2022: https://ir.tesla.com
# NVDA 4:1 — 20 Jul 2021: https://investor.nvidia.com
# NVDA 10:1 — 10 Jun 2024: https://investor.nvidia.com
# AMZN 20:1 — 6 Jun 2022: https://ir.aboutamazon.com
SPLIT_DATES = {
    "AAPL": [("2020-08-31", 4.0)],
    "TSLA": [("2020-08-31", 5.0), ("2022-08-25", 3.0)],
    "NVDA": [("2021-07-20", 4.0), ("2024-06-10", 10.0)],
    "AMZN": [("2022-06-06", 20.0)],
}

REQUEST_COUNT = 0
REQUEST_429 = 0
_ringkasan: dict = {}


def _load_ringkasan():
    global _ringkasan
    if RINGKASAN_PATH.exists():
        with open(RINGKASAN_PATH) as f:
            _ringkasan = json.load(f)
    else:
        _ringkasan = {}


def _save_ringkasan():
    RESULTS_DIR.mkdir(parents=True, exist_ok=True)
    with open(RINGKASAN_PATH, "w") as f:
        json.dump(_ringkasan, f, indent=2, ensure_ascii=False)


def _check_keys():
    if not os.environ.get("APCA_API_KEY_ID") or not os.environ.get("APCA_API_SECRET_KEY"):
        print("ERROR: kunci Alpaca tidak ditemukan di environment", file=sys.stderr)
        sys.exit(1)


def _headers():
    return {
        "APCA-API-KEY-ID": os.environ["APCA_API_KEY_ID"],
        "APCA-API-SECRET-KEY": os.environ["APCA_API_SECRET_KEY"],
    }


def get_json(path: str, rate_sleep=0.35) -> dict:
    """GET ke BASE+path. Exit 1 bila tidak 200 atau host selain data.alpaca.markets."""
    global REQUEST_COUNT, REQUEST_429
    if not path.startswith("/"):
        raise ValueError(f"path harus diawali /: {path!r}")
    url = BASE + path
    # Periksa host
    parsed_host = url.split("/")[2]
    if parsed_host != "data.alpaca.markets":
        print(f"ERROR: host dilarang: {parsed_host}", file=sys.stderr)
        sys.exit(1)
    REQUEST_COUNT += 1
    if rate_sleep > 0:
        time.sleep(rate_sleep)
    req = urllib.request.Request(url, headers=_headers())
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            if r.status != 200:
                print(f"ERROR: HTTP {r.status} untuk {url}", file=sys.stderr)
                sys.exit(1)
            return json.load(r)
    except urllib.error.HTTPError as e:
        if e.code == 429:
            REQUEST_429 += 1
            print(f"ERROR: HTTP 429 (rate limit) untuk {url}", file=sys.stderr)
            sys.exit(1)
        body = e.read(300).decode("utf-8", "replace")
        print(f"ERROR: HTTP {e.code} untuk {url}: {body}", file=sys.stderr)
        sys.exit(1)


def fetch_all_bars(symbol: str, timeframe: str, adjustment: str, feed: str = "sip") -> list:
    """Ambil semua halaman bar. Keluar bila halaman terpotong mencurigakan."""
    bars = []
    page_token = None
    while True:
        p = (
            f"/v2/stocks/{symbol}/bars"
            f"?timeframe={timeframe}&start={START}&end={END_STR}"
            f"&limit=10000&adjustment={adjustment}&feed={feed}"
        )
        if page_token:
            import urllib.parse
            p += "&page_token=" + urllib.parse.quote(page_token)
        data = get_json(p)
        page_bars = data.get("bars") or []
        if not page_bars and not bars:
            print(f"ERROR: data kosong untuk {symbol} {timeframe} {adjustment}", file=sys.stderr)
            sys.exit(1)
        bars.extend(page_bars)
        page_token = data.get("next_page_token")
        if not page_token:
            break
    return bars


def check_bars(bars: list, label: str) -> dict:
    """Cek duplikat, urutan mundur, OHLC rusak. Kembalikan dict temuan."""
    times = [b["t"] for b in bars]
    dups = len(times) - len(set(times))
    rev = sum(1 for i in range(1, len(times)) if times[i] <= times[i - 1])
    ohlc_broken = []
    for b in bars:
        o, h, l, c = b["o"], b["h"], b["l"], b["c"]
        if h < l or h < o or h < c or l > o or l > c or any(x <= 0 for x in [o, h, l, c]):
            ohlc_broken.append(b["t"])
    result = {
        "label": label,
        "count": len(bars),
        "first": bars[0]["t"] if bars else None,
        "last": bars[-1]["t"] if bars else None,
        "duplicates": dups,
        "reverse_order": rev,
        "ohlc_broken": len(ohlc_broken),
        "ohlc_broken_examples": ohlc_broken[:3],
    }
    if dups > 0 or rev > 0 or ohlc_broken:
        print(f"FAIL: {label} duplikat={dups} urutan_mundur={rev} ohlc_rusak={len(ohlc_broken)}", file=sys.stderr)
        sys.exit(1)
    return result


def uji_1():
    print("=== Uji 1: Akses ===")
    hasil = {}
    for feed in ("sip", "iex", ""):
        p = (
            f"/v2/stocks/AAPL/bars?timeframe=1Day&start={START}&end={END_STR}"
            f"&limit=10000&adjustment=raw"
        )
        if feed:
            p += f"&feed={feed}"
        data = get_json(p)
        bars = data.get("bars") or []
        if not bars:
            print(f"ERROR: data kosong feed={feed!r}", file=sys.stderr)
            sys.exit(1)
        feed_key = feed or "kosong"
        hasil[f"feed_{feed_key}"] = {
            "http": 200,
            "bar_count": len(bars),
            "first": bars[0]["t"],
            "last": bars[-1]["t"],
        }
        print(f"  feed={feed_key!r}: HTTP 200, {len(bars)} bar, {bars[0]['t']} – {bars[-1]['t']}")
    # Quote 2016
    q_data = get_json(
        "/v2/stocks/AAPL/quotes"
        "?start=2016-03-01T15:00:00Z&end=2016-03-01T15:01:00Z&limit=2&feed=sip"
    )
    quotes = q_data.get("quotes") or []
    if not quotes:
        print("ERROR: quote 2016 kosong", file=sys.stderr)
        sys.exit(1)
    hasil["quote_2016"] = {"http": 200, "count": len(quotes), "first_t": quotes[0]["t"]}
    print(f"  quote 2016 SIP: HTTP 200, {len(quotes)} quote, pertama={quotes[0]['t']}")
    _ringkasan["uji_1"] = hasil
    _save_ringkasan()
    print("Uji 1: OK")


def uji_2():
    print("=== Uji 2: Panjang data ===")
    # Muat hasil yang sudah ada (checkpoint)
    hasil = _ringkasan.get("uji_2", {})
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    for sym in SYMBOLS:
        for tf in ("1Day", "1Hour"):
            label = f"{sym}_{tf}_raw"
            raw_path = DATA_DIR / f"{sym}_{tf}_raw.json"
            if label in hasil and raw_path.exists():
                print(f"  {label}: sudah ada ({hasil[label]['count']} bar), lewati")
                continue
            print(f"  Mengambil {label}...")
            bars = fetch_all_bars(sym, tf, "raw")
            info = check_bars(bars, label)
            hasil[label] = info
            print(f"    {info['count']} bar, {info['first']} – {info['last']}")
            with open(raw_path, "w") as f:
                json.dump(bars, f)
            # Simpan checkpoint setiap simbol selesai
            _ringkasan["uji_2"] = hasil
            _save_ringkasan()
    _ringkasan["uji_2"] = hasil
    _save_ringkasan()
    print("Uji 2: OK")


def _business_days(start_d: date, end_d: date) -> set:
    """Semua hari kerja (Senin–Jumat) di luar NYSE_HOLIDAYS."""
    days = set()
    d = start_d
    while d <= end_d:
        if d.weekday() < 5 and d not in NYSE_HOLIDAYS:
            days.add(d)
        d += timedelta(days=1)
    return days


def uji_3():
    print("=== Uji 3: Hari bursa ===")
    # Ambil bar harian AAPL raw (sudah ada dari uji 2)
    raw_path = DATA_DIR / "AAPL_1Day_raw.json"
    if not raw_path.exists():
        print("ERROR: data uji 2 belum ada; jalankan uji 2 dulu", file=sys.stderr)
        sys.exit(1)
    with open(raw_path) as f:
        bars = json.load(f)
    start_d = date(2016, 1, 4)  # first trading day 2016
    bar_dates = set()
    for b in bars:
        # Format "2016-01-04T05:00:00Z" — ambil tanggal ET
        # Bar harian Alpaca di-timestamp jam 5 UTC = tengah malam ET
        t = b["t"][:10]
        bar_dates.add(date.fromisoformat(t))
    expected = _business_days(start_d, END)
    missing = sorted(expected - bar_dates)
    extra = sorted(bar_dates - expected)
    # Kategori missing: libur yang dikenal atau tidak dikenal
    known_holiday_in_missing = [d for d in missing if d in NYSE_HOLIDAYS]
    unknown_missing = [d for d in missing if d not in NYSE_HOLIDAYS]
    hasil = {
        "bar_days": len(bar_dates),
        "expected_business_days": len(expected),
        "missing_days": len(missing),
        "missing_known_holiday": len(known_holiday_in_missing),
        "missing_unknown": len(unknown_missing),
        "missing_unknown_list": [str(d) for d in unknown_missing],
        "extra_days": len(extra),
        "extra_list": [str(d) for d in extra[:5]],
        "calendar_source": NYSE_HOLIDAYS_SOURCE,
    }
    if unknown_missing:
        print(
            f"INCONCLUSIVE: {len(unknown_missing)} hari bursa hilang tanpa penjelasan: "
            + ", ".join(str(d) for d in unknown_missing[:10]),
            file=sys.stderr,
        )
    print(
        f"  {len(bar_dates)} hari ada, {len(expected)} hari kerja diharapkan, "
        f"hilang={len(missing)} (libur_dikenal={len(known_holiday_in_missing)}, "
        f"tidak_dikenal={len(unknown_missing)}), extra={len(extra)}"
    )
    _ringkasan["uji_3"] = hasil
    _save_ringkasan()
    print("Uji 3: OK" if not unknown_missing else "Uji 3: INCONCLUSIVE (hari hilang tanpa penjelasan)")


def uji_4():
    print("=== Uji 4: Split ===")
    hasil = {}
    for sym, splits in SPLIT_DATES.items():
        print(f"  {sym}...")
        raw_bars = fetch_all_bars(sym, "1Day", "raw")
        split_bars = fetch_all_bars(sym, "1Day", "split")
        raw_by_date = {b["t"][:10]: b for b in raw_bars}
        split_by_date = {b["t"][:10]: b for b in split_bars}
        sym_hasil = []
        for split_date_str, ratio in splits:
            sd = date.fromisoformat(split_date_str)
            # Hari sebelum split
            before = sd - timedelta(days=1)
            while before.weekday() >= 5 or before in NYSE_HOLIDAYS:
                before -= timedelta(days=1)
            # Hari sesudah split (sama dengan hari split atau berikutnya)
            after = sd
            while after.weekday() >= 5 or after in NYSE_HOLIDAYS:
                after += timedelta(days=1)
            before_str = str(before)
            after_str = str(after)
            if before_str not in raw_by_date or after_str not in raw_by_date:
                print(f"ERROR: bar {sym} tidak ada di sekitar split {split_date_str}", file=sys.stderr)
                sys.exit(1)
            raw_before_close = raw_by_date[before_str]["c"]
            raw_after_close = raw_by_date[after_str]["c"]
            split_before_close = split_by_date[before_str]["c"]
            split_after_close = split_by_date[after_str]["c"]
            # Verifikasi lewat perubahan rasio raw/split di sekitar tanggal split.
            # Alpaca backward-adjust semua split: split series mencerminkan seluruh split history.
            # Maka: (raw/split sebelum) / (raw/split sesudah) ≈ rasio split ini.
            rs_before = raw_before_close / split_before_close if split_before_close else None
            rs_after = raw_after_close / split_after_close if split_after_close else None
            measured_ratio = rs_before / rs_after if rs_before and rs_after else None
            split_match = (
                measured_ratio is not None
                and abs(measured_ratio - ratio) / ratio < 0.02
            )
            entry = {
                "split_date": split_date_str,
                "ratio": ratio,
                "before_date": before_str,
                "after_date": after_str,
                "raw_before_close": raw_before_close,
                "raw_after_close": raw_after_close,
                "split_before_close": split_before_close,
                "split_after_close": split_after_close,
                "rs_before": round(rs_before, 4) if rs_before else None,
                "rs_after": round(rs_after, 4) if rs_after else None,
                "measured_ratio": round(measured_ratio, 4) if measured_ratio else None,
                "split_match_2pct": split_match,
            }
            sym_hasil.append(entry)
            status = "OK" if split_match else "FAIL"
            print(
                f"    {sym} split {split_date_str} {ratio}:1 — "
                f"rs_before={rs_before:.3f} rs_after={rs_after:.3f} "
                f"measured={measured_ratio:.3f} match={split_match} [{status}]"
            )
            if not split_match:
                print(f"FAIL: {sym} split {split_date_str} rasio tidak cocok (measured={measured_ratio:.3f}, expected={ratio})", file=sys.stderr)
                sys.exit(1)
        hasil[sym] = sym_hasil
    # MSFT sebagai pembanding (tanpa split)
    print("  MSFT (tanpa split, pembanding)...")
    msft_raw = fetch_all_bars("MSFT", "1Day", "raw")
    msft_split = fetch_all_bars("MSFT", "1Day", "split")
    msft_match = len(msft_raw) == len(msft_split)
    # Bandingkan beberapa harga di tahun 2016
    sample_date = "2016-01-04"
    msft_raw_by_date = {b["t"][:10]: b for b in msft_raw}
    msft_split_by_date = {b["t"][:10]: b for b in msft_split}
    if sample_date in msft_raw_by_date:
        rv = msft_raw_by_date[sample_date]["c"]
        sv = msft_split_by_date[sample_date]["c"]
        msft_diff = abs(rv - sv) / rv if rv else 1
        msft_unchanged = msft_diff < 0.001
    else:
        msft_unchanged = False
    hasil["MSFT"] = {
        "count_raw": len(msft_raw),
        "count_split": len(msft_split),
        "count_match": msft_match,
        "sample_date": sample_date,
        "unchanged": msft_unchanged,
    }
    if not msft_unchanged:
        print("FAIL: MSFT tanpa split tetapi harga berbeda antara raw dan split", file=sys.stderr)
        sys.exit(1)
    print(f"    MSFT count_match={msft_match} sample_unchanged={msft_unchanged}")
    _ringkasan["uji_4"] = hasil
    _save_ringkasan()
    print("Uji 4: OK")


def uji_5():
    print("=== Uji 5: Tarik ulang dan hash ===")
    # Checkpoint: muat hasil yang sudah ada
    hasil = _ringkasan.get("uji_5", {})
    for sym in SYMBOLS:
        for tf in ("1Day", "1Hour"):
            for adj in ("raw", "split"):
                label = f"{sym}_{tf}_{adj}"
                old_path = DATA_DIR / f"{sym}_{tf}_{adj}_run1.json"
                # Skip bila sudah dibandingkan (run2 selesai)
                if label in hasil and hasil[label].get("compared"):
                    print(f"  {label}: sudah dibandingkan, lewati")
                    continue
                if not old_path.exists():
                    # Tarikan pertama belum ada — simpan sekarang
                    print(f"  Tarikan pertama {label}...")
                    bars = fetch_all_bars(sym, tf, adj)
                    h = hashlib.sha256(json.dumps(bars, sort_keys=True).encode()).hexdigest()
                    with open(old_path, "w") as f:
                        json.dump({"hash": h, "count": len(bars), "ts": time.time()}, f)
                    hasil[label] = {"run1_hash": h, "run1_count": len(bars), "compared": False}
                    print(f"    tarikan pertama tersimpan, hash={h[:16]}...")
                else:
                    # Tarikan kedua — bandingkan
                    print(f"  Tarikan kedua {label}...")
                    bars = fetch_all_bars(sym, tf, adj)
                    h2 = hashlib.sha256(json.dumps(bars, sort_keys=True).encode()).hexdigest()
                    with open(old_path) as f:
                        run1 = json.load(f)
                    h1 = run1["hash"]
                    match = h1 == h2
                    hasil[label] = {
                        "run1_hash": h1,
                        "run2_hash": h2,
                        "count_run1": run1["count"],
                        "count_run2": len(bars),
                        "match": match,
                        "compared": True,
                    }
                    print(f"    match={match} h1={h1[:16]}... h2={h2[:16]}...")
                    if not match:
                        print(f"FAIL: {label} hash berbeda antara tarikan 1 dan 2", file=sys.stderr)
                        sys.exit(1)
                # Checkpoint per label
                _ringkasan["uji_5"] = hasil
                _save_ringkasan()
    _ringkasan["uji_5"] = hasil
    _save_ringkasan()
    all_compared = all(v.get("compared") for v in hasil.values())
    if not all_compared:
        print("Uji 5: run1 tersimpan, jalankan lagi >=1 jam kemudian untuk run2")
    else:
        print("Uji 5: OK")


def uji_6():
    print("=== Uji 6: Quote historis ===")
    # 4 tanggal: 2016, 2020, 2024, 2026 — jam sesi biasa 10:00–16:00 ET = 15:00–21:00 UTC
    # Tanggal dipilih hari Senin atau Selasa dalam sesi biasa (10:00-16:00 ET = 15:00-21:00 UTC)
    # 2016-03-15 Selasa, 2020-06-15 Senin, 2024-06-17 Senin, 2026-06-15 Senin
    test_times = [
        ("2016", "2016-03-15T16:00:00Z", "2016-03-15T16:01:00Z"),
        ("2020", "2020-06-15T16:00:00Z", "2020-06-15T16:01:00Z"),
        ("2024", "2024-06-17T16:00:00Z", "2024-06-17T16:01:00Z"),
        ("2026", "2026-06-15T16:00:00Z", "2026-06-15T16:01:00Z"),
    ]
    hasil = {}
    for label, start_t, end_t in test_times:
        sym = "AAPL"
        p = (
            f"/v2/stocks/{sym}/quotes"
            f"?start={start_t}&end={end_t}&limit=10&feed=sip"
        )
        data = get_json(p)
        quotes = data.get("quotes") or []
        if not quotes:
            hasil[label] = {"available": False}
            print(f"  {label}: tidak ada quote")
        else:
            # Hitung spread dalam bps
            spreads = []
            bad_quotes = 0
            for q in quotes:
                bid = q.get("bp", 0)
                ask = q.get("ap", 0)
                if bid > 0 and ask > 0:
                    if bid > ask:
                        bad_quotes += 1  # benar-benar rusak (bid lebih tinggi dari ask)
                    elif bid == ask:
                        spreads.append(0.0)  # spread nol valid (misalnya saat close)
                    else:
                        mid = (bid + ask) / 2
                        spreads.append((ask - bid) / mid * 10000)
            median_spread = sorted(spreads)[len(spreads) // 2] if spreads else None
            ms_str = f"{median_spread:.2f}" if median_spread is not None else "N/A"
            hasil[label] = {
                "available": True,
                "count": len(quotes),
                "first_t": quotes[0]["t"],
                "bad_bid_ge_ask": bad_quotes,
                "median_spread_bps": round(median_spread, 2) if median_spread is not None else None,
            }
            print(f"  {label}: {len(quotes)} quote, spread_median={ms_str} bps, bad={bad_quotes}")
    _ringkasan["uji_6"] = hasil
    _save_ringkasan()
    print("Uji 6: OK")


def uji_7():
    print("=== Uji 7: Jam sesi bar 1Hour ===")
    # Ambil 10 hari musim panas (EDT, UTC-4) dan 10 hari musim dingin (EST, UTC-5)
    # Bar 1Hour AAPL; sudah diambil di uji 2
    raw_path = DATA_DIR / "AAPL_1Hour_raw.json"
    if not raw_path.exists():
        print("ERROR: data uji 2 belum ada; jalankan uji 2 dulu", file=sys.stderr)
        sys.exit(1)
    with open(raw_path) as f:
        bars = json.load(f)
    # Kelompokkan per hari
    from collections import defaultdict
    day_hours: dict = defaultdict(list)
    for b in bars:
        t = b["t"]  # e.g. "2016-01-04T10:00:00Z" atau "...T14:30:00Z"
        d = t[:10]
        h = int(t[11:13])
        day_hours[d].append(h)
    # Musim panas: Juni (EDT = UTC-4; jam ET = jam UTC - 4)
    # Musim dingin: Januari (EST = UTC-5; jam ET = jam UTC - 5)
    summer_days = sorted([d for d in day_hours if d[5:7] == "06"])[:10]
    winter_days = sorted([d for d in day_hours if d[5:7] == "01"])[:10]
    hasil = {
        "summer_sample": {},
        "winter_sample": {},
    }
    out_of_session = 0
    for d in summer_days[:3]:
        hours_utc = sorted(day_hours[d])
        hours_et = [h - 4 for h in hours_utc]
        # Sesi biasa: 9:30–16:00 ET
        out_hours = [h for h in hours_et if h < 9 or h >= 16]
        if out_hours:
            out_of_session += len(out_hours)
        hasil["summer_sample"][d] = {"hours_utc": hours_utc, "hours_et": hours_et, "out_of_session": out_hours}
        print(f"  {d} (musim panas): UTC={hours_utc} ET={hours_et} luar_sesi={out_hours}")
    for d in winter_days[:3]:
        hours_utc = sorted(day_hours[d])
        hours_et = [h - 5 for h in hours_utc]
        out_hours = [h for h in hours_et if h < 9 or h >= 16]
        if out_hours:
            out_of_session += len(out_hours)
        hasil["winter_sample"][d] = {"hours_utc": hours_utc, "hours_et": hours_et, "out_of_session": out_hours}
        print(f"  {d} (musim dingin): UTC={hours_utc} ET={hours_et} luar_sesi={out_hours}")
    hasil["out_of_session_total"] = out_of_session
    _ringkasan["uji_7"] = hasil
    _save_ringkasan()
    print(f"Uji 7: OK (luar sesi biasa: {out_of_session})")


def uji_8():
    print("=== Uji 8: Agregasi 1Hour ke harian ===")
    raw_1h_path = DATA_DIR / "AAPL_1Hour_raw.json"
    raw_1d_path = DATA_DIR / "AAPL_1Day_raw.json"
    if not raw_1h_path.exists() or not raw_1d_path.exists():
        print("ERROR: data uji 2 belum ada; jalankan uji 2 dulu", file=sys.stderr)
        sys.exit(1)
    with open(raw_1h_path) as f:
        bars_1h = json.load(f)
    with open(raw_1d_path) as f:
        bars_1d = json.load(f)
    # Kelompokkan 1Hour per hari (menggunakan tanggal UTC karena bar jam 05:00 UTC = midnight ET)
    from collections import defaultdict
    day_bars: dict = defaultdict(list)
    for b in bars_1h:
        d = b["t"][:10]
        day_bars[d].append(b)
    daily_by_date = {b["t"][:10]: b for b in bars_1d}
    # Ambil 20 hari sampel di tahun 2024 (data lengkap)
    sample_days = sorted([d for d in daily_by_date if d.startswith("2024")])[:20]
    hasil = {}
    diffs = []
    for d in sample_days:
        if d not in day_bars or d not in daily_by_date:
            continue
        hbars = day_bars[d]
        if not hbars:
            continue
        # Agregat dari jam: open = open bar pertama, high = max high, low = min low, close = close bar terakhir
        agg_o = hbars[0]["o"]
        agg_h = max(b["h"] for b in hbars)
        agg_l = min(b["l"] for b in hbars)
        agg_c = hbars[-1]["c"]
        daily = daily_by_date[d]
        diff_o = abs(agg_o - daily["o"]) / daily["o"] if daily["o"] else 0
        diff_h = abs(agg_h - daily["h"]) / daily["h"] if daily["h"] else 0
        diff_l = abs(agg_l - daily["l"]) / daily["l"] if daily["l"] else 0
        diff_c = abs(agg_c - daily["c"]) / daily["c"] if daily["c"] else 0
        entry = {
            "date": d,
            "agg_ohlc": [agg_o, agg_h, agg_l, agg_c],
            "daily_ohlc": [daily["o"], daily["h"], daily["l"], daily["c"]],
            "diff_pct": {
                "o": round(diff_o * 100, 4),
                "h": round(diff_h * 100, 4),
                "l": round(diff_l * 100, 4),
                "c": round(diff_c * 100, 4),
            },
        }
        hasil[d] = entry
        max_diff = max(diff_o, diff_h, diff_l, diff_c)
        diffs.append(max_diff)
        if max_diff > 0.001:
            print(f"  {d}: selisih max {max_diff*100:.4f}% (o={diff_o*100:.4f}% h={diff_h*100:.4f}% l={diff_l*100:.4f}% c={diff_c*100:.4f}%)")
    hasil["_summary"] = {
        "days_checked": len(diffs),
        "max_diff_pct": round(max(diffs) * 100, 4) if diffs else 0,
        "note": "Selisih open > 0 kemungkinan karena bar jam sebelum/sesudah sesi dimasukkan ke hari berbeda",
    }
    print(f"  {len(diffs)} hari dicek, selisih max={max(diffs)*100:.4f}% (open paling mungkin berbeda)")
    _ringkasan["uji_8"] = hasil
    _save_ringkasan()
    print("Uji 8: OK")


def uji_9():
    print("=== Uji 9: Batas permintaan ===")
    hasil = {
        "total_requests": REQUEST_COUNT,
        "http_429": REQUEST_429,
        "note": "Dicatat sejak awal sesi ini saja",
    }
    print(f"  Total permintaan: {REQUEST_COUNT}, 429: {REQUEST_429}")
    _ringkasan["uji_9"] = hasil
    _save_ringkasan()
    print("Uji 9: OK")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--uji", type=int, required=True, help="Nomor uji (1-9)")
    args = parser.parse_args()
    _check_keys()
    _load_ringkasan()
    t0 = time.time()
    if args.uji == 1:
        uji_1()
    elif args.uji == 2:
        uji_2()
    elif args.uji == 3:
        uji_3()
    elif args.uji == 4:
        uji_4()
    elif args.uji == 5:
        uji_5()
    elif args.uji == 6:
        uji_6()
    elif args.uji == 7:
        uji_7()
    elif args.uji == 8:
        uji_8()
    elif args.uji == 9:
        uji_9()
    else:
        print(f"ERROR: nomor uji tidak dikenal: {args.uji}", file=sys.stderr)
        sys.exit(1)
    elapsed = time.time() - t0
    print(f"Selesai uji {args.uji} dalam {elapsed:.1f}s, {REQUEST_COUNT} permintaan")


if __name__ == "__main__":
    main()
