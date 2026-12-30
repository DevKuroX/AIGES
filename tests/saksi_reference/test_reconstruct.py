"""Tests of reconstruct.py on ledgers built here from the 0023 schema (P0C-03).

The Rust side writes real ledgers in crates/storage (integrity_tests::p0c03) and runs
reconstruct.py on them; these tests only need the standard library.
"""

from __future__ import annotations

import hashlib
import json
import pathlib
import shutil
import sqlite3
import tempfile
import unittest

import reconstruct as rc

HERE = pathlib.Path(__file__).resolve().parent
SCHEMA = HERE.parent.parent / "crates/storage/migrations/0023_saksi_fill_ledger.sql"
ACCOUNT = "acc-py"
COHORT = "primary_signal_quality"
T = "2027-01-01T00:00:00Z"


def fixture_ids() -> list:
    return sorted(p.stem for p in (HERE / "fixtures").glob("*.json"))


class Ledger:
    def __init__(self, root: pathlib.Path):
        self.root = root
        self.db = root / "ledger.sqlite"
        self.records = root / "saksi_price_records"
        self.records.mkdir()
        self.conn = sqlite3.connect(self.db)
        self.conn.executescript(SCHEMA.read_text(encoding="utf-8"))

    def put_record(self, ticks: list) -> str:
        data = rc.canonical({"ticks": ticks}).encode("utf-8")
        sha = rc.sha256_hex(data)
        (self.records / f"{sha}.json").write_bytes(data)
        return sha

    def run(self, run_id: str, ids: list, close: bool = True, output=None, digest=None) -> None:
        manifest = rc.canonical({"fixtures": ids})
        self.conn.execute(
            "INSERT INTO saksi_fill_runs VALUES (?, 'py', ?, '{}', ?, ?, ?, 'synthetic', ?)",
            (run_id, rc.LEDGER_FORMAT, manifest, rc.sha256_hex(manifest.encode()), "0" * 64, T))
        entries = []
        for i in ids:
            fx = json.loads((HERE / "fixtures" / f"{i}.json").read_text(encoding="utf-8"))
            ticks = fx.pop("ticks", [])
            inp = rc.canonical(fx)
            out_obj = json.loads((HERE / "expected" / f"{i}.json").read_text(encoding="utf-8"))
            if output is not None:
                out_obj = output(i, out_obj)
            out = rc.canonical(out_obj)
            price = self.put_record(ticks)
            e = (i, COHORT, ACCOUNT, rc.sha256_hex(inp.encode()), price, rc.sha256_hex(out.encode()))
            entries.append(e)
            self.conn.execute(
                "INSERT INTO saksi_fill_run_signals VALUES (?, ?, ?, ?, 'TRADE', ?)",
                (run_id, i, COHORT, ACCOUNT, T))
            money = out_obj.get("money") if isinstance(out_obj.get("money"), dict) else {}
            self.conn.execute(
                "INSERT INTO saksi_fill_results (run_id, signal_id, cohort, account_id, input_json,"
                " input_sha256, price_record_sha256, output_json, output_sha256, status,"
                " account_ccy, total_pnl, r_multiple, recorded_at)"
                " VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (run_id, i, COHORT, ACCOUNT, inp, e[3], price, out, e[5], out_obj["status"],
                 fx["account_ccy"], money.get("total_pnl"), money.get("R"), T))
        if close:
            last = self.conn.execute(
                "SELECT MAX(result_seq) FROM saksi_fill_results WHERE run_id = ?", (run_id,)).fetchone()[0]
            self.conn.execute(
                "INSERT INTO saksi_fill_run_closures VALUES (?, 'CLOSED', ?, ?, 0, 0, ?, '{}', ?, '', ?)",
                (run_id, len(ids), len(ids), last, digest or rc.results_digest(run_id, entries), T))
        self.conn.commit()

    def check(self) -> dict:
        self.conn.close()
        return rc.reconstruct(self.db, self.records)


class ReconstructTest(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix="p0c03-py-"))
        self.ledger = Ledger(self.tmp)

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_all_scenarios_reconstruct_field_for_field(self):
        ids = fixture_ids()
        self.assertEqual(len(ids), 91)
        self.ledger.run("all", ids)
        rep = self.ledger.check()
        self.assertEqual((rep["same"], rep["total"]), (91, 91), rep["differ"])
        self.assertEqual(rc.unexplained(rep), 0, rep)
        self.assertEqual(rep["runs"][0]["digest"], "ok")

    def test_unclosed_run_is_not_reported(self):
        self.ledger.run("open", ["E-05"], close=False)
        rep = self.ledger.check()
        self.assertEqual(rep["total"], 0)
        self.assertEqual(rep["not_reported"], [{"run_id": "open", "state": "OPEN"}])

    def test_missing_or_changed_price_record_is_price_record_mismatch(self):
        self.ledger.run("r", ["E-05", "E-21"])
        files = sorted(self.ledger.records.iterdir())
        files[0].unlink()
        data = bytearray(files[1].read_bytes())
        data[data.index(b"[") + 2] ^= 1
        files[1].write_bytes(bytes(data))
        rep = self.ledger.check()
        kinds = sorted((e["error"], e["detail"]) for e in rep["errors"])
        self.assertEqual(kinds, [("PriceRecordMismatch", "file changed"),
                                 ("PriceRecordMismatch", "file missing")])
        self.assertEqual(rep["same"], 0)

    def test_other_output_is_an_unexplained_difference_by_field(self):
        def change(_id, out):
            out["exit_reason"] = "TP"
            return out
        self.ledger.run("r", ["E-05"], output=change)
        rep = self.ledger.check()
        self.assertEqual(rep["differ"], [{"result": f"r/E-05/{COHORT}/{ACCOUNT}",
                                          "fields": ["exit_reason"]}])
        self.assertEqual(rc.unexplained(rep), 1)

    def test_stale_mark_only_difference_is_unexplained(self):
        def change(_id, out):
            out["stale_mark"] = 1
            return out
        self.ledger.run("r", ["E-05"], output=change)
        rep = self.ledger.check()
        self.assertEqual(rep["differ"], [{"result": f"r/E-05/{COHORT}/{ACCOUNT}",
                                          "fields": ["stale_mark"]}])
        self.assertEqual(rep["same"], 0)
        self.assertEqual(rc.unexplained(rep), 1)

    def test_wrong_closure_digest_is_reported(self):
        self.ledger.run("r", ["E-05"], digest="0" * 64)
        rep = self.ledger.check()
        self.assertEqual(rep["runs"][0]["digest"], "MISMATCH")
        self.assertEqual(rc.unexplained(rep), 1)

    def test_digest_is_order_independent_and_matches_rust(self):
        a = ("a", "c", "a", "i", "p", "o")
        b = ("b", "c", "a", "i", "p", "o")
        self.assertEqual(rc.results_digest("x", [a, b]), rc.results_digest("x", [b, a]))
        # Same constant as p0c03_digest_matches_python_constant in crates/storage.
        self.assertEqual(rc.results_digest("x", [b, a]), DIGEST_X_AB)

    def test_ledger_is_opened_read_only(self):
        self.ledger.run("r", ["E-05"])
        before = hashlib.sha256(self.ledger.db.read_bytes()).hexdigest()
        self.ledger.check()
        conn = rc.open_ledger(self.ledger.db)
        with self.assertRaises(sqlite3.OperationalError):
            conn.execute("CREATE TABLE x (y)")
        conn.close()
        self.assertEqual(hashlib.sha256(self.ledger.db.read_bytes()).hexdigest(), before)


DIGEST_X_AB = "9444e4fbcdeaf67934ca9a83a967da061adc7169a40fe8d7291c2ba7e2675c31"


if __name__ == "__main__":
    unittest.main()
