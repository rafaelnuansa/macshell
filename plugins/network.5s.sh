#!/bin/bash
# <xbar.title>Network Speed</xbar.title>
# <xbar.desc>Bytes per second coming in and going out, over all real connections.</xbar.desc>
# <xbar.author>macshell</xbar.author>
count() {
  down=0 up=0
  for d in /sys/class/net/*; do
    [ -e "$d/device" ] || continue
    read -r r < "$d/statistics/rx_bytes"; read -r t < "$d/statistics/tx_bytes"
    down=$((down + r)) up=$((up + t))
  done
}
human() {
  if [ "$1" -ge 1000000 ]; then echo "$(($1 / 1000000)).$(($1 % 1000000 / 100000)) MB/s"; else echo "$(($1 / 1000)) KB/s"; fi
}
count; before=$down sent=$up; sleep 1; count
echo "↓ $(human $((down - before)))  ↑ $(human $((up - sent))) | size=12"
echo "---"
echo "Since start: ↓ $((down / 1000000)) MB, ↑ $((up / 1000000)) MB"
