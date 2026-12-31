#!/bin/bash
# P0A-14: namespace aiges-p0a14 + veth + NAT satu subnet. Semua nama berawalan aiges-p0a14.
set -euo pipefail
NS=aiges-p0a14; H=aiges-p0a14-h; N=aiges-p0a14-n; SUB=10.214.14.0/30; HIP=10.214.14.1; NIP=10.214.14.2
OUT=enp39s0; C="aiges-p0a14"
S="sudo -n"
$S ip netns add $NS
$S ip link add $H type veth peer name $N
$S ip link set $N netns $NS
$S ip addr add $HIP/30 dev $H
$S ip link set $H up
$S ip netns exec $NS ip addr add $NIP/30 dev $N
$S ip netns exec $NS ip link set $N up
$S ip netns exec $NS ip link set lo up
$S ip netns exec $NS ip route add default via $HIP
$S iptables -t nat -A POSTROUTING -s $SUB -o $OUT -m comment --comment $C -j MASQUERADE
$S sysctl -q -w net.ipv4.ip_forward=1
if [ ! -d /etc/netns ]; then $S mkdir /etc/netns; $S touch /etc/netns/.aiges-p0a14-created; fi
$S mkdir -p /etc/netns/$NS
echo "nameserver 172.31.0.2" | $S tee /etc/netns/$NS/resolv.conf >/dev/null
echo "naik OK $(date -u +%FT%T.%3NZ)"
