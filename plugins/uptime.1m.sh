#!/bin/bash
# <xbar.title>Uptime</xbar.title>
# <xbar.desc>How long the computer has been on.</xbar.desc>
# <xbar.author>macshell</xbar.author>
read -r s _ < /proc/uptime
m=$((${s%.*} / 60)) h=$((${s%.*} / 3600))
if [ $h -ge 24 ]; then echo "up $((h / 24))d $((h % 24))h"; else echo "up ${h}h $((m % 60))m"; fi
echo "---"
echo "Running since $(uptime -s)"
echo "Load: $(cut -d' ' -f1-3 /proc/loadavg)"
