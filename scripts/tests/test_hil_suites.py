# SPDX-License-Identifier: Apache-2.0

import os
import subprocess
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUNNER = ROOT / "scripts/hil/run.sh"


def stages(board, suite, restart=False):
    return subprocess.run(
        ["sh", RUNNER, board, suite, "--stages"],
        env={**os.environ, "RPMSG_HIL": "", "RESTART": str(int(restart))},
        check=False,
        text=True,
        capture_output=True,
    )


def ids(prefix, count):
    return {f"{prefix}{i}" for i in range(1, count + 1)}


class HilSuites(unittest.TestCase):
    def test_stage_contracts(self):
        baseline = ids("A", 12) | ids("M", 8)
        for board, platform in [("imx93", 6), ("imx95", 4), ("stm32mp25", 5)]:
            suites = {
                "bringup": set(),
                "dma": {"HWCHK-DMA"},
                "platform": ids("P", platform) | {"R1"},
            }
            if board == "imx95":
                suites.update(
                    refusal=ids("P", 5) | {"R1"},
                    hmi=ids("H", 5),
                    tee=ids("T", 5),
                    scmi=ids("S", 2),
                )
            else:
                suites.update(
                    uart={"E11"},
                    scatter={"E14"},
                    can={"E15"},
                    timer={"E16"},
                    runtime={"D1", "D2", "D4", "R1"},
                )
                for suite in ("ipc-uart", "ipc-can", "ipc-can-fd"):
                    suites[suite] = ids("W", 9)
                if board == "stm32mp25":
                    suites["serial-buses"] = {"E12", "E13"}

            root = ROOT / "examples" / board / "hil"
            ipc = {"ipc-rpmsg": "pair", "ipc-memory": "memory"}
            projects = {p.parent.name for p in root.glob("*/Consortium.toml")}
            self.assertEqual(projects, suites.keys() | ipc.keys())
            for suite in projects:
                with self.subTest(board=board, suite=suite):
                    cargo = root / suite / "app/Cargo.toml"
                    self.assertEqual(
                        tomllib.loads(cargo.read_text())["package"]["name"],
                        f"hil-{board}-{suite}-app",
                    )
                    result = stages(board, suite)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    if suite in ipc:
                        self.assertEqual(result.stdout.strip(), f"rpmsg/{ipc[suite]}")
                        continue
                    rows = [line.split() for line in result.stdout.splitlines()]
                    self.assertCountEqual(
                        [r[0] for r in rows], baseline | suites[suite]
                    )
                    self.assertEqual([r[0] for r in rows if r[1] != "yes"], ["A6"])

    def test_restart_and_invalid_pairs(self):
        self.assertIn("P7 yes", stages("imx93", "platform", True).stdout)
        self.assertNotIn("P7 yes", stages("imx95", "platform", True).stdout)
        for board, suite in [
            ("imx93", "tee"),
            ("imx95", "runtime"),
            ("imx95", "ipc-can-fd"),
            ("imx93", "dist-bringup"),
            ("unknown", "bringup"),
            ("stm32mp25", ""),
        ]:
            self.assertEqual(stages(board, suite).returncode, 2)
