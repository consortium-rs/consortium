# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

# Measure how long the i.MX 93 M33 keeps running after remoteproc stops it.
# Usage, on the FRDM-IMX93 as root: sh run.sh [TRIALS]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
trials=${1:-5}
# The firmware writes to this DRAM. Refuse a device tree that does not reserve it.
if [ ! -d /proc/device-tree/reserved-memory/vdev0vring0@a4000000 ]; then
  echo "this device tree does not reserve 0xa4000000, not running" >&2
  exit 2
fi
rproc=
for dir in /sys/class/remoteproc/remoteproc*; do
  case "$(cat "$dir/name" 2>/dev/null)" in
    imx-rproc|remoteproc-cm33) rproc=$dir ;;
  esac
done
[ -n "$rproc" ] || { echo "no M33 remoteproc found" >&2; exit 2; }
if [ "$(cat "$rproc/state")" != offline ]; then
  echo stop >"$rproc/state"
  sleep 1
fi
cp "$here/m33-stop.elf" /lib/firmware/m33-stop.elf
old=$(cat "$rproc/firmware")
echo m33-stop.elf >"$rproc/firmware"
log=/tmp/m33-stop-$(date +%Y%m%d-%H%M%S).log
code=0
{ uname -a; "$here/measure" "$rproc" "$trials"; } >"$log" 2>&1 || code=$?
if [ "$(cat "$rproc/state")" != offline ]; then echo stop >"$rproc/state"; sleep 1; fi
echo "$old" >"$rproc/firmware"
cat "$log"
echo "log: $log"
exit "$code"
