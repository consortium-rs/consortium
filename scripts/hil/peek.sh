#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
#
# Read 32-bit words from physical memory through /dev/mem, for boards with no
# devmem or devmem2. Needs root and a kernel that allows /dev/mem reads of the
# address (CONFIG_STRICT_DEVMEM permits MMIO, not RAM).
#
#   sh peek.sh <address> [address ...]
#   sh peek.sh imx93-ccm <root> [root ...]   # an i.MX 93 CCM root, decoded
#   sh peek.sh imx93-gpc                     # the CM33's GPC sleep control, decoded
#
# Example, the FRDM-i.MX93 LPI2C4 and LPUART2 roots:
#   sh peek.sh imx93-ccm 36 26

set -eu

peek() {
  # /dev/mem is read with 4-byte blocks, so `skip` counts words.
  err=$(mktemp)
  word=$(dd if=/dev/mem bs=4 count=1 skip=$(($1 / 4)) 2>"$err" | od -An -tx4 | tr -d ' ')
  if [ -z "$word" ]; then
    echo "cannot read $(printf '%#010x' "$1") from /dev/mem: $(tail -n 1 "$err")" >&2
    echo "(a region a driver claims is refused under CONFIG_IO_STRICT_DEVMEM; see /proc/iomem)" >&2
    rm -f "$err"
    exit 1
  fi
  rm -f "$err"
  echo "$word"
}

if [ "${1:-}" = imx93-ccm ]; then
  shift
  for root in "$@"; do
    address=$((0x44450000 + root * 0x80))
    control=$((0x$(peek "$address")))
    status=$((0x$(peek $((address + 4)))))
    printf 'root %s @ %#010x: CONTROL=%#010x OFF=%d MUX=%d DIV=%d (divide by %d) STATUS0=%#010x BUSY=%d\n' \
      "$root" "$address" "$control" $(((control >> 24) & 1)) $(((control >> 8) & 3)) \
      $((control & 0xff)) $(((control & 0xff) + 1)) "$status" $(((status >> 28) & 1))
  done
  exit 0
fi

# GPC_CTRL_CM33 (GPC_CPU_CTRL block). CPU modes: 0 RUN, 1 WAIT, 2 STOP, 3 SUSPEND.
if [ "${1:-}" = imx93-gpc ]; then
  base=0x44470000
  authen=$((0x$(peek $((base + 0x04)))))
  misc=$((0x$(peek $((base + 0x0c)))))
  ctrl=$((0x$(peek $((base + 0x10)))))
  stat=$((0x$(peek $((base + 0x14)))))
  wake=$((0x$(peek $((base + 0x140)))))
  printf 'CM_AUTHEN_CTRL     @ %#010x = %#010x\n' $((base + 0x04)) "$authen"
  printf 'CM_MISC            @ %#010x = %#010x\n' $((base + 0x0c)) "$misc"
  printf 'CM_MODE_CTRL       @ %#010x = %#010x TARGET=%d WFE_EN=%d\n' $((base + 0x10)) \
    "$ctrl" $((ctrl & 3)) $(((ctrl >> 4) & 1))
  printf 'CM_MODE_STAT       @ %#010x = %#010x CURRENT=%d PREVIOUS=%d\n' $((base + 0x14)) \
    "$stat" $((stat & 3)) $(((stat >> 2) & 3))
  printf 'CM_NON_IRQ_WAKEUP  @ %#010x = %#010x\n' $((base + 0x140)) "$wake"
  exit 0
fi

[ $# -gt 0 ] || { echo "usage: sh peek.sh <address>... | imx93-ccm <root>... | imx93-gpc" >&2; exit 2; }
for address in "$@"; do
  printf '%#010x: 0x%s\n' "$((address))" "$(peek $((address)))"
done
