# Laporan Audit — Batch P0A-18 (PR #110)

| Field | Nilai |
|---|---|
| PR | [#110](https://github.com/DevKuroX/AIGES/pull/110) (`fix/p0a-18-natural-keys` → `main`) |
| SHA dasar | `6f7c799` |
| Commit diaudit | `40b99c9`; kode akhir sesudah fix auditor `a31aa09` |
| Fix auditor | `9140c45` (A1) dan `f8e4b21` (A3), keduanya kode produksi di migrasi 0013. `fc54cf0`, `4020573`, `a31aa09` hanya test |
| Izin owner | Migrasi termasuk skema DB (AUDIT Bab 5.1), jadi owner ditanya dulu. Izin diberikan 26 Des 2026 untuk 11 trigger (A1), lalu 3 trigger event (A3), langsung di 0013 karena belum masuk `main` |
| Auditor | Claude Opus 5.6, sesi terpisah dari pembuat batch (VPS Linux, 2 vCPU) |
| Verifikator | Dua agen berkonteks baru: yang pertama memeriksa `9140c45` dan menolak, yang kedua memeriksa kode akhir dan setuju, terakhir secara eksplisit untuk `cb2d718` (Bab 6) |
| Tanggal | 26 Des 2026 |
| CI | 4 job hijau di `cb2d718` (run [`51876449945`](https://github.com/DevKuroX/AIGES/actions/runs/51876449945)): Ubuntu 657 lulus, Windows 651 lulus, 0 gagal. Di `84fe09e` dan `774eca7`, yang hanya menambah dokumen, job Windows gagal karena `AUD-P0-WORKER-39` (Bab 5). CI SHA kepala `18ae58b` (run [`51888674189`](https://github.com/DevKuroX/AIGES/actions/runs/51888674189)) dan CI `main` `5462c68` (run [`51889337274`](https://github.com/DevKuroX/AIGES/actions/runs/51889337274)): 4 job hijau |
| Keputusan | **Merge (squash)**, izin owner 26 Des 2026, sesudah CI hijau di SHA kepala. Sesudah `a31aa09` kode produksi tidak berubah; yang berubah hanya dokumen dan satu file test (`c9051cb`, `57c6dde`) |

## 1. Checklist `AUDIT.md` Bab 3

| Butir | Hasil |
|---|---|
| Test | `cargo test --workspace --locked`: 652 lulus, 0 gagal, 1 ignored di `40b99c9`, sama dengan laporan pembuat. Di `a31aa09`: 657 lulus, 0 gagal, 1 ignored (`p0a10_local_rejection_diagnostic`, sudah ada sebelumnya). Python SAKSI 38/38 |
| Lint | `fmt` dan `clippy -D warnings` bersih |
| Lingkup | Semua file di `Touches` ditambah file batch itu sendiri. Migrasi 0001 sampai 0012 tidak berubah. Tanpa dependency baru |
| Skema | `sqlite_master` di `40b99c9` dan `a31aa09`: 188 objek, tepat 14 berbeda, semuanya trigger `trg_*_no_replace` yang diizinkan owner. Tabel, primary key, indeks, dan `tick_frames` identik |
| Status | `roadmap-status` OK; batch `Selesai` sesudah merge `5462c68` dan CI `main` hijau (syarat owner) |
| Secret | `secret-scan --ref HEAD`: 0 temuan |

## 2. Kriteria terima

| Kriteria | Verdict | Bukti auditor |
|---|---|---|
| 1. Ingest ulang tidak menggandakan | PASS | Binary asli: salinan DB BEI v3 naik ke v13, lalu sampel yang sama di-ingest dua kali. Jumlah tetap 1 corporate action, 2.424 trading state, 1 karantina, 38.637 `daily_bars`. Laporan pembuat belum menguji ingest ulang di DB lama |
| 2. Koreksi sah tersimpan | PASS | `p0a18_every_content_column_separates_rows`: beda di satu kolom isi mana pun menjadi baris baru |
| 3. Baris ganda lama selamat | PASS | Salinan DB BEI yang baris event-nya digandakan tiga kali: 3, 7.272, dan 3 baris, isi sama persis sesudah naik versi dan sesudah ingest ulang |
| 4. Baris sama dalam satu batch tetap dua | PASS | Mutasi M4 tertangkap di ketiga tabel |
| 5. `REPLACE` ditolak tanpa `recursive_triggers` | PASS sesudah A1 dan A3 | Gagal di `40b99c9`. Di kode akhir ditolak lewat setiap kunci unik, termasuk `rowid` (positif, 0, negatif) dan `occurrence` NULL, pada DB baru dan DB hasil upgrade |

## 3. Jalur asli, dengan binary dari kode akhir

Kode produksi `a31aa09` identik dengan `f8e4b21`, tempat binary ini dibuat.

| Uji | Hasil |
|---|---|
| Migrasi salinan DB BEI (v3), salinan DB forex (v4), dan DB baru | Ketiganya v13. Tidak ada jumlah baris yang berubah; isi tujuh tabel utama sama; `quick_check` ok; `foreign_key_check` kosong; trigger dan indeks ketiganya identik. Hash file sumber sama sebelum dan sesudah |
| `kill -9` saat WAL mencapai 2, 10, 16, dan 21 MB (di tengah transaksi simpan), DB baru tiap kali | 0 baris parsial; ulangannya lengkap: 1, 2.424, 1, 38.637 |
| `kill -9` sesudah simpan, sebelum job selesai (di `40b99c9`) | Ulangannya tidak menambah baris |
| Biaya insert, 3 × 20.000 baris di 7 tabel (di `40b99c9`) | Naik kira-kira dua kali dibanding v12, tetap di bawah 0,02 ms per baris, dan tidak membesar seiring isi tabel |

## 4. Uji mutasi

Dijalankan ulang seluruhnya di `a31aa09`: **90 dari 90 tertangkap**. Semua gagal saat test berjalan, bukan saat kompilasi; kode tanpa mutasi lulus lebih dulu sebagai pembanding.

| Kelompok | Isi |
|---|---|
| M1 sampai M9 | Tabel mutasi batch; M4 dan M6 diulang untuk ketiga tabel event |
| X1 sampai X10 | Satu kolom hilang dari `WHERE`, indeks, hitungan `occurrence`, atau backfill; konflik digest diabaikan; jumlah karantina dikarang |
| R, P | Cabang `rowid` dihapus, atau hanya berlaku untuk nilai positif, di 11 tabel |
| K, I | Cabang primary key dihapus di 11 tabel, dan cabang `INTEGER PRIMARY KEY` di 11 tabel lain |
| N, N2, U, E | Tabel event: `occurrence` NULL tidak dibaca sebagai 1, dibaca sebagai 2, cabang kunci alami mati, NULL disamakan dengan `''` |
| C, F, U | Cabang `corrects`, indeks parsial, `record_id`, dan `page_seq` |

Yang lolos di putaran sebelumnya dan sekarang tertangkap test baru:

| Putaran | Lolos |
|---|---|
| `40b99c9` | 7 dari 8 mutasi auditor (X1 sampai X6, X8) |
| `9140c45` | 1 dari 46 (primary key `exit_events`, karena `event_id` ikut bentrok) |
| `4020573` | 3 dari 85 (N2); verifikator menemukan hal yang sama, ditambah `isin` NULL disamakan dengan `''` |

Satu putaran dibuang: skrip melaporkan 46 mutasi lolos dalam 0 detik karena `cargo` tidak ditemukan. Sejak itu skrip mewajibkan kode asli lulus dan membedakan "tidak jalan" dari "lolos".

## 5. Temuan

### `P0A-18-A1` (Medium, menahan) — baris append-only bisa diganti lewat `rowid` — diperbaiki

- **Expected:** `INSERT OR REPLACE` ditolak di semua tabel append-only, juga dari koneksi tanpa `recursive_triggers` (kriteria 5).
- **Actual di `40b99c9`:** 11 tabel tanpa `INTEGER PRIMARY KEY` menerima `INSERT OR REPLACE INTO t (rowid, …)` dengan `rowid` yang sudah terpakai dan kunci lain yang baru. Baris lama hilang. `rowid` tersembunyi juga kunci unik, tetapi tidak diperiksa trigger.
- **Dampak:** hanya koneksi luar. Tidak ada kode AIGES yang menulis `rowid` ke tabel itu.
- **Fix `9140c45`:** satu syarat `rowid = NEW.rowid` di 11 trigger.
- **Test:** `p0a18_append_only_rows_cannot_be_replaced_through_rowid`, gagal sebelum fix.

### `P0A-18-A2` (celah test, bukan bug) — ditutup

Kunci alami, hitungan `occurrence`, dan backfill bisa kehilangan satu kolom tanpa ada test yang gagal. Akibatnya koreksi sah dibuang diam-diam. Kodenya benar; test ditambah di `fc54cf0`, `f8e4b21`, dan `a31aa09`.

### `P0A-18-A3` (Medium, menahan) — baris event bisa diganti lewat `occurrence` NULL — diperbaiki

- **Ditemukan oleh** verifikator pertama (V-1), lalu direproduksi auditor pada salinan DB BEI. Audit awal melewatkannya.
- **Actual di `40b99c9`:** `INSERT OR REPLACE` dengan isi sama dan `occurrence` NULL diterima di ketiga tabel event, dan baris lama hilang. SQLite mengganti NULL dengan default 1 sesudah trigger berjalan, jadi trigger tidak mengenali bentroknya.
- **Dampak:** hanya koneksi luar tanpa `recursive_triggers`. Jalur aplikasi selalu mengisi angka dan menyalakan pragma itu.
- **Fix `f8e4b21`:** `COALESCE(NEW.occurrence, 1)` di tiga trigger. DDL ketiga tabel diperiksa satu per satu: `INTEGER NOT NULL DEFAULT 1 CHECK (occurrence >= 1)`. Dari 22 tabel, hanya kolom kunci ini yang punya default; test menjaga hal itu.
- **Test:** `p0a18_null_occurrence_cannot_replace_a_stored_event` (gagal sebelum fix) dan `p0a18_event_triggers_compare_nulls_exactly`.

### `P0A-18-A4` (Low, terbuka) — `rowid` -1 memblokir insert biasa

Di trigger `BEFORE INSERT`, SQLite memberi `NEW.rowid` nilai -1 bila `rowid` belum ditentukan. Kalau ada baris tersimpan dengan `rowid` -1, insert biasa ke tabel itu ditolak seterusnya. Data lama tetap utuh dan error-nya jelas. Baris itu hanya muncul bila seseorang menulis `rowid` negatif dari luar: -1 langsung, atau di 11 tabel tanpa `INTEGER PRIMARY KEY` juga bila semua `rowid` yang ada negatif (misalnya hanya -2), karena SQLite lalu memberi -1 pada insert berikutnya. Tidak ada kode AIGES yang melakukannya. Perilaku ini dibawa PR ini: skema versi 12 belum punya trigger `BEFORE INSERT`, `40b99c9` memilikinya di 11 tabel `INTEGER PRIMARY KEY`, dan fix A1 memperluasnya ke 22 tabel. Tidak diperbaiki, sesuai keputusan owner: belum ada bukti melanggar kontrak atau terjadi di operasi normal.

### `P0A-18-A5` (Low, terbuka, di luar scope) — `tick_frames` bisa diganti lewat `REPLACE`

Ditemukan verifikator. Tanpa `recursive_triggers`, `INSERT OR REPLACE` mengganti baris `tick_frames`, juga untuk segmen yang dirujuk ledger dan `DELETE`-nya ditolak. Sudah ada sebelum PR ini. Untuk segmen yang tidak dirujuk, `REPLACE` diterima juga dengan pragma menyala, karena penghapusannya memang diizinkan untuk retensi. Tabel itu bukan bagian dari 22 tabel batch, dan owner meminta perilaku retensinya tidak diubah. Menurut pemeriksaan verifikator, satu-satunya koneksi produksi yang menulis `tick_frames` menyalakan pragma itu dan memakai `INSERT` biasa. Sebaiknya dibereskan sebelum ledger mulai merujuk segmen tick di jalur produksi.

### `AUD-P0-WORKER-39` (Low, di luar scope batch) — test kalender gagal di mesin lambat — diperbaiki

- **Terlihat di** CI Windows run [`51879013046`](https://github.com/DevKuroX/AIGES/actions/runs/51879013046) (`84fe09e`) dan [`51879678728`](https://github.com/DevKuroX/AIGES/actions/runs/51879678728) (`774eca7`), dua commit dokumen. Di 17 run CI lain yang diperiksa, test ini lulus.
- **Akar masalah:** jam test mulai pukul 23:59:58 UTC. Bila recorder baru mulai lebih dari 2 detik kemudian, ia sudah mulai di hari berikutnya. Pergantian hari yang ditunggu tidak terjadi, dan test habis waktu sesudah 15 detik.
- **Bukti:** dengan jeda 3 detik, test lama gagal dengan pesan yang sama di `main` `6f7c799` dan di `84fe09e`.
- **Peran migrasi 0013:** ikut memakai sebagian kecil jeda itu, tetapi bukan penyebabnya (Bab 5.1).
- **Dampak:** hanya CI. Recorder tetap memberi peringatan kalender saat mulai.
- **Fix `c9051cb` dan `57c6dde`, hanya `p0a17_provider_currency_units.rs`, izin owner 26 Des 2026:** jam mulai 23:30, test menunggu recorder berlangganan, baru jam dimajukan lewat tengah malam. Setiap penantian punya batas 30 detik dan langsung gagal bila recorder berhenti lebih dulu. `57c6dde` menutup T1 dari verifikator (Bab 6): sebelum dan sesudah tengah malam recorder menyelesaikan sekitar tiga putaran, dan jumlah kalender harus tepat 1 lalu 2.
- **Kasus uji** pada `57c6dde`:

| Kasus | Hasil |
|---|---|
| Tanpa perubahan | Lulus, 4,7 detik |
| Recorder telat 3 detik, sebelum dipanggil | Lulus |
| Recorder telat 3 detik, di tengah startup | Lulus |
| Refresh harian tidak pernah terpicu | Gagal: habis waktu menunggu refresh |
| Refresh hanya memberi peringatan | Gagal: habis waktu menunggu refresh |
| Refresh tanpa peringatan kedaluwarsa | Gagal: peringatan tidak tercatat |
| Kalender diambil tetapi tidak disimpan | Gagal: habis waktu menunggu refresh |
| Peringatan refresh memakai jam start | Gagal: peringatan tidak tercatat |
| Refresh di setiap putaran | Gagal: ada refresh sebelum tengah malam |
| Satu refresh ekstra sesudah start | Gagal: ada refresh sebelum tengah malam |
| Hari terakhir tidak diingat | Gagal: refresh lebih dari sekali sehari |
| Recorder mati saat startup | Gagal dalam 0,2 detik: recorder berhenti lebih dulu |

### 5.1 Dampak migrasi 0013 di Windows

Run [`51885549987`](https://github.com/DevKuroX/AIGES/actions/runs/51885549987), branch sementara (sudah dihapus). `main` `6f7c799` (v12) dan `774eca7` (v13) dibangun dan dijalankan bergantian di mesin yang sama: tiga mesin build debug seperti CI, satu mesin build release, semuanya `windows-latest` dengan 4 CPU. "Sibuk" berarti enam thread lain terus membuat DB baru. Satuan ms.

| Build, beban | n per versi | Ukuran | Tanpa 0013: median / p95 / maks | Dengan 0013: median / p95 / maks |
|---|---|---|---|---|
| debug, tenang | 96 | Buat DB baru, semua migrasi | 188 / 407 / 484 | 199 / 498 / 1.366 |
| debug, tenang | 96 | Naik v12 ke v13 (0013 saja) | — | 40 / 194 / 309 |
| debug, tenang | 96 | Buka ulang | 4 / 5 / 8 | 6 / 7 / 8 |
| debug, tenang | 96 | Recorder dipanggil sampai berlangganan | 28 / 68 / 156 | 27 / 82 / 188 |
| debug, sibuk | 96 | Buat DB baru, semua migrasi | 1.165 / 1.871 / 2.887 | 1.286 / 1.964 / 3.390 |
| debug, sibuk | 96 | Naik v12 ke v13 (0013 saja) | — | 246 / 599 / 1.048 |
| debug, sibuk | 96 | Buka ulang | 9 / 129 / 223 | 14 / 132 / 930 |
| debug, sibuk | 96 | Recorder dipanggil sampai berlangganan | 178 / 342 / 604 | 189 / 338 / 2.021 |
| release, tenang | 32 | Buat DB baru, semua migrasi | 172 / 4.592 / 5.084 | 177 / 227 / 231 |
| release, tenang | 32 | Naik v12 ke v13 (0013 saja) | — | 44 / 73 / 88 |
| release, tenang | 32 | Buka ulang | 2 / 2 / 3 | 3 / 3 / 3 |
| release, tenang | 32 | Recorder dipanggil sampai berlangganan | 27 / 609 / 1.060 | 27 / 31 / 32 |
| release, sibuk | 32 | Buat DB baru, semua migrasi | 1.184 / 1.711 / 1.777 | 1.266 / 1.578 / 10.788 |
| release, sibuk | 32 | Naik v12 ke v13 (0013 saja) | — | 264 / 547 / 6.693 |
| release, sibuk | 32 | Buka ulang | 14 / 110 / 182 | 4 / 122 / 123 |
| release, sibuk | 32 | Recorder dipanggil sampai berlangganan | 186 / 340 / 341 | 200 / 257 / 1.620 |

| Ukuran inti: buat DB baru sampai recorder berlangganan | Tenang, debug | Sibuk, debug | Sibuk, release |
|---|---|---|---|
| Median selisih berpasangan (CI 95%) | 13 ms (10 sampai 18) | 82 ms (28 sampai 168) | 84 ms (-1 sampai 156) |
| Melewati 2 detik, tanpa 0013 | 0 dari 96 | 7 dari 96 | 0 dari 32 |
| Melewati 2 detik, dengan 0013 | 0 dari 96 | 12 dari 96 | 1 dari 32 |

- Jeda 2 detik sudah terlampaui tanpa 0013. 0013 menambah sekitar 6% saat sibuk; 7 lawan 12 dari 96 terlalu sedikit untuk membuktikan beda tingkat kegagalan.
- Test lama dijalankan 36 kali per versi di tiga mesin itu: 0 gagal di keduanya. Jadi kegagalan CI tidak terulang di pengukuran ini; sebabnya dibuktikan lewat jeda buatan.
- Produksi: 0013 berjalan sekali per DB. Buka ulang bertambah 1 sampai 2 ms, dan waktu recorder siap tidak berubah. Tidak ada masalah performa yang perlu ditangani.
- Pencilan di atas 4 detik muncul di kedua versi (runner berhenti sejenak), jadi maksimum tidak dipakai untuk menyimpulkan.
- Dampak saat sibuk berbeda antar mesin: median selisih 31, 106, dan 189 ms. Di mesin release yang tenang selisihnya -4 ms, dan 2 detik terlampaui 3 kali tanpa 0013, 0 kali dengan 0013.
- Di tiap putaran pengukuran DB, versi tanpa 0013 selalu jalan lebih dulu, jadi bias kecil karena urutan tidak bisa dikesampingkan.
- Yang tidak diukur: laptop owner, DB besar di Windows, dan biaya trigger per insert di Windows.

## 6. Verdict verifikator (disalin utuh)

Tiga verdict pertama dibuat dari SHA dan kontrak, tanpa kesimpulan auditor. Verdict keempat juga memeriksa laporan ini; catatannya di butir 2 sudah dimasukkan ke uraian A4 dan A5 di Bab 5. V-1 di verdict pertama adalah `P0A-18-A3`.

### Verdict pertama, `9140c45`: tidak setuju

> ## Verifikasi independen P0A-18-A1, `40b99c9..9140c45`
>
> **Verdict: TIDAK SETUJU merge PR.**
> - Perubahan 11 trigger itu sendiri benar dan sesuai syarat owner. Gua tidak menemukan cacat yang menahan di situ.
> - Kriteria terima 5 batch belum terpenuhi. `INSERT OR REPLACE` dari koneksi tanpa `recursive_triggers` masih bisa mengganti baris lama di 3 tabel event (V-1). Celah ini sudah ada di `40b99c9`, bukan akibat fix rowid.
> - Perbaikan V-1 menyentuh trigger di luar 11 yang diizinkan, jadi butuh keputusan owner. Gua tidak memperbaiki apa pun.
>
> Cara uji: SQLite bawaan `rusqlite` 3.46.0 lewat test Rust sementara (sudah dihapus), dan Python SQLite 3.45.1 untuk eksplorasi.
>
> ### a. Lingkup dan tabel
> - `sqlite_master` dari 0013 lama dan baru dibandingkan: 188 objek, tepat 11 berbeda, semuanya `trg_*_no_replace`. Tabel, PK, indeks, dan trigger `tick_frames` identik.
> - Pilihan 11 tabel tepat. Dari 22 tabel append-only, 11 ini tidak punya `INTEGER PRIMARY KEY`. Sebelas lainnya sudah memeriksa kolom itu, yang merupakan alias rowid. Tidak ada trigger yang diubah tanpa perlu.
> - Di `40b99c9`, REPLACE lewat rowid diterima di 11 tabel itu. Di `9140c45` ditolak di semuanya, termasuk lewat alias `rowid`, `_rowid_`, dan `oid`.
> - Kunci unik lain dicoba pada 22 tabel dengan variasi int, real, teks, blob, dan NULL: 11.376 kasus, 0 lolos. Matriks itu tidak memuat NULL pada kolom `NOT NULL DEFAULT`; uji terpisah untuk itu menemukan V-1.
>
> ### b. `NEW.rowid` yang "undefined"
> - Di kedua versi yang diuji, `NEW.rowid` bernilai -1 bila rowid tidak diisi atau NULL.
> - **Insert normal salah ditolak:** hanya bila ada baris tersimpan dengan rowid -1. Setelah itu semua insert tanpa rowid ke tabel itu ditolak (V-2). Gagalnya tertutup, data lama utuh.
> - **REPLACE buruk salah diterima lewat rowid:** tidak ditemukan. Kalau rowid diisi eksplisit, nilainya terdefinisi. Kalau tidak diisi, SQLite memilih rowid yang belum dipakai.
> - Desain yang sama sudah ada di `40b99c9` untuk 11 tabel `INTEGER PRIMARY KEY`; syarat `NEW.id IS NOT NULL` tidak mencegahnya.
> - Diuji pada 11 tabel, DB baru dan DB hasil upgrade, dengan `foreign_keys`, `ignore_check_constraints`, dan `recursive_triggers` masing-masing ON dan OFF:
>   - rowid 0, -5, 7, maksimum, `'7'`, dan `7.0` lewat `INSERT`, `REPLACE`, `INSERT OR REPLACE`, `INSERT OR IGNORE`, dan kedua bentuk UPSERT: ditolak, isi utuh.
>   - `UPDATE OR REPLACE`: ditolak.
>   - Rowid NULL dan `INSERT ... SELECT` multi-baris yang sah: diterima.
> - Di Python, baris kedua yang memakai rowid sama dalam satu statement REPLACE juga ditolak.
> - Fix rowid tidak bergantung pada pragma apa pun. V-1 bergantung pada `recursive_triggers`.
> - Biaya insert tidak naik secara terukur (sekitar 6–10 µs per baris, lama dan baru).
>
> ### c. Kode produksi dan migrasi
> - Tidak ada kode produksi yang menulis rowid eksplisit ke 11 tabel. Insert ulang memakai `WHERE NOT EXISTS` atau cek keberadaan lebih dulu.
> - `cargo test -p aiges-storage`: 128 lulus, 1 *ignored* (`p0a10_local_rejection_diagnostic`); `db_inspect` 5 lulus.
> - Test worker: `p0a18_reingest` 1, `p0c09_price_versions` 7, `raw_payload_store` 11, `saksi_shadow_job` 8, semua lulus. Ini mencakup proses dimatikan di tengah ingest lalu diulang.
> - DB versi 12 buatan yang berisi data (termasuk rowid 0, -5, dan maksimum, plus baris rangkap tiga di 3 tabel event) naik ke 13. Rowid di 11 tabel dan isi semua tabel yang diperiksa tetap sama. DB baru juga berfungsi.
>
> ### d. Mutasi (semua gagal saat test berjalan, bukan saat kompilasi)
> - Klausa rowid dihapus satu per satu: **11/11 tertangkap** oleh `p0a18_append_only_rows_cannot_be_replaced_through_rowid`.
> - Klausa PK biasa dihapus di `job_reports`, `raw_payloads`, `saksi_evidence_ledger`: **3/3 tertangkap**, masing-masing oleh 2 test.
> - Mutasi tambahan, klausa rowid hanya berlaku untuk `rowid > 0`: **LOLOS**, 12 test tetap lulus (V-3).
> - Test juga tidak mencakup V-1, karena semua kasus REPLACE memakai `occurrence` terisi.
>
> ### Kelemahan
>
> **V-1, Medium, MENAHAN merge (Bab 5.0: kriteria terima 5 tidak terpenuhi, data lama bisa hilang).**
> Tabel: `corporate_action_events`, `trading_state_events`, `quarantine_records`.
>
> Penyebab: `occurrence` adalah `NOT NULL DEFAULT 1`. Trigger melihat `NEW.occurrence` = NULL, jadi tidak menemukan baris yang sama. Sesudah itu `OR REPLACE` mengganti NULL dengan 1, bentrok dengan indeks unik, dan menghapus baris lama.
>
> Reproduksi pada DB versi 13, koneksi SQLite biasa (`recursive_triggers` bawaan OFF):
> ```sql
> INSERT INTO trading_state_events(venue_id,session_date,orderbook_id,timestamp_ns,trading_state,reason,source_product,source_file,occurrence)
> VALUES('IDX','2021-01-04',1,1,'T','o','s','f',1);            -- id=1
> INSERT OR REPLACE INTO trading_state_events(venue_id,session_date,orderbook_id,timestamp_ns,trading_state,reason,source_product,source_file,occurrence)
> VALUES('IDX','2021-01-04',1,1,'T','o','s','f',NULL);         -- diterima; id=1 hilang, diganti id=2
> ```
> - Terbukti di 3.46.0 pada baris yang disimpan lewat `persist_ingestion`, CHECK aktif, `foreign_keys` ON maupun OFF.
> - Di `corporate_action_events`, `received_at` ikut tertimpa (2026-12-15 menjadi 2030-01-01). Di dua tabel lain hanya `id` yang berubah.
> - Dengan `recursive_triggers` ON, ditolak. Koneksi aplikasi menyalakannya dan mengisi `occurrence` dengan angka, jadi jalur aplikasi saat ini tidak kena. Yang kena adalah alat atau koneksi luar, persis kasus kriteria 5.
> - Dari 22 tabel, hanya 3 ini yang punya kolom kunci `NOT NULL DEFAULT`.
>
> **V-2, Low, tidak menahan.** Satu baris dengan rowid -1 memblokir semua insert normal ke tabel itu, dan baris itu tidak bisa dihapus karena append-only. Hanya terjadi bila seseorang menulis -1 secara eksplisit; tidak ada kode aplikasi yang melakukannya. Fix ini memperluas perilaku lama ke 11 tabel.
>
> **V-3, Low, tidak menahan.** Test rowid hanya memakai nilai 7000, jadi rowid 0 dan negatif tidak dijaga. Kode sekarang benar untuk nilai itu (uji b).
>
> **V-4, observasi di luar scope.** `tick_frames` punya trigger UPDATE berpesan "is append-only", tetapi barisnya bisa diganti dengan `INSERT OR REPLACE` lewat `seq_no` tanpa `recursive_triggers`. Sama sebelum dan sesudah perubahan, dan tidak ada di daftar tabel batch. Owner meminta perilakunya tidak diubah.
>
> ### Tidak diverifikasi
> - Salinan DB nyata owner (BEI dan forex), sampel BEI, dan test workspace penuh.
> - `fmt`, `clippy`, CI, `roadmap-status`, dan `secret-scan`.
> - Versi SQLite selain 3.45.1 dan 3.46.0. Perilaku -1 di versi lain belum diuji.
> - Mutasi M1–M9 batch, kecuali yang setara dengan mutasi di bagian d.
>
> Worktree bersih di `9140c45`. Tidak ada commit, push, atau komentar GitHub. Skrip uji ada di `/tmp/claude-1000/s/059219669402/scratchpad/verif`.

### Verdict kedua, `4020573`: setuju

> ## Verifikasi independen P0A-18, PR #110 @ `4020573`
>
> **Verdict: SETUJU** untuk desain dan isi akhir migrasi 0013. Tidak ada temuan yang menahan merge menurut AUDIT.md Bab 5.0.
>
> **Catatan:** 2 dari 19 mutasi pilihan gua **lolos** dari test (W1 dan W2). Kode produksinya benar; yang kurang test-nya. Kalau gate yang berlaku adalah "tidak boleh ada mutasi yang lolos", W1 perlu diputuskan dulu sebelum merge.
>
> SQLite yang dipakai: bawaan `rusqlite` 3.46.0 (test Rust sementara, sudah dihapus) dan Python 3.45.1.
>
> ### a. Batas perubahan: sesuai
> - `sqlite_master` hasil 0013 di `40b99c9` dan `4020573` sama-sama 188 objek.
> - Yang berbeda tepat 14 objek, yaitu trigger `trg_*_no_replace` milik 14 tabel yang diizinkan. Tabel, PK, indeks, dan trigger lain identik.
> - Objek `tick_frames` dan `tick_segments` identik di v12, `40b99c9`, dan `4020573`.
> - v12 → v13 hanya mengubah 3 tabel event (kolom `occurrence`) dan menambah 31 objek: 3 indeks dan 28 trigger.
>
> ### b. Kriteria 5: tidak ada jalur yang tembus di 22 tabel
> **DDL diperiksa per tabel:**
> - Setiap kunci unik (PK, UNIQUE, indeks parsial, indeks natural, rowid) punya cabang di trigger.
> - `occurrence` satu-satunya kolom ber-default di 22 tabel. Ketiganya `INTEGER NOT NULL DEFAULT 1`, jadi `COALESCE(NEW.occurrence, 1)` benar.
> - Tidak ada `COLLATE`, kolom generated, `WITHOUT ROWID`, `ON CONFLICT` di DDL, aksi FK, atau trigger lain yang menulis ke tabel itu.
>
> **Fuzz pembanding** terhadap DB yang sama tanpa trigger `no_replace`, dengan `recursive_triggers` OFF. Nilai uji: NULL, `''`, `x''`, `x'00'`, int/real/teks, 2^53±1, batas int64, ±inf, blob, NUL di tengah teks, alias rowid, kolom dihilangkan, dan statement multi-baris yang saling bentrok.
>
> | Mesin | Statement | Hasil |
> |---|---|---|
> | 3.46.0, DB baru dan DB hasil upgrade dari v8 | 110.000 | 0 baris hilang/berubah, 0 penolakan yang salah |
> | 3.45.1 | sekitar 444.000 | sama |
>
> - Di 3.46.0, DB pembanding kehilangan atau mengganti baris pada lebih dari separuh statement dan di semua 22 tabel. Jadi serangannya memang kuat.
> - Fuzz yang sama pada 0013 versi `40b99c9` menemukan kehilangan data di 11 tabel rowid (A1) dan pada `occurrence` NULL (A3).
> - Juga ditolak dengan data utuh: `UPDATE OR REPLACE` (termasuk lewat rowid), `UPDATE`, `DELETE`, UPSERT `DO UPDATE`, `INSERT … SELECT` dari tabel sendiri, CTE, dan DB `ATTACH`.
> - Mengutak-atik `sqlite_sequence` tidak menghilangkan baris.
> - Trigger tidak bergantung pada `recursive_triggers`, `foreign_keys`, atau CHECK. Syaratnya hanya trigger SQLite aktif, yang memang bawaan. Kode Rust di `crates/` dan `apps/` tidak memanggil `db_config`.
>
> **Kejujuran proses:** satu putaran fuzz Python gua buang, karena membaca 0013 dari worktree saat mutasi berjalan. Semua hit-nya hanya di tabel yang sedang dimutasi. Putaran ulang dengan SQL dipin ke `4020573` menghasilkan 0 hit.
>
> ### c. Insert sah: tetap diterima
> - Untuk `INSERT` biasa, hasil diterima/ditolak sama persis dengan DB tanpa trigger. Pengecualiannya hanya rowid -1 (butir e).
> - **v12 berisi baris ganda → v13 → ingest ulang 2x** lewat `persist_ingestion`: isi lama tidak berubah, jumlah tetap 6/6/6. `data_version` 2, isi berbeda pada versi sama, dan koreksi `daily_bars` masuk sebagai baris baru. `integrity_check` ok.
> - **Jalur tulis:** semua `INSERT` produksi ke 22 tabel tidak lagi memakai `OR IGNORE`, `OR REPLACE`, atau `ON CONFLICT`, dan tidak ada yang mengisi rowid sendiri.
> - **Biaya:** 20.000 baris per tabel event selesai dalam 1,3–1,9 detik (build debug), tidak kuadratik.
> - **Test storage:** 129 lulus, 0 gagal, 1 ignored.
> - **Test worker:** `p0a18_reingest` 1/1 (binary asli dimatikan di tengah ingest), `p0a_vertical_slice` 4/4 dengan sampel BEI (2.424 trading state), `p0c09_price_versions` 7/7, `raw_payload_store` 11/11.
>
> ### d. Mutasi: 17 dari 19 tertangkap
> Semua dijalankan pada seluruh test lib storage, dan tidak ada yang gagal karena kompilasi.
>
> **Tertangkap:**
> - Tabel event: NULL `occurrence` corporate action; syarat `occurrence` karantina dihapus; `isin` tanpa COALESCE; `venue_segment` dihapus; cabang `id` trading state.
> - Rowid: `raw_artifacts` dihapus; `saksi_run_price_versions` hanya > 0; `evaluated_research_records` mengabaikan negatif.
> - PK biasa: `raw_payloads`, `job_reports`, `exit_events`, `ledger_segment_refs` (sebagian), `saksi_evidence_ledger` (tanpa cohort).
> - Kunci lain: `corrects` intraday; `listing_id` daily; `record_id` research decision; seluruh trigger `team_lifecycle_events`.
>
> **Lolos:** W1 dan W2 di bawah.
>
> ### e. Rowid -1: tidak melanggar kontrak, tidak ditemukan di operasi normal
> - Sesudah -1 tersimpan, insert tanpa rowid ditolak di 22 tabel. Insert dengan rowid eksplisit tetap diterima. Data lama utuh dan error-nya jelas.
> - Penyebabnya: SQLite memberi `NEW.rowid = -1` di trigger BEFORE saat rowid belum ditentukan.
> - **Tambahan:** pada tabel ber-rowid implisit, -1 juga bisa muncul sendiri kalau semua rowid yang ada negatif. Contoh: hanya ada baris -2, lalu insert biasa mendapat -1, dan insert berikutnya ditolak. Tabel AUTOINCREMENT tidak begitu.
> - Tetap perlu orang yang menulis rowid negatif lebih dulu; rowid otomatis di tabel kosong mulai dari 1. Baris -1 tidak bisa dihapus selama trigger ada, dan `VACUUM` tidak mengubahnya pada percobaan gua.
>
> ### Kelemahan
>
> | # | Severity | Isi | Menahan (Bab 5.0)? |
> |---|---|---|---|
> | W1 | Low (test) | `COALESCE(NEW.occurrence, 1)` diganti `, 2` di trading state: semua test lulus, padahal mutan itu menghapus data. Sebabnya test A3 selalu menyimpan occurrence 1 **dan** 2, jadi NULL→2 tetap bentrok. Reproduksi: simpan satu baris, lalu `INSERT OR REPLACE` isi sama dengan `occurrence` NULL. Mutan: baris id 1 hilang, diganti id 2. Kode asli: ditolak, baris utuh. Reproduksi yang sama berlaku di karantina. Test dengan satu baris tersimpan akan menutupnya. | Tidak, kode benar |
> | W2 | Low (test) | Trigger corporate action yang menyamakan `isin` NULL dengan `''` tidak tertangkap. Dampak mutan: baris sah ditolak dengan error, bukan data hilang. | Tidak |
> | W3 | Low | Rowid -1 (butir e). | Tidak |
> | W4 | Info, di luar scope | `tick_frames` punya trigger `no_update` berpesan "append-only", tetapi tidak termasuk 22 tabel. `INSERT OR REPLACE` lewat `seq_no` tanpa `recursive_triggers` mengganti baris, juga untuk segmen yang dirujuk ledger dan `DELETE`-nya ditolak. Perilaku ini sudah ada sebelum PR dan memang diminta tidak diubah. `tick_frames` tidak disebut di `bug_finding.md`; sebaiknya dicatat. | Tidak |
>
> ### Tidak diverifikasi
> - Salinan DB nyata BEI v3 dan Forex v4. Yang gua uji DB sintetis v8 dan v12.
> - Test seluruh workspace, fmt, clippy, CI, `roadmap-status`, `secret-scan`, dan Windows.
> - Daftar 46 mutasi milik pembuat; gua memakai mutasi sendiri. Laporan P0A-18 sengaja tidak dibaca.
> - Serangan yang mengubah skema (`DROP TRIGGER`, `DROP TABLE`, trigger TEMP, `writable_schema`) atau mematikan trigger lewat konfigurasi koneksi.
> - Fuzz Python dengan CHECK aktif tidak mencakup 5 tabel (`exit_event_journal`, `intraday_bars`, `job_admission_audit`, `shared_team_reports`, `team_lifecycle_events`) karena pengisi acaknya gagal membuat baris. Kelimanya tercakup dengan CHECK dimatikan.
>
> Worktree `/home/ubuntu/aiges/audit/verif` bersih di `4020573`. Tidak ada commit, push, atau komentar GitHub. Skrip dan log ada di `/tmp/claude-1000/s/059219669402/scratchpad/verif2`.

### Verdict lanjutan, `a31aa09`: setuju

> ## Verifikasi delta P0A-18: `4020573` → `a31aa0922324fce763958ded355a530de3bb647f4d03be0602a95e1a2ac42b05`
>
> **Verdict: SETUJU, tetap berlaku untuk `a31aa09`.** W1 dan W2 dari laporan sebelumnya sudah tertutup. Tidak ada temuan baru.
>
> ### 1. Isi delta: hanya satu test baru
> - Satu commit, satu file: `crates/storage/src/integrity_tests.rs`, 71 baris ditambah, 0 baris dihapus. Tidak ada test yang dihapus atau dilonggarkan.
> - Tidak ada kode produksi yang berubah. Hash tree `crates/storage/migrations` di kedua SHA sama (`f73c3860…`), jadi hasil pemeriksaan desain, fuzz, dan jalur tulis di `4020573` tetap berlaku.
>
> ### 2. Test baru `p0a18_event_triggers_compare_nulls_exactly`: menguji yang diklaim
> - **NULL dibaca tepat sebagai 1:** yang tersimpan hanya `occurrence` 1, jadi `INSERT OR REPLACE` dengan NULL cuma bisa bentrok dengan baris itu. Ini menutup lubang W1; test A3 lama selalu menyimpan occurrence 1 dan 2.
> - **NULL berbeda dari `''`:** setiap kolom nullable bergantian diisi `''` dan harus diterima sebagai baris baru.
> - **Cakupan kolom:** gua cocokkan dengan DDL. Kolom nullable-nya 21 (corporate action), 3 (trading state), dan 1 (karantina), persis sama dengan kolom ber-`COALESCE` di indeks natural.
> - **Barisnya sah menurut skema:** insert biasa wajib berhasil, dengan CHECK dan NOT NULL aktif. Foreign key dimatikan dan nilainya sintetis (`'a'`, `1`), jadi ini uji kunci, bukan uji data realistis.
> - **Penggantian baris pasti ketahuan:** test mencocokkan pesan error dan daftar `id`. Baris yang diganti akan mendapat `id` baru.
> - **Batas:** hanya DB baru, dengan `recursive_triggers` OFF. DB hasil upgrade dan mode ON sudah dicakup test A3 yang lama.
>
> ### 3. Mutasi: 8 dari 8 tertangkap saat test berjalan
> Test lib storage tanpa mutasi: 130 lulus, 0 gagal, 1 ignored. Tidak ada mutasi yang gagal karena kompilasi.
>
> | Mutasi pada trigger | Hasil |
> |---|---|
> | W1 corporate action: NULL `occurrence` → 2 | tertangkap, hanya oleh test baru |
> | W1 trading state: sama | tertangkap, hanya oleh test baru |
> | W1 karantina: sama | tertangkap, hanya oleh test baru |
> | W2 corporate action: `isin` NULL = `''` | tertangkap, hanya oleh test baru |
> | Trading state: `venue_segment` NULL = `''` | tertangkap, hanya oleh test baru |
> | Karantina: `symbol` NULL = `''` | tertangkap, 3 test |
> | Corporate action: `source_time_raw` tanpa COALESCE | tertangkap, 3 test |
> | `saksi_runs`: cabang rowid dihapus | tertangkap, 1 test |
>
> Dari 19 mutasi di putaran pertama, 17 sudah tertangkap di `4020573`. Dua yang lolos sekarang tertangkap. Ke-17 itu tidak dijalankan ulang; test penangkapnya tidak berubah.
>
> ### 4. Sisa
> - **W3** (rowid -1, Low) dan **W4** (`tick_frames` di luar 22 tabel, Info) tidak berubah dan tidak menahan merge menurut AUDIT.md Bab 5.0. W4 sebaiknya dicatat di `bug_finding.md`.
> - **Tidak diverifikasi di putaran ini:** test worker (terakhir lulus di `4020573`), test seluruh workspace, fmt, clippy, CI pada `a31aa09`, salinan DB nyata BEI dan Forex, dan Windows.
>
> Worktree bersih di `a31aa09`. Tidak ada commit, push, atau perbaikan dari gua. Log mutasi: `/tmp/claude-1000/s/059219669402/scratchpad/verif2/mut2.out`.

### Verdict akhir, `cb2d718`: setuju

> ## Verifikasi SHA kepala PR #110: `cb2d7184c20ef9464380e51bf42b602fba12f7817fe5611592430de5aa084e22`
>
> **Apakah desain final di `cb2d718` disetujui? YA, SETUJU.**
>
> Persetujuan ini untuk desain trigger dan migrasi 0013. CI, commit sesudah `cb2d718`, dan izin merge tidak termasuk.
>
> ### 1. Delta `a31aa09..cb2d718`: dokumen saja
> - Satu commit, dua file: `docs/reports/P0A-18-audit.md` (baru) dan `docs/reports/bug_finding.md`.
> - Hash tree `crates`, `apps`, `config`, dan `.github` identik di kedua SHA, dan `Cargo.*` tidak berubah. Jadi tidak ada kode, migrasi, atau test yang berbeda.
> - `sqlite_master` hasil 0013 dari kedua SHA sama. `cargo` tidak dijalankan lagi, dan hasil uji sebelumnya tetap berlaku.
>
> ### 2. Laporan audit dan registry
> Pernyataan soal desain trigger, sebab A1 dan A3, serta verdict gua sesuai. Tidak ada yang salah atau dibesar-besarkan sampai memengaruhi keputusan. Yang kurang lengkap, semuanya tidak menahan merge:
>
> - **A4, asal perilaku:** laporan menulis perilakunya sudah ada di `40b99c9` untuk 11 tabel. Itu benar, gua uji ulang: 11 tabel di `40b99c9`, 22 di `cb2d718`. Yang belum tertulis: skema v12 (sebelum PR) tidak punya trigger `BEFORE INSERT` sama sekali. Jadi A4 **dibawa oleh PR ini**, bukan bawaan lama.
> - **A4, pemicu:** tidak harus menulis -1 langsung. Di 11 tabel ber-rowid implisit, bila semua rowid yang ada negatif (misalnya hanya -2), insert biasa berikutnya bisa mendapat -1. Ini hanya ada di salinan verdict gua, belum di uraian A4.
> - **A5, cakupan:** "tanpa `recursive_triggers`" tepat untuk segmen yang **dirujuk ledger**. Untuk segmen yang tidak dirujuk, `REPLACE` diterima juga dengan pragma ON, karena penghapusannya memang diizinkan untuk retensi.
> - **Tidak gua verifikasi:** angka milik auditor, yaitu 90/90 mutasi, 657 test workspace, uji salinan DB nyata, dan uji `kill -9`.
>
> ### 3. A4 dan A5: setuju tetap Low dan terbuka
>
> **A4 (rowid -1)**
> - **Kriteria terima:** tidak melanggar. Kriteria 5 melarang data lama diganti, dan di sini data lama utuh.
> - **Risiko tersembunyi:** tidak ditemukan. Insert ditolak dengan error, bukan dilewati diam-diam. `persist_ingestion` berjalan dalam satu transaksi, jadi tidak ada simpanan setengah jadi.
> - **Pemicu:** tidak ada kode produksi yang menulis rowid ke 22 tabel itu.
> - **Dampak bila terjadi:** tabel itu berhenti menerima insert biasa sampai ada perbaikan manual. Ini masalah ketersediaan, bukan kerusakan data.
>
> **A5 (`tick_frames`), diperiksa ulang di kode**
> - **Kriteria terima:** tidak melanggar. Bab 4 butir 7 mendefinisikan 19 tabel ditambah 3 tabel event, dan `tick_frames` tidak termasuk. Objeknya identik sebelum dan sesudah PR.
> - **Penulis produksi hanya dua, di `tick_segments.rs`:**
>   - `append_tick_frame` memakai `INSERT` biasa dengan `seq_no` = MAX+1 di dalam transaksi `IMMEDIATE`. Bentrok akan error, bukan mengganti baris.
>   - `delete_tick_segment` memakai `DELETE` dan menolak segmen yang dirujuk. Saat ini hanya dipanggil dari test.
> - **Koneksi produksi:**
>
> | Koneksi | `recursive_triggers` | Bisa menulis `tick_frames`? |
> |---|---|---|
> | `SqliteMarketStore::open` dan `open_in_memory` | ON | Ya, lewat dua jalur di atas |
> | `open_existing_read_only` dan `db_inspect` | tidak dinyalakan | Tidak, dibuka hanya-baca |
> | `seed_pre_0010_database_with_legacy_job` (`jobs.rs:1304`) | tidak dinyalakan | Tidak. Hanya membuat DB baru versi 9 dan mengisi `jobs`, menolak path yang sudah ada, dan hanya dipanggil dari test |
>
>   Jadi ada koneksi tanpa pragma, tetapi tidak ada yang menulis `tick_frames`.
> - **Risiko tersembunyi:** tidak ditemukan yang lebih berat dari Low. Isi tick ada di file `.atks`; `tick_frames` hanya indeksnya. Saat recorder mulai, `file_matches_index` mencocokkan offset, panjang, nomor urut, jumlah, waktu, dan SHA-256 tiap frame dengan file, lalu menandai segmen yang beda sebagai `TRUNCATED_RECOVERED`. Ini gua baca dari kode, tidak diuji ulang.
> - **Batasnya:** segmen `ARCHIVED` tidak ikut dipindai, dan pihak luar yang mengubah indeks **dan** file sekaligus tidak akan ketahuan.
> - **Kapan perlu dinaikkan:** `add_tick_ledger_ref` belum dipanggil kode produksi, jadi perlindungan segmen oleh ledger belum dipakai di jalur nyata. Sebaiknya A5 dibereskan sebelum ledger mulai merujuk segmen tick.
>
> ### 4. Kesimpulan
> - **Desain final di `cb2d718`: YA, disetujui.** Kriteria 5 terpenuhi untuk 22 tabel, dan fix tidak bergantung pada `recursive_triggers`, `foreign_keys`, atau CHECK.
> - Tidak ada temuan yang menahan merge menurut AUDIT.md Bab 5.0. Catatan di butir 2 cukup dirapikan di dokumen kapan saja.
> - **Belum gua verifikasi:** CI di `cb2d718`, fmt, clippy, `roadmap-status`, `secret-scan`, Windows, dan salinan DB nyata.
>
> Worktree bersih di `cb2d718`. Tidak ada commit, push, perbaikan, atau komentar GitHub dari gua.

### Perbaikan test kalender, `c9051cb`: setuju

T1 ditutup sesudahnya di `57c6dde`.

> ## Verifikasi perbaikan test `c4_calendar…`: `774eca7` → `c9051cb85c4ef50ae724e67b54ffcbde705cc78b8f57d07e92c6cfb89aca0d8a`
>
> **Verdict: SETUJU** untuk perubahan test ini. Satu kelemahan Low (T1), tidak menahan merge. Verdict ini bukan untuk SHA final PR atau dampak migrasi 0013 di Windows.
>
> ### 1. Isi perubahan
> - Hanya `apps/worker/tests/p0a17_provider_currency_units.rs` yang berubah (+43/−17). Kode produksi, migrasi, config, dan dokumen tidak tersentuh.
> - **M11 dan M12 tetap terbukti.** Bagian batas 11 dan 12 Maret tidak diubah, dan kedua mutasinya tertangkap.
> - **`gap_threshold_seconds` 10 → 3.600:** perlu, karena lompatan sekitar 30 menit akan dianggap feed macet. Deteksi feed macet memang bukan tugas test ini; itu diuji di `recorder_loop.rs`.
> - **`duration_sec` 30 → 120:** wajar, lebih panjang dari total batas tunggu 3 × 30 detik.
> - **Server menerima lebih dari satu koneksi:** aman. Refresh yang hanya jalan saat koneksi baru tetap tertangkap.
>
> ### 2. Sinkronisasi: cukup
> - Recorder mengambil `now_utc`, menyimpan kalender awal, lalu menetapkan hari awal dari `now_utc` yang sama. Baru sesudah itu ia menyambung dan mengirim subscribe.
> - Jadi begitu server menerima pesan pertama, hari awal pasti sudah diambil. Jam test saat itu mulai dari 23:30, jadi harinya 11 Maret kecuali start molor 30 menit; test sudah gagal jelas di 30 detik.
> - Sambungan putus atau handshake lambat sesudah itu tidak mengubah hari awal. Tidak ada race tersisa yang gua temukan.
>
> ### 3. Bukti saat dijalankan
> **Jeda 3 detik**
>
> | Skenario | Hasil |
> |---|---|
> | Test lama, jeda sebelum recorder | **Gagal**, pesannya sama dengan CI Windows |
> | Test baru, jeda sebelum recorder | Lulus |
> | Test baru, jeda di sesi provider | Lulus |
> | Test baru, setiap fetch lambat | Lulus |
> | Test baru, handshake pertama tertahan (melewati batas sambung 2 detik) | Lulus |
> | Test baru, jeda sesudah hari awal diambil | Lulus |
> | Test baru, setiap simpan kalender lambat | Lulus |
> | Test baru, koneksi pertama diputus sesudah subscribe (tanpa jeda) | Lulus |
>
> **Mutasi kode produksi, dengan test baru: 10 dari 11 tertangkap saat berjalan**
>
> | Mutasi | Hasil |
> |---|---|
> | Refresh tidak pernah terpicu | tertangkap |
> | Butuh selisih lebih dari satu hari | tertangkap |
> | Arah perbandingan hari terbalik | tertangkap |
> | Peringatan hanya saat start (M11) | tertangkap |
> | Hanya peringatan, kalender tidak diambil | tertangkap |
> | Kalender diambil tetapi tidak disimpan | tertangkap |
> | Refresh hanya saat koneksi baru | tertangkap |
> | Peringatan refresh memakai jam start | tertangkap |
> | Kalender refresh memakai jam start | tertangkap |
> | Batas peringatan bergeser satu hari (M12) | tertangkap |
> | Refresh di setiap putaran | **lolos** di test ini (T1) |
>
> **Pengulangan:** 15/15 lulus saat mesin sepi (sekitar 1,7 detik), 12/12 lulus dengan 6 proses beban di 2 vCPU (paling lama 2,1 detik).
>
> **Tanpa mutasi:** `p0a17_provider_currency_units` 9/9 dan `recorder_loop` 24/24.
>
> ### 4. Jalur gagal: semua jelas dan terbatas
>
> | Kondisi | Waktu | Pesan |
> |---|---|---|
> | Recorder mengembalikan error di awal | 0,1 dtk | `recorder ended before: the recorder to subscribe` |
> | Recorder panic di awal | 0,1 dtk | sama, ditambah pesan panic aslinya |
> | Tidak pernah tersambung | 30 dtk | `timed out waiting for: the recorder to subscribe` |
> | Server menerima tetapi tidak handshake | 30 dtk | sama |
> | Recorder mati sesudah subscribe | 0,1 dtk | `recorder ended before: daily calendar refresh …` |
> | Permintaan berhenti diabaikan | 31 dtk | `recorder did not stop` |
>
> Tidak ada yang hang.
>
> ### Kelemahan
>
> **T1, Low, tidak menahan: test ini tidak lagi menangkap refresh yang terlalu sering.**
> - Test lama gagal bila kalender kedua muncul sebelum tengah malam. Test baru meloloskan tiga varian: refresh di setiap putaran, hari terakhir tidak diingat, dan satu refresh ekstra tepat sesudah start.
> - Sebabnya, `assert_eq!(calendars(), 1)` diperiksa tepat saat subscribe, sebelum putaran pertama recorder sempat melakukan refresh. Jadi teks "none refreshed yet" lebih kuat daripada yang dibuktikan.
> - **Suite tetap menangkap ketiganya** lewat 2 sampai 3 test di `recorder_loop.rs`, dan varian pertama juga lewat unit test di `recorder_runner.rs`. Gua jalankan, dan test itu lulus tanpa mutasi.
> - Kalau mau ditutup di test ini juga, cukup periksa di akhir bahwa `summary.provider_calendars_persisted` tepat 2. Saran ini belum gua uji.
>
> **T2, Info:** bila recorder berhenti dengan `Err`, pesan test tidak memuat isi error-nya. Test lama juga tidak; ia malah menunggu 15 detik lalu melapor timeout.
>
> ### Tidak diverifikasi
> - Windows: semua uji di Linux, 2 vCPU. Bukti Windows harus dari CI.
> - Dampak waktu migrasi 0013 di Windows, yang pengukurannya masih berjalan.
> - Test seluruh workspace, fmt, clippy, dan CI pada `c9051cb`.
> - Baris `AUD-P0-WORKER-39` di `bug_finding.md` masih `CONFIRMED` dan perlu diperbarui di commit dokumen.
>
> Worktree bersih di `c9051cb`. Tidak ada commit, push, atau perbaikan dari gua. Skrip dan log: `/tmp/claude-1000/s/059219669402/scratchpad/verif3`.

### Verdict SHA kepala, `18ae58b`: setuju

> ## Verifikasi akhir PR #110: `18ae58b314190e7d65ad373bab1eb243eed22114cadcd4e42126119325d5cc77`
>
> **Apakah versi final di `18ae58b` disetujui? YA, SETUJU.**
>
> Persetujuan ini mencakup migrasi 0013, perubahan test, dan isi laporan. CI untuk SHA ini, CI `main` sesudah merge, dan izin merge tidak termasuk. Tidak ada temuan yang menahan merge menurut AUDIT.md Bab 5.0.
>
> ### 1. Perubahan `cb2d718..18ae58b`
> - Di luar `docs/`, hanya `apps/worker/tests/p0a17_provider_currency_units.rs` yang berubah.
> - Hash tree `crates` (termasuk migrasi 0013), `config`, `.github`, dan `Cargo.lock` identik. Di `apps`, hanya file test itu yang beda. Jadi persetujuan desain di `cb2d718` tetap berlaku.
> - File batch dengan kriteria terimanya identik byte per byte.
> - **A4 dan A5:** severity Low dan status `CONFIRMED` tidak berubah. Uraiannya ditambah sesuai catatan gua sebelumnya, dan isinya benar.
> - Status P0A-18 `Review`, menunggu merge dan CI `main`. A1, A3, dan `AUD-P0-WORKER-39` masih `FIXED_PENDING_VERIFICATION`, sesuai keadaan.
>
> ### 2. T1 tertutup
> Semua dijalankan pada file test final.
>
> | Kasus | Hasil |
> |---|---|
> | Tanpa perubahan | lulus, 4,7 detik |
> | Recorder telat 3 detik | lulus |
> | Koneksi pertama putus sesudah subscribe | lulus |
> | Setiap fetch lambat 3 detik | lulus |
> | Refresh di setiap putaran | **tertangkap**: `no refresh before midnight` |
> | Hari terakhir tidak diingat | **tertangkap**, pesan sama |
> | Satu refresh ekstra sesudah start | **tertangkap**, juga saat koneksi pertama putus |
> | Satu refresh ekstra di putaran ke-2 | **tertangkap** |
> | Refresh tidak pernah terpicu | tertangkap, habis waktu 30 detik |
> | Peringatan hanya saat start (M11) | tertangkap |
>
> **Pengulangan:** 10/10 lulus saat sepi (4,6–4,7 detik) dan 10/10 dengan 6 proses beban di 2 vCPU (5,0 detik). Seluruh file test: 9/9.
>
> **Apakah menghitung pembacaan jam itu cara yang sah? Ya, cukup untuk test ini.**
> - **Tidak tercampur bacaan test:** test tidak pernah memanggil `clock.now()`; ia hanya mengubah offset. Yang terhitung hanya recorder.
> - **Hitungannya cocok dengan kode:** tiap putaran membaca jam tiga kali, ditambah satu kali saat cek feed berkala. Dua belas bacaan berarti sekitar tiga putaran.
> - **Gagal palsu:** tidak ditemukan. Recorder yang benar tidak me-refresh sebelum tengah malam. Mesin lambat hanya memperpanjang tunggu, dengan batas 30 detik per tahap.
> - **Lulus palsu:** mungkin, tetapi hanya di kondisi yang tidak terjadi di test ini:
>   - Fetch lebih lambat dari sekitar tiga putaran. Gua coba refresh ekstra dengan fetch 3 detik, dan mutasi itu **lolos**. Fetch di test ini langsung selesai.
>   - Koneksi yang putus berulang bisa menambah bacaan tanpa mencapai cek refresh. Ini dari membaca kode, tidak diuji.
> - Kedua batas itu hanya melemahkan deteksi mutasi, bukan membuat CI merah tanpa sebab. Severity Info.
>
> ### 3. Pengukuran Windows: gua hitung ulang dari `result.log`
> Yang diukur: buat DB baru sampai recorder berlangganan, berpasangan per putaran.
>
> | Kondisi | Median selisih (CI 95%) | Lewat 2 detik: tanpa / dengan 0013 |
> |---|---|---|
> | debug, tenang (96) | 13 ms (10–18) | 0 / 0 |
> | debug, sibuk (96) | 82 ms (29–168) | 7 / 12 |
> | release, sibuk (32) | 84 ms (1–156) | 0 / 1 |
> | release, tenang (32) | −4 ms (−9 sampai 9) | 3 / 0 |
>
> Angka inti laporan cocok; beda kecil di batas CI berasal dari pengacakan bootstrap. Median tabel besar juga cocok. Sebagian p95 beda karena aturan pembulatan. Test lama: 36/36 lulus di kedua versi.
>
> **Kesimpulan laporan adil:**
> - **Dampak kecil: ya.** Sekitar 6% saat sibuk (82 dari 1.392 ms).
> - **Bukan akar masalah: ya.** Batas 2 detik sudah terlewati tanpa 0013, dan jeda 3 detik menggagalkan test lama tanpa bergantung pada migrasi.
> - **Tidak ada masalah performa produksi: ya, sebatas yang diukur.** Migrasi jalan sekali per DB, buka ulang bertambah sekitar 1 ms, dan waktu siap recorder tidak berubah (selisih median −0,2 sampai 1 ms).
>
> **Catatan supaya tidak dibaca berlebihan, semuanya Info:**
> - 7 lawan 12 tidak signifikan (Fisher p = 0,33), tetapi itu juga **tidak membuktikan** peluang gagal test lama sama. 0013 mungkin sedikit menaikkannya. Laporan sudah menulis bahwa datanya terlalu sedikit.
> - Dampak saat sibuk beda antar mesin: median 31, 106, dan 189 ms. Laporan hanya memberi angka gabungan.
> - Kolom "release, tenang" tidak ada di tabel ukuran inti. Isinya 3 / 0, jadi tidak menyembunyikan kerugian 0013.
> - Pada pengukuran DB, versi tanpa 0013 selalu jalan lebih dulu di tiap putaran. Urutan ini tidak disebut di laporan dan bisa memberi bias kecil.
> - Biaya insert karena trigger tidak diukur di Windows; angka di laporan berasal dari Linux.
>
> ### 4. Tidak diverifikasi
> - CI pada `18ae58b`, termasuk job Windows. Perbaikan test ini baru gua uji di Linux.
> - Klaim "17 run CI lain lulus" dan isi run GitHub yang dirujuk; gua hanya membaca log mentah lokal.
> - Test seluruh workspace, fmt, clippy, `roadmap-status`, dan `secret-scan` pada SHA ini.
> - Laptop owner, dan DB besar di Windows.
>
> Worktree bersih di `18ae58b`. Tidak ada commit, push, perbaikan, atau komentar GitHub dari gua. Log: `/tmp/claude-1000/s/059219669402/scratchpad/verif3` (`final.out`, `rep.out`).

## 7. Yang tidak dibuktikan auditor

- Versi SQLite selain 3.46.0 (bawaan `rusqlite`) dan 3.45.1. Nilai -1 untuk `NEW.rowid` tidak dijamin dokumentasi SQLite; kalau berubah, akibatnya insert sah ditolak, bukan data hilang, dan test insert biasa akan gagal.
- Alat luar yang menghapus trigger, mengubah skema, atau mematikan trigger. Trigger tidak melindungi dari itu.
- DB nyata yang memang berisi baris ganda. Kedua DB owner tidak punya; dipakai salinan yang digandakan.
- Windows: hanya lewat CI.
