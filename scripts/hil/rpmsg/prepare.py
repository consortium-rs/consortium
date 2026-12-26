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
    "openamp": "ipc-rpmsg-openamp",
    "tty": "ipc-rpmsg-tty",
    "debug": "ipc-rpmsg-debug",
    "c-linux": "ipc-rpmsg-c-linux",
    "c-firmware": "ipc-rpmsg-c-firmware",
}


def prepare(board, mode, index=0, devkit=None, output=None):
    core, _ = BOARDS[board]
    project = ROOT / "examples" / board / PROJECTS[mode]
    source = project / "Consortium.toml"
    text = source.read_text()
    base = tomllib.loads(text)
    profile = base["profile"]
    if not index and (devkit is None or devkit == profile["devkit"]):
        return source

    dest = (output or ROOT / "target/rpmsg-hil") / board / mode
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
    if mode != "memory":
        set_value("index", index)
    if devkit is not None:
        set_value("devkit", devkit)
        if board == "imx95" and devkit not in (profile["devkit"], "imx95-15x15-frdm"):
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
    print(prepare(**vars(parser.parse_args())))
