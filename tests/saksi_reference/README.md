# Evaluator referensi SAKSI

Evaluator independen untuk suite uji sintetis SAKSI ([`docs/dev-notes/2026-12-18-saksi-synthetic-suite-design.md`](../../docs/dev-notes/2026-12-18-saksi-synthetic-suite-design.md)), sesuai keputusan O-8.

## Aturan

- Ditulis dari teks kontrak (`SAKSI-C01` s.d. `C13`, keputusan O-1 s.d. O-8), **bukan** dari kode SAKSI. Folder ini tidak mengimpor apa pun dari crate Rust AIGES.
- Hanya standard library Python 3.11+ (`decimal`, `zoneinfo`, `statistics`). Tidak ada paket luar.
- Harga dalam bilangan bulat point, uang dalam `Decimal`, waktu dalam milidetik UTC. Tidak ada `float` untuk harga atau uang.
- Kasus yang belum diputuskan kontrak menimbulkan `Undecided("<id pertanyaan>")`, bukan tebakan.
- Bukan bagian dari binary produksi. Dependensi pengembangan saja.

## Isi

| File | Fungsi |
|---|---|
| `ref_core.py` | Semantik order, fill, exit, biaya, swap, konversi, kualitas tick |
| `ref_risk.py` | Risiko gabungan, leverage efektif, cluster, sizing, daily loss dengan boundary DST |
| `ref_market.py` | Generator deterministik (SplitMix64), EWMAC, hasil analitik |
| `scenarios.py` | Fixture mentah (input saja, tanpa expected value) |
| `run.py` | Menghasilkan `fixtures/`, `expected/`, dan `EXPECTED.md` |
| `test_ref.py` | Test evaluator sendiri, dengan hitungan tangan di komentar |

## Menjalankan

```bash
cd tests/saksi_reference
python3 -m unittest -v test_ref
python3 run.py
```

`run.py` keluar dengan kode 1 bila self-check Monte Carlo M-02 gagal.

## Batas independensi

Evaluator dan SAKSI ditulis oleh agent yang sama, sehingga salah tafsir kontrak yang sama dapat masuk ke keduanya. Mitigasi:

1. Evaluator ditulis sebelum SAKSI diimplementasikan, langsung dari teks kontrak.
2. Expected result skenario deterministik ditinjau owner (`EXPECTED.md`).
3. Setiap aturan evaluator diuji dengan mutasi: mengubah aturan harus membuat test gagal.

`EXPECTED.md` dan isi `expected/` jangan diedit manual. Ubah fixture atau aturan, lalu jalankan ulang.
