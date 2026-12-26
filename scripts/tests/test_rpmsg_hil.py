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

import importlib.util
import os
import subprocess
import tomllib
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

HIL = Path(__file__).resolve().parents[1] / "hil/rpmsg"
spec = importlib.util.spec_from_file_location("prepare", HIL / "prepare.py")
profiles = importlib.util.module_from_spec(spec)
spec.loader.exec_module(profiles)


class RpmsgHil(unittest.TestCase):
    def test_profiles(self):
        with TemporaryDirectory() as tmp:
            for board, (core, _) in profiles.BOARDS.items():
                for mode in ["pair", "tty", "openamp", "memory", "debug"]:
                    path = profiles.prepare(board, mode, 2, output=Path(tmp))
                    manifest = tomllib.loads(path.read_text())
                    self.assertEqual("linux" in manifest["endpoints"], mode != "tty")
                    self.assertEqual(core in manifest["endpoints"], mode != "openamp")
                    channels = manifest["ipc"]["channel"]
                    self.assertEqual(
                        len(channels), 2 if mode in ("pair", "debug") else 1
                    )
                    if mode != "memory":
                        self.assertEqual(manifest["remoteproc"][core]["index"], 2)
                    for side in manifest["endpoints"].values():
                        cargo = tomllib.loads(
                            (path.parent / side / "Cargo.toml").read_text()
                        )
                        if "target" in cargo:
                            cargo = next(iter(cargo["target"].values()))
                        deps = cargo["dependencies"]
                        features = deps[f"consortium-runtime-{Path(side).name}"][
                            "features"
                        ]
                        self.assertEqual("dbg-rpmsg" in features, mode == "debug")
                        self.assertEqual(
                            "consortium-ipc-rpmsg" in deps, mode != "memory"
                        )

    def test_restart_grading(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for d in ["app", "firmware", "lib"]:
                (root / d).mkdir()
            (root / "sys").mkdir()
            (root / "sys/state").write_text("offline")
            (root / "firmware/cm33.elf").write_bytes(b"test")

            def executable(path, code):
                path.write_text("#!/bin/sh\n" + code + "\n")
                path.chmod(0o755)

            executable(
                root / "cat",
                'case "$(/bin/cat "$1")" in start) echo running;; *) echo offline;; esac',
            )
            executable(root / "app/test", 'echo "probe $1"; exit "${FAIL:-0}"')
            executable(root / "timeout", 'shift; exec "$@"')
            executable(root / "sha256sum", "exit 0")
            env = dict(
                os.environ,
                PATH=f"{tmp}:/usr/bin:/bin",
                FW="cm33",
                FW_NAME="test.elf",
                DIST=tmp,
                BOARD="imx93",
                APP="test",
                FIRMWARE_DIR=str(root / "lib"),
                RPROC=str(root / "sys"),
                LOG=str(root / "log"),
                DURATION="1",
                RESTARTS="10",
                FAIL="0",
            )
            cmd = ["sh", str(HIL / "run.sh"), "pair"]
            result = subprocess.run(cmd, check=False, env=env)
            self.assertEqual(result.returncode, 0, (root / "log").read_text()[-600:])
            log = (root / "log").read_text()
            self.assertEqual(log.count("probe 0"), 20)
            self.assertIn("R4 firmware 10", log)
            self.assertIn("R4 app 10", log)
            self.assertNotEqual(
                subprocess.run(cmd, check=False, env=dict(env, FAIL="1")).returncode, 0
            )
