#!/bin/bash
# P0A-14: putus.sh <nama> <detik> <log>. Menurunkan sisi HOST veth (route di namespace tetap ada).
set -euo pipefail
NAME=$1; SEC=$2; LOG=$3; H=aiges-p0a14-h
t() { date -u +%FT%T.%3NZ; }
j() { echo "{\"cut\":\"$NAME\",\"step\":\"$1\",\"utc\":\"$2\"}" >> "$LOG"; }
a=$(t); sudo -n ip link set $H down; b=$(t); j down_before "$a"; j down_after "$b"
sleep "$SEC"
a=$(t); sudo -n ip link set $H up; b=$(t); j up_before "$a"; j up_after "$b"
