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

"""Select a family project, staging only board overrides for csti."""

import argparse
import json
import os
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
BOARDS = {
    "stm32mp25": ("cm33", "ipcc1"),
    "imx93": ("cm33", "mu1"),
    "imx95": ("cm7", "mu7"),
}
PROJECTS = {
    "pair": "hil/ipc-rpmsg",
    "memory": "hil/ipc-memory",
    # i.MX 93 only: `pair` with the controller logging to a memory ring.
    "trace": "hil/ipc-rpmsg-trace",
    "openamp": "ipc-rpmsg-openamp",
    "tty": "ipc-rpmsg-tty",
    "debug": "ipc-rpmsg-debug",
    # Measurements for the STM32MP25 DK only.
    "timing": "ipc-rpmsg-timing",
    "memory-timing": "ipc-memory-timing",
    "c-linux": "ipc-rpmsg-c-linux",
    "c-firmware": "ipc-rpmsg-c-firmware",
}

# STM32MP25 SRAM2 at its instruction-fetch alias, 128 KiB. ST's trees reserve it for
# the M33 and list it in the remoteproc's memory-region.
SRAM = """vector = { origin = 0x0A060000, length = 0x1000, reserve = false }
flash = { origin = 0x0A061000, length = 0x13000, reserve = false }
ram = { origin = 0x0A074000, length = 0xC000, reserve = false }
"""
# The first 32 KiB hold the debug ring and the memory transport's window.
SRAM_MEMORY = """vector = { origin = 0x0A068000, length = 0x1000, reserve = false }
flash = { origin = 0x0A069000, length = 0xF000, reserve = false }
ram = { origin = 0x0A078000, length = 0x8000, reserve = false }
"""


def prepare(board, mode, index=0, devkit=None, output=None, sram=False):
    core, _ = BOARDS[board]
    project = ROOT / "examples" / board / PROJECTS[mode]
    source = project / "Consortium.toml"
    text = source.read_text()
    base = tomllib.loads(text)
    profile = base["profile"]
    if sram and (board != "stm32mp25" or mode == "memory"):
        raise ValueError("--sram needs an STM32MP25 RPMsg mode or memory-timing")
    if not sram and not index and (devkit is None or devkit == base["board"]["devkit"]):
        return source

    dest = (output or ROOT / "target/rpmsg-hil") / board / (mode + "-sram" * sram)
    dest.mkdir(parents=True, exist_ok=True)

    # Keep the original endpoint workspaces, Cargo.lock and build scripts.
    def set_value(key, value):
        nonlocal text
        pattern = rf"^{re.escape(key)}\s*=.*$"
        text, count = re.subn(
            pattern, lambda _: f"{key} = {json.dumps(value)}", text, flags=re.MULTILINE
        )
        if count != 1:
            raise ValueError(f"expected one {key} in {source}")

    for key, path in {"shared": profile["shared"], **base["endpoints"]}.items():
        set_value(key, os.path.relpath(project / path, dest.resolve()))
    if not mode.startswith("memory"):
        set_value("index", index)
    if sram and mode == "memory-timing":
        text += f"\n[remoteproc.{core}]\n{SRAM_MEMORY}"
    elif sram:
        text = text.replace(f"[remoteproc.{core}]\n", f"[remoteproc.{core}]\n{SRAM}")
    if devkit is not None:
        set_value("devkit", devkit)
        if board == "imx95" and devkit not in (
            base["board"]["devkit"],
            "imx95-15x15-frdm",
        ):
            # The EVK loader permits DDR. Only FRDM needs the TCM overrides.
            text = re.sub(r"^(vector|flash|ram)\s*=.*\n", "", text, flags=re.MULTILINE)
            if mode == "memory":
                text = text.replace(f"[remoteproc.{core}]\n", "")
    path = dest / source.name
    path.write_text(text)
    return path


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("board", choices=BOARDS)
    parser.add_argument("mode", choices=PROJECTS)
    parser.add_argument("--index", type=int, default=0)
    parser.add_argument("--devkit")
    parser.add_argument("--sram", action="store_true", help="run the M33 from SRAM2")
    print(prepare(**vars(parser.parse_args())))
