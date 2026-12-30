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
    def test_header_routes(self):
        # Physical connector positions in the hardware runbook. The DK
        # needs an external CAN transceiver, while P12 uses onboard CAN2.
        for board, uart, can, pins in [
            (
                "imx93",
                "lpuart3",
                "can2",
                {
                    8: "GPIO_IO14",
                    10: "GPIO_IO15",
                    11: "GPIO_IO17",
                    36: "GPIO_IO16",
                    22: "GPIO_IO25",
                    13: "GPIO_IO27",
                },
            ),
            (
                "stm32mp25",
                "usart6",
                "fdcan3",
                {8: "PF13", 10: "PF14", 11: "PG5", 36: "PF15", 12: "PD2", 38: "PD1"},
            ),
        ]:
            root = ROOT / "examples" / board
            for suite in (
                "ipc-uart",
                "ipc-can",
                "ipc-wired",
                "hil/ipc-uart",
                "hil/ipc-can",
                "hil/ipc-can-fd",
                "hil/uart",
            ):
                with self.subTest(board=board, suite=suite):
                    devices = tomllib.loads(
                        (root / suite / "Consortium.toml").read_text()
                    )["peripheral"]
                    if "uart" in suite or suite == "ipc-wired":
                        # A pin is a pad name, or a table that adds settings to one.
                        route = {
                            name: pin["pad"] if isinstance(pin, dict) else pin
                            for name, pin in devices[uart]["pin"].items()
                        }
                        self.assertEqual(
                            (route["tx"], route["rx"]), (pins[8], pins[10])
                        )
                        if suite == "hil/uart":
                            suffix = "_b" if board == "imx93" else ""
                            self.assertEqual(
                                (route["rts" + suffix], route["cts" + suffix]),
                                (pins[11], pins[36]),
                            )
                    if "can" in suite or suite == "ipc-wired":
                        tx, rx = (22, 13) if board == "imx93" else (12, 38)
                        self.assertEqual(
                            devices[can]["pin"], {"tx": pins[tx], "rx": pins[rx]}
                        )

    def test_frdm_pmics_stay_off_the_probe_bus(self):
        for suite in ("dma", "platform"):
            path = ROOT / "examples/imx93/hil" / suite / "Consortium.toml"
            manifest = tomllib.loads(path.read_text())
            self.assertNotIn("lpi2c2", manifest["peripheral"])
            self.assertNotIn("lpi2c2", manifest["clock"])
            self.assertNotIn("pin", manifest["peripheral"]["lpi2c4"])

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
                    uid={"D3", "D3I"},
                )
            else:
                if board == "imx93":
                    suites["fault"] = ids("F", 4)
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
            if board == "imx93":
                ipc["ipc-rpmsg-trace"] = "trace"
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
                    if suite == "fault":
                        # The core stops in the fault handler, so no IPC stages.
                        self.assertCountEqual([r[0] for r in rows], suites[suite])
                        continue
                    self.assertCountEqual(
                        [r[0] for r in rows], baseline | suites[suite]
                    )
                    self.assertEqual(
                        [r[0] for r in rows if r[1] != "yes"], ["A6", "A8"]
                    )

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
