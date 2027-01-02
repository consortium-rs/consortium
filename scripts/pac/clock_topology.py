#!/usr/bin/env python3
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

"""Extract M5 clock edges from pinned Linux clock drivers.

Run with a Linux checkout to refresh the input consumed by annotate_chips.py.
STM32 flexgen selectors themselves are firmware-owned; only the verified
consumer-to-parent edge is recorded.
"""

import argparse
import json
import re
from pathlib import Path

CATALOG = Path(__file__).with_suffix(".json")


def stm32mp2(linux, die):
    driver = (linux / f"drivers/clk/stm32/clk-{die}.c").read_text()
    bindings = (linux / f"include/dt-bindings/clock/st,{die}-rcc.h").read_text()
    ids = {
        node: int(value)
        for node, value in re.findall(
            r"^#define\s+(\w+)\s+(\d+)\s*$", bindings, re.MULTILINE
        )
    }
    roots = {}
    for name, parent in re.findall(
        r'CLK_HW_INIT_INDEX\("(ck_ker_\w+)",\s*(\w+),', driver
    ):
        if name.upper() not in ids:
            continue
        index = None
        if match := re.fullmatch(r"FLEXGEN_(\d+)", parent):
            index = int(match[1])
            parent = f"CK_{parent}"
            if parent not in ids:
                raise ValueError(f"missing {parent} in {die} clock bindings")
        roots[name.removeprefix("ck_ker_").upper()] = {
            "name": parent.lower(),
            "index": index,
        }
    if not roots:
        raise ValueError(f"no {die} kernel clock edges found")

    # RM0506 (MP21) and RM0457 (MP23/25), peripheral kernel clock
    # distribution. Shared register names are expanded by annotate_chips.
    def node_name(symbol):
        if symbol.startswith("FLEXGEN_"):
            return f"ck_flexgen_{int(symbol.split('_')[-1]):02}"
        return symbol.lower()

    for name, array in re.findall(
        r'CLK_HW_INIT_PARENTS_DATA\("ck_ker_(adc\w+|dts)",\s*(\w+),', driver
    ):
        body = re.search(rf"\b{array}\[\] = \{{(.*?)\}};", driver, re.DOTALL)[1]
        roots[name.upper()] = {
            "name": f"ck_ker_{name}",
            "index": None,
            "sources": [
                node_name(parent) for parent in re.findall(r"\.index = (\w+)", body)
            ],
        }

    for name, parent in re.findall(
        r'CLK_HW_INIT_INDEX\("ck_icn_[pm]_(\w+)",\s*(ICN_LS_MCU|ICN_APB[1-4]),',
        driver,
    ):
        roots.setdefault(name.upper(), {"name": parent.lower(), "index": None})
    nodes = sorted(
        name.lower().removesuffix("_ck")
        for name in ids
        if re.fullmatch(r"(PLL\d+|HSE|HSI|MSI|LSE|LSI)_CK", name)
    )
    return {"roots": roots, "nodes": nodes}


def imx93(linux, mcux):
    driver = (linux / "drivers/clk/imx/clk-imx93.c").read_text()
    selectors = re.search(r"enum clk_sel\s*\{(.*?)\};", driver, re.DOTALL)[1]
    names = re.findall(r"(\w+_SEL),", selectors)
    parents = re.search(
        r"parent_names\[MAX_SEL\]\[4\]\s*=\s*\{(.*?)\};", driver, re.DOTALL
    )[1]
    rows = [
        re.findall(r'"([^"]+)"', row) for row in re.findall(r"\{([^}]+)\}", parents)
    ]
    if len(rows) != len(names):
        raise ValueError("i.MX93 root selectors and parent lists differ")
    selectors = dict(zip(names, rows))
    vendor = {
        name.upper(): int(index)
        for name, index in re.findall(
            r"kCLOCK_Root_(\w+)\s*=\s*(\d+)", mcux.read_text()
        )
    }
    roots = {}
    for name, offset, selector in re.findall(
        r'\{\s*IMX93_CLK_\w+,\s*"([^"]+)",\s*(0x[\da-f]+),\s*(\w+_SEL)', driver
    ):
        index, remainder = divmod(int(offset, 16), 0x80)
        if remainder:
            raise ValueError(f"unaligned i.MX93 root {name}: {offset}")
        vendor_name = name.removesuffix("_root").replace("_", "").upper()
        if vendor_name in vendor and vendor[vendor_name] != index:
            raise ValueError(f"Linux and MCUX disagree on the root index of {name}")
        roots[name] = {"name": name, "index": index, "sources": selectors[selector]}
    gates = {}
    for gate, root in re.findall(
        r'\{\s*IMX93_CLK_\w+_GATE,\s*"([^"]+)",\s*"([^"]+)",\s*0x[\da-f]+', driver
    ):
        if root in roots:
            gates[gate.upper()] = roots[root]
    if not gates:
        raise ValueError("no i.MX93 clock edges found")
    nodes = sorted(
        roots.keys() | {name for row in rows for name in row} | {"sys_pll", "arm_pll"}
    )
    return {"roots": gates, "nodes": nodes}


def extract(linux, mcux):
    return {
        "stm32mp21": stm32mp2(linux, "stm32mp21"),
        "stm32mp25": stm32mp2(linux, "stm32mp25"),
        "mimx93": imx93(linux, mcux),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("linux", type=Path)
    parser.add_argument(
        "--mcux", type=Path, default=Path("data/clock/mimx93/fsl_clock.h")
    )
    args = parser.parse_args()
    CATALOG.write_text(
        json.dumps(extract(args.linux, args.mcux), sort_keys=True, indent=2) + "\n"
    )


if __name__ == "__main__":
    main()
