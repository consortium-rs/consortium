#!/bin/sh
# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0
#
# Compare the UID in an i.MX 95 `uid` run's log with Linux's own copy, and
# optionally with U-Boot's `ele_info`. Never prints a UID.
# Usage: check-uid.sh [LOG]
set -eu
soc=${SOC_SERIAL:-/sys/devices/soc0/serial_number}

# The four 32-bit words as 32 lowercase digits. Accepts a U-Boot dump line, with
# or without its offset and text columns, or plain digits. Spaces do not matter.
words() {
  tr 'A-F' 'a-f' | sed -e 's/^[[:space:]]*uid[:=]//' -e 's/^[[:space:]]*[0-9a-f]*://' | tr -d ' \t\r\n' | cut -c1-32 |
    grep -xE '[0-9a-f]{32}'
}
# Say how two UIDs differ without showing either.
compare() {
  if [ "$2" = "$3" ]; then
    echo "MATCH     $1: all 32 digits"
  elif [ "$(echo "$2" | fold -w8 | sort)" = "$(echo "$3" | fold -w8 | sort)" ]; then
    echo "DIFFERENT $1: same four words in another order"
    failed=1
  else
    echo "DIFFERENT $1"
    failed=1
  fi
}

log=${1:-}
if [ -z "$log" ]; then
  # Newest log with a UID, first in /tmp and then in ~/logs.
  for f in $(ls -t /tmp/hil-imx95-*.log 2>/dev/null) $(ls -t "$HOME"/logs/hil-imx95-*.log 2>/dev/null); do
    if grep -q 'HIL D3 PASS uid=' "$f"; then log=$f; break; fi
  done
fi
[ -n "$log" ] || { echo "no log with 'HIL D3 PASS uid='" >&2; exit 2; }
m7=$(sed -n 's/.*HIL D3 PASS uid=\([0-9A-Fa-f]*\).*/\1/p' "$log" | head -n 1 | words) ||
  { echo "no 32-digit UID in $log" >&2; exit 2; }
echo "log: $log"

checked=0
failed=0
if linux=$(words 2>/dev/null <"$soc"); then
  compare "M7 and Linux" "$m7" "$linux"
  checked=1
else
  echo "SKIPPED   no 32-digit serial number in $soc"
fi

if [ -t 0 ]; then
  trap 'stty echo' EXIT
  stty -echo
fi
printf "U-Boot UID line (hidden, Enter to skip): " >&2
IFS= read -r line || true
# A paste may start with the heading that U-Boot prints above the UID.
case "$line" in
  UID: | "UID: " | "UID:$(printf '\r')") IFS= read -r line || true ;;
esac
echo >&2
if [ -n "${line:-}" ]; then
  if uboot=$(echo "$line" | words); then
    compare "M7 and U-Boot" "$m7" "$uboot"
    checked=1
  else
    echo "INVALID   the U-Boot line has no 32-digit UID"
    failed=1
  fi
fi
[ "$checked" = 1 ] || { echo "RESULT: NOTHING COMPARED"; exit 2; }
[ "$failed" = 0 ] && echo "RESULT: MATCH" || { echo "RESULT: MISMATCH"; exit 1; }
