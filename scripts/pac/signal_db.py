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

"""Vendor-neutral half of the signal parsers.

`parse_signals_stm32.py` and `parse_signals_nxp.py` read different vendor
sources, but both hand this module the same records and get the same file back:
`crates/consortium-data/database/signal/<family>.json`, one per die family.

Schema:

    {
      "family":   "stm32mp25",
      "sources":  ["STM32_open_pin_data/mcu/IP/GPIO-STM32MP2_gpio_v1_0_Modes.xml", ...],
      "packages": [{"name": "TFBGA436", "parts": ["STM32MP251AAIx", ...]}],
      "pads":     [{"name": "PA4", "packages": ["TFBGA436", ...]}],
      "signals":  [{"pad": "PA4", "function": "USART2_TX",
                    "peripheral": "USART2", "signal": "TX", "mux": {...}}],
      "dma":      [{"controller": "HPDMA", "request": 10, "function": "USART1_TX",
                    "peripheral": "USART1", "signal": "TX"}]
    }

`function` is always the vendor's own name, verbatim. `peripheral` is the
singleton name in the chip-wide list that function belongs to, or `null` when no matching
peripheral is known. `signal` is the name within that peripheral, or `null`
if there is no match. In a part, a lowercase `x` stands for any
character. ST packages are named as CubeMX names them; NXP ones as their file under
`database/packages/coordinates/`, because i.MX 93 has two `FCBGA306` sizes. A pad's
`packages` is `null` when the source does not say which packages bond it out.
Pads outside the GPIO/IOMUXC mux have an additional `"dedicated": true` field.
Their function comes from a vendor signal tag or the dedicated pad name.

`mux` is `{"kind": "af", "af": n}`, `{"kind": "additional"}` (an ST pad function
that needs no AF, such as `RTC_OUT1` or `PWR_WKUP1`), `{"kind": "analog"}` (an
ST ADC input), `{"kind": "dedicated"}` (a fixed pad function), or
`{"kind": "iomuxc", "mux_register", "mux_mode",
"input_register", "input_daisy", "config_register"}` (NXP; the input pair is
`null` when the signal has no input-select register).
"""

from __future__ import annotations

import json
import re
from collections.abc import Iterable
from pathlib import Path
from typing import Any

from common import write_json

ROOT = Path(__file__).resolve().parents[2]
DATA_DIR = ROOT / "data" / "signal"
CHIP_DIR = ROOT / "crates" / "consortium-data" / "database" / "chip"
SOC_DIR = ROOT / "crates" / "consortium-data" / "database" / "soc"
PACKAGES_DIR = ROOT / "crates" / "consortium-data" / "database" / "packages"
OUTPUT_DIR = ROOT / "crates" / "consortium-data" / "database" / "signal"

#: The schema, as `test_output.py` enforces it: each record's exact keys, and
#: for each `mux` kind the exact keys besides `kind`.
TOP_KEYS = ("family", "sources", "packages", "pads", "signals", "dma")
PACKAGE_KEYS = ("name", "parts")
PAD_KEYS = ("name", "packages")
SIGNAL_KEYS = ("pad", "function", "peripheral", "signal", "mux")
DMA_KEYS = ("controller", "request", "function", "peripheral", "signal")
MUX_KINDS: dict[str, tuple[str, ...]] = {
    "af": ("af",),
    "additional": (),
    "analog": (),
    "dedicated": (),
    "iomuxc": (
        "mux_register",
        "mux_mode",
        "input_register",
        "input_daisy",
        "config_register",
    ),
}


def natural_key(text: str) -> list[Any]:
    """Sort `PA10` after `PA9`, and `GPIO_IO10` after `GPIO_IO9`."""
    return [int(part) if part.isdigit() else part for part in re.split(r"(\d+)", text)]


def family_peripherals(family: str) -> set[str]:
    """Every peripheral of `family`, from the chip-wide list `gen_soc.py` writes."""
    path = SOC_DIR / f"{family}.json"
    if not path.exists():
        raise SystemExit(f"{path} missing; run gen_soc.py")
    return {p["name"] for p in json.loads(path.read_text())["peripherals"]}


def split_function(
    function: str, peripherals: Iterable[str]
) -> tuple[str | None, str | None]:
    """Split `USART2_TX` into (`USART2`, `TX`) by the longest matching peripheral.

    A function that is exactly a peripheral name (some single-signal DMA
    requests) gets signal `None`; one no peripheral prefixes gets `(None, None)`.
    """
    best = max(
        (p for p in peripherals if function == p or function.startswith(p + "_")),
        key=len,
        default=None,
    )
    if best is None:
        return None, None
    return best, function[len(best) + 1 :] or None


def split_stm32_pin_function(
    function: str, peripherals: set[str]
) -> tuple[str | None, str | None]:
    """I2S pins route to the same SPI/I2S peripheral singleton."""
    match = re.fullmatch(r"I2S([0-9]+)_(CK|WS|SDI|SDO|MCK)", function)
    if match:
        instance, signal = match.groups()
        spi = f"SPI{instance}"
        if spi in peripherals:
            return spi, signal
    return split_function(function, peripherals)


# Pad-table names that differ from the register block names in the chip dumps.
# A shared USB host/PHY name or a DDR interface without a matching pad-facing
# block has no alias.
STM32_DEDICATED_ALIASES = {
    "DSIHOST": "DSI",
    "LVDS1": "LVDS",
    "LVDS2": "LVDS",
    "USB3DR": "USB3",
}
NXP_LVDS_ALIASES = {"LVDS0": "LVDS", "LVDS1": "LVDS"}
DEDICATED_ALIASES = {
    "stm32mp21": STM32_DEDICATED_ALIASES,
    "stm32mp23": STM32_DEDICATED_ALIASES,
    "stm32mp25": STM32_DEDICATED_ALIASES,
    "mimx93": {
        "ADC": "ADC1",
        "USB1": "USB__USB_OTG1",
        "USB2": "USB__USB_OTG2",
    },
    "mimx91": {
        "ADC": "ADC1",
        "USB1": "USB__USB_OTG1",
        "USB2": "USB__USB_OTG2",
    },
    "mimx937": {
        **NXP_LVDS_ALIASES,
        "ETH_PCIE1": "HSIO__PCIE_ENET1__PCIE_ENET_SERDES__SERDES_SS",
        "MIPI_DSI": "DISPLAY__MIPI_DSI_PHY",
        "USB1": "USB_OTG1",
        "USB2": "USB_OTG2",
    },
    "mimx95": {
        **NXP_LVDS_ALIASES,
        "PCIE1": "HSIO__PCIE1__SERDES_SS",
        "PCIE2": "HSIO__PCIE2__SERDES_SS",
        "USB1": "HSIO__USB_3_01__USB3",
        "USB2": "USBC",
    },
    "mimx952": {
        **NXP_LVDS_ALIASES,
        "ETH_PCIE1": "HSIO__PCIE_ENET1__PCIE_ENET_SERDES__SERDES_SS",
        "MIPI_DSI": "DISPLAY__MIPI_DSI_PHY",
        "USB1": "USB_OTG1",
        "USB2": "USB_OTG2",
    },
}


def split_dedicated_function(
    family: str, function: str, peripherals: set[str]
) -> tuple[str | None, str | None]:
    """Prefer the longest chip-dump name, then try a known vendor prefix."""
    peripheral, signal = split_function(function, peripherals)
    if peripheral is not None:
        return peripheral, signal

    aliases = DEDICATED_ALIASES[family]
    prefix, signal = split_function(function, aliases.keys())
    if prefix is None or aliases[prefix] not in peripherals:
        return None, None
    peripheral = aliases[prefix]
    # LVDS0 and LVDS1 can be outputs of one block. Preserve the output number.
    output = prefix.removeprefix(peripheral)
    if output.isdecimal() and signal is not None:
        signal = f"{output}_{signal}"
    return peripheral, signal


def write_signal_db(
    family: str,
    *,
    sources: list[str],
    packages: list[dict[str, Any]],
    pads: list[dict[str, Any]],
    signals: list[dict[str, Any]],
    dma: list[dict[str, Any]],
) -> Path:
    """Sort every list deterministically and write the family's database."""
    for package in packages:
        package["parts"] = sorted(package["parts"])
    for pad in pads:
        if pad["packages"] is not None:
            pad["packages"] = sorted(pad["packages"])
    data = {
        "family": family,
        "sources": sorted(sources),
        "packages": sorted(packages, key=lambda p: p["name"]),
        "pads": sorted(pads, key=lambda p: natural_key(p["name"])),
        "signals": sorted(
            signals, key=lambda s: (natural_key(s["pad"]), natural_key(s["function"]))
        ),
        "dma": sorted(dma, key=lambda d: (d["controller"], d["request"])),
    }
    path = OUTPUT_DIR / f"{family}.json"
    write_json(data, path)
    return path
