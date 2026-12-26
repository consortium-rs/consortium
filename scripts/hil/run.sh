#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
#
# melt-pot bring-up HIL, run on the board as root:
#
#   sh run.sh <imx93|imx95|stm32mp25> [dist-dir]
#
# Loads the M-core firmware through remoteproc, runs the A-core application for
# DURATION seconds (default 15), then checks the `HIL A<n>` / `HIL M<n>` stage
# lines both binaries print. The binaries do the real checking and print a
# trace when a stage stalls; this script only loads, runs and summarizes.
#
# dist-dir is the copied `dist-bringup/` tree (default: the current directory),
# holding firmware/<core>.elf and app/<application>. A tree with an `hmi/`
# directory (`dist-hmi/`, from `Consortium.hmi.toml`) also installs the
# PocketJS bundle under $DEPLOY_ROOT/hmi, runs the application against Weston's
# socket, and grades the `HIL H<n>` stages; Weston must be up, which needs a
# display attached. A tree with a `ta/` directory (`dist-tee/`, from
# `Consortium.tee.toml`) installs the signed `<uuid>.ta` in /lib/optee_armtz
# and grades the `HIL T<n>` stages. A firmware that reports `HIL S1`
# (`dist-scmi/`, from `examples/melt-pot/imx95/Consortium.scmi.toml`) also
# grades that stage: BASE over the System Manager's SCMI channel on MU5. One
# that reports `HIL S2` also grades the M7 agent's clock, pin and peripheral
# rights against the board's System Manager configuration.
#
# A firmware that reports `HIL P1` (`dist-platform/`, from each board's
# `Consortium.platform.toml`, SUP-C1.8/C2.9/C3.6) is a stage-C board run: its
# `HIL P<n>` stages are graded, and so is the application's `HIL R1` line, the
# firmware's one-second send period on Linux's clock, which must be within 2%.
# An i.MX 95 firmware that also reports `HIL P5` (`dist-refusal/`, from
# `Consortium.refusal.toml`) grades that refusal. On i.MX 93, `RESTART=1` then
# stops and restarts the firmware once without a reset (`HIL P7`).
# docs/book/src/dev/verification/platform-runs.md is the runbook.
#
# A firmware that reports `HIL D1` (`dist-runtime/`, from
# `Consortium.runtime.toml` on STM32MP25 and i.MX 93) is a SUP-D runtime run:
# GPIO edges through a jumper (D1), an interrupt executor (D2), the unique ID
# (D3, only when the firmware prints it: compared with /proc/device-tree/serial-number;
# the DK's OP-TEE does not grant the M33 BSEC, so its runtime firmware leaves D3 out) and the
# SysTick time driver (D4). `HIL R1` is graded too, since it measures the
# SysTick rate on Linux's clock.
# docs/book/src/dev/verification/runtime-runs.md is the runbook.
#
# The peripheral parity firmware reports HIL E11 through E16.
#
# imx95 needs the System Manager's `rpmsg` configuration in the boot image
# (imx-sm configs/other/mx95frdmrpmsg.cfg on the FRDM,
# mx95evkrpmsg.cfg on the EVK): the stock one gives Linux no right
# to boot the M7, so `start` fails with a permission error from SCMI LMM.

set -u

BOARD="${1:-}"
DIST="${2:-.}"
HMI=0
[ -d "$DIST/hmi" ] && HMI=1
TEE=0
[ -d "$DIST/ta" ] && TEE=1
# defmt keeps each log format string in the ELF's symbol table, so the firmware
# itself says whether it reports the SCMI stage.
SCMI=0
grep -q "HIL S1 " "$DIST/firmware/"*.elf 2>/dev/null && SCMI=1
RIGHTS=0
grep -q "HIL S2 " "$DIST/firmware/"*.elf 2>/dev/null && RIGHTS=1
PLATFORM=0
grep -q "HIL P1 " "$DIST/firmware/"*.elf 2>/dev/null && PLATFORM=1
RUNTIME=0
grep -q "HIL D1 " "$DIST/firmware/"*.elf 2>/dev/null && RUNTIME=1
UART_CHECK=0
grep -q "HIL E11 " "$DIST/firmware/"*.elf 2>/dev/null && UART_CHECK=1
SPI_CHECK=0
grep -q "HIL E12 " "$DIST/firmware/"*.elf 2>/dev/null && SPI_CHECK=1
I2C_PARITY_CHECK=0
grep -q "HIL E13 " "$DIST/firmware/"*.elf 2>/dev/null && I2C_PARITY_CHECK=1
SCATTER_CHECK=0
grep -q "HIL E14 " "$DIST/firmware/"*.elf 2>/dev/null && SCATTER_CHECK=1
CAN_CHECK=0
grep -q "HIL E15 " "$DIST/firmware/"*.elf 2>/dev/null && CAN_CHECK=1
TIMER_CHECK=0
grep -q "HIL E16 " "$DIST/firmware/"*.elf 2>/dev/null && TIMER_CHECK=1
SERIAL=0
grep -q "HIL D3 " "$DIST/firmware/"*.elf 2>/dev/null && SERIAL=1
REFUSAL=0
grep -q "HIL P5 LPI2C1" "$DIST/firmware/"*.elf 2>/dev/null && REFUSAL=1
# The HMI stages need the link up plus 600 UI frames (10 s at 60 Hz).
# R1 needs ten send periods after the handshake.
if [ "$UART_CHECK" = 1 ]; then DURATION="${DURATION:-150}"
elif [ "$HMI" = 1 ]; then DURATION="${DURATION:-30}"
elif [ "$PLATFORM" = 1 ] || [ "$RUNTIME" = 1 ]; then DURATION="${DURATION:-25}"
else DURATION="${DURATION:-15}"; fi
# `[profile] deploy_root` in every melt-pot manifest; the HMI paths are baked
# into the application beneath it.
DEPLOY_ROOT="${DEPLOY_ROOT:-/opt/consortium}"
# CORES lists the remoteproc names the core may carry: NXP's linux-imx reports
# `imx-rproc`, mainline the device-tree node name.
case "$BOARD" in
  stm32mp25) CORES=m33; FW=cm33; APP=melt-pot-stm32mp25-app; IPC_BASE=0x20064000 ;;
  imx93) CORES="imx-rproc remoteproc-cm33"; FW=cm33; APP=melt-pot-imx93-app; IPC_BASE=0x20480000 ;;
  imx95) CORES="imx-rproc remoteproc-cm7"; FW=cm7; APP=melt-pot-imx95-app; IPC_BASE=0x88300000 ;;
  *) echo "usage: sh run.sh <imx93|imx95|stm32mp25> [dist-dir]" >&2; exit 2 ;;
esac
FW_NAME="consortium-$FW.elf"

LOG="/tmp/hil-$BOARD-$(date +%Y%m%d-%H%M%S).log"
die() { echo "FAIL: $*" >&2; exit 1; }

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
  if [ "$BOARD" = imx93 ] && [ "$PLATFORM" = 1 ]; then
    # Consortium.platform.toml: CIPC v2 including sessions, then the CDBG
    # header in the next OCRAM window. Never grade a previous run's ring.
    clear_region "$IPC_BASE" 256 || die "cannot clear the IPC descriptor"
    clear_region 0x20484000 16 || die "cannot clear the debug header"
  else
    clear_region "$IPC_BASE" 4 || echo "   skipped (a stale descriptor can make M6 fail)"
  fi
}

[ "$(cat "$RPROC/state")" = offline ] || echo stop > "$RPROC/state"
prepare_load

echo "== Load $DIST/firmware/$FW.elf on $(basename "$RPROC") ($CORE)"
[ -r "$DIST/firmware/$FW.elf" ] || die "$DIST/firmware/$FW.elf not found"
cp "$DIST/firmware/$FW.elf" "/lib/firmware/$FW_NAME" || die "copy to /lib/firmware failed"
echo "$FW_NAME" > "$RPROC/firmware" || die "cannot select firmware"
mark="$(dmesg | wc -l)"
echo start > "$RPROC/state"
sleep 1
dmesg | tail -n +"$((mark + 1))" | grep -i -E "remoteproc|rproc"
[ "$(cat "$RPROC/state")" = running ] || die "remoteproc state is '$(cat "$RPROC/state")'"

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
[ -x "$DIST/app/$APP" ] || die "$DIST/app/$APP not found or not executable"
RUST_LOG="${RUST_LOG:-info}" NO_COLOR=1 timeout -s INT "$DURATION" "$DIST/app/$APP" 2>&1 | tee "$LOG"

echo
echo "== Stages"
# <id> <required?> <description>, in protocol order. A6 samples a doorbell
# that is consumed within microseconds, so they may legitimately be absent.
failed=0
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
A8 yes A-core interrupt fired
A9 yes A-core responded (handshake complete)
M7 yes M-core message sent
A10 yes message in the slot
A11 yes A-core message interrupt fired
A12 yes A-core message read
M8 yes M-core saw the message consumed"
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
P6 yes GPIO: named output and input through the claimed port" ;;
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
  [ "$SERIAL" = 1 ] && STAGES="$STAGES
D3 yes unique ID matches Linux's serial-number"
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
# P7 (i.MX 93, RESTART=1): stop and start the firmware once more without a
# reset, then run the application again. The secure stage must hand over a
# second time (revoke-first, or its secure read of TCM is refused) and every
# claim must succeed again, so P1-P6 must all pass again. IPC is not graded on
# the restart.
if [ "$PLATFORM" = 1 ] && [ "$BOARD" = imx93 ] && [ "${RESTART:-0}" = 1 ]; then
  STAGES="$STAGES
P7 yes restart without a reset: P1-P6 pass again"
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

# D3 carries a value: U-Boot sets the serial-number property from the same OTP
# words, in the same format (three words as uppercase hex).
if [ "$RUNTIME" = 1 ] && [ "$SERIAL" = 1 ]; then
  fw="$(sed -n 's/.*HIL D3 uid serial=\([0-9A-F]*\).*/\1/p' "$LOG" | head -n 1)"
  linux="$(tr -d '\000' < /proc/device-tree/serial-number 2>/dev/null)"
  if [ -n "$fw" ] && [ "$fw" = "$linux" ]; then
    echo "HIL D3 PASS uid serial $fw matches /proc/device-tree/serial-number" >> "$LOG"
  elif [ -n "$fw" ]; then
    echo "HIL D3 FAIL uid serial $fw, Linux has '${linux:-nothing}'" >> "$LOG"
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
