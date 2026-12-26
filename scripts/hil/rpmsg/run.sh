# Copyright 2026 Ethan Wu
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
case "$mode" in pair|tty|memory|openamp|debug) ;; *) exit 2 ;; esac
seconds=${DURATION:-600}
restarts=${RESTARTS:-10}
[ "$seconds" -gt 0 ] && [ "$restarts" -gt 0 ] || exit 2
echo "RPMsg HIL $BOARD $mode $(uname -r) log=$LOG"
exec >>"$LOG" 2>&1
echo "board=$BOARD mode=$mode seconds=$seconds restarts=$restarts"
uname -a
firmware="$DIST/firmware/$FW.elf"
[ "$mode" != openamp ] || firmware=${OPENAMP_ELF:?supply ST raw echo firmware}
test -r "$firmware"
[ "$mode" = tty ] || test -x "$DIST/app/$APP"
stop() {
  if [ "$(cat "$RPROC/state")" != offline ]; then echo stop >"$RPROC/state"; fi
  test "$(cat "$RPROC/state")" = offline
}
start() {
  echo start >"$RPROC/state"
  test "$(cat "$RPROC/state")" = running
}
probe() {
  timeout "$(($1+60))" "$DIST/app/$APP" "$1"
}
install_dir=${FIRMWARE_DIR:-/lib/firmware}
stop
cp "$firmware" "$install_dir/$FW_NAME"
sha256sum "$firmware" "$install_dir/$FW_NAME"
echo "$FW_NAME" >"$RPROC/firmware"
start
case "$mode" in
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
