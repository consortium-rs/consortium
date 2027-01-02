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

"""Parse i.MX 9 pin-mux and DMA-request data into the signal database.

Sources, staged per family under `data/signal/<family>/` by `prepare.sh`:

  * `fsl_iomuxc.h` -- MCUX's pad-function table. Each
    `IOMUXC_PAD_<PAD>__<FUNCTION>` row is the five-tuple the IOMUXC needs:
    mux register, mux mode, input-select (daisy) register, daisy value, and
    pad-config register. A zero input register means the signal has no daisy.
  * eDMA request-source enums: `PERI_DMA.h` / `PERI_DMA4.h` (i.MX 91/93, eDMA3
    and eDMA4) and `fsl_edma_soc.h` (i.MX 937/95/952, eDMA3 and eDMA5), whose members read
    `[k]Dma<n>RequestMux<Function> = <request>U`.

Writes `crates/consortium-data/database/signal/<family>.json` through
`signal_db.write_signal_db`. Run after `parse_nxp.py`, whose chip dumps name the
peripherals signals are matched against.

  * `devices/<device>.h` -- each variant's `fsl_device_registers.h`, whose
    `CPU_<part>` macros list the part numbers sold.

The MCUX tables list pads per die, not per package. Which pads a package bonds
out comes from the committed ball maps (`database/packages/ball-maps/`), whose
part patterns (`MIMX93xxxVV`) also say which package a part number comes in.
The ball maps also identify dedicated interface pads outside the IOMUXC table.

    python3 scripts/pac/parse_signals_nxp.py --all
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path

from signal_db import (
    DATA_DIR,
    PACKAGES_DIR,
    ROOT,
    family_peripherals,
    split_dedicated_function,
    split_function,
    write_signal_db,
)

#: Family -> (MCUX device directory, DMA request headers).
FAMILIES = {
    "mimx91": ("i.MX91/MIMX9131", ("PERI_DMA.h", "PERI_DMA4.h")),
    "mimx93": ("i.MX93/MIMX9352", ("PERI_DMA.h", "PERI_DMA4.h")),
    "mimx937": ("i.MX937/MIMX9375", ("fsl_edma_soc.h",)),
    "mimx95": ("i.MX95/MIMX9596", ("fsl_edma_soc.h",)),
    "mimx952": ("i.MX952/MIMX9529", ("fsl_edma_soc.h",)),
}

HEX = r"(0x[0-9a-fA-F]+)U?"
IOMUXC_ROW = re.compile(
    rf"#define\s+IOMUXC_PAD_(\w+?)__(\w+)\s+{HEX},\s*{HEX},\s*{HEX},\s*{HEX},\s*{HEX}"
)
DMA_ROW = re.compile(r"^\s*k?(Dma\d+)RequestMux(\w+?)\s*=\s*(\d+)U", re.MULTILINE)
#: `ToBusRequest` -> `To_Bus_Request`, and `ELERequest` -> `ELE_Request`.
CAMEL_BOUNDARY = re.compile(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])")


#: `CPU_MIMX9352CVVXM_cm33` -> `MIMX9352CVV`, the part up to its package
#: letters. MCUX writes i.MX 937's and 952's temperature characters as `xx`, and
#: gives the single-core i.MX 91 no core suffix.
CPU_PART = re.compile(
    r"\bCPU_(?:(MIMX\w{4}\w{1,2}?V[A-Z])\w*_c[am]\d+|(MIMX91\d\d[A-Z]V[A-Z])\w*)\b"
)

#: Pads the pin header defines that no package connects. i.MX 937's 19x19 map
#: marks the eight balls that carry i.MX 952's `LD_*` pads as no-connect, and
#: NXP's boundary-scan file for that package names them `NC_BGA_<ball>`. The
#: 15x15 map has none of them.
UNBONDED_PADS = {
    "mimx937": {
        "LD_GPIO0",
        "LD_GPIO1",
        "LD_HSYNC",
        "LD_SPI_CS0",
        "LD_SPI_DI",
        "LD_SPI_DO",
        "LD_SPI_SCK",
        "LD_VSYNC",
    }
}

#: Function prefixes of blocks the chip does not have. i.MX 91's pin and request
#: headers keep i.MX 93's FlexIO rows; IMX91RM Rev. 5 never mentions FlexIO, and
#: its mux registers (§20.3) and request table (pp. 89-93) have none of them.
ABSENT_BLOCKS = {"mimx91": ("FLEXIO", "FLEX_IO")}

#: Requests the reference manual marks Reserved though the header names them.
#: IMX91RM Rev. 5, p. 93.
RESERVED_REQUESTS = {"mimx91": {("DMA4", 92), ("DMA4", 93), ("DMA4", 94)}}

#: Parts NXP documents but MCUX has no device directory for: the 800 MHz i.MX 91
#: lines, from IMX91CEC Rev. 5, table 2. The nomenclature figure gives each line
#: both temperature grades; only the commercial (`D`) parts are in the table.
DOCUMENTED_PARTS = {"mimx91": {"MIMX9121DVV", "MIMX9101DVX"}}

#: Parts in a package NXP publishes no ball map for. They resolve to no package.
UNMAPPED_PARTS = {"MIMX95N6CVY"}

# Fixed interfaces and system signals named in the ball maps. The maps also
# contain supplies, reserved balls, and pads with incomplete mux data.
DEDICATED_PAD = re.compile(
    r"(?:ADC_IN\d+|AUD_(?:AUX|N_HPD|P_UTIL)|CLKIN[12]|DRAM_\w+|"
    r"ETH_(?:PCIE1_)?(?:REF_PAD_CLK_[NP]|RESREF|[RT]X\d_[NP])|"
    r"FCCU_ERR0|LVDS\d?_(?:CLK|D\d)_[NP]|MIPI_\w+|"
    r"PCIE\d?_(?:REF_(?:PAD_CLK|OUT_CLK)_[NP]|[RT]X\d_[NP]|RESREF)|"
    r"USB[12]_(?:D_[NP]|[RT]X\d_[NP]|ID|TXRTUNE|VBUS)|"
    r"ONOFF|PMIC_(?:ON|STBY)_REQ|POR_B|RTC_XTAL[IO]|TAMPER[01]|XTAL[IO]_24M)"
)


def register(value: str) -> str:
    return f"0x{int(value, 16):08x}"


def parse_pins(path: Path, peripherals: set[str]) -> tuple[set[str], list[dict]]:
    pads: set[str] = set()
    signals = []
    rows = IOMUXC_ROW.findall(path.read_text(encoding="latin-1"))
    if not rows:
        raise SystemExit(f"{path}: no IOMUXC_PAD rows")
    for pad, function, mux_reg, mode, input_reg, daisy, config_reg in rows:
        pads.add(pad)
        has_input = int(input_reg, 16) != 0
        peripheral, signal = split_function(function, peripherals)
        signals.append(
            {
                "pad": pad,
                "function": function,
                "peripheral": peripheral,
                "signal": signal,
                "mux": {
                    "kind": "iomuxc",
                    "mux_register": register(mux_reg),
                    "mux_mode": int(mode, 16),
                    "input_register": register(input_reg) if has_input else None,
                    "input_daisy": int(daisy, 16) if has_input else None,
                    "config_register": register(config_reg),
                },
            }
        )
    return pads, signals


def parse_packages(
    family: str, devices: list[Path], pads: set[str]
) -> tuple[list[dict], list[dict]]:
    """The family's packages with their parts, and each pad with its packages."""
    parts = {
        match[1] or match[2]
        for path in devices
        for match in CPU_PART.finditer(path.read_text(encoding="latin-1"))
    }
    if not parts:
        raise SystemExit(f"{family}: no CPU_<part> macros; run prepare.sh")
    parts |= DOCUMENTED_PARTS.get(family, set())
    parts -= UNMAPPED_PARTS

    packages = []
    bonded: dict[str, list[str]] = {pad: [] for pad in pads}
    dedicated: dict[str, list[str]] = {}
    for path in sorted((PACKAGES_DIR / "ball-maps").glob("*.json")):
        ball_map = json.loads(path.read_text())
        if ball_map["family"] != family:
            continue
        # A lowercase `x` stands for any character.
        pattern = re.compile(ball_map["part"].replace("x", "."))
        mine = {part for part in parts if pattern.fullmatch(part)}
        if not mine:
            raise SystemExit(f"{path.name}: no {family} part comes in this package")
        parts -= mine
        name = ball_map["package"]
        # The trailing `x` stands for the speed grade and revision.
        packages.append({"name": name, "parts": [f"{part}x" for part in mine]})
        ball_pads = set(ball_map["balls"].values())
        for pad in pads & ball_pads:
            bonded[pad].append(name)
        for pad in ball_pads - pads:
            if DEDICATED_PAD.fullmatch(pad):
                dedicated.setdefault(pad, []).append(name)
    if parts:
        raise SystemExit(f"{family}: no ball map for {sorted(parts)}")
    if unbonded := sorted(pad for pad, names in bonded.items() if not names):
        raise SystemExit(f"{family}: no package bonds out {unbonded}")
    return packages, [
        *({"name": k, "packages": v} for k, v in bonded.items()),
        *({"name": k, "packages": v, "dedicated": True} for k, v in dedicated.items()),
    ]


def dma_function(
    name: str, peripherals: set[str]
) -> tuple[str, str | None, str | None]:
    """Split MCUX's CamelCase request name against the chip's peripherals.

    `LPUART1Tx` -> (`LPUART1_TX`, `LPUART1`, `TX`); `Sai1Rx` -> (`SAI1_RX`,
    `SAI1`, `RX`); `TPM1Request0Request2` -> (..., `TPM1`,
    `REQUEST0_REQUEST2`). The remainder is MCUX's own wording in upper snake
    case, deliberately not reinterpreted.
    """
    upper = name.upper()
    # The prefix must end on a CamelCase word boundary, so `ADC1Request` is not
    # read as peripheral `ADC` (i.MX 95's dump name) with signal `1_REQUEST`.
    best = max(
        (
            p
            for p in peripherals
            if p
            and upper.startswith(p)
            and (len(name) == len(p) or name[len(p)].isupper())
        ),
        key=len,
        default=None,
    )
    if best is None:
        return CAMEL_BOUNDARY.sub("_", name).upper(), None, None
    rest = CAMEL_BOUNDARY.sub("_", name[len(best) :]).upper().strip("_") or None
    function = f"{best}_{rest}" if rest else best
    return function, best, rest


def parse_dma(paths: list[Path], peripherals: set[str]) -> list[dict]:
    dma = []
    seen: set[tuple[str, int]] = set()
    for path in paths:
        rows = DMA_ROW.findall(path.read_text(encoding="latin-1"))
        if not rows:
            raise SystemExit(f"{path}: no DMA request-source rows")
        for controller, name, request in rows:
            key = (controller.upper(), int(request))
            if key in seen:
                raise SystemExit(f"{path.name}: duplicate {key[0]} request {key[1]}")
            seen.add(key)
            function, peripheral, signal = dma_function(name, peripherals)
            dma.append(
                {
                    "controller": key[0],
                    "request": key[1],
                    "function": function,
                    "peripheral": peripheral,
                    "signal": signal,
                }
            )
    return dma


def parse_family(family: str) -> Path:
    device_dir, dma_headers = FAMILIES[family]
    src = DATA_DIR / family
    peripherals = family_peripherals(family)

    iomuxc = src / "fsl_iomuxc.h"
    if not iomuxc.exists():
        raise SystemExit(f"{iomuxc} missing; run prepare.sh")
    pads, signals = parse_pins(iomuxc, peripherals)
    unbonded = UNBONDED_PADS.get(family, set())
    if missing := unbonded - pads:
        raise SystemExit(f"{family}: {iomuxc} has no unbonded pads {sorted(missing)}")
    pads -= unbonded
    signals = [signal for signal in signals if signal["pad"] not in unbonded]
    dma = parse_dma([src / h for h in dma_headers], peripherals)
    absent = ABSENT_BLOCKS.get(family, ())
    reserved = RESERVED_REQUESTS.get(family, set())
    signals = [
        signal for signal in signals if not signal["function"].startswith(absent)
    ]
    dma = [
        row
        for row in dma
        if not row["function"].startswith(absent)
        and (row["controller"], row["request"]) not in reserved
    ]
    devices = sorted((src / "devices").glob("*.h"))
    packages, bonded = parse_packages(family, devices, pads)
    for pad in bonded:
        if not pad.get("dedicated"):
            continue
        function = pad["name"]
        peripheral, signal = split_dedicated_function(family, function, peripherals)
        signals.append(
            {
                "pad": function,
                "function": function,
                "peripheral": peripheral,
                "signal": signal,
                "mux": {"kind": "dedicated"},
            }
        )

    periph_dir = device_dir.split("/")[0] + "/periph"
    dma_sources = [
        f"mcux-devices-imx/{periph_dir if h.startswith('PERI_') else device_dir + '/drivers'}/{h}"
        for h in dma_headers
    ]
    die = device_dir.split("/")[0]
    part_sources = [
        f"mcux-devices-imx/{die}/{path.stem}/fsl_device_registers.h" for path in devices
    ]
    return write_signal_db(
        family,
        sources=[
            f"mcux-devices-imx/{device_dir}/drivers/fsl_iomuxc.h",
            *dma_sources,
            *part_sources,
        ],
        packages=packages,
        pads=bonded,
        signals=signals,
        dma=dma,
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--family", choices=sorted(FAMILIES))
    parser.add_argument("--all", action="store_true", help="parse every family")
    args = parser.parse_args()
    families = sorted(FAMILIES) if args.all else [args.family]
    if families == [None]:
        parser.error("pass --family or --all")
    for family in families:
        print(f"Wrote {parse_family(family).relative_to(ROOT)}")


if __name__ == "__main__":
    main()
