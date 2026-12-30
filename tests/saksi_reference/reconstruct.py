"""Independent reconstruction of the SAKSI fill ledger (P0C-03; FR-SAKSI-07, SAKSI-C13, TP-07).

Reads only the SQLite ledger (opened read-only) and the price record files, recomputes
every result of every CLOSED run with ref_core, and compares the fields. Standard library
only; nothing from the AIGES Rust crates.

    python reconstruct.py LEDGER.sqlite [--records DIR] [--run RUN_ID] [--json]

DIR defaults to `saksi_price_records` beside the database. The free text `notes` is not
compared. Known differences of the reference evaluator (`P0C-01-A-F3`) are counted
separately by name, never hidden. Exit code 0 only when nothing else differs.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import sqlite3
import sys
from decimal import Decimal

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import ref_core  # noqa: E402

LEDGER_FORMAT = "aiges-saksi-fill-ledger-v1"
DIGEST_VERSION = "aiges-saksi-fill-digest-v1"
KNOWN = "P0C-01-A-F3"


def canonical(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def results_digest(run_id: str, entries: list) -> str:
    rows = sorted(entries, key=lambda e: (e[0], e[1], e[2]))
    return sha256_hex(canonical([DIGEST_VERSION, run_id, [list(e) for e in rows]]).encode("utf-8"))


def _plain(obj):
    def enc(o):
        if isinstance(o, Decimal):
            return str(o)
        raise TypeError(type(o))
    return json.loads(json.dumps(obj, default=enc))


def differing_fields(stored: dict, ref: dict) -> list:
    out = []
    for k in sorted(set(stored) | set(ref)):
        if k == "notes":
            continue
        a, b = stored.get(k), ref.get(k)
        if k == "money" and isinstance(a, dict) and isinstance(b, dict):
            out += [f"money.{m}" for m in sorted(set(a) | set(b)) if a.get(m) != b.get(m)]
        elif a != b:
            out.append(k)
    return out


def known_difference(fields: list) -> bool:
    """P0C-01-A-F3: the evaluator keeps an earlier `stale_mark` (Bab 4.3, decision 5)."""
    return fields == ["stale_mark"]


def open_ledger(path: pathlib.Path) -> sqlite3.Connection:
    uri = path.resolve().as_uri() + "?mode=ro"
    conn = sqlite3.connect(uri, uri=True)
    conn.row_factory = sqlite3.Row
    return conn


def reconstruct(db: pathlib.Path, records: pathlib.Path, run: str | None = None) -> dict:
    conn = open_ledger(db)
    try:
        runs = conn.execute(
            "SELECT r.run_id, r.ledger_format, r.manifest_json, r.manifest_sha256, c.outcome,"
            " c.results_digest_sha256, c.last_result_seq, c.result_count"
            " FROM saksi_fill_runs r LEFT JOIN saksi_fill_run_closures c ON c.run_id = r.run_id"
            " ORDER BY r.run_id").fetchall()
        report = {"runs": [], "not_reported": [], "total": 0, "same": 0, KNOWN: 0,
                  "differ": [], "errors": []}
        for r in runs:
            if run is not None and r["run_id"] != run:
                continue
            if r["outcome"] != "CLOSED":
                report["not_reported"].append({"run_id": r["run_id"], "state": r["outcome"] or "OPEN"})
                continue
            report["runs"].append(_run(conn, r, records, report))
        return report
    finally:
        conn.close()


def _run(conn, r, records: pathlib.Path, report: dict) -> dict:
    run_id = r["run_id"]
    info = {"run_id": run_id, "results": 0, "digest": "ok"}
    if r["ledger_format"] != LEDGER_FORMAT:
        report["errors"].append({"run_id": run_id, "error": "LedgerFormatMismatch",
                                 "detail": r["ledger_format"]})
        info["digest"] = "not checked"
        return info
    if sha256_hex(r["manifest_json"].encode("utf-8")) != r["manifest_sha256"]:
        report["errors"].append({"run_id": run_id, "error": "ManifestHashMismatch"})
    rows = conn.execute(
        "SELECT result_seq, signal_id, cohort, account_id, input_json, input_sha256,"
        " price_record_sha256, output_json, output_sha256 FROM saksi_fill_results"
        " WHERE run_id = ? ORDER BY result_seq", (run_id,)).fetchall()
    last = r["last_result_seq"]
    rows = [x for x in rows if last is not None and x["result_seq"] <= last]
    entries = [(x["signal_id"], x["cohort"], x["account_id"], x["input_sha256"],
                x["price_record_sha256"], x["output_sha256"]) for x in rows]
    if results_digest(run_id, entries) != r["results_digest_sha256"] or len(rows) != r["result_count"]:
        info["digest"] = "MISMATCH"
        report["errors"].append({"run_id": run_id, "error": "DigestMismatch"})
    for x in rows:
        info["results"] += 1
        report["total"] += 1
        _result(x, run_id, records, report)
    return info


def _result(x, run_id: str, records: pathlib.Path, report: dict) -> None:
    name = f"{run_id}/{x['signal_id']}/{x['cohort']}/{x['account_id']}"

    def error(kind: str, detail: str = "") -> None:
        report["errors"].append({"result": name, "error": kind, "detail": detail})

    path = records / f"{x['price_record_sha256']}.json"
    try:
        record_bytes = path.read_bytes()
    except FileNotFoundError:
        return error("PriceRecordMismatch", "file missing")
    if sha256_hex(record_bytes) != x["price_record_sha256"]:
        return error("PriceRecordMismatch", "file changed")
    if sha256_hex(x["input_json"].encode("utf-8")) != x["input_sha256"]:
        return error("InputHashMismatch")
    if sha256_hex(x["output_json"].encode("utf-8")) != x["output_sha256"]:
        return error("OutputHashMismatch")
    scenario = json.loads(x["input_json"])
    if "ticks" in scenario:
        return error("InvalidInput", "ticks inside the stored input")
    scenario["ticks"] = json.loads(record_bytes.decode("utf-8"))["ticks"]
    stored = json.loads(x["output_json"])
    try:
        ref = _plain(ref_core.simulate(scenario).as_dict())
    except (ref_core.FixtureError, ref_core.Undecided, ArithmeticError, KeyError) as e:
        report[KNOWN] += 1
        report["differ"].append({"result": name, "known": KNOWN,
                                 "fields": [f"evaluator error: {type(e).__name__}: {e}"]})
        return
    fields = differing_fields(stored, ref)
    if not fields:
        report["same"] += 1
    elif known_difference(fields):
        report[KNOWN] += 1
        report["differ"].append({"result": name, "known": KNOWN, "fields": fields})
    else:
        report["differ"].append({"result": name, "known": None, "fields": fields})


def unexplained(report: dict) -> int:
    return sum(1 for d in report["differ"] if d["known"] is None) + len(report["errors"])


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("db", type=pathlib.Path)
    ap.add_argument("--records", type=pathlib.Path)
    ap.add_argument("--run")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args(argv)
    records = a.records or a.db.resolve().parent / "saksi_price_records"
    rep = reconstruct(a.db, records, a.run)
    if a.json:
        print(canonical(rep))
    else:
        for run in rep["runs"]:
            print(f"run {run['run_id']}: results={run['results']} digest={run['digest']}")
        for nr in rep["not_reported"]:
            print(f"run {nr['run_id']}: {nr['state']}, not reported")
        for d in rep["differ"]:
            tag = d["known"] or "UNEXPLAINED"
            print(f"  differ [{tag}] {d['result']}: {', '.join(d['fields'])}")
        for e in rep["errors"]:
            print(f"  error {e}")
        print(f"same {rep['same']}/{rep['total']} {KNOWN} {rep[KNOWN]} "
              f"unexplained {unexplained(rep)}")
    return 0 if unexplained(rep) == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
