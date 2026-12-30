"""Independent reconstruction of the SAKSI fill ledger (P0C-03; FR-SAKSI-07, SAKSI-C13, TP-07).

Reads only the SQLite ledger (opened read-only) and the price record files, recomputes
every result of every CLOSED run with ref_core, and compares the fields. Standard library
only; nothing from the AIGES Rust crates.

    python reconstruct.py LEDGER.sqlite [--records DIR] [--run RUN_ID] [--json]

DIR defaults to `saksi_price_records` beside the database. The free text `notes` is not
compared. No known-difference exceptions are allowed: any field difference, evaluator
error, missing input field, post-closure result, signal/result mismatch, summary column
mismatch, or closed run without results while TRADE signals exist is unexplained and
exits non-zero.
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
            " c.results_digest_sha256, c.last_result_seq, c.result_count,"
            " c.expected_count, c.abstain_count, c.missing_count"
            " FROM saksi_fill_runs r LEFT JOIN saksi_fill_run_closures c ON c.run_id = r.run_id"
            " ORDER BY r.run_id").fetchall()
        report = {"runs": [], "not_reported": [], "total": 0, "same": 0,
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
    all_rows = conn.execute(
        "SELECT result_seq, signal_id, cohort, account_id, input_json, input_sha256,"
        " price_record_sha256, output_json, output_sha256,"
        " status, account_ccy, total_pnl, r_multiple"
        " FROM saksi_fill_results WHERE run_id = ? ORDER BY result_seq", (run_id,)).fetchall()
    last = r["last_result_seq"]
    rows = [x for x in all_rows if last is not None and x["result_seq"] <= last]
    for x in all_rows:
        if last is None or x["result_seq"] > last:
            name = f"{run_id}/{x['signal_id']}/{x['cohort']}/{x['account_id']}"
            report["errors"].append({
                "run_id": run_id, "result": name, "error": "ResultAfterClosure",
                "detail": f"result_seq={x['result_seq']} last_result_seq={last}",
            })
    sig_rows = conn.execute(
        "SELECT signal_id, cohort, account_id, decision"
        " FROM saksi_fill_run_signals WHERE run_id = ?", (run_id,)).fetchall()
    trade_keys = {(s["signal_id"], s["cohort"], s["account_id"])
                  for s in sig_rows if s["decision"] == "TRADE"}
    abstain_count = sum(1 for s in sig_rows if s["decision"] == "ABSTAIN")
    result_keys = {(x["signal_id"], x["cohort"], x["account_id"]) for x in all_rows}
    missing = sorted(trade_keys - result_keys)
    extra = sorted(result_keys - trade_keys)
    for k in missing:
        report["errors"].append({"run_id": run_id, "result": f"{run_id}/{k[0]}/{k[1]}/{k[2]}",
                                 "error": "MissingResultForSignal"})
    for k in extra:
        report["errors"].append({"run_id": run_id, "result": f"{run_id}/{k[0]}/{k[1]}/{k[2]}",
                                 "error": "ResultWithoutTradeSignal"})
    if trade_keys and not all_rows:
        report["errors"].append({"run_id": run_id, "error": "ClosedRunWithoutResults",
                                 "detail": f"expected {len(trade_keys)} TRADE signals"})
    if r["expected_count"] != len(trade_keys):
        report["errors"].append({"run_id": run_id, "error": "ClosureCountMismatch",
                                 "detail": f"expected_count={r['expected_count']} signals={len(trade_keys)}"})
    if r["abstain_count"] != abstain_count:
        report["errors"].append({"run_id": run_id, "error": "ClosureCountMismatch",
                                 "detail": f"abstain_count={r['abstain_count']} signals={abstain_count}"})
    if r["missing_count"] != 0:
        report["errors"].append({"run_id": run_id, "error": "ClosureCountMismatch",
                                 "detail": f"missing_count={r['missing_count']}"})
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

    summary_ok = True
    money = stored.get("money") if isinstance(stored.get("money"), dict) else {}
    for col, expected in (
        ("status", stored.get("status")),
        ("account_ccy", scenario.get("account_ccy")),
        ("total_pnl", money.get("total_pnl")),
        ("r_multiple", money.get("R")),
    ):
        if x[col] != expected:
            summary_ok = False
            error("SummaryColumnMismatch", f"{col}: ledger={x[col]!r} json={expected!r}")

    try:
        ref = _plain(ref_core.simulate(scenario).as_dict())
    except (ref_core.FixtureError, ref_core.Undecided, ArithmeticError, KeyError, TypeError, ValueError) as e:
        return error("EvaluatorError", f"{type(e).__name__}: {e}")
    fields = differing_fields(stored, ref)
    if not fields:
        if summary_ok:
            report["same"] += 1
    else:
        report["differ"].append({"result": name, "fields": fields})


def unexplained(report: dict) -> int:
    return len(report["differ"]) + len(report["errors"])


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
            print(f"  differ [UNEXPLAINED] {d['result']}: {', '.join(d['fields'])}")
        for e in rep["errors"]:
            print(f"  error {e}")
        print(f"same {rep['same']}/{rep['total']} unexplained {unexplained(rep)}")
    return 0 if unexplained(rep) == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
