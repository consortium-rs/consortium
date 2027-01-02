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

"""The i.MX 937/95/952 System Manager's resource names, joined to the CM7 chip dumps.

A System Manager configuration (`imx-sm` `configs/*.cfg`) grants a logical
machine its resources by name (`LPUART3`, `CAN_FD1`, `MU7_B`, `EDMA2_CH2_3`,
`PIN_GPIO_IO14`). Those names are defined in `devices/<SoC>/configtool/*.cfg`,
each with the memory block checker (MBC) slot it occupies, but they do not
always match the chip dump's singleton names (`CAN1`, `MU7_MUB`, `EDMA5_2`).

The join is by address. For every MBC memory (`MBC_W0=0.n` is slot `n` of
memory 0 of MBC `W0`), the resources whose names equal a dump peripheral's
calibrate the memory's base and slot size; every disagreement fails the run.
Each dump peripheral, and each synthesized eDMA channel, is then the resource
whose slot holds its base address. Pins are `PIN_<pad>` from `dev_sm_pin.h`,
and memory names come from the `begin`/`end` ranges the shipped
configurations grant.

Writes `crates/consortium-data/database/platform/<family>-sm.json`.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

from gen_peripherals import IMX9_DMA_CHANNELS

REPO = Path(__file__).resolve().parents[2]
SM = REPO / "submodules" / "imx-sm"
DATABASE = REPO / "crates" / "consortium-data" / "database"

#: Chip family -> imx-sm device directory.
FAMILIES = {"mimx937": "MIMX937", "mimx95": "MIMX95", "mimx952": "MIMX952"}

#: Dump peripherals whose resource name differs and that a memory needs as an
#: anchor: on i.MX 937 and 952 no resource of the wake-up MBC's second memory (`W1`) is
#: named like a dump peripheral. NXP's eDMA5 instance n is the System Manager's
#: `EDMA<n>`; its management page is the controller's base and its `_MP` slot.
SEEDS = {"EDMA5_2": "EDMA2_MP", "EDMA5_3": "EDMA3_MP"}

#: Channel register stride per eDMA class, as `consortium-hal-imx9`'s `dma.rs`
#: computes channel pages (`0x1_0000 + channel * stride` from the controller).
DMA_STRIDE = {"Dma3": 0x1_0000, "Dma4": 0x1000, "Dma5": 0x8000}

RESOURCE = re.compile(r"^([A-Z][A-Z0-9_]*):\s*(.*)$")
MBC = re.compile(r"MBC_([A-Z]\d+)=(\d+)\.(\d+)(?:-(\d+))?")
PIN = re.compile(r"#define\s+DEV_SM_PIN_([A-Z0-9_]+)\s+\d+U")
MEMORY_LINE = re.compile(r"^([A-Z][A-Z0-9_]*)\s+(.*\bbegin=.*)$")
SOC = re.compile(r"^MAKE\s+.*\bsoc=(\w+)")


def logical_lines(path: Path) -> list[str]:
    """The file's lines with comments dropped and `\\` continuations joined."""
    out: list[str] = []
    pending = ""
    for raw in path.read_text().splitlines():
        line = raw.split("#", 1)[0].rstrip()
        if line.endswith("\\"):
            pending += line[:-1] + " "
            continue
        line = (pending + line).strip()
        pending = ""
        if line:
            out.append(line)
    return out


def resources(device: str) -> dict[str, list[tuple[str, int, int, int]]]:
    """Resource name -> its MBC slots, as (mbc, memory, first, last)."""
    found: dict[str, list[tuple[str, int, int, int]]] = {}
    for path in sorted((SM / "devices" / device / "configtool").glob("*.cfg")):
        for line in logical_lines(path):
            match = RESOURCE.match(line)
            if not match:
                continue
            name, attrs = match.groups()
            slots = [
                (mbc, int(memory), int(first), int(last or first))
                for mbc, memory, first, last in MBC.findall(attrs)
            ]
            found.setdefault(name, []).extend(slots)
    return found


def ele_anchors(device: str) -> dict[str, int]:
    """Two adjacent AON slots documented by SM, absent from the i.MX 95 M7 headers."""
    root = SM / "devices" / device
    headers = {
        "MIMX95": ("MIMX95_FSB.h", "MIMX95_MU.h"),
        "MIMX937": ("periph/PERI_FSB.h", "fsl_device_registers.h"),
        "MIMX952": ("periph/PERI_FSB.h", "fsl_device_registers.h"),
    }
    anchors = {}
    for name, header in zip(("FSB", "MU_ELE0"), headers[device], strict=True):
        path = root / header
        match = re.search(
            rf"^#define\s+{name}_BASE\s+\((0x[\da-fA-F]+)[uU]?\)",
            path.read_text(),
            re.MULTILINE,
        )
        if not match:
            raise ValueError(f"{path}: missing {name}_BASE")
        anchors[name] = int(match[1], 16)
    return anchors


def calibrate(
    defined: dict[str, list[tuple[str, int, int, int]]], bases: dict[str, int]
) -> dict[tuple[str, int], tuple[int, int]]:
    """(mbc, memory) -> (base, slot size), from the resources named like a dump peripheral."""
    anchors: dict[tuple[str, int], set[tuple[int, int]]] = {}
    seeded = {
        resource: bases[peripheral]
        for peripheral, resource in SEEDS.items()
        if peripheral in bases
    }
    for name, slots in defined.items():
        address = bases.get(name, seeded.get(name))
        if address is None:
            continue
        # A resource spanning several memories anchors only its first slot.
        mbc, memory, first, _ = slots[0] if slots else (None, 0, 0, 0)
        if mbc is not None:
            anchors.setdefault((mbc, memory), set()).add((first, address))
    memories: dict[tuple[str, int], tuple[int, int]] = {}
    for key, points in anchors.items():
        ordered = sorted(points)
        if len(ordered) < 2:
            continue
        (s0, a0), (s1, a1) = ordered[0], ordered[-1]
        size, rest = divmod(a1 - a0, s1 - s0) if s1 != s0 else (0, 1)
        if rest or size <= 0 or size & (size - 1):
            sys.exit(f"MBC {key}: anchors {ordered} give no power-of-two slot size")
        base = a0 - s0 * size
        bad = [(s, a) for s, a in ordered if base + s * size != a]
        if bad:
            sys.exit(f"MBC {key}: base {base:#x}, size {size:#x} disagree with {bad}")
        memories[key] = (base, size)
    return memories


def windows(
    defined: dict[str, list[tuple[str, int, int, int]]],
    memories: dict[tuple[str, int], tuple[int, int]],
) -> list[tuple[int, int, str]]:
    """Every resource's address ranges, as (start, end, name), on calibrated memories."""
    out = []
    for name, slots in defined.items():
        for mbc, memory, first, last in slots:
            if (mbc, memory) in memories:
                base, size = memories[(mbc, memory)]
                out.append((base + first * size, base + (last + 1) * size, name))
    return out


def ele_mailboxes(device: str) -> dict[str, int]:
    """Recover the ELE windows from the SM slot table, using MCUX singleton names."""
    defined = resources(device)
    ranges = windows(defined, calibrate(defined, ele_anchors(device)))
    return {
        f"ELE_MU{match[1]}_MUA": start
        for start, _, name in ranges
        if (match := re.fullmatch(r"MU_ELE(\d+)", name))
    }


def holder(
    ranges: list[tuple[int, int, str]], address: int, start_only: bool = False
) -> str | None:
    """The one resource whose slot holds `address`. Aliases of one slot
    (`SYSCTR_RD` and `SYSCTR_RD_STOP`) name no single resource, so none. With
    `start_only`, the address must open the resource's window: a block inside a
    many-slot resource (an ISP sub-block in `ISP_CPU`) is not that resource's
    peripheral, only part of it."""
    names = {
        name
        for start, end, name in ranges
        if (address == start if start_only else start <= address < end)
    }
    return names.pop() if len(names) == 1 else None


def size_of(text: str) -> int:
    units = {"K": 1 << 10, "M": 1 << 20, "G": 1 << 30}
    if text[-1] in units:
        return int(text[:-1], 0) * units[text[-1]]
    return int(text, 0)


def memory_ranges(device: str) -> list[dict]:
    """Memory names and the address ranges the shipped configurations grant under them."""
    ranges: dict[str, list[tuple[int, int]]] = {}
    configs = sorted((SM / "configs").glob("*.cfg")) + sorted(
        (SM / "configs" / "other").glob("*.cfg")
    )
    for path in configs:
        lines = logical_lines(path)
        socs = [m.group(1) for line in lines if (m := SOC.match(line))]
        if socs != [device]:
            continue
        for line in lines:
            match = MEMORY_LINE.match(line)
            if not match:
                continue
            name, attrs = match.groups()
            fields = dict(
                part.strip().split("=", 1) for part in attrs.split(",") if "=" in part
            )
            begin = int(fields["begin"], 0)
            if "end" in fields:
                end = int(fields["end"], 0) + 1
            elif "size" in fields:
                end = begin + size_of(fields["size"])
            else:
                continue
            if end > begin + 1:
                ranges.setdefault(name, []).append((begin, end))
    out = []
    for name, spans in sorted(ranges.items()):
        merged: list[list[int]] = []
        for begin, end in sorted(spans):
            if merged and begin <= merged[-1][1]:
                merged[-1][1] = max(merged[-1][1], end)
            else:
                merged.append([begin, end])
        out.extend({"name": name, "begin": b, "end": e} for b, e in merged)

    # A range over several other memories is a catch-all window, not their
    # name: the AP's `FLEXSPI1_MEM` spans 0..4 GiB, over OCRAM, TCM and the GPU.
    def inner(m: dict) -> set[str]:
        return {
            o["name"]
            for o in out
            if o["name"] != m["name"]
            and m["begin"] <= o["begin"]
            and o["end"] <= m["end"]
        }

    return [m for m in out if len(inner(m)) < 2]


def build(family: str, device: str) -> dict:
    chip = json.loads((DATABASE / "chip" / f"{family}_cm7.json").read_text())
    bases = {
        p["name"]: int(p["base_address"], 16)
        for p in chip["peripherals"]
        if p.get("base_address")
    }
    defined = resources(device)
    memories = calibrate(defined, bases | ele_anchors(device))
    ranges = windows(defined, memories)

    peripherals = {}
    for name, base in sorted(bases.items()):
        if name in defined:
            peripherals[name] = name
        elif (resource := holder(ranges, base, start_only=True)) is not None:
            peripherals[name] = resource

    for resource in defined:
        if match := re.fullmatch(r"MU_ELE(\d+)", resource):
            singleton = f"ELE_MU{match[1]}_MUA"
            if peripherals.get(singleton) != resource:
                raise ValueError(f"{device}: expected {singleton} to map to {resource}")

    dma = {}
    for p in chip["peripherals"]:
        kind = p.get("block", "").split("/", 1)[0]
        if kind not in IMX9_DMA_CHANNELS:
            continue
        class_, count = IMX9_DMA_CHANNELS[kind]
        base = int(p["base_address"], 16)
        # Only a channel resource grants a channel; EDMA5_4's pages sit inside
        # the ISP's window and have none.
        channels = [
            name
            if (name := holder(ranges, base + 0x1_0000 + n * DMA_STRIDE[class_]))
            and "_CH" in name
            else None
            for n in range(count)
        ]
        dma[p["name"]] = {
            "mp": holder(ranges, base, start_only=True),
            "channels": channels,
        }

    pins = sorted(
        PIN.findall((SM / "devices" / device / "sm" / "dev_sm_pin.h").read_text())
    )
    if not pins:
        sys.exit(f"no DEV_SM_PIN_* in {device}'s dev_sm_pin.h")

    # The commit, not `git describe --tags`: CI checks submodules out with
    # `--depth 1`, which fetches no tags, and the table must not depend on that.
    describe = subprocess.run(
        ["git", "-C", str(SM), "rev-parse", "HEAD"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()[:12]
    return {
        "family": family,
        "source": f"nxp-imx/imx-sm {describe}, devices/{device}",
        "resources": sorted(defined),
        "peripherals": peripherals,
        "dma": dict(sorted(dma.items())),
        "pins": [f"PIN_{pin}" for pin in pins],
        "memory": memory_ranges(device),
    }


def main() -> None:
    out_dir = DATABASE / "platform"
    out_dir.mkdir(parents=True, exist_ok=True)
    for family, device in FAMILIES.items():
        data = build(family, device)
        path = out_dir / f"{family}-sm.json"
        path.write_text(json.dumps(data, indent=2) + "\n")
        mapped = sum(1 for k, v in data["peripherals"].items() if k != v)
        print(
            f"{path.relative_to(REPO)}: {len(data['peripherals'])} peripherals "
            f"({mapped} renamed), {len(data['dma'])} eDMA controllers, {len(data['pins'])} pins"
        )


if __name__ == "__main__":
    main()
