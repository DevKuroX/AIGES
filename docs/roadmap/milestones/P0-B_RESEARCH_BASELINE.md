# Milestone M-P0-B — Research Baseline

| Atribut | Nilai |
|---|---|
| Fase | P0-B |
| Status | **BERJALAN** — B-04, B-09, B-10 Selesai; gerbang belum dinilai |
| Dependensi milestone | M-P0-A |
| Acuan | PRD Bab 7.2–7.8, 8.3–8.5, 8.7, 8.8, 13.2 · ARCHITECTURE Bab 5.2, 9, 10 |

## 1. Tujuan

Tiga kelas pasar menghasilkan Discovery beralasan, Research Report, dan evaluasi Event/Risk; adapter mendalam menghasilkan ResearchSignal/ABSTAIN, Trade Proposal hipotetis, dan data Signal Card (PRD Bab 13.2).

## 2. MVP

Untuk satu waktu keputusan, engine menghasilkan snapshot Discovery tiga kelas, Research Report, dan—untuk adapter mendalam—satu ResearchSignal atau ABSTAIN beserta verdict Event/Risk dan data Signal Card untuk dua akun uji, dan hasilnya identik bila dijalankan ulang.

## 3. Requirement

- **Utama:** `FR-RESEARCH-02`, `FR-RESEARCH-04`, `FR-RESEARCH-05`, `FR-RESEARCH-06`, `FR-RESEARCH-07`, `FR-RESEARCH-09`, `FR-RESEARCH-10`, `FR-RESEARCH-16`, `FR-RESEARCH-17`, `FR-RESEARCH-21`, `FR-RESEARCH-22`, `FR-RESEARCH-23` (registri hipotesis, aktif sejak awal P0-B), `FR-RISK-01` s.d. `FR-RISK-06`, `FR-RISK-09`, `FR-RISK-15` s.d. `FR-RISK-17`, `FR-RISK-19`, `FR-EVENT-02`, `FR-EVENT-03`, `FR-EVENT-05`, `FR-BOT-01`, `FR-BOT-02`, `FR-BOT-04`, `FR-BOT-05`, `FR-UX-01` (data)
- **Dependensi:** `FR-EVIDENCE-01`, `FR-EVIDENCE-02`, `FR-EVIDENCE-03`, `FR-DATA-01` s.d. `FR-DATA-06`, `FR-RESEARCH-01`, `FR-EVENT-01`, `FR-EVENT-07`, `FR-EVENT-08`, `FR-EVENT-09` (terap warm-up)

## 4. Keputusan yang harus ditutup

`OD-03` (angka master rules untuk uji, berlabel versi uji), `OD-17` (ditutup untuk spesifikasi strategi EWMAC 16/64, K-48; tersisa rumus Discovery di P0B-08), `OD-21` (ditutup, K-48; pemeriksaan biayanya belum diimplementasikan), `OD-22` (rincian kontrak stres), `OD-23` (definisi risiko yang belum lengkap).

## 5. Entry criteria

- Task boleh mulai saat dependensi teknisnya `Selesai` (K-16). M-P0-B dinyatakan lulus hanya sesudah M-P0-A lulus.
- Spesifikasi tertulis 1–2 strategi awal dikunci versinya sebelum dijalankan.
- Konfigurasi berversi: registry, master rules uji, model biaya per provider.

## 6. Task

ROADMAP Bab 4.3: `B-01` s.d. `B-11`.

## 7. Boleh dan tidak boleh

**Boleh:**

- Menjalankan 1–2 strategi awal yang spesifikasinya sudah dikunci.
- Memakai master rules uji yang dilabeli versi uji.
- Membuat Trade Proposal hipotetis tanpa akun nyata.

**Tidak boleh:**

- Mengoptimalkan parameter tanpa mencatatnya di trial registry.
- Mengubah strategi sesudah melihat hasil tanpa membuat versi baru.
- Memakai berita, Top Mover, atau Discovery sebagai pemicu entry.
- Membuat jalur order dalam bentuk apa pun.
- Mengklaim edge, winrate, atau profit.

Aturan umum tetap berlaku: PRD, RULES Bab 5 dan Bab 7.

## 8. Deliverables

1. Spesifikasi berversi 1–2 strategi awal yang memenuhi `FR-RESEARCH-05`, diimplementasikan di belakang strategy interface (ADR-034).
2. Modul Discovery dengan snapshot prioritas dan non-prioritas.
3. Risk Engine Tier 1 dan Event Gate per profile; Trade Proposal hipotetis dan data Signal Card per akun uji.
4. Fondasi job: kontrak job/report, registry tim/peran, job research per kelas pasar.
5. Sampel output riset reproducible untuk tiga kelas.

## 9. PoC wajib

- Tidak ada PoC baru. Hasil PoC-05 dipakai bila Exness menjadi sumber data.

## 10. Validasi dan evidence

| Kriteria | Evidence |
|---|---|
| `TP-01` (Discovery) | Snapshot prioritas/non-prioritas tiga kelas dengan alasan |
| `TP-03` | Hasil validator metadata untuk kandidat dan ABSTAIN |
| `TP-05` (Tier 1) | Kasus sizing, batas margin, net RR, SL lebar, lockout |
| `FR-RESEARCH-04` | Uji anti-lookahead dengan `decision_time` |
| `FR-RESEARCH-10` | Uji dedup/umur/cooldown |
| `FR-RISK-15` | Kasus TP struktur dengan net RR di bawah minimum |
| `FR-BOT-05` | Contract test job/report: idempotency, retry, timeout, cancel |
| `FR-UX-01` | Satu sinyal untuk dua akun uji menghasilkan dua data kartu terpisah |
| Reprodusibilitas | Dua run identik menghasilkan output identik |

**Jenis evidence wajib** (RULES Bab 4.1): test otomatis, golden replay, kasus tepi (SL lebar, lot di bawah minimum, net RR di bawah batas, lockout, pasar tutup), mutation test pada aturan Risk.

**Bukti UI:** Tidak ada UI di milestone ini. Signal Card dibuktikan sebagai data terstruktur (JSON/laporan) yang memuat semua field PRD Bab 7.10.

## 11. Exit criteria

1. Tiga kelas menghasilkan Discovery, Research Report, dan verdict Event/Risk yang tertelusur.
2. Adapter mendalam menghasilkan ResearchSignal/ABSTAIN dan Trade Proposal hipotetis reproducible.
3. Semua validasi Bab 10 lulus; tidak ada jalur order di modul riset; tidak ada klaim edge.

## 12. Kondisi gagal

- **BLOCKED:** M-P0-A belum lulus atau spesifikasi strategi belum dikunci.
- **FAIL:** look-ahead; prioritas hanya dari gerakan terbesar; non-prioritas tidak dicatat; Manager melewati Event/Risk; sinyal eksekutabel saat pasar tutup/lockout; Discovery, berita, atau Top Mover memicu sinyal; parameter dioptimalkan tanpa trial registry.
- **INCONCLUSIVE:** output tidak reproducible pada input yang sama.

## 13. Ditunda

`CandidateLifecycle` penuh dan strategy library (P1.2), penggabungan multi-engine (`FR-RESEARCH-11`), router (`FR-RESEARCH-20`).

## 14. Definition of Done

- [ ] M-P0-A lulus.
- [ ] 1–2 strategi awal terspesifikasi, dikunci, dan berjalan di belakang strategy interface.
- [ ] Validasi Bab 10 lulus dengan evidence tersimpan.
- [ ] Status requirement utama di ROADMAP Bab 7 diperbarui.
