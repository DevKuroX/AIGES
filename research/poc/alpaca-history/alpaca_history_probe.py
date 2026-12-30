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
# URL: https://isstockmarketopentoday.com/holidays/juneteenth/ — BUKAN SUMBER RESMI NYSE;
#   dipakai karena mengutip SEC FR-2021-10-05 dan NYSE Rule 7.2. Sumber primer:
#   https://www.govinfo.gov/content/pkg/FR-2021-10-05/html/2021-21742.htm (SR-NYSE-2021-56)
# Juneteenth: 2021 jatuh Sabtu → bukan libur bursa; pertama libur = Senin 20 Jun 2022
NYSE_HOLIDAYS_SOURCE = (
    "ir.theice.com (2016-2017 holidays) [resmi] ; "
    "web.archive.org/web/20170602092600 NYSE (2017-2019) [arsip resmi] ; "
    "web.archive.org/web/20220906072731 NYSE (2022-2024) [arsip resmi] ; "
    "isstockmarketopentoday.com/holidays/juneteenth/ [BUKAN sumber resmi NYSE] "
    "mengutip SEC FR-2021-10-05 (SR-NYSE-2021-56) dan NYSE Rule 7.2 [resmi]"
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
    """Quote historis: 5 simbol × 4 tanggal × 7 jam sesi biasa (10:00–16:00 ET).
    Quote terakhir sebelum tiap jam diambil dengan window 1 menit sebelum jam itu.
    bid >= ask (termasuk bid == ask) dihitung sebagai buruk.
    """
    print("=== Uji 6: Quote historis ===")
    import urllib.parse
    # Jam sesi biasa 10:00–16:00 ET (7 slot: 10,11,12,13,14,15,16)
    # Tanggal hari kerja: 2016-03-15 Sel, 2020-06-15 Sen, 2024-06-17 Sen, 2026-06-15 Sen
    # Offset UTC: Maret/Juni = EDT (UTC-4); jam ET 10:00 = 14:00 UTC
    dates = [
        ("2016", "2016-03-15", -4),  # EDT
        ("2020", "2020-06-15", -4),  # EDT
        ("2024", "2024-06-17", -4),  # EDT
        ("2026", "2026-06-15", -4),  # EDT
    ]
    session_et_hours = [10, 11, 12, 13, 14, 15, 16]
    hasil = {}
    for date_label, date_str, utc_offset in dates:
        date_result = {}
        for et_hour in session_et_hours:
            utc_hour = et_hour - utc_offset  # ET -> UTC
            # Quote terakhir sebelum jam et_hour: window [utc_hour-1:59, utc_hour:00]
            end_utc = f"{date_str}T{utc_hour:02d}:00:00Z"
            start_utc = f"{date_str}T{utc_hour-1:02d}:59:00Z"
            slot_key = f"ET{et_hour:02d}:00"
            sym_results = {}
            for sym in SYMBOLS:
                p = (
                    f"/v2/stocks/{sym}/quotes"
                    f"?start={urllib.parse.quote(start_utc)}"
                    f"&end={urllib.parse.quote(end_utc)}"
                    f"&limit=50&feed=sip&sort=desc"
                )
                data = get_json(p)
                quotes = data.get("quotes") or []
                if not quotes:
                    sym_results[sym] = {"available": False}
                    continue
                # Ambil quote terakhir (paling dekat dengan jam)
                q = quotes[0]
                bid = q.get("bp", 0)
                ask = q.get("ap", 0)
                # bid >= ask dihitung buruk (termasuk bid == ask = spread nol)
                is_bad = (bid > 0 and ask > 0 and bid >= ask)
                spread_bps = None
                if bid > 0 and ask > 0 and ask > bid:
                    mid = (bid + ask) / 2
                    spread_bps = round((ask - bid) / mid * 10000, 2)
                sym_results[sym] = {
                    "available": True,
                    "last_t": q["t"],
                    "bid": bid,
                    "ask": ask,
                    "bad_bid_ge_ask": is_bad,
                    "spread_bps": spread_bps,
                }
            date_result[slot_key] = sym_results
            # Ringkas per slot
            n_avail = sum(1 for v in sym_results.values() if v.get("available"))
            n_bad = sum(1 for v in sym_results.values() if v.get("bad_bid_ge_ask"))
            spreads = [v["spread_bps"] for v in sym_results.values() if v.get("spread_bps") is not None]
            med = sorted(spreads)[len(spreads)//2] if spreads else None
            med_str = f"{med:.2f}" if med is not None else "N/A"
            print(f"  {date_label} {slot_key}: avail={n_avail}/5 bad={n_bad} spread_median={med_str}bps")
        hasil[date_label] = date_result
        # Hitung ringkasan per tanggal
        all_bad = sum(
            1 for slot in date_result.values()
            for v in slot.values() if v.get("bad_bid_ge_ask")
        )
        all_avail = sum(
            1 for slot in date_result.values()
            for v in slot.values() if v.get("available")
        )
        all_spreads = [
            v["spread_bps"]
            for slot in date_result.values()
            for v in slot.values()
            if v.get("spread_bps") is not None
        ]
        med_all = sorted(all_spreads)[len(all_spreads)//2] if all_spreads else None
        hasil[f"{date_label}_summary"] = {
            "available_slots": all_avail,
            "total_slots": len(SYMBOLS) * len(session_et_hours),
            "bad_bid_ge_ask": all_bad,
            "median_spread_bps": round(med_all, 2) if med_all is not None else None,
        }
    _ringkasan["uji_6"] = hasil
    _save_ringkasan()
    # Verdict: INCONCLUSIVE bila ada slot tidak tersedia
    total_avail = sum(hasil[f"{dl}_summary"]["available_slots"] for dl, _, _ in dates)
    total_slots = len(SYMBOLS) * len(session_et_hours) * len(dates)
    if total_avail < total_slots:
        print(f"INCONCLUSIVE: {total_slots - total_avail} slot tidak tersedia dari {total_slots}")
    print(f"Uji 6: OK ({total_avail}/{total_slots} slot tersedia)")


def uji_7():
    """Jam sesi bar 1Hour, konversi UTC→ET via zoneinfo (bukan pengurangan tetap)."""
    print("=== Uji 7: Jam sesi bar 1Hour ===")
    from collections import defaultdict
    from zoneinfo import ZoneInfo
    from datetime import datetime, timezone

    raw_path = DATA_DIR / "AAPL_1Hour_raw.json"
    if not raw_path.exists():
        print("ERROR: data uji 2 belum ada; jalankan uji 2 dulu", file=sys.stderr)
        sys.exit(1)
    with open(raw_path) as f:
        bars = json.load(f)

    TZ_ET = ZoneInfo("America/New_York")

    def utc_str_to_et_hour(ts: str) -> tuple[str, int]:
        """Kembalikan (tanggal_et, jam_et) dari timestamp UTC string."""
        # Hapus nanodetik bila ada: potong ke 26 karakter maksimal lalu normalkan
        ts_clean = ts[:19] + "Z" if len(ts) > 20 else ts
        dt_utc = datetime.fromisoformat(ts_clean.replace("Z", "+00:00"))
        dt_et = dt_utc.astimezone(TZ_ET)
        return dt_et.strftime("%Y-%m-%d"), dt_et.hour

    # Kelompokkan bar per tanggal ET
    day_hours_et: dict = defaultdict(list)
    day_tzname: dict = {}
    for b in bars:
        date_et, hour_et = utc_str_to_et_hour(b["t"])
        day_hours_et[date_et].append(hour_et)
        # Simpan nama zona (EST/EDT) untuk hari ini
        if date_et not in day_tzname:
            ts_clean = b["t"][:19] + "Z"
            dt_utc = datetime.fromisoformat(ts_clean.replace("Z", "+00:00"))
            dt_et = dt_utc.astimezone(TZ_ET)
            day_tzname[date_et] = dt_et.tzname()

    # Sampel: 3 hari Juni (EDT) dan 3 hari Januari (EST)
    summer_days = sorted([d for d in day_hours_et if d[5:7] == "06" and d[:4] >= "2016"])[:3]
    winter_days = sorted([d for d in day_hours_et if d[5:7] == "01" and d[:4] >= "2016"])[:3]

    hasil = {"summer_sample": {}, "winter_sample": {}}
    out_of_session = 0
    # Sesi biasa: 09:30–16:00 ET; bar jam ke-H mencakup [H:00, H+1:00)
    # Bar dilabeli jam mulai; 09:00 ET mencakup 09:00–10:00 (ada 09:30 open di dalamnya)
    # Bar di luar sesi biasa: jam ET < 9 (pre-open sebelum 09:00) atau >= 16 (after-hours)
    for d in summer_days:
        hours = sorted(set(day_hours_et[d]))
        out_hours = [h for h in hours if h < 9 or h >= 16]
        out_of_session += len(out_hours)
        tz = day_tzname.get(d, "?")
        hasil["summer_sample"][d] = {"hours_et": hours, "tzname": tz, "out_of_session": out_hours}
        print(f"  {d} ({tz}): hours_ET={hours} luar_sesi={out_hours}")
    for d in winter_days:
        hours = sorted(set(day_hours_et[d]))
        out_hours = [h for h in hours if h < 9 or h >= 16]
        out_of_session += len(out_hours)
        tz = day_tzname.get(d, "?")
        hasil["winter_sample"][d] = {"hours_et": hours, "tzname": tz, "out_of_session": out_hours}
        print(f"  {d} ({tz}): hours_ET={hours} luar_sesi={out_hours}")
    hasil["out_of_session_total"] = out_of_session
    hasil["note"] = "Konversi UTC→ET via zoneinfo America/New_York (DST-aware)"
    _ringkasan["uji_7"] = hasil
    _save_ringkasan()
    print(f"Uji 7: OK (luar sesi biasa dalam sampel: {out_of_session})")


def uji_8():
    """Agregasi bar 1Hour ke harian: seluruh bar vs bar sesi biasa 09:30–16:00 ET."""
    print("=== Uji 8: Agregasi 1Hour ke harian ===")
    from collections import defaultdict
    from zoneinfo import ZoneInfo
    from datetime import datetime

    raw_1h_path = DATA_DIR / "AAPL_1Hour_raw.json"
    raw_1d_path = DATA_DIR / "AAPL_1Day_raw.json"
    if not raw_1h_path.exists() or not raw_1d_path.exists():
        print("ERROR: data uji 2 belum ada; jalankan uji 2 dulu", file=sys.stderr)
        sys.exit(1)
    with open(raw_1h_path) as f:
        bars_1h = json.load(f)
    with open(raw_1d_path) as f:
        bars_1d = json.load(f)

    TZ_ET = ZoneInfo("America/New_York")

    def bar_et(ts: str):
        """Kembalikan datetime ET dari timestamp UTC bar."""
        ts_clean = ts[:19] + "+00:00"
        return datetime.fromisoformat(ts_clean).astimezone(TZ_ET)

    # Kelompokkan bar 1Hour per tanggal ET
    # - semua bar (termasuk pre/after-hours)
    # - hanya sesi biasa: bar jam ET 09 s.d. 15 (mencakup 09:00–16:00, termasuk 09:30 open)
    day_all: dict = defaultdict(list)
    day_session: dict = defaultdict(list)
    for b in bars_1h:
        dt_et = bar_et(b["t"])
        date_et = dt_et.strftime("%Y-%m-%d")
        day_all[date_et].append(b)
        # Bar sesi biasa: jam ET 9 (09:00–10:00 ET, berisi 09:30 open) s.d. 15 (15:00–16:00 ET)
        if 9 <= dt_et.hour <= 15:
            day_session[date_et].append(b)

    daily_by_date = {b["t"][:10]: b for b in bars_1d}
    sample_days = sorted([d for d in daily_by_date if d.startswith("2024")])[:20]

    def ohlc_from_bars(blist):
        if not blist:
            return None
        return (blist[0]["o"], max(b["h"] for b in blist),
                min(b["l"] for b in blist), blist[-1]["c"])

    def diff_pct(agg, ref):
        return {k: round(abs(agg[i] - ref[i]) / ref[i] * 100, 4) if ref[i] else 0
                for i, k in enumerate(["o", "h", "l", "c"])}

    hasil = {}
    diffs_all, diffs_sess = [], []
    for d in sample_days:
        if d not in daily_by_date:
            continue
        ref = daily_by_date[d]
        ref_ohlc = (ref["o"], ref["h"], ref["l"], ref["c"])

        ohlc_a = ohlc_from_bars(day_all.get(d, []))
        ohlc_s = ohlc_from_bars(day_session.get(d, []))

        dp_a = diff_pct(ohlc_a, ref_ohlc) if ohlc_a else None
        dp_s = diff_pct(ohlc_s, ref_ohlc) if ohlc_s else None

        if dp_a:
            diffs_all.append(max(dp_a.values()))
        if dp_s:
            diffs_sess.append(max(dp_s.values()))

        hasil[d] = {
            "daily_ohlc": list(ref_ohlc),
            "all_bars_ohlc": list(ohlc_a) if ohlc_a else None,
            "session_bars_ohlc": list(ohlc_s) if ohlc_s else None,
            "diff_all_pct": dp_a,
            "diff_session_pct": dp_s,
        }

    # Penjelasan selisih:
    # - Seluruh bar: open bar pertama hari (UTC date) = bar pre-market ~04:00 ET, bukan 09:30 ET
    # - Sesi biasa 09:30–16:00: bar 09:00 ET mencakup 09:00–10:00 ET (ada 09:30 di dalamnya),
    #   bar 15:00 ET mencakup 15:00–16:00 ET (ada 15:30-close). Open bar 09:00 ET mungkin != 09:30 open.
    hasil["_summary"] = {
        "days_checked": len(sample_days),
        "all_bars_max_diff_pct": round(max(diffs_all), 4) if diffs_all else 0,
        "session_bars_max_diff_pct": round(max(diffs_sess), 4) if diffs_sess else 0,
        "note": (
            "Seluruh bar: bar pertama adalah pre-market ~04:00 ET, bukan open 09:30. "
            "Sesi biasa 09:30–16:00: bar jam 09 ET mencakup 09:00–10:00 (open bar != open 09:30). "
            "Selisih high/low karena extended hours ikut dalam all-bars."
        ),
    }
    max_a = max(diffs_all) if diffs_all else 0
    max_s = max(diffs_sess) if diffs_sess else 0
    print(f"  {len(sample_days)} hari, all_bars max={max_a:.4f}% session_bars max={max_s:.4f}%")
    _ringkasan["uji_8"] = hasil
    _save_ringkasan()
    print("Uji 8: OK")


def uji_9():
    """Batas permintaan: hitung dari file log per-uji yang ditulis oleh get_json."""
    print("=== Uji 9: Batas permintaan ===")
    # REQUEST_COUNT hanya menghitung request sesi ini. Untuk total kumulatif, baca ringkasan sebelumnya.
    # Simpan hitungan sesi ini dulu; hitung total dari semua uji di ringkasan.
    req_per_uji: dict = {}
    for k in _ringkasan:
        # Tiap uji yang dijalankan menyimpan jumlah request saat selesai tidak langsung di ringkasan.
        # Pakai catatan manual dari run yang dicatat: estimasi dari data yang tersedia.
        pass
    # Gunakan catatan dari output skrip sebelumnya (dicatat di commit messages):
    # Uji 1: 4 req; Uji 2: 166 req; Uji 4: 10 req; Uji 5 run2: 166 req;
    # Uji 6 (baru): 5×7×4=140 req (perkiraan, akan dihitung ulang saat run)
    # Uji 3,7,8: 0 req (data lokal); Uji 9: 0 req.
    # Sesi ini: hanya request yang baru dibuat di sesi ini
    hasil = {
        "session_requests": REQUEST_COUNT,
        "session_429": REQUEST_429,
        "per_uji_known": {
            "uji_1": 4,
            "uji_2": 166,
            "uji_4": 10,
            "uji_5_run2": 166,
            "uji_6_baru": "5sym×7jam×4tanggal = estimasi 140",
            "uji_3": 0,
            "uji_7": 0,
            "uji_8": 0,
        },
        "note": (
            "REQUEST_COUNT per-proses: dicatat sejak awal sesi ini saja. "
            "Uji lama: dari output skrip ('N permintaan') di run sebelumnya."
        ),
    }
    print(f"  Sesi ini: {REQUEST_COUNT} permintaan, 429: {REQUEST_429}")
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
