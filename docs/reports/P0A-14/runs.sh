#!/bin/bash
# P0A-14 Run 1..3 + revision-check, memegang ~/aiges/build.lock selama Run 1-3.
P=/home/ubuntu/aiges/lead/ws/opus/p0a14; B=/home/ubuntu/.local/share/AIGES/p0a-14
t() { date -u +%FT%T.%3NZ; }
trap '$P/turun.sh >> $P/log/turun-runs.log 2>&1; kill $HC 2>/dev/null' EXIT
exec 9>/home/ubuntu/aiges/build.lock
flock 9
echo "lock held $(t)" >> $P/log/runs-jam.log
$P/naik.sh > $P/log/naik-runs.log 2>&1 || exit 1
sudo -n tcpdump -n -tt -q -l -i any net 10.214.14.0/30 > $P/log/tcpdump-runs.txt 2> $P/log/tcpdump-runs.err & echo $! > $P/tcpdump.pid
( while sleep 30; do echo "$(t) host_curl=$(curl -sS -o /dev/null -m 8 -w '%{http_code}' https://www.google.com 2>&1)"; done ) > $P/log/host-alive-runs.log 2>&1 &
HC=$!
# Run 1: 60 menit tanpa gangguan
L=$P/log/run1; mkdir -p $L $B/run1
echo "run1 start $(t)" >> $P/log/runs-jam.log
$P/rekam.sh $B/run1 3600 $L/summary.json $L/stdout.json $L/stderr.log; echo "run1 exit=$? $(t)" >> $P/log/runs-jam.log
# Run 2: 60 menit, putus 180 s di menit 15, 10 s di menit 35
L=$P/log/run2; mkdir -p $L $B/run2
echo "run2 start $(t)" >> $P/log/runs-jam.log
$P/rekam.sh $B/run2 3600 $L/summary.json $L/stdout.json $L/stderr.log & RP=$!
sleep 900; $P/putus.sh run2_180s 180 $L/putus.jsonl
sleep $((2100-900-180)); $P/putus.sh run2_10s 10 $L/putus.jsonl
wait $RP; echo "run2 exit=$? $(t)" >> $P/log/runs-jam.log
# Run 3: rekam 600 s, kill -9 di detik ~240, jalankan lagi 300 s di data dir sama
L=$P/log/run3; mkdir -p $L $B/run3
echo "run3a start $(t)" >> $P/log/runs-jam.log
$P/rekam.sh $B/run3 600 $L/summary-a.json $L/stdout-a.json $L/stderr-a.log & RP=$!
sleep 240
WP=$(pgrep -u ubuntu -f "^$P/aiges-worker record-ticks --data-dir $B/run3 ")
echo "{\"step\":\"kill_before\",\"utc\":\"$(t)\",\"pid\":\"$WP\"}" >> $L/kill.jsonl
kill -9 $WP; echo "{\"step\":\"kill_after\",\"utc\":\"$(t)\",\"rc\":$?}" >> $L/kill.jsonl
wait $RP; echo "run3a exit=$? $(t)" >> $P/log/runs-jam.log
sleep 20
echo "run3b start $(t)" >> $P/log/runs-jam.log
$P/rekam.sh $B/run3 300 $L/summary-b.json $L/stdout-b.json $L/stderr-b.log; echo "run3b exit=$? $(t)" >> $P/log/runs-jam.log
$P/turun.sh >> $P/log/turun-runs.log 2>&1
flock -u 9; exec 9>&-
echo "lock released $(t)" >> $P/log/runs-jam.log
# revision-check: sesudah semua rekaman, di jaringan host, keluaran ke folder sementara
R=$P/log/revision; mkdir -p $R/raw $R/results
cp /home/ubuntu/.local/share/AIGES/data/poc05/revision_run1.json $R/raw/revision_run1.json
sha256sum /home/ubuntu/.local/share/AIGES/data/poc05/revision_run1.json $R/raw/revision_run1.json > $R/sha256-input.txt
echo "revision start $(t)" >> $P/log/runs-jam.log
(cd $R && $P/revision-check-bin --raw-dir $R/raw --results-dir $R/results revision-check > $R/stdout.log 2> $R/stderr.log); echo "revision exit=$? $(t)" >> $P/log/runs-jam.log
echo "ALL DONE $(t)" >> $P/log/runs-jam.log
