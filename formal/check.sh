#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
cd "$(dirname "$0")/tla"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

check() {
    local module=$1 name=$2 code=$3 expected=$4 status=0
    echo "Checking $name"
    ../tlc -noGenerateSpecTE -metadir "$tmp/$name" -config "$name.cfg" "$module" >"$tmp/log" 2>&1 || status=$?
    if [[ $status != "$code" ]] || ! grep -Fxq "$expected" "$tmp/log"; then
        cat "$tmp/log" >&2
        echo "Expected exit $code and '$expected' for $name, got exit $status" >&2
        exit 1
    fi
    echo "Matched ${expected#Error: }"
    grep '^[0-9]* states generated, .* distinct states found' "$tmp/log"
}

passed='Model checking completed. No error has been found.'
if [[ ${1:-all} != wait ]]; then
    for name in Handshake Duplex Memory; do
        check Memory "$name" 0 "$passed"
    done
    check Memory EarlyFlag 12 'Error: Invariant Owned is violated.'
    check Memory NoFence 12 'Error: Invariant NoTears is violated.'
    check Memory NoNonce 12 'Error: Invariant Echo is violated.'
    check Memory KeepHeaders 12 'Error: Invariant Authentic is violated.'
    check Memory LostEcho 13 'Error: Temporal property Connects was violated.'
fi

if [[ ${1:-all} != memory ]]; then
    check Wait Wait 0 "$passed"
    check Wait NoRecheck 13 'Error: Temporal property Completion was violated.'
    check Wait WakeFirst 12 'Error: Invariant MaskBeforeWake is violated.'
    check Wait NoMask 13 'Error: Temporal property Quiescence was violated.'
    check Wait AckOnArm 12 'Error: Invariant SignalPreserved is violated.'
    check Wait AckOnCancel 12 'Error: Invariant SignalPreserved is violated.'
    check Wait StaleMask 13 'Error: Temporal property Completion was violated.'

    check Memory AckDuplex 0 "$passed"
    check Memory AckReuse 0 "$passed"
    check Memory SilentCRC 13 'Error: Temporal property AckProgress was violated.'
    check Memory RawRing 12 'Error: Invariant NoBusyFailure is violated.'
    check Memory Unsplit 11 'Error: Deadlock reached.'
    # Require both senders to be asleep in the terminal state.
    awk '/^State / { asleep=0 } /pc \|-> "sleep"/ { asleep++ }
         END { exit (asleep != 2) }' "$tmp/log" || { cat "$tmp/log" >&2; exit 1; }
fi
