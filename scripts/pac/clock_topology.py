#!/usr/bin/env python3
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
