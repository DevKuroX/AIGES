# Milestone M-P0-B — Research Baseline

| Atribut | Nilai |
|---|---|
| Fase | P0-B |
| Status | **NOT STARTED** |
| Dependensi milestone | M-P0-A |
| Acuan | PRD Bab 7.2–7.8, 8.3–8.5, 8.7, 8.8, 13.2 · ARCHITECTURE Bab 5.2, 9, 10 |

## 1. Tujuan

Tiga kelas pasar menghasilkan Discovery beralasan, Research Report, dan evaluasi Event/Risk; adapter mendalam menghasilkan ResearchSignal/ABSTAIN, Trade Proposal hipotetis, dan data Signal Card (PRD Bab 13.2).

## 2. Requirement

- **Utama:** `FR-RESEARCH-02`, `FR-RESEARCH-04`, `FR-RESEARCH-05`, `FR-RESEARCH-06`, `FR-RESEARCH-07`, `FR-RESEARCH-09`, `FR-RESEARCH-10`, `FR-RESEARCH-16`, `FR-RESEARCH-17`, `FR-RISK-01` s.d. `FR-RISK-06`, `FR-RISK-09`, `FR-RISK-15`, `FR-EVENT-02`, `FR-EVENT-03`, `FR-EVENT-05`, `FR-BOT-01`, `FR-BOT-02`, `FR-BOT-04`, `FR-BOT-05`, `FR-UX-01` (data)
- **Dependensi:** `FR-EVIDENCE-01`, `FR-EVIDENCE-02`, `FR-EVIDENCE-03`, `FR-DATA-01` s.d. `FR-DATA-06`, `FR-RESEARCH-01`, `FR-EVENT-01`, `FR-EVENT-07`, `FR-EVENT-08`

## 3. Keputusan yang harus ditutup

`OD-03` (angka master rules untuk uji, berlabel versi uji), `OD-17` (1–2 strategi awal dan rumus Discovery).

## 4. Entry criteria

- M-P0-A lulus.
- Spesifikasi tertulis 1–2 strategi awal dikunci versinya sebelum dijalankan.
- Konfigurasi berversi: registry, master rules uji, model biaya per provider.

## 5. Deliverables

1. Spesifikasi berversi 1–2 strategi awal yang memenuhi `FR-RESEARCH-05`, diimplementasikan di belakang strategy interface (ADR-034).
2. Modul Discovery dengan snapshot prioritas dan non-prioritas.
3. Risk Engine Tier 1 dan Event Gate per profile; Trade Proposal hipotetis dan data Signal Card per akun uji.
4. Fondasi job: kontrak job/report, registry tim/peran, job research per kelas pasar.
5. Sampel output riset reproducible untuk tiga kelas.

## 6. Validasi dan evidence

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

## 7. Exit criteria

1. Tiga kelas menghasilkan Discovery, Research Report, dan verdict Event/Risk yang tertelusur.
2. Adapter mendalam menghasilkan ResearchSignal/ABSTAIN dan Trade Proposal hipotetis reproducible.
3. Semua validasi Bab 6 lulus; tidak ada jalur order di modul riset; tidak ada klaim edge.

## 8. Kondisi gagal

- **BLOCKED:** M-P0-A belum lulus atau spesifikasi strategi belum dikunci.
- **FAIL:** look-ahead; prioritas hanya dari gerakan terbesar; non-prioritas tidak dicatat; Manager melewati Event/Risk; sinyal eksekutabel saat pasar tutup/lockout; Discovery, berita, atau Top Mover memicu sinyal; parameter dioptimalkan tanpa trial registry.
- **INCONCLUSIVE:** output tidak reproducible pada input yang sama.

## 9. Ditunda

`CandidateLifecycle` penuh dan strategy library (P1.2), penggabungan multi-engine (`FR-RESEARCH-11`), router (`FR-RESEARCH-20`).

## 10. Definition of Done

- [ ] M-P0-A lulus.
- [ ] 1–2 strategi awal terspesifikasi, dikunci, dan berjalan di belakang strategy interface.
- [ ] Validasi Bab 6 lulus dengan evidence tersimpan.
- [ ] Status requirement utama di ROADMAP Bab 5 diperbarui.
