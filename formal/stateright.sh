#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

export CARGO_TARGET_DIR="$PWD/target/formal-stateright"
run() {
    cargo run --release --locked --manifest-path "$1/formal/stateright/Cargo.toml"
}
run "$PWD"

# Weaken the actual Rust decision in an isolated copy. A compile failure or
# another invariant failing is never evidence that the stale echo was caught.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
src=crates/consortium-ipc-memory/src/handshake.rs
mkdir -p "$tmp/formal/stateright" "$tmp/$(dirname "$src")"
cp -R formal/stateright/{Cargo.toml,Cargo.lock,src} "$tmp/formal/stateright/"
sed 's/Ack if word == p => Peer,/Ack if word != 0 => Peer,/' "$src" > "$tmp/$src"
if cmp -s "$src" "$tmp/$src"; then
    echo "Review the NoNonce seed" >&2
    exit 1
fi
if run "$tmp" >"$tmp/log" 2>&1 || ! grep -q '^Echo violated:' "$tmp/log"; then
    cat "$tmp/log" >&2
    exit 1
fi
grep -E '^(Stale echo|Echo violated):' "$tmp/log"

# Replay LostEcho using deterministic firmware nonces and the std implementation.
replay() {
    local suite=$1 test=$2
    shift 2
    cargo test --locked -p consortium-ipc-memory "$@" --test "$suite" "$test" -- --exact | tee "$tmp/replay"
    grep -Fxq "test $test ... ok" "$tmp/replay"
}
replay async_atomic_waker_test transport::restart_and_reconnect --no-default-features
replay async_tokio_test connect::restart_and_reconnect
