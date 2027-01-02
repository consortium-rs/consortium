# Copyright 2026-2027 Ethan Wu
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# SPDX-License-Identifier: Apache-2.0

# Invoked by scripts/hil/run.sh after identifying the board's remoteproc.
set -eu
mode=$1
case "$mode" in
  c-linux) APP=rpmsg-counter-c ;;
  c-firmware) APP=rpmsg-counter-app ;;
  pair|tty|memory|openamp|debug|timing|memory-timing|trace) ;;
  *) exit 2 ;;
esac
seconds=${DURATION:-600}
restarts=${RESTARTS:-10}
. "$(dirname "$0")/../secure-ram.sh"
[ "$seconds" -gt 0 ] && [ "$restarts" -gt 0 ] || exit 2
firmware="$DIST/firmware/$FW.elf"
[ "$mode" != openamp ] || firmware=${OPENAMP_ELF:?supply ST raw echo firmware}
test -r "$firmware"
if [ "$BOARD" = imx93 ]; then
  check_image "$firmware"
  [ "$mode" != c-firmware ] || need_memdump
fi
echo "RPMsg HIL $BOARD $mode $(uname -r) log=$LOG"
exec >>"$LOG" 2>&1
echo "board=$BOARD mode=$mode seconds=$seconds restarts=$restarts"
uname -a
[ "$mode" = tty ] || test -x "$DIST/app/$APP"
stop() {
  if [ "$(cat "$RPROC/state")" != offline ]; then
    echo stop >"$RPROC/state"
    # TF-A on i.MX 93 returns before the watchdog resets the M33, about 30 ms
    # later. Loading a new image earlier overwrites code that is still running.
    # STOP_WAIT=0 drops the wait, to test a TF-A with that fixed.
    [ "$BOARD" != imx93 ] || sleep "${STOP_WAIT:-1}"
  fi
  test "$(cat "$RPROC/state")" = offline
}
start() {
  echo start >"$RPROC/state"
  test "$(cat "$RPROC/state")" = running
}
probe() {
  if [ "$mode" != debug ] || ! command -v awk >/dev/null; then
    timeout "$(($1+60))" "$DIST/app/$APP" "$1"
    return
  fi
  # The firmware logs every echo, which is hundreds of megabytes in a full run.
  # Keep the first lines of each probe and count the rest.
  {
    timeout "$(($1+60))" "$DIST/app/$APP" "$1" && code=0 || code=$?
    echo "$code" >"$LOG.status"
  } 2>&1 | awk '
    /HIL RPMsg echo/ { echoes++; if (echoes > 20) next }
    /debug records lost/ {
      reports++
      # The console colors its fields, also between the name and the number.
      text = $0
      gsub(/\033\[[0-9;]*m/, "", text)
      if (match(text, /count=[0-9]+/)) lost += substr(text, RSTART + 6, RLENGTH - 6)
      if (reports > 20) next
    }
    { print; fflush() }
    END { printf "debug console: %d echo lines, %d records lost in %d reports\n", echoes, lost, reports }'
  code=$(cat "$LOG.status")
  rm -f "$LOG.status"
  return "$code"
}
# Linux allocates the device number at probe time, including after restarts.
counter_device() {
  i=0
  while [ "$i" -lt 15 ]; do
    match=
    for path in "${RPMSG_CLASS:-/sys/class/rpmsg}"/rpmsg[0-9]*; do
      [ -r "$path/name" ] || continue
      case "$(readlink -f "$path")" in
        */"${RPROC##*/}"/*) ;;
        *) continue ;;
      esac
      [ "$(cat "$path/name")" = rpmsg-raw ] || continue
      [ "$(cat "$path/dst")" = 256 ] || continue
      [ -z "$match" ] || { echo "ambiguous counter device" >&2; return 1; }
      match="${RPMSG_DEV:-/dev}/${path##*/}"
    done
    if [ -n "$match" ] && [ -e "$match" ]; then echo "$match"; return; fi
    i=$((i+1))
    sleep 1
  done
  echo "missing rpmsg-raw endpoint 256 on $RPROC" >&2
  return 1
}
# The counter client checks nothing itself, so compare its three replies.
count() {
  result=$(timeout 20 "$DIST/app/$APP" "$@")
  echo "$result"
  [ "$result" = "sequence=0 value=0 result=1
sequence=4660 value=305463295 result=305463296
sequence=65535 value=4294967295 result=0" ]
}
install_dir=${FIRMWARE_DIR:-/lib/firmware}
stop
cp "$firmware" "$install_dir/$FW_NAME"
sha256sum "$firmware" "$install_dir/$FW_NAME"
echo "$FW_NAME" >"$RPROC/firmware"
start
case "$mode" in
  c-linux|c-firmware)
    set --
    stage=R8
    if [ "$mode" = c-linux ]; then
      device=$(counter_device)
      set -- "$device"
      stage=R7
    fi
    count "$@"
    echo "$stage PASS $mode"
    # The C firmware has its own secure stage, which closes the same access.
    if [ "$mode" = c-firmware ] && [ "$BOARD" = imx93 ]; then
      refused L1 "$SECURE_RAM" "$M33_MAILBOX" || exit 1
      if [ "${RESTART:-0}" = 1 ]; then
        stop
        start
        count
        echo "$stage PASS $mode after a restart"
        refused L2 "$SECURE_RAM" "$M33_MAILBOX" || exit 1
      fi
    fi ;;
  tty)
    tty=${RPMSG_TTY:-/dev/ttyRPMSG0}
    i=0
    until [ -c "$tty" ]; do i=$((i+1)); [ "$i" -lt 30 ]; sleep 1; done
    stty -F "$tty" raw -echo
    exec 3<>"$tty"
    token="rpmsg-echo-$$"
    printf %s "$token" >&3
    reply=$(timeout 10 dd bs=1 count=${#token} <&3 2>/dev/null)
    [ "$reply" = "$token" ]
    echo "R6 PASS Linux rpmsg_tty" ;;
  openamp) probe 0; echo "R5 PASS OpenAMP" ;;
  timing|memory-timing) probe 0; echo "TIMING PASS" ;;
  # The controller logs to a memory ring, so this also reports a link that never opens.
  trace)
    ls /sys/class/uio
    timeout 30 "$DIST/app/$APP" 0
    echo "TRACE PASS" ;;
  memory) probe "$seconds"; echo "CIPC baseline" ;;
  pair|debug)
    if [ "$mode" = debug ]; then
      NO_CONSOLE=1 probe 0
      echo "IPC without console PASS"
    fi
    probe "$seconds"
    if [ "$mode" = debug ]; then
      grep -q "HIL RPMsg echo" "$LOG"
      echo "RPMsg decode PASS"
    fi
    i=0
    while [ "$i" -lt "$restarts" ]; do
      probe 0
      i=$((i+1))
      echo "R4 app $i"
    done
    i=0
    while [ "$i" -lt "$restarts" ]; do
      stop
      start
      probe 0
      i=$((i+1))
      echo "R4 firmware $i"
    done
    echo "R4 PASS"
    if [ "$mode" = debug ] && [ "${PANIC_TEST:-0}" = 1 ]; then
      HIL_PANIC=1 probe 0
      echo "Panic requested. Inspect output and remoteproc state before reset."
    fi
    ;;
esac
echo "PASS $BOARD $mode"
