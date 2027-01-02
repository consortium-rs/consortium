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
"""The chip-wide peripheral list of every family, one file each.

`database/chip/<family>_<core>.json` is a *local* view: what one real-time core
reaches, with that core's interrupt numbers and clock handles. This writes the
*global* view, `database/soc/<family>.json`: every instance on the chip once, with
the facts no core changes:

    {
      "family":      "stm32mp25",
      "peripherals": [{"name": "USART2", "base_address": "0x400e0000",
                       "block": "usart/USART"}]
    }

Linux has no local view, so device-tree output and anything else that is not about
one core reads this file.

A family's list is the union of its cores' dumps. Two cores that disagree on an
instance's address or block are an error. i.MX 91 has no real-time core and so no
dump: its list comes from NXP's device header.

Run after the chip dumps are corrected and before the signal parsers.
"""

from __future__ import annotations

import json
from collections import defaultdict

from common import write_json
from parse_nxp import DATA_DIR, NXPCommonParser
from signal_db import CHIP_DIR, SOC_DIR

#: Families without a chip dump -> their staged device header.
HEADERS = {"mimx91": "imx91/MIMX9131_COMMON.h"}

#: Instances a header defines that the chip does not have. i.MX 91's header keeps
#: i.MX 93's FlexIO and messaging-unit addresses but none of their interrupts.
#: IMX91RM Rev. 5 mentions neither block in its memory map (pp. 30-74), which also
#: marks AXBS's address Reserved (p. 50).
ABSENT_INSTANCES = {
    "mimx91": {
        "AXBS",
        "FLEXIO1",
        "FLEXIO2",
        "MU1__MUA",
        "MU1__MUB",
        "MU2__MUA",
        "MU2__MUB",
    }
}


def merge(family: str, dumps: list[list[dict]]) -> dict:
    """One list from the lists of a family's cores."""
    merged: dict[str, dict] = {}
    for dump in dumps:
        for peripheral in dump:
            entry = {key: peripheral[key] for key in ("name", "base_address", "block")}
            known = merged.setdefault(entry["name"], entry)
            if known != entry:
                raise SystemExit(f"{family}: cores disagree: {known} and {entry}")
    return {"family": family, "peripherals": [merged[name] for name in sorted(merged)]}


def header_peripherals(family: str) -> list[dict]:
    parser = NXPCommonParser(DATA_DIR / HEADERS[family])
    parser.parse_base_addresses()
    absent = ABSENT_INSTANCES[family]
    if missing := absent - parser.instances.keys():
        raise SystemExit(f"{family}: the header has no {sorted(missing)}")
    return [
        {
            "name": name,
            "base_address": f"0x{base:08x}",
            "block": f"{block.lower()}/{block}",
        }
        for name, (block, base) in parser.instances.items()
        if name not in absent
    ]


def core_dumps() -> dict[str, list[list[dict]]]:
    """Each family's peripheral lists, one per bundled core."""
    dumps = defaultdict(list)
    for path in sorted(CHIP_DIR.glob("*.json")):
        family = path.stem.rsplit("_", 1)[0]
        dumps[family].append(json.loads(path.read_text())["peripherals"])
    return dumps


def main() -> None:
    dumps = core_dumps()
    dumps |= {family: [header_peripherals(family)] for family in HEADERS}
    for family, lists in sorted(dumps.items()):
        path = SOC_DIR / f"{family}.json"
        write_json(merge(family, lists), path)
        print(f"Wrote {path}")


if __name__ == "__main__":
    main()
