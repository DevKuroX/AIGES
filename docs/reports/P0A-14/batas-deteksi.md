# Batas deteksi (ditulis SEBELUM Run 2) — dibuat pada waktu file ini (lihat mtime / baris terakhir)
Nilai dari kode main 6e50cda (recorder_runner.rs RecorderTiming::default, RecorderConfig::default):
gap_threshold_seconds G=15 s; pong_timeout P=10 s; silence_factor F=20 -> silence_limit S=G*F=300 s;
connect_timeout C=20 s; backoff b(n)=min(1 s*2^(n-1), 60 s); read_timeout 0,5 s; feed check tiap 0,5 s.
Cara putus: sisi host veth down -> paket hilang diam-diam (tidak ada RST/ENETUNREACH di namespace).

Awal gap tercatat = feed.alive_at = receive_ts tick diterima terakhir sebelum putus (t_L).
  Syarat cocok: t_L <= jam_putus(down_after) dan jam_putus - t_L <= jeda tick terbesar menjelang putus
  (BTCUSD; diukur dari .atks) — tidak ada tick dengan receive_ts di dalam rentang putus.
Deteksi putus (kapan recorder sadar):
  A. Server membalas ping (peer_answers_pings=true): ping dikirim G sesudah pesan terakhir, mati bila
     tak ada pesan P sesudahnya -> deteksi <= t_L + G + P + 1 s (granularitas loop) = t_L + 26 s.
     Alasan di tick_gap_events: "WS connection dead: ping not answered".
  B. Server tidak membalas ping: hanya sunyi feed > S -> deteksi = t_L + 300 s (+0,5 s); putus 3 menit
     (180 s) TIDAK terdeteksi lewat jalur ini; koneksi TCP bisa bertahan dan tick tertunda masuk lewat
     retransmisi -> tidak ada gap tercatat walau feed 180 s mati (itu temuan bila terjadi).
Akhir gap tercatat = receive_ts tick pertama sesudah sambung lagi (t_F).
  Batas bawah: t_F >= jam_sambung(up_before). Batas atas (kasus A): percobaan connect yang sedang jalan
  saat sambung bisa gagal paling lambat C sesudahnya, lalu tidur backoff <= 60 s, lalu connect+subscribe
  dan tick pertama: t_F <= up_after + C + 60 s + C + 1 s = up_after + 101 s.
  Rumus: jam_sambung <= t_F <= jam_sambung + C + b_max + C + 1 s.
Putus 10 s (< G+P): kasus A — ping baru dikirim t_L+15 s, saat itu link sudah pulih; TCP meretransmisi,
  harapan: TIDAK ada gap, koneksi bertahan, tick yang dikirim server selama putus tiba sesudah pulih
  (event_ts di dalam rentang putus, receive_ts sesudahnya). Bukti "tidak ada tick hilang" hanya bisa
  sebatas: tidak ada reconnect, TCP tidak reset, dan ada tick dengan event_ts di dalam rentang putus.
2026-12-31T11:32:02.690Z
