#!/bin/bash
# P0A-14: rekam.sh <data_dir> <durasi_detik> <summary> <stdout> <stderr> — recorder sebagai ubuntu di namespace.
D=$1; DUR=$2; SUM=$3; OUT=$4; ERR=$5
P=/home/ubuntu/aiges/lead/ws/opus/p0a14
exec sudo -n ip netns exec aiges-p0a14 setpriv --reuid=ubuntu --regid=ubuntu --init-groups \
  env -i HOME=/home/ubuntu PATH=/usr/bin:/bin LANG=C.UTF-8 \
  $P/aiges-worker record-ticks --data-dir "$D" --discovery BTCUSD --duration-sec "$DUR" \
  --holidays-config $P/venue_calendar.exness_v0_4.toml --summary-out "$SUM" >"$OUT" 2>"$ERR"
