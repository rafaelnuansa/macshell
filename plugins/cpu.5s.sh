#!/bin/bash
# <xbar.title>CPU and Memory</xbar.title>
# <xbar.desc>Load of the processor and memory in use, with the busiest programs.</xbar.desc>
# <xbar.author>macshell</xbar.author>
read_cpu() { read -r _ u n s i w q t x _ < /proc/stat; busy=$((u + n + s + q + t + x)); all=$((busy + i + w)); }
read_cpu; b=$busy; a=$all; sleep 0.5; read_cpu
cpu=$(((busy - b) * 100 / (all - a > 0 ? all - a : 1)))
while read -r k v _; do case $k in MemTotal:) total=$v ;; MemAvailable:) free=$v ;; esac; done < /proc/meminfo
used=$((total - free))
[ $cpu -ge 85 ] && color=" | color=orange"
echo "CPU $cpu%  RAM $((used * 100 / total))%$color"
echo "---"
echo "Memory: $((used / 1048576)).$((used % 1048576 * 10 / 1048576)) of $((total / 1048576)) GB"
echo "---"
echo "Most Active"
ps -eo pcpu,comm --sort=-pcpu --no-headers | head -5 | while read -r p c; do echo "$c  $p%"; done
echo "---"
echo "Activity Monitor | shell=macshell param1=apps param2=monitor terminal=false"
