#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
#
# Run on the board as root: sh run.sh BOARD SUITE [dist-dir]
# Inspect the grading contract anywhere: sh run.sh BOARD SUITE --stages
# See docs/book/src/dev/verification for wiring and board prerequisites.
# imx95 needs the System Manager's `rpmsg` configuration in the boot image
# (imx-sm configs/other/mx95frdmrpmsg.cfg on the FRDM,
# mx95evkrpmsg.cfg on the EVK): the stock one gives Linux no right
# to boot the M7, so `start` fails with a permission error from SCMI LMM.

set -u

BOARD="${1:-}"
SUITE="${2:-}"
DIST="${3:-.}"
APP="hil-$BOARD-$SUITE-app"
WIRED=0 DMA="" HMI=0 TEE=0 SCMI=0 RIGHTS=0 PLATFORM=0 RUNTIME=0 REFUSAL=0
UART_CHECK=0 SPI_CHECK=0 I2C_PARITY_CHECK=0 SCATTER_CHECK=0 CAN_CHECK=0 TIMER_CHECK=0

# The interop matrix prepared by rpmsg/prepare.py has its own runner.
if [ -n "${RPMSG_HIL:-}" ]; then
  DIST="${2:-.}"
  case "$RPMSG_HIL" in
    pair) APP="hil-$BOARD-ipc-rpmsg-app" ;;
    trace) APP="hil-$BOARD-ipc-rpmsg-trace-app" ;;
    memory) APP="hil-$BOARD-ipc-memory-app" ;;
    tty|openamp|debug|timing) APP="$BOARD-ipc-rpmsg-$RPMSG_HIL-app" ;;
    memory-timing) APP="$BOARD-ipc-memory-timing-app" ;;
    c-linux) APP=rpmsg-counter-c ;;
    c-firmware) APP=rpmsg-counter-app ;;
    *) echo "unsupported RPMsg mode: $RPMSG_HIL" >&2; exit 2 ;;
  esac
else
  case "$BOARD:$SUITE" in
    *:bringup) ;;
    imx95:dma) DMA=loopback ;;
    imx95:uid) ;;
    imx93:dma|stm32mp25:dma) DMA=typed ;;
    *:platform) PLATFORM=1 ;;
    imx93:ipc-uart|stm32mp25:ipc-uart|imx93:ipc-can|stm32mp25:ipc-can|imx93:ipc-can-fd|stm32mp25:ipc-can-fd)
      WIRED=1 ;;
    *:ipc-memory) RPMSG_HIL=memory ;;
    *:ipc-rpmsg) RPMSG_HIL=pair ;;
    imx93:ipc-rpmsg-trace) RPMSG_HIL=trace ;;
    imx95:scmi) SCMI=1 RIGHTS=1 ;;
    imx95:hmi) HMI=1 ;;
    imx95:tee) TEE=1 ;;
    imx95:refusal) PLATFORM=1 REFUSAL=1 ;;
    imx93:runtime|stm32mp25:runtime) RUNTIME=1 ;;
    imx93:fault) ;;
    stm32mp25:serial-buses) SPI_CHECK=1 I2C_PARITY_CHECK=1 ;;
    stm32mp25:uart|imx93:uart) UART_CHECK=1 ;;
    stm32mp25:scatter|imx93:scatter) SCATTER_CHECK=1 ;;
    stm32mp25:can|imx93:can) CAN_CHECK=1 ;;
    stm32mp25:timer|imx93:timer) TIMER_CHECK=1 ;;
    *) echo "unsupported board/suite: $BOARD/$SUITE" >&2; exit 2 ;;
  esac
fi
# The HMI stages need the link up plus 600 UI frames (10 s at 60 Hz).
# R1 needs ten send periods after the handshake.
if [ "$UART_CHECK" = 1 ]; then DURATION="${DURATION:-150}"
elif [ "$WIRED" = 1 ]; then DURATION="${DURATION:-40}"
elif [ "$HMI" = 1 ]; then DURATION="${DURATION:-30}"
elif [ "$PLATFORM" = 1 ] || [ "$RUNTIME" = 1 ]; then DURATION="${DURATION:-25}"
else DURATION="${DURATION:-15}"; fi
# `[profile] deploy_root` in each suite manifest; the HMI paths are baked
# into the application beneath it.
DEPLOY_ROOT="${DEPLOY_ROOT:-/opt/consortium}"
# CORES lists the remoteproc names the core may carry: NXP's linux-imx reports
# `imx-rproc`, mainline the device-tree node name.
case "$BOARD" in
  stm32mp25) CORES=m33; FW=cm33; IPC_BASE=0x20064000 ;;
  imx93) CORES="imx-rproc remoteproc-cm33"; FW=cm33; IPC_BASE=0x20480000 ;;
  imx95) CORES="imx-rproc remoteproc-cm7"; FW=cm7; IPC_BASE=0x88300000 ;;
  *) echo "usage: sh run.sh <imx93|imx95|stm32mp25> SUITE [dist-dir]" >&2; exit 2 ;;
esac
FW_NAME="consortium-$FW.elf"

LOG="/tmp/hil-$BOARD-$(date +%Y%m%d-%H%M%S).log"
[ "$WIRED" = 0 ] || LOG="${LOG%.log}-$SUITE.log"
die() { echo "FAIL: $*" >&2; exit 1; }

# <id> <required?> <description>, in protocol order. A6 samples a doorbell
# that is consumed within microseconds, so they may legitimately be absent.
# A8 is absent when the ack is already in memory at the first check, before its
# interrupt. A11 grades the same interrupt line and stays required.
STAGES="A1 yes application started
A2 yes firmware loaded (remoteproc running)
M1 yes firmware launched, defmt ring up
A3 yes UIO windows mapped
A4 yes defmt shared memory initialized
M2 yes interrupt routing (vector table, NVIC)
M3 yes M-core waiting for connection (line armed)
A5 yes connection requested
M4 yes M-core sees the published descriptor
A6 no AP->M doorbell asserted (sampled)
M5 yes M-core interrupt fired
A7 yes M-core consumed the doorbell
M6 yes M-core connected and acked
A8 no A-core interrupt fired (absent if the ack was seen first)
A9 yes A-core responded (handshake complete)
M7 yes M-core message sent
A10 yes message in the slot
A11 yes A-core message interrupt fired
A12 yes A-core message read
M8 yes M-core saw the message consumed"
if [ "$WIRED" = 1 ]; then
  STAGES="$STAGES
W1 yes correct schema accepted and wrong schema rejected
W2 yes 16 typed command and reading pairs
W3 yes boundary echoes and MTU+1 refusal
W4 yes peer verified 256 full-size messages under load
W5 yes staggered startup
W6 yes peer hello recovered a lost hello
W7 yes malformed frame discarded and next message delivered
W8 yes foreign identifier or UART channel discarded
W9 yes reconnect ignored stale ACK and exchanged fresh data"
fi
if [ -n "$DMA" ]; then
  STAGES="$STAGES
HWCHK-DMA yes $DMA transfer and negative control"
fi
if [ "$HMI" = 1 ]; then
  STAGES="$STAGES
H1 yes Wayland compositor socket present
H2 yes PocketJS bundle and pak loaded
H3 yes UI mounted
H4 yes UI shows a CM7 reading
H5 yes UI sustained 600 frames, readings advancing"
fi
if [ "$SCMI" = 1 ]; then
  STAGES="$STAGES
S1 yes SCMI BASE over MU5 (agent M7, poll = doorbell, bad CRC rejected)"
fi
if [ "$RIGHTS" = 1 ]; then
  STAGES="$STAGES
S2 yes SCMI rights match mx95frdmrpmsg (clocks, pins, peripherals)"
fi
if [ "$PLATFORM" = 1 ]; then
  case "$BOARD" in
    stm32mp25) STAGES="$STAGES
P1 yes ownership: RIF CID check, LPTIM1 (CID1) refused
P2 yes clocks: runtime check, snapshot and live rates, TIM2 measured
P3 yes time base: 200 ms of Embassy time in core cycles
P4 yes pins: USART6 on PF13/PF14, mux read back, 64 bytes sent
P5 yes GPIO: named output and input" ;;
    imx93) STAGES="$STAGES
P1 yes handover: non-secure CPUID, stage complete, CMSE table version
P2 yes ownership: claimed blocks read back, LPI2C1 refused and faulting
P3 yes CMSE: registers scrubbed, claim release gates the block
P4 yes clocks: runtime check, LPIT1 at 400/3 MHz
P5 yes pins: LPUART pads claimed, loopback round trip
P6 yes GPIO: named output and input through the claimed port
L1 yes Linux is refused the secure RAM and the M33's ELE mailbox" ;;
    imx95) STAGES="$STAGES
P1 yes SCMI agent handed over, async rate matches the snapshot
P2 yes clocks: LPUART3 expect, LPIT1 at 400/3 MHz, CAN1
P3 yes pins over SCMI: LPUART3 loopback on GPIO_IO14/15
P4 yes async LPUART3 from generated Irqs, SetConfig round trip" ;;
  esac
  if [ "$REFUSAL" = 1 ]; then
    STAGES="$STAGES
P5 yes LPI2C1 (not granted) refused as NotGranted(Denied)"
  fi
fi
if [ "$SUITE" = uid ]; then
  STAGES="$STAGES
D3 yes ELE MU5 GET_INFO by polling, cache agrees
D3I yes second GET_INFO via IRQ 26, one RX entry and identical UID"
fi
if [ "$UART_CHECK" = 1 ]; then
  STAGES="$STAGES
E11 yes HWCHK-E1.1 UART framing, flow control and DMA receive"
fi
if [ "$SPI_CHECK" = 1 ]; then
  STAGES="$STAGES
E12 yes HWCHK-E1.2 SPI DMA loopback"
fi
if [ "$I2C_PARITY_CHECK" = 1 ]; then
  STAGES="$STAGES
E13 yes HWCHK-E1.3 I2C DMA and ten-bit target"
fi
if [ "$SCATTER_CHECK" = 1 ]; then
  STAGES="$STAGES
E14 yes HWCHK-E1.4 DMA scatter-gather"
fi
if [ "$CAN_CHECK" = 1 ]; then
  STAGES="$STAGES
E15 yes HWCHK-E1.5 CAN FIFO and FD loopback"
fi
if [ "$TIMER_CHECK" = 1 ]; then
  STAGES="$STAGES
E16 yes HWCHK-E1.6 timer modes"
fi
if [ "$RUNTIME" = 1 ]; then
  STAGES="$STAGES
D1 yes GPIO edges: 100 through the jumper, none spurious, cancel-safe
D2 yes interrupt executor keeps its period while thread mode spins"
  STAGES="$STAGES
D4 yes SysTick time base: lap arithmetic and alarms"
fi
if [ "$PLATFORM" = 1 ] || [ "$RUNTIME" = 1 ]; then
  STAGES="$STAGES
R1 yes firmware's 1 s send period on Linux's clock, within 2%"
fi
if [ "$TEE" = 1 ]; then
  STAGES="$STAGES
T1 yes /dev/tee0 present, tee-supplicant running
T2 yes TA installed
T3 yes TEEC session opened
T4 yes known-answer verdicts
T5 yes TA judged 10 live readings"
fi
if [ "$PLATFORM" = 1 ] && [ "$BOARD" = imx93 ] && [ "${RESTART:-0}" = 1 ]; then
  STAGES="$STAGES
P7 yes restart without a reset: P1-P6 pass again
L2 yes Linux is still refused after the restart"
fi

# This suite ends in the secure fault handler, before any IPC.
if [ "$SUITE" = fault ]; then
  STAGES="F1 yes secure fault handler ran in this start (breadcrumb in OCRAM)
F2 yes fault recorded, with Linux still up
F3 yes SecureFault at the Secure address the firmware read
F4 yes EXC_RETURN names Non-secure thread mode
F5 yes Linux is refused the secure RAM after the fault"
fi

if [ "$DIST" = --stages ]; then
  if [ -n "${RPMSG_HIL:-}" ]; then
    echo "rpmsg/$RPMSG_HIL"
  else
    echo "$STAGES"
  fi
  exit 0
fi
case "${RPMSG_HIL:-}" in
  tty) ;;
  *) [ -x "$DIST/app/$APP" ] || die "expected executable $DIST/app/$APP" ;;
esac

if [ "${RPMSG_HIL:-}" != openamp ]; then
  [ -r "$DIST/firmware/$FW.elf" ] || die "$DIST/firmware/$FW.elf not found"
fi

# Build memdump from memdump.c for the board. These images have no devmem.
MEMDUMP="$(dirname "$0")/memdump"
if [ "$BOARD" = imx93 ] && { [ "$PLATFORM" = 1 ] || [ "$SUITE" = fault ]; }; then
  [ -x "$MEMDUMP" ] || die "build memdump.c and put it beside run.sh"
fi
words() { "$MEMDUMP" "$1" "$2" | od -An -v -tx4 | tr -s ' \n' ' '; }

# Linux's view of the M33's first 8 KiB of TCM and of its ELE mailbox. A refused read
# ends memdump with SIGBUS. The control reads code that stays open to Linux, so a
# reader that cannot read anything does not pass.
# refused <stage> <address>...
refused() {
  stage="$1"
  shift
  control="$("$MEMDUMP" 0x201e2000 16 2>/dev/null | od -An -v -tx4 | tr -d ' \n0')"
  if [ -z "$control" ]; then
    echo "HIL $stage FAIL cannot read the M33's open memory, so nothing is shown"
    return 1
  fi
  for address in "$@"; do
    # The braces also hide the shell's own "Bus error" message.
    { ( "$MEMDUMP" "$address" 4 >/dev/null ); code=$?; } 2>/dev/null
    if [ "$code" != 135 ]; then
      echo "HIL $stage FAIL reading $address ended with $code, not a bus error (135)"
      return 1
    fi
  done
  echo "HIL $stage PASS bus error at $*"
}
SECURE_RAM=0x20200000
M33_MAILBOX=0x47540000

if [ "$SUITE" = uid ]; then
  # The firmware uses a physical address, so reject a mismatched live tree
  # before stopping anything or submitting a write request to ELE.
  dt=/sys/firmware/devicetree/base
  page="$dt/reserved-memory/cm7-firmware-ele_info@88306000"
  [ -f "$page/no-map" ] && [ -r "$page/reg" ] || die "boot the UID suite DTB first"
  reg="$(od -An -tx1 "$page/reg" | tr -d '[:space:]')"
  [ "$reg" = 00000000883060000000000000001000 ] || die "unexpected ELE_INFO page"
  mu="$(find "$dt" -name 'mailbox@47570000' -type d)"
  [ -n "$mu" ] && [ "$(tr -d '\000' < "$mu/status")" = disabled ] ||
    die "ELE MU5 must be disabled on Linux"
  [ ! -e /run/consortium-uid-started ] || die "cold boot before repeating the ELE test"
fi

echo "== Stop the previous run"
command -v systemctl >/dev/null && systemctl stop consortium-app 2>/dev/null
killall "$APP" 2>/dev/null && sleep 1

RPROC=""
for r in /sys/class/remoteproc/remoteproc*; do
  name="$(cat "$r/name" 2>/dev/null)"
  for c in $CORES; do [ "$name" = "$c" ] && RPROC="$r" && CORE="$c"; done
done
[ -n "$RPROC" ] || die "no remoteproc named any of '$CORES' (is the tailored DTB booted?)"
# RPMsg runs must never clear a Linux-owned vring or buffer pool.
if [ -n "${RPMSG_HIL:-}" ]; then
  export RPROC BOARD DIST FW APP FW_NAME LOG
  exec sh "$(dirname "$0")/rpmsg/run.sh" "$RPMSG_HIL"
fi
# Invalidate a descriptor only while remoteproc is offline. Prefer the
# reserved window's UIO mapping on NXP images without /dev/mem access.
clear_region() {
  base="$1"
  size="$2"
  echo "== Clear $size bytes at $base"
  if command -v python3 >/dev/null; then
    for u in /sys/class/uio/uio*; do
      addr="$(cat "$u/maps/map0/addr" 2>/dev/null)" || continue
      [ "$((addr))" = "$((base))" ] || continue
      python3 -c 'import mmap, os, sys
fd = os.open(sys.argv[1], os.O_RDWR | os.O_SYNC)
size = int(sys.argv[2])
with mmap.mmap(fd, mmap.PAGESIZE) as m:
    m[:size] = bytes(size)
    if any(m[:size]):
        sys.exit("cleared header did not read back as zero")' "/dev/${u##*/}" "$size"
      return $?
    done
  fi
  offset=0
  while [ "$offset" -lt "$size" ]; do
    word="$(printf '0x%x' "$((base + offset))")"
    if command -v devmem2 >/dev/null; then
      devmem2 "$word" w 0 >/dev/null || return 1
    elif command -v devmem >/dev/null; then
      devmem "$word" 32 0 || return 1
    elif command -v memtool >/dev/null; then
      memtool -32 "$word=0" >/dev/null || return 1
    else
      return 1
    fi
    offset=$((offset + 4))
  done
}

prepare_load() {
  [ "$(cat "$RPROC/state")" = offline ] || die "refusing to clear live firmware memory"
  if [ "$SUITE" = uid ]; then
    clear_region "$IPC_BASE" 256 || die "cannot clear the IPC descriptor"
    clear_region 0x88304000 16 || die "cannot clear the debug header"
  elif [ "$SUITE" = fault ]; then
    # F1 relies on this: a breadcrumb seen later comes from this start.
    clear_region 0x20484000 16 || die "cannot clear the debug header"
  elif [ "$BOARD" = imx93 ] && [ "$PLATFORM" = 1 ]; then
    # hil/platform: CIPC v2 including sessions, then the CDBG
    # header in the next OCRAM window. Never grade a previous run's ring.
    clear_region "$IPC_BASE" 256 || die "cannot clear the IPC descriptor"
    clear_region 0x20484000 16 || die "cannot clear the debug header"
  else
    clear_region "$IPC_BASE" 4 || echo "   skipped (a stale descriptor can make M6 fail)"
  fi
}

if [ "$SUITE" = uid ]; then
  [ "$(cat "$RPROC/state")" = offline ] || die "start UID from a cold boot with M7 offline"
  mkdir /run/consortium-uid-started || die "cannot mark this UID run"
fi
if [ "$(cat "$RPROC/state")" != offline ]; then
  echo stop > "$RPROC/state"
  # The i.MX 93 M33 runs for about 30 ms after TF-A reports it stopped.
  [ "$BOARD" != imx93 ] || sleep 1
fi
prepare_load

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
if [ "$BOARD" = imx93 ] && loads_secure_ram "$DIST/firmware/$FW.elf"; then
  die "$FW.elf loads into the M33's secure RAM, which could crash Linux. Rebuild it with the current csti"
fi

echo "== Load $DIST/firmware/$FW.elf on $(basename "$RPROC") ($CORE)"
cp "$DIST/firmware/$FW.elf" "/lib/firmware/$FW_NAME" || die "copy to /lib/firmware failed"
echo "$FW_NAME" > "$RPROC/firmware" || die "cannot select firmware"
mark="$(dmesg | wc -l)"
echo start > "$RPROC/state"
sleep 1
dmesg | tail -n +"$((mark + 1))" | grep -i -E "remoteproc|rproc"
[ "$(cat "$RPROC/state")" = running ] || die "remoteproc state is '$(cat "$RPROC/state")'"

if [ "$SUITE" = fault ]; then
  sha256sum "$DIST/firmware/$FW.elf" | tee "$LOG"
  crumb="$(words 0x20484000 4)"
  # Magic, CFSR, HFSR, SFSR, SFAR, BFAR, MSP_NS, EXC_RETURN.
  record="$(words 0x20201000 32)"
  echo "breadcrumb:$crumb" | tee -a "$LOG"
  echo "record:$record" | tee -a "$LOG"
  # shellcheck disable=SC2086 # split the words into fields
  set -- $record
  [ $# = 8 ] || die "cannot read the fault record"
  failed=0
  grade() {
    if [ "$2" = 1 ]; then echo "HIL $1 PASS $3"; else echo "HIL $1 FAIL $3"; fi | tee -a "$LOG"
    [ "$2" = 1 ] || failed=1
  }
  case "$crumb" in *5ec0f0??*) ok=1 ;; *) ok=0 ;; esac
  grade F1 "$ok" "breadcrumb$crumb"
  [ "$1" = 5ec0fa17 ] && ok=1 || ok=0
  grade F2 "$ok" "magic $1"
  # AUVIOL (bit 3) and SFARVALID (bit 6).
  [ $((0x$4 & 0x48)) = 72 ] && [ "$5" = 30000000 ] && ok=1 || ok=0
  grade F3 "$ok" "SFSR $4 SFAR $5"
  # The value differs only in FType, which is 0 while the FPU context is live.
  case "$8" in ffffffb9|ffffffa9) ok=1 ;; *) ok=0 ;; esac
  grade F4 "$ok" "EXC_RETURN $8 MSP_NS $7"
  refused F5 "$SECURE_RAM" >> "$LOG" || failed=1
  tail -n 1 "$LOG"
  [ "$failed" = 0 ] && echo "PASS (log: $LOG)" || echo "FAIL (log: $LOG)"
  exit "$failed"
fi

if [ "$HMI" = 1 ]; then
  echo "== Install the PocketJS bundle in $DEPLOY_ROOT/hmi"
  mkdir -p "$DEPLOY_ROOT/hmi" || die "cannot create $DEPLOY_ROOT/hmi"
  for f in "$DIST"/hmi/*.js "$DIST"/hmi/*.pak; do
    [ -r "$f" ] || die "$DIST/hmi holds no .js/.pak pair"
    cp "$f" "$DEPLOY_ROOT/hmi/" || die "copy $f failed"
  done
  ls -l "$DEPLOY_ROOT/hmi"
  # Weston runs as root on these images; its socket is /run/user/0/wayland-0.
  export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/0}"
  export WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-wayland-0}"
fi

if [ "$TEE" = 1 ]; then
  echo "== Install the TA in /lib/optee_armtz"
  for f in "$DIST"/ta/*.ta; do
    [ -r "$f" ] || die "$DIST/ta holds no signed .ta (built with --skip-tee-sign?)"
    cp "$f" /lib/optee_armtz/ || die "copy $f failed"
    ls -l "/lib/optee_armtz/$(basename "$f")"
  done
fi

echo "== Run $APP for ${DURATION}s (log: $LOG)"
: > "$LOG" || die "cannot open $LOG"
if [ "$WIRED" = 1 ]; then
  {
    echo "board=$BOARD suite=$SUITE revision=${REVISION:-unknown}"
    uname -a
    sha256sum "$DIST/app/$APP" "$DIST/firmware/$FW.elf"
  } > "$LOG" || die "cannot record wired artifacts"
fi
RUST_LOG="${RUST_LOG:-info}" NO_COLOR=1 timeout -s INT "$DURATION" "$DIST/app/$APP" 2>&1 | tee -a "$LOG"

echo
echo "== Stages"
failed=0
if [ "$PLATFORM" = 1 ] && [ "$BOARD" = imx93 ]; then
  refused L1 "$SECURE_RAM" "$M33_MAILBOX" >> "$LOG"
fi
# P7 (i.MX 93, RESTART=1): stop and start the firmware once more without a
# reset, then run the application again. The secure stage must hand over a
# second time (revoke-first, or its secure read of TCM is refused) and every
# claim must succeed again, so P1-P6 must all pass again. IPC is not graded on
# the restart.
if [ "$PLATFORM" = 1 ] && [ "$BOARD" = imx93 ] && [ "${RESTART:-0}" = 1 ]; then
  LOG2="${LOG%.log}-restart.log"
  echo
  echo "== Restart the firmware without a reset (log: $LOG2)"
  mark="$(dmesg | wc -l)"
  started=0
  if echo stop > "$RPROC/state"; then
    sleep 1
    prepare_load
    echo start > "$RPROC/state" && started=1
    sleep 1
  fi
  echo "== Restart kernel messages"
  dmesg | tail -n +"$((mark + 1))" | tee "${LOG2%.log}-dmesg.log"
  if [ "$started" != 1 ]; then
    echo "HIL P7 FAIL remoteproc stop/start failed (see ${LOG2%.log}-dmesg.log)" >> "$LOG"
  elif [ "$(cat "$RPROC/state")" = running ]; then
    RUST_LOG="${RUST_LOG:-info}" NO_COLOR=1 timeout -s INT "$DURATION" "$DIST/app/$APP" > "$LOG2" 2>&1
    grep -E "HIL (P6 |A4 |trace)|[Ss]ecure stage|[Bb]readcrumb" "$LOG2" | head -n 20
    again=0
    for n in 1 2 3 4 5 6; do
      grep -q "HIL P$n PASS" "$LOG2" && again=$((again + 1))
    done
    if [ "$again" = 6 ]; then
      echo "HIL P7 PASS P1-P6 passed again after a restart without a reset" >> "$LOG"
    else
      echo "HIL P7 FAIL only $again of P1-P6 passed after the restart (see $LOG2)" >> "$LOG"
      grep -E "HIL P[1-5] " "$LOG2" | head -n 20
    fi
  else
    echo "HIL P7 FAIL remoteproc state is '$(cat "$RPROC/state")' after the restart" >> "$LOG"
  fi
  refused L2 "$SECURE_RAM" "$M33_MAILBOX" >> "$LOG"
fi

# Keep the original HWCHK-DMA lines. Both the transfer and the negative
# control must succeed, even when the rest of the IPC handshake passes.
if [ -n "$DMA" ]; then
  if grep -q "HWCHK-DMA $DMA PASS" "$LOG" && grep -q "HWCHK-DMA control PASS" "$LOG"; then
    echo "HIL HWCHK-DMA PASS" >> "$LOG"
  else
    echo "HIL HWCHK-DMA FAIL missing $DMA or control pass" >> "$LOG"
  fi
fi

# R1 carries a measurement, not a verdict: grade it here.
if [ "$PLATFORM" = 1 ] || [ "$RUNTIME" = 1 ]; then
  mean="$(sed -n 's/.*HIL R1 interval mean_us=\([0-9]*\).*/\1/p' "$LOG" | head -n 1)"
  if [ -n "$mean" ] && [ "$mean" -ge 980000 ] && [ "$mean" -le 1020000 ]; then
    echo "HIL R1 PASS mean period ${mean} us" >> "$LOG"
  elif [ -n "$mean" ]; then
    echo "HIL R1 FAIL mean period ${mean} us, not 1 s +- 2%" >> "$LOG"
  fi
fi

while read -r id need what; do
  line="$(grep -E "HIL $id (PASS|FAIL)" "$LOG" | head -n 1)"
  case "$line" in
    *"HIL $id FAIL"*) verdict=FAIL; failed=1 ;;
    *"HIL $id PASS"*) verdict=PASS ;;
    *) if [ "$need" = yes ]; then verdict=MISSING; failed=1; else verdict="-"; fi ;;
  esac
  printf '  %-4s %-7s %s\n' "$id" "$verdict" "$what"
done <<EOF
$STAGES
EOF

if grep -q "HIL .* FAIL\|HIL trace" "$LOG"; then
  failed=1
  echo
  echo "== Failures and traces"
  grep "HIL .* FAIL\|HIL trace\|HIL .*still\|HIL .*gap\|HIL .* has not" "$LOG"
fi
echo
if [ "$failed" = 0 ]; then echo "RESULT: PASS ($LOG)"; else echo "RESULT: FAIL ($LOG)"; fi
[ "$failed" = 0 ]
