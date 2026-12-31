#!/bin/bash
# P0A-14 PoC: rekam 360 s di namespace, putus 60 s pada detik 120.
P=/home/ubuntu/aiges/lead/ws/opus/p0a14; L=$P/log/poc; D=/home/ubuntu/.local/share/AIGES/p0a-14/poc
mkdir -p $L; mkdir -p $D
trap '$P/turun.sh >> $L/turun.log 2>&1' EXIT
t() { date -u +%FT%T.%3NZ; }
$P/naik.sh > $L/naik.log 2>&1 || exit 1
sudo -n tcpdump -n -tt -q -l -i any net 10.214.14.0/30 > $L/tcpdump.txt 2> $L/tcpdump.err & echo $! > $P/tcpdump.pid
echo "start $(t)" > $L/jam.log
$P/rekam.sh $D 360 $L/summary.json $L/stdout.json $L/stderr.log &
RP=$!
( while sleep 10; do echo "$(t) host_curl=$(curl -sS -o /dev/null -m 8 -w '%{http_code}' https://www.google.com 2>&1)" ; done ) > $L/host-alive.log 2>&1 &
HC=$!
sleep 120
$P/putus.sh poc60 60 $L/putus.jsonl
wait $RP; echo "recorder exit=$? $(t)" >> $L/jam.log
kill $HC
