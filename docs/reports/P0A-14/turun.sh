#!/bin/bash
# P0A-14: kembalikan semua; aman dijalankan berulang.
NS=aiges-p0a14; H=aiges-p0a14-h; SUB=10.214.14.0/30; OUT=enp39s0; C="aiges-p0a14"
S="sudo -n"
P=/home/ubuntu/aiges/lead/ws/opus/p0a14
if [ -f $P/tcpdump.pid ]; then $S kill "$(cat $P/tcpdump.pid)" 2>/dev/null; rm -f $P/tcpdump.pid; fi
while $S iptables -t nat -C POSTROUTING -s $SUB -o $OUT -m comment --comment $C -j MASQUERADE 2>/dev/null; do
  $S iptables -t nat -D POSTROUTING -s $SUB -o $OUT -m comment --comment $C -j MASQUERADE
done
$S ip netns list | grep -qw "^$NS" && $S ip netns del $NS
ip link show $H >/dev/null 2>&1 && $S ip link del $H
$S sysctl -q -w net.ipv4.ip_forward=0
$S rm -rf /etc/netns/$NS
if [ -f /etc/netns/.aiges-p0a14-created ]; then $S rm -f /etc/netns/.aiges-p0a14-created; $S rmdir /etc/netns 2>/dev/null; fi
echo "turun OK $(date -u +%FT%T.%3NZ)"
