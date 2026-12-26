#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

version=0.69.0
toolchain=beta-2026-12-22
case $(uname -m) in
    arm64|aarch64)
        arch=aarch64
        digest=dbf9545e7a4d9c0daeb0e66ac095c3d9dd42aeb89acb976ccf942d41ea6925ec ;;
    x86_64)
        arch=x86_64
        digest=1e1085ea784c153027bc0160b37fc530efbebad31751158f2a8063684de23e35 ;;
    *) echo "Unsupported Kani architecture" >&2; exit 1 ;;
esac
archive=kani-$version-$arch-unknown-linux-gnu.tar.gz
bundle=$PWD/.cache/kani/$archive
if [[ ${1:-} == --setup ]]; then
    mkdir -p "$(dirname "$bundle")"
    if [[ ! -f $bundle ]]; then
        curl -fsSL --retry 3 "https://github.com/model-checking/kani/releases/download/kani-$version/$archive" -o "$bundle.part"
        mv "$bundle.part" "$bundle"
    fi
    echo "$digest  $bundle" | shasum -a 256 -c -
fi

# Download on the Mac and keep both Rust toolchains in the Linux environment.
if [[ $(uname -s) == Darwin ]]; then
    exec just linux-full "bash formal/kani.sh ${1:-}"
fi

# Persist across disposable linux-full containers without changing rustup defaults.
export KANI_HOME=${CARGO_HOME:-$HOME/.cargo}/kani-$version
export PATH="$KANI_HOME/bin:$PATH"
if [[ ${1:-} == --setup && ! -x $KANI_HOME/bin/cargo-kani ]]; then
    cargo install kani-verifier --version "=$version" --locked --root "$KANI_HOME"
fi
export RUSTUP_HOME="$KANI_HOME/rustup" RUSTUP_TOOLCHAIN="$toolchain"
if [[ ${1:-} == --setup ]]; then
    if ! rustup toolchain list | grep -q "^$toolchain-"; then
        rustup toolchain install "$toolchain" --profile minimal --no-self-update
    fi
    cargo kani setup --use-local-bundle "$bundle" --use-local-toolchain "$(rustc --print sysroot)"
elif [[ ! -x $KANI_HOME/kani-$version/bin/kani-driver ]]; then
    echo 'Run just setup-kani first.' >&2
    exit 1
fi
cargo kani --version
if [[ ${1:-} != --setup ]]; then
    python3 formal/kani.py
fi
