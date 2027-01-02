#!/bin/sh
# Copyright 2026-2027 Ethan Wu
# SPDX-License-Identifier: Apache-2.0
#
# Set CONSORTIUM_CARGO to this file so that `csti build` compiles the i.MX 95
# `hil/ipc-rpmsg` firmware with its rings and buffers in TCM. See tcm_rpmsg.py.
set -eu
module="${CSTI_OUT_DIR:-}/consortium.gen.rs"
if [ -f "${module}" ] && grep -q 'da: 2281832448usize' "${module}"; then
  python3 "$(dirname "$0")/tcm_rpmsg.py" source "${module}"
  echo "moved the RPMsg windows to TCM in ${module}" >&2
fi
exec "$(rustup which cargo)" "$@"
