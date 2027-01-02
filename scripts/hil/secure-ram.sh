# SPDX-License-Identifier: Apache-2.0
# shellcheck shell=sh
#
# The i.MX 93 M33's secure RAM as Linux sees it. Sourced by run.sh and rpmsg/run.sh.

# Build memdump from memdump.c for the board. These images have no devmem.
if [ -z "${MEMDUMP:-}" ]; then
  MEMDUMP="$(dirname "$0")/memdump"
  [ "$(basename "$(dirname "$0")")" != rpmsg ] || MEMDUMP="$(dirname "$0")/../memdump"
fi
need_memdump() {
  [ -x "$MEMDUMP" ] && return
  echo "FAIL: build memdump.c and put it beside run.sh" >&2
  exit 1
}

# Linux's view of the M33's first 8 KiB of TCM and of its ELE mailbox. A refused read
# ends memdump with SIGBUS. The control reads code that stays open to Linux, so a
# reader that cannot read anything does not pass.
# refused <stage> <address>...
refused() {
  graded="$1"
  shift
  control="$("$MEMDUMP" 0x201e2000 16 2>/dev/null | od -An -v -tx4 | tr -d ' \n0')"
  if [ -z "$control" ]; then
    echo "HIL $graded FAIL cannot read the M33's open memory, so nothing is shown"
    return 1
  fi
  for address in "$@"; do
    # The braces also hide the shell's own "Bus error" message.
    { ( "$MEMDUMP" "$address" 4 >/dev/null ); code=$?; } 2>/dev/null
    if [ "$code" != 135 ]; then
      echo "HIL $graded FAIL reading $address ended with $code, not a bus error (135)"
      return 1
    fi
  done
  echo "HIL $graded PASS bus error at $*"
}
SECURE_RAM=0x20200000
M33_MAILBOX=0x47540000

# The i.MX 93 secure stage closes the first 4 KiB of system TCM to Linux until the SoC
# resets. Loading a segment there would then be a refused kernel write, which could
# crash Linux. Images built by csti since EXP-C4.5 have no such segment.
loads_secure_ram() {
  elf="$1"
  field() { od -An -v -t"u$2" -j "$1" -N "$2" "$elf" | tr -d ' \n'; }
  at="$(field 28 4)"
  count="$(field 44 2)"
  [ -n "$at" ] && [ -n "$count" ] || return 0
  while [ "$count" -gt 0 ]; do
    load="$(field $((at + 12)) 4)"
    size="$(field $((at + 20)) 4)"
    # PT_LOAD, in the non-secure or the secure alias.
    if [ "$(field "$at" 4)" = 1 ] && [ "$size" != 0 ]; then
      load=$((load & 0xefffffff))
      [ "$load" -lt $((0x20001000)) ] && [ $((load + size)) -gt $((0x20000000)) ] && return 0
    fi
    at=$((at + 32))
    count=$((count - 1))
  done
  return 1
}
# check_image <elf>
check_image() {
  loads_secure_ram "$1" || return 0
  echo "FAIL: $1 loads into the M33's secure RAM, which could crash Linux. Rebuild it with the current csti" >&2
  exit 1
}
