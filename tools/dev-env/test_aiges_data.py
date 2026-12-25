"""Tests for aiges-data.ps1. Run: python3 -m unittest tools/dev-env/test_aiges_data.py

Needs pwsh. On Windows with Python, set AIGES_PS=powershell to test Windows PowerShell 5.1.
All secrets below are assembled at run time and are fake.
"""

import gzip
import hashlib
import json
import os
import shutil
import sqlite3
import struct
import subprocess
import tempfile
import threading
import time
import unittest
import zipfile
from pathlib import Path

SCRIPT = Path(__file__).with_name("aiges-data.ps1")
PS = os.environ.get("AIGES_PS", "pwsh")
FAKE_KEY = "exnsk" + "-" + "abcdefghij0123456789"


def run(*args):
    cmd = [PS, "-NoProfile", "-File", str(SCRIPT), *map(str, args)]
    p = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return p.returncode, p.stdout + p.stderr


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def make_db(path, rows=50):
    c = sqlite3.connect(path)
    c.executescript(
        """PRAGMA journal_mode=WAL;
        CREATE TABLE schema_migrations(version INTEGER, name TEXT, checksum TEXT);
        INSERT INTO schema_migrations VALUES (1,'a','x'),(11,'b','y');
        CREATE TABLE intraday_bars(symbol TEXT, timeframe TEXT, period_start TEXT, price_basis TEXT, provider_id TEXT);
        CREATE TABLE pair(a INTEGER);  CREATE TABLE pair_total(n INTEGER); INSERT INTO pair_total VALUES (0);"""
    )
    c.executemany(
        "INSERT INTO intraday_bars VALUES ('EURUSD','H1',?,'bid','exness')",
        [("2026-12-%02dT%02d:00:00Z" % (1 + i // 24, i % 24),) for i in range(rows)],
    )
    c.commit()
    c.close()


def atks_frame(seq, count, lo, hi, payload=b"zz"):
    return b"ATK2" + struct.pack("<QIqqI", seq, count, lo, hi, len(payload)) + b"\0" * 32 + payload


class AigesData(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="aiges-data-test-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.src, self.out, self.dest = self.tmp / "src", self.tmp / "out", self.tmp / "dest"
        (self.src / "ticks").mkdir(parents=True)
        make_db(self.src / "aiges.sqlite")
        (self.src / "ticks/EURUSD.atks").write_bytes(
            atks_frame(1, 3, 1_700_000_000_000_000, 1_700_000_001_000_000)
            + atks_frame(2, 4, 1_700_000_002_000_000, 1_700_000_003_000_000)
        )
        (self.src / "bars.csv").write_text("a,b\n1,2\n")
        (self.src / "engine.lock").write_text("")

    def pack(self, *extra):
        code, text = run("pack", "-Source", self.src, "-Out", self.out, "-Machine", "laptop", *extra)
        zips = sorted(self.out.glob("*.zip")) if self.out.exists() else []
        return code, text, (zips[-1] if zips else None)

    def good(self):
        code, text, z = self.pack()
        self.assertEqual(code, 0, text)
        return z

    def rewrite(self, z, change):
        """Copies the archive through `change(name, data)`; None drops the entry, a list adds entries."""
        new = self.tmp / "bad.zip"
        with zipfile.ZipFile(z) as a, zipfile.ZipFile(new, "w") as b:
            for i in a.infolist():
                for name, data in change(i.filename, a.read(i)) or []:
                    b.writestr(name, data)
        return new

    def refused(self, archive, words):
        for args in (("verify", "-Archive", archive), ("restore", "-Archive", archive, "-Dest", self.dest)):
            code, text = run(*args)
            self.assertEqual(code, 1, text)
            self.assertIn(words, text)
        self.assertEqual(list(self.dest.rglob("*")) if self.dest.exists() else [], [])

    def test_roundtrip_identity_and_facts(self):
        before = sha(self.src / "aiges.sqlite")
        z = self.good()
        self.assertEqual(sha(self.src / "aiges.sqlite"), before)
        with zipfile.ZipFile(z) as a:
            rows = [json.loads(x) for x in a.read("manifest.jsonl").decode().splitlines()]
        head, files = rows[0], {r["path"]: r for r in rows[1:]}
        self.assertEqual((head["source_machine"], head["role"]), ("laptop", "copy-not-primary"))
        self.assertEqual(head["source_root"], str(self.src))
        db = files["aiges.sqlite"]
        self.assertEqual(db["source_path"], str(self.src / "aiges.sqlite"))
        self.assertEqual((db["db"]["schema_version"], db["db"]["integrity_check"]), ("11", "ok"))
        self.assertEqual(db["db"]["tables"]["intraday_bars"], 50)
        m = db["market"][0]
        self.assertEqual((m["symbol"], m["timeframe"], m["records"]), ("EURUSD", "H1", 50))
        self.assertEqual((m["start"], m["end"]), ("2026-12-01T00:00:00Z", "2026-12-03T01:00:00Z"))
        self.assertEqual(sorted(files), ["aiges.sqlite", "bars.csv", "ticks/EURUSD.atks"])
        t = files["ticks/EURUSD.atks"]["market"][0]
        self.assertEqual((t["symbol"], t["records"], t["start"]), ("unknown", 7, "2023-11-14T22:13:20.000000Z"))
        self.assertEqual(files["bars.csv"]["market"][0]["records"], "unknown")
        self.assertNotIn("engine.lock", files)

        self.assertEqual(run("verify", "-Archive", z)[0], 0)
        code, text = run("restore", "-Archive", z, "-Dest", self.dest)
        self.assertEqual(code, 0, text)
        root = self.dest / head["snapshot_id"]
        copy = root / f"aiges.snapshot-{head['snapshot_id']}.sqlite"
        self.assertFalse((root / "aiges.sqlite").exists())
        self.assertEqual(sha(copy), db["sha256"])
        self.assertEqual(copy.stat().st_mode & 0o222, 0)
        self.assertEqual((root / "bars.csv").read_text(), "a,b\n1,2\n")

        # Restoring the same snapshot again must refuse and leave the first copy alone.
        code, text = run("restore", "-Archive", z, "-Dest", self.dest)
        self.assertEqual(code, 1)
        self.assertIn("tidak ditimpa", text)
        self.assertEqual(sha(copy), db["sha256"])
        self.assertEqual([p.name for p in self.dest.iterdir()], [head["snapshot_id"]])

    def test_restore_never_touches_an_existing_database(self):
        z = self.good()
        self.dest.mkdir()
        (self.dest / "aiges.sqlite").write_bytes(b"primary")
        self.assertEqual(run("restore", "-Archive", z, "-Dest", self.dest)[0], 0)
        self.assertEqual((self.dest / "aiges.sqlite").read_bytes(), b"primary")

    def test_live_wal_database_gives_one_consistent_transaction(self):
        stop, n = threading.Event(), [0]

        def writer():
            c = sqlite3.connect(self.src / "aiges.sqlite", timeout=30, isolation_level=None)
            c.execute("PRAGMA wal_autocheckpoint=0")
            while not stop.is_set():
                c.execute("BEGIN IMMEDIATE")
                c.executemany("INSERT INTO pair VALUES (?)", [(n[0],)] * 20)
                c.execute("UPDATE pair_total SET n = n + 20")
                c.execute("COMMIT")
                n[0] += 1
            c.close()

        th = threading.Thread(target=writer)
        th.start()
        try:
            time.sleep(0.5)
            at_start = n[0]
            z = self.good()
            at_end = n[0]
        finally:
            stop.set()
            th.join()
        self.assertGreater(at_end, at_start, "writer must have been active during the snapshot")
        with zipfile.ZipFile(z) as a:
            a.extract("files/aiges.sqlite", self.tmp / "x")
        c = sqlite3.connect(self.tmp / "x/files/aiges.sqlite")
        rows, total = c.execute("SELECT (SELECT COUNT(*) FROM pair), (SELECT n FROM pair_total)").fetchone()
        c.close()
        self.assertEqual(rows, total)
        self.assertGreaterEqual(rows, at_start * 20)
        self.assertLessEqual(rows, at_end * 20)

    def test_tampering_is_refused(self):
        z = self.good()

        def flip(n, d):
            return [(n, d.replace(b"1,2", b"1,3") if n == "files/bars.csv" else d)]

        self.refused(self.rewrite(z, flip), "checksum tidak cocok: bars.csv")
        self.refused(self.rewrite(z, lambda n, d: [] if n == "files/bars.csv" else [(n, d)]), "file hilang")
        self.refused(self.rewrite(z, lambda n, d: [] if n == "manifest.jsonl" else [(n, d)]), "manifest.jsonl tidak ada")

        def add(name):
            return self.rewrite(z, lambda n, d: [(n, d)] + ([(name, b"x")] if n == "manifest.jsonl" else []))

        self.refused(add("files/extra.txt"), "file tambahan")
        self.refused(add("files/../../evil.txt"), "entri arsip ditolak")
        self.refused(add("/abs.txt"), "entri arsip ditolak")
        self.refused(add("files/C:\\evil.txt"), "entri arsip ditolak")
        self.refused(add("files/BARS.csv"), "entri ganda")

        def edit(old, new):
            return self.rewrite(z, lambda n, d: [(n, d.replace(old, new) if n == "manifest.jsonl" else d)])

        self.refused(edit(b'"path":"bars.csv"', b'"path":"../bars.csv"'), "path manifest ditolak")
        self.refused(edit(b'"file_count":3', b'"file_count":4'), "manifest menyebut 4")
        self.refused(edit(b'"snapshot_id":"laptop-', b'"snapshot_id":"../laptop-'), "snapshot_id tidak sah")
        self.assertFalse((self.tmp / "evil.txt").exists())

        # Wrong database facts pass the checksums, so only restore can see them.
        bad = edit(b'"intraday_bars":50', b'"intraday_bars":51')
        code, text = run("restore", "-Archive", bad, "-Dest", self.dest)
        self.assertEqual(code, 1)
        self.assertIn("isi database tidak sama", text)
        self.assertEqual(list(self.dest.iterdir()), [])

        # The .sha256 file next to the archive catches any change to the archive itself.
        with open(z, "ab") as f:
            f.write(b"x")
        self.refused(z, "SHA-256 arsip")

    def test_secrets_stop_the_pack_and_are_never_printed(self):
        c = sqlite3.connect(self.src / "aiges.sqlite")
        c.execute("CREATE TABLE note(t TEXT)")
        c.commit()
        cases = {
            ".env": b"A=1",
            "sub/id_ed25519": b"x",
            "exness.key": b"x",
            "credentials.json": b"{}",
            "a.txt": b"-----BEGIN PRIVATE" + b" KEY-----",
            "b.json": json.dumps({"password": "hunter2" + "hunter2"}).encode(),
            "utf16.txt": FAKE_KEY.encode("utf-16"),
            "raw/x.gz": gzip.compress(FAKE_KEY.encode()),
            "big.txt": b"." * (1 << 20) + b"\n" + FAKE_KEY.encode(),
            "edge.txt": b"." * ((1 << 20) - 10) + FAKE_KEY.encode(),
        }
        for name, data in cases.items():
            with self.subTest(name):
                p = self.src / name
                p.parent.mkdir(exist_ok=True)
                p.write_bytes(data)
                code, text, z = self.pack()
                p.unlink()
                self.assertEqual(code, 1, text)
                self.assertIn(name, text)
                self.assertNotIn(FAKE_KEY, text)
                self.assertNotIn("hunter2", text)
                self.assertIsNone(z)
        with self.subTest("zip member"):
            with zipfile.ZipFile(self.src / "s.zip", "w") as a:
                a.writestr("in/.env", "A=1")
            self.assertEqual(self.pack()[0], 1)
            (self.src / "s.zip").unlink()
        with self.subTest("database row"):
            c.execute("INSERT INTO note VALUES (?)", (FAKE_KEY,))
            c.commit()
            code, text, _ = self.pack()
            self.assertEqual(code, 1)
            self.assertIn("aiges.sqlite", text)
        c.close()
        self.assertEqual(list(self.out.iterdir()), [])

    def test_links_orphan_wal_and_bad_arguments(self):
        (self.src / "x.sqlite-wal").write_bytes(b"x")
        self.assertIn("tanpa database utama", self.pack()[1])
        code, text, z = self.pack("-Exclude", "x.sqlite-wal")
        self.assertEqual(code, 0, text)
        if os.name != "nt":
            (self.src / "link").symlink_to("/etc/hostname")
            code, text, _ = self.pack("-Exclude", "x.sqlite-wal")
            self.assertEqual(code, 1)
            self.assertIn("link tidak dikemas", text)
        self.assertEqual(run("pack", "-Source", self.src, "-Out", self.src / "out")[0], 1)
        self.assertEqual(run("verify", "-Archive", self.tmp / "none.zip")[0], 1)
        self.assertEqual(run("hapus")[0], 1)


if __name__ == "__main__":
    unittest.main()
