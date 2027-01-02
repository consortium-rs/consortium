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

import importlib.util
import os
import struct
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
    def test_sram_layout_fills_sram2_without_overlap(self):
        with TemporaryDirectory() as tmp:
            for mode, start in (("timing", 0x0A060000), ("memory-timing", 0x0A068000)):
                path = profiles.prepare("stm32mp25", mode, output=Path(tmp), sram=True)
                manifest = tomllib.loads(path.read_text())
                core = manifest["remoteproc"]["cm33"]
                end = start
                for window in (core["vector"], core["flash"], core["ram"]):
                    self.assertEqual(window["origin"], end)
                    end += window["length"]
                self.assertEqual(end, 0x0A080000)
            memory = manifest["ipc"]["channel"][0]["config"]["memory"]
            self.assertLessEqual(memory["base"] + memory["length"], 0x68000)
            for board, mode in (("imx93", "pair"), ("stm32mp25", "memory")):
                with self.assertRaises(ValueError):
                    profiles.prepare(board, mode, output=Path(tmp), sram=True)

    def test_profiles(self):
        with TemporaryDirectory() as tmp:
            for board, (core, _) in profiles.BOARDS.items():
                for mode in [
                    "pair",
                    "tty",
                    "openamp",
                    "memory",
                    "debug",
                    "c-linux",
                    "c-firmware",
                ]:
                    path = profiles.prepare(board, mode, 2, output=Path(tmp))
                    manifest = tomllib.loads(path.read_text())
                    self.assertEqual(
                        "linux" in manifest["endpoints"], mode not in ("tty", "c-linux")
                    )
                    self.assertEqual(
                        core in manifest["endpoints"],
                        mode not in ("openamp", "c-firmware"),
                    )
                    channels = manifest["ipc"]["channel"]
                    self.assertEqual(
                        len(channels), 2 if mode in ("pair", "debug") else 1
                    )
                    if mode != "memory":
                        self.assertEqual(manifest["remoteproc"][core]["index"], 2)
                    if board == "imx95":
                        self.assertEqual(
                            manifest["profile"]["devkit"], "imx95-15x15-frdm-rpmsg"
                        )
                        m7 = manifest["remoteproc"]["cm7"]
                        for key, origin in [
                            ("vector", 0),
                            ("flash", 0x1000),
                            ("ram", 0x20000000),
                        ]:
                            self.assertEqual(m7[key]["origin"], origin)
                            self.assertFalse(m7[key]["reserve"])
                    if mode.startswith("c-"):
                        channel = channels[0]
                        self.assertEqual(
                            channel["config"], {"address": 256, "service": "rpmsg-raw"}
                        )
                        self.assertEqual(channel["mtu"], 8)
                        self.assertEqual(channel["secondary"], core)
                        self.assertEqual(channel["doorbell"], profiles.BOARDS[board][1])
                        self.assertTrue(
                            channel["party"]["linux" if mode == "c-linux" else core][
                                "foreign"
                            ]
                        )
                    source = profiles.prepare(board, mode)
                    self.assertTrue(
                        source.is_relative_to(profiles.ROOT / "examples" / board)
                    )
                    original = tomllib.loads(source.read_text())
                    self.assertEqual(channels, original["ipc"]["channel"])
                    self.assertEqual(
                        (path.parent / manifest["profile"]["shared"]).resolve(),
                        (source.parent / original["profile"]["shared"]).resolve(),
                    )
                    for party, side in manifest["endpoints"].items():
                        endpoint = (path.parent / side).resolve()
                        self.assertEqual(
                            endpoint, source.parent / original["endpoints"][party]
                        )
                        cargo = tomllib.loads((endpoint / "Cargo.toml").read_text())
                        build = endpoint / cargo["package"]["build"]
                        self.assertTrue(build.is_file())
                        if endpoint.name == "mcu":
                            self.assertIn("link::firmware()", build.read_text())
                            self.assertIn(
                                "-Tlink.x",
                                (profiles.ROOT / "examples/shared/link.rs").read_text(),
                            )
                        self.assertTrue((endpoint / cargo["bin"][0]["path"]).is_file())
                        deps = cargo["dependencies"]
                        features = deps[f"consortium-runtime-{endpoint.name}"].get(
                            "features", []
                        )
                        self.assertEqual("dbg-rpmsg" in features, mode == "debug")
                        self.assertEqual(
                            "consortium-ipc-rpmsg" in deps, mode != "memory"
                        )

    def test_imx95_evk_keeps_ddr_defaults(self):
        with TemporaryDirectory() as tmp:
            path = profiles.prepare("imx95", "c-linux", 1, "imx95-19x19-evk", Path(tmp))
            manifest = tomllib.loads(path.read_text())
            self.assertEqual(manifest["remoteproc"]["cm7"], {"index": 1})

    def test_restart_grading(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for d in ["app", "firmware", "lib"]:
                (root / d).mkdir()
            (root / "sys").mkdir()
            (root / "sys/state").write_text("offline")
            # An empty program header table loads nothing into the secure RAM.
            (root / "firmware/cm33.elf").write_bytes(bytes(64))

            def executable(path, code):
                path.write_text("#!/bin/sh\n" + code + "\n")
                path.chmod(0o755)

            executable(
                root / "cat",
                'case "$1" in */state) case "$(/bin/cat "$1")" in start) echo running;; *) echo offline;; esac;; *) /bin/cat "$1";; esac',
            )
            executable(root / "app/test", 'echo "probe $1"; exit "${FAIL:-0}"')
            executable(root / "timeout", 'shift; exec "$@"')
            executable(root / "sha256sum", "exit 0")
            executable(root / "sleep", 'echo "settle $1"')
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
                MEMDUMP=str(root / "memdump"),
                DURATION="1",
                RESTARTS="10",
                FAIL="0",
            )
            # Linux can read the open code. Anything else ends in SIGBUS.
            executable(
                root / "memdump",
                '[ "$1" = 0x201e2000 ] || exit "${READ:-135}"; printf 1234',
            )
            cmd = ["sh", str(HIL / "run.sh"), "pair"]
            result = subprocess.run(cmd, check=False, env=env)
            self.assertEqual(result.returncode, 0, (root / "log").read_text()[-600:])
            log = (root / "log").read_text()
            self.assertEqual(log.count("probe 0"), 20)
            self.assertIn("R4 firmware 10", log)
            # The i.MX 93 M33 still runs briefly after each reported stop.
            self.assertEqual(log.count("settle 1"), 10)
            self.assertIn("R4 app 10", log)
            self.assertNotEqual(
                subprocess.run(cmd, check=False, env=dict(env, FAIL="1")).returncode, 0
            )

            # The debug log keeps a sample of repeated lines, and every other line.
            executable(
                root / "app/test",
                """i=0
while [ "$i" -lt 50 ]; do
  i=$((i+1)); echo "HIL RPMsg echo 495"; printf 'debug records lost \\033[3mcount\\033[0m\\033[2m=\\033[0m2\\n' >&2
done
[ -z "${HIL_PANIC:-}" ] || echo "HIL RPMsg panic"
echo "R2 PASS"
exit "${FAIL:-0}\"""",
            )
            debug = ["sh", str(HIL / "run.sh"), "debug"]
            (root / "log").unlink()
            subprocess.run(debug, check=True, env=dict(env, PANIC_TEST="1"))
            log = (root / "log").read_text()
            # One without the console, one timed, 20 restarts and the panic.
            self.assertEqual(log.count("R2 PASS"), 23)
            self.assertEqual(log.count("HIL RPMsg echo"), 23 * 20)
            self.assertEqual(
                log.count("50 echo lines, 100 records lost in 50 reports"), 23
            )
            self.assertEqual(log.count("HIL RPMsg panic"), 1)
            self.assertIn("RPMsg decode PASS", log)
            bad = subprocess.run(debug, check=False, env=dict(env, FAIL="3"))
            self.assertEqual(bad.returncode, 3)

            # Two boards expose the same service. Select only this remoteproc.
            for directory in ("class", "dev", "other"):
                (root / directory).mkdir()
            for owner, name in [("sys", "rpmsg7"), ("other", "rpmsg1")]:
                node = root / owner / name
                node.mkdir()
                (node / "name").write_text("rpmsg-raw")
                (node / "dst").write_text("256")
                (root / "class" / name).symlink_to(node)
                (root / "dev" / name).touch()
            env.update(RPMSG_CLASS=str(root / "class"), RPMSG_DEV=str(root / "dev"))
            for mode, app, stage, arg in [
                ("c-linux", "rpmsg-counter-c", "R7", str(root / "dev/rpmsg7")),
                ("c-firmware", "rpmsg-counter-app", "R8", ""),
            ]:
                cmd[-1] = mode
                executable(
                    root / "app" / app,
                    f'''[ "$1" = "{arg}" ] || exit 1
echo sequence=0 value=0 result=1
echo sequence=4660 value=305463295 result=305463296
echo sequence=65535 value=4294967295 result=$FAIL''',
                )
                subprocess.run(cmd, check=True, env=env)
                self.assertIn(f"{stage} PASS", (root / "log").read_text())
                bad = subprocess.run(cmd, check=False, env=dict(env, FAIL="1"))
                self.assertNotEqual(bad.returncode, 0)

            # The C firmware has its own secure stage, so its run grades the access.
            (root / "log").unlink()
            subprocess.run(cmd, check=True, env=dict(env, RESTART="1"))
            log = (root / "log").read_text()
            self.assertIn("HIL L1 PASS", log)
            self.assertIn("R8 PASS c-firmware after a restart", log)
            self.assertIn("HIL L2 PASS", log)
            (root / "log").unlink()
            bad = subprocess.run(cmd, check=False, env=dict(env, READ="0"))
            self.assertNotEqual(bad.returncode, 0)
            self.assertIn("HIL L1 FAIL", (root / "log").read_text())

            # An image that loads into the secure RAM must not be started.
            image = bytearray(84)
            struct.pack_into("<I", image, 28, 52)
            struct.pack_into("<H", image, 44, 1)
            struct.pack_into("<8I", image, 52, 1, 0, 0, 0x20000000, 0, 64, 6, 4)
            (root / "firmware/cm33.elf").write_bytes(image)
            (root / "sys/state").write_text("offline")
            bad = subprocess.run(
                cmd, check=False, env=env, text=True, capture_output=True
            )
            self.assertEqual(bad.returncode, 1)
            self.assertIn("could crash Linux", bad.stderr)
            self.assertEqual((root / "sys/state").read_text(), "offline")
