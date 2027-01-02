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

"""Test and validate all generated register YAML, chip JSON, and signal JSON files."""

import json
import os
import re
import sys
from collections import Counter
from pathlib import Path

import yaml
from annotate_chips import (
    IRQ_TABLES,
    annotate_clocks,
    attribute,
    clock_topology,
    family_of,
)
from clock_topology import CATALOG, extract
from gen_blocks import BLOCKS
from gen_interrupts import usable_irqs
from gen_peripherals import TARGETS
from signal_db import (
    DMA_KEYS,
    MUX_KINDS,
    PACKAGE_KEYS,
    PACKAGES_DIR,
    PAD_KEYS,
    SIGNAL_KEYS,
    TOP_KEYS,
    family_peripherals,
    split_dedicated_function,
    split_stm32_pin_function,
)
from trdc import check_imx_atf, trdc_ir

REPO = Path(__file__).resolve().parents[2]
OUTPUT_DIR = REPO / "crates" / "consortium-data" / "database"

# Generated chip HAL singleton maps and the signal database each one reads.
HAL_PERIPHERAL_MAPS = {
    "crates/consortium-hal-imx9/src/peripherals/imx93.rs": "mimx93",
    "crates/consortium-hal-imx9/src/peripherals/imx95.rs": "mimx95",
    "crates/consortium-hal-imx9/src/peripherals/imx952.rs": "mimx952",
    "crates/consortium-hal-stm32mp2/src/peripherals/stm32mp21.rs": "stm32mp21",
    "crates/consortium-hal-stm32mp2/src/peripherals/stm32mp23.rs": "stm32mp23",
    "crates/consortium-hal-stm32mp2/src/peripherals/stm32mp25.rs": "stm32mp25",
}
DMA_IMPL = re.compile(
    r"dma_trait_impl!\((?P<trait>\w+::\w+), (?P<peri>\w+)(?: ?\[(?P<marker>[\w:]+)\])?, "
    r"(?P<controller>\w+)(?:, (?P<channel>\w+))?, (?P<request>\d+)\);"
)
# PAC crate -> the dies whose blocks get IR of their own where their layout
# differs, mounted under the shared module name behind the same-named feature.
PER_DIE_SUFFIXES = {
    "consortium-pac-imx9": ("mimx937", "mimx952"),
    "consortium-pac-stm32mp2": ("stm32mp21",),
}
# Die -> the die whose module it mounts for a block it has no IR of its own for.
PER_DIE_FALLBACK = {"mimx937": "mimx952"}
#: One generated `impl_<driver>!` invocation: singleton name and line list.
IMPL_LINES = re.compile(
    r"(?P<macro>crate::\w+::impl_\w+)!\((?P<name>\w+), [^{]*\{(?P<lines>[^}]*)\}\);"
)
NVIC_LINE = re.compile(r"Line::Nvic\((\d+)\)")
#: One `field: line => LINE_TYPE` entry: the CPU line number (a direct line's,
#: or a steered source's output's) and the type named for it.
LINE_ENTRY = re.compile(
    r"\w+: Line::(?:Nvic\((?P<direct>\d+)\)|steered\(\d+, \d+, (?P<output>\d+)\))"
    r" => (?P<type>\w+)"
)
#: The generated `typelevel_interrupts!` list.
TYPELEVEL = re.compile(r"typelevel_interrupts! \{\s*crate;(?P<names>[^}]*)\}")
STEERED_LINE = re.compile(r"Line::steered\((\d+), (\d+), (\d+)\)")
DMA_CONTROLLERS = {
    "Dma3": "DMA3",
    "Dma4": "DMA4",
    "Dma5": "DMA5",
    "Hpdma": "HPDMA",
    "Lpdma": "LPDMA",
}


def validate_yaml_syntax(file_path: Path) -> tuple[bool, str]:
    """Check if YAML file is valid."""
    try:
        with open(file_path) as f:
            yaml.safe_load(f)
        return True, "OK"
    except (OSError, UnicodeError, yaml.YAMLError) as e:
        return False, str(e)


def validate_json_syntax(file_path: Path) -> tuple[bool, str]:
    """Check if JSON file is valid."""
    try:
        with open(file_path) as f:
            json.load(f)
        return True, "OK"
    except (OSError, UnicodeError, json.JSONDecodeError) as e:
        return False, str(e)


def check_descriptions(data: dict) -> list[str]:
    """Check for common description issues."""
    issues = []

    # Check blocks and fieldsets for bad descriptions
    for key, value in data.items():
        if not isinstance(value, dict):
            continue

        desc = value.get("description", "")
        if not isinstance(desc, str):
            continue

        # Check for comment artifacts
        if "/*!<" in desc or "/*!" in desc or "*/" in desc:
            issues.append(f"  {key}: has comment artifact in description: {desc[:60]}")

        # Check for Doxygen tags
        if re.search(r"@\w+", desc):
            issues.append(f"  {key}: has Doxygen tag in description: {desc[:60]}")

        # Check for Address offset metadata
        if "Address offset" in desc or "address offset" in desc:
            issues.append(f"  {key}: has offset metadata in description: {desc[:60]}")

        # Check for array metadata
        if "array step" in desc.lower() or "step:" in desc:
            issues.append(f"  {key}: has array metadata in description: {desc[:60]}")

        # Check for excessive whitespace
        if "  " in desc:
            issues.append(
                f"  {key}: has excessive whitespace in description: {desc[:60]}"
            )

        # Check fields in fieldsets
        if "fields" in value:
            for field in value["fields"]:
                field_desc = field.get("description", "")
                if isinstance(field_desc, str) and (
                    "/*!<" in field_desc or "@" in field_desc
                ):
                    issues.append(
                        f"  {key}.{field['name']}: bad description: {field_desc[:60]}"
                    )

    return issues


def check_bitfield_widths(data: dict) -> list[str]:
    """Check for invalid bitfield widths."""
    issues = []

    for key, value in data.items():
        if not isinstance(value, dict) or "fields" not in value:
            continue

        # Check for zero or negative bit sizes
        for field in value["fields"]:
            bit_size = field.get("bit_size")

            if not isinstance(bit_size, int):
                continue

            if bit_size <= 0:
                issues.append(f"  {key}.{field['name']}: invalid bit_size: {bit_size}")

            # NXP headers include legitimate 64-bit registers, so only flag
            # widths that exceed the largest scalar register size we model.
            if bit_size > 64:
                issues.append(
                    f"  {key}.{field['name']}: suspiciously large bit_size: {bit_size}"
                )

    return issues


def check_field_overlaps(data: dict) -> list[str]:
    """Report fields starting at the same bit.

    CMSIS headers define some aliases at one offset (single-bit/array pairs such
    as RLOCK/RLOCK0), so these are informational warnings rather than errors;
    `just pac-validate` is what rejects genuine overlaps. A split field's
    `bit_offset` is a list of `{start, end}` ranges, keyed here by its first bit.
    """
    warnings = []

    for key, value in data.items():
        if not isinstance(value, dict) or "fields" not in value:
            continue

        fields_by_offset: dict[int, list] = {}
        for field in value["fields"]:
            offset = field.get("bit_offset", 0)
            if isinstance(offset, list):
                offset = offset[0]["start"]
            fields_by_offset.setdefault(offset, []).append(field)

        for offset, fields in fields_by_offset.items():
            if len(fields) > 1:
                names = [f["name"] for f in fields]
                warnings.append(f"  {key}: multiple fields at offset {offset}: {names}")

    return warnings


def check_chip_json(data: dict) -> list[str]:
    """Check chip JSON structure."""
    issues = []

    if "name" not in data:
        issues.append("  Missing 'name' field")

    if "peripherals" in data:
        for periph in data["peripherals"]:
            # Check base_address format
            if "base_address" in periph:
                addr = periph["base_address"]
                if not re.match(r"^0x[0-9a-f]{8}$", addr, re.IGNORECASE):
                    issues.append(
                        f"  {periph.get('name', '?')}: invalid base_address format: {addr}"
                    )

            # Check block reference
            if "block" not in periph:
                issues.append(f"  {periph.get('name', '?')}: missing block reference")

    return issues


def test_register_yamls():
    """Test all register YAML files."""
    print("=" * 70)
    print("Testing Register YAML Files")
    print("=" * 70)

    registers_dir = OUTPUT_DIR / "peri"
    yaml_files = list(registers_dir.rglob("*.yaml"))

    if not yaml_files:
        print("No register YAML files found")
        return 0, 0

    passed = 0
    failed = 0

    for yaml_file in sorted(yaml_files):
        rel_path = yaml_file.relative_to(OUTPUT_DIR)

        # Check syntax
        ok, msg = validate_yaml_syntax(yaml_file)
        if not ok:
            print(f"❌ {rel_path}: YAML syntax error: {msg}")
            failed += 1
            continue

        # Load and check content
        try:
            with open(yaml_file) as f:
                data = yaml.safe_load(f)
        except (OSError, UnicodeError, yaml.YAMLError) as e:
            print(f"❌ {rel_path}: Failed to load: {e}")
            failed += 1
            continue

        issues = []
        issues.extend(check_descriptions(data))
        issues.extend(check_bitfield_widths(data))

        # Non-fatal: legitimate CMSIS alternate-function / alias overlaps.
        warnings = check_field_overlaps(data)

        if issues:
            print(f"❌ {rel_path}:")
            for issue in issues[:5]:  # Show first 5 issues
                print(issue)
            if len(issues) > 5:
                print(f"  ... and {len(issues) - 5} more issues")
            failed += 1
        elif warnings:
            print(f"⚠️  {rel_path}: {len(warnings)} overlapping field view(s)")
            for warning in warnings[:5]:
                print(warning)
            if len(warnings) > 5:
                print(f"  ... and {len(warnings) - 5} more")
            passed += 1
        else:
            print(f"✓ {rel_path}")
            passed += 1

    return passed, failed


def test_chip_jsons():
    """Test all chip JSON files."""
    print("\n" + "=" * 70)
    print("Testing Chip JSON Files")
    print("=" * 70)

    chips_dir = OUTPUT_DIR / "chip"
    json_files = list(chips_dir.glob("*.json"))

    if not json_files:
        print("No chip JSON files found")
        return 0, 0

    passed = 0
    failed = 0

    for json_file in sorted(json_files):
        rel_path = json_file.relative_to(OUTPUT_DIR)

        # Check syntax
        ok, msg = validate_json_syntax(json_file)
        if not ok:
            print(f"❌ {rel_path}: JSON syntax error: {msg}")
            failed += 1
            continue

        # Load and check content
        try:
            with open(json_file) as f:
                data = json.load(f)
        except (OSError, UnicodeError, json.JSONDecodeError) as e:
            print(f"❌ {rel_path}: Failed to load: {e}")
            failed += 1
            continue

        issues = check_chip_json(data)
        issues.extend(check_annotations(json_file.stem, data))

        if issues:
            print(f"⚠️  {rel_path}:")
            for issue in issues[:5]:
                print(issue)
            if len(issues) > 5:
                print(f"  ... and {len(issues) - 5} more issues")
            failed += 1
        else:
            # Check IRQ count
            irq_count = len(data.get("irqs", []))
            periph_count = len(data.get("peripherals", []))
            owned = {
                line["name"] for p in data["peripherals"] for line in p.get("irqs", [])
            }
            gates = sum("clock" in p for p in data["peripherals"])
            print(
                f"✓ {rel_path}: {irq_count} IRQs ({len(owned)} attributed), "
                f"{periph_count} peripherals ({gates} gated)"
            )
            passed += 1

    return passed, failed


# Linux `drivers/clk/imx/clk-imx93.c` (`ccgr_array`): the LPCG offsets the
# i.MX 93 HAL used before they were generated from MCUX `fsl_clock.h`. An
# independent source, so a parsing slip in either shows up here.
IMX93_LPCG_LINUX = {
    "ADC1": 0x82C0,
    "WDOG1": 0x8300,
    "WDOG2": 0x8340,
    "WDOG3": 0x8380,
    "WDOG4": 0x83C0,
    "WDOG5": 0x8400,
    "MU1_MUA": 0x84C0,
    "MU2_MUA": 0x84C0,
    "MU1_MUB": 0x8500,
    "MU2_MUB": 0x8500,
    "DMA3": 0x8540,
    "DMA4": 0x8580,
    "GPIO1": 0x8880,
    "GPIO2": 0x88C0,
    "GPIO3": 0x8900,
    "GPIO4": 0x8940,
    "LPIT1": 0x8A00,
    "LPIT2": 0x8A40,
    "LPTMR1": 0x8A80,
    "LPTMR2": 0x8AC0,
    **{f"TPM{n}": 0x8B00 + 0x40 * (n - 1) for n in range(1, 7)},
    "CAN1": 0x8C80,
    "CAN2": 0x8CC0,
    **{f"LPUART{n}": 0x8D00 + 0x40 * (n - 1) for n in range(1, 9)},
    **{f"LPI2C{n}": 0x8F00 + 0x40 * (n - 1) for n in range(1, 9)},
    **{f"LPSPI{n}": 0x9100 + 0x40 * (n - 1) for n in range(1, 9)},
    "I3C1": 0x9300,
    "I3C2": 0x9340,
}

#: Clock record kind per chip-dump family prefix.
#: STM32MP2 blocks that filter by CID themselves, per pin or per channel.
RIF_AWARE = {"gpio", "dma_channel"}
CLOCK_KINDS = {
    "stm32mp2": "rcc",
    "mimx937": "scmi",
    "mimx93": "lpcg",
    "mimx95": "scmi",
}


def driven_kinds(stem: str) -> set[str]:
    """Block kinds the HAL binds an `impl_*!` driver to on this chip."""
    for target in TARGETS:
        if target.chip == stem:
            return {kind for binding in target.bindings for kind in binding.blocks}
    return set()


def check_annotations(stem: str, data: dict) -> list[str]:
    """Check the `irqs`, `clock` and `rifsc` keys `annotate_chips.py` adds."""
    issues = []
    table = IRQ_TABLES[family_of(stem)]
    lines = {irq["name"] for irq in data["irqs"]}
    names = {p["name"].upper(): p["name"] for p in data["peripherals"]}
    owned = set()
    for periph in data["peripherals"]:
        seen = Counter(line["name"] for line in periph.get("irqs", []))
        for line, count in seen.items():
            if line not in lines:
                issues.append(f"  {periph['name']}: unknown interrupt {line}")
            if count > 1:
                issues.append(f"  {periph['name']}: lists {line} {count} times")
        owned.update(seen)
    for line in sorted(lines - owned):
        if attribute(line, names, table) is None:
            issues.append(f"  {line}: neither attributed nor marked unowned")

    kind = next(v for k, v in CLOCK_KINDS.items() if stem.startswith(k))
    # A core without the gate controller in its map opens no gate itself.
    gated = {"rcc": "RCC", "lpcg": "CCM_CTRL"}.get(kind)
    reaches = gated is None or gated.upper() in names
    driven = driven_kinds(stem)
    for periph in data["peripherals"]:
        clock = periph.get("clock")
        if clock is None:
            # SM-owned i.MX 937/95/952 instances on a bus root have no clock of
            # their own to request.
            if reaches and kind != "scmi" and periph["block"].split("/")[0] in driven:
                issues.append(f"  {periph['name']}: driven but has no clock gate")
            continue
        if not reaches:
            issues.append(f"  {periph['name']}: clock gate on a core without {gated}")
        if clock["kind"] != kind:
            issues.append(
                f"  {periph['name']}: clock kind {clock['kind']}, want {kind}"
            )
        if kind == "rcc" and (clock["offset"] % 4 or clock["enable"] is None):
            issues.append(f"  {periph['name']}: malformed RCC gate {clock}")
        if kind == "lpcg" and clock["offset"] != 0x8000 + 0x40 * clock["index"]:
            issues.append(f"  {periph['name']}: LPCG offset disagrees with its index")

    rifsc = {
        (p["rifsc"]["id"], p["rifsc"]["index"])
        for p in data["peripherals"]
        if "rifsc" in p
    }
    if len({i for i, _ in rifsc}) != len(rifsc) or len({n for _, n in rifsc}) != len(
        rifsc
    ):
        issues.append("  RIFSC ids and indices are not one to one")
    if stem.startswith("stm32mp2"):
        for periph in data["peripherals"]:
            block = periph["block"].split("/")[0]
            if block in driven - RIF_AWARE and "rifsc" not in periph:
                issues.append(f"  {periph['name']}: driven but has no RIFSC entry")
    elif rifsc:
        issues.append("  RIFSC entries on a chip without a RIFSC")

    if stem == "mimx93_cm33":
        gates = {
            p["name"]: p["clock"]["offset"] for p in data["peripherals"] if "clock" in p
        }
        for name, offset in IMX93_LPCG_LINUX.items():
            if gates.get(name) != offset:
                got = f"{gates[name]:#x}" if name in gates else "none"
                issues.append(f"  {name}: LPCG {got}, Linux clk-imx93.c {offset:#x}")
    return issues


REGISTER = re.compile(r"0x[0-9a-f]{8}")


def check_function(record: dict, peripherals: set[str], where: str) -> list[str]:
    """`peripheral`/`signal` must be a real split of `function`, or both null."""
    function = record["function"]
    peripheral = record["peripheral"]
    signal = record["signal"]
    if not isinstance(function, str) or not function:
        return [f"  {where}: function {function!r} is not a name"]
    if peripheral is None:
        if signal is not None:
            return [f"  {where}: {function} has a signal but no peripheral"]
        return []
    if peripheral not in peripherals:
        return [f"  {where}: {function}: peripheral {peripheral} is in no chip dump"]
    expected = function[len(peripheral) + 1 :] or None
    if not (function == peripheral or function.startswith(peripheral + "_")):
        return [f"  {where}: {function} does not start with {peripheral}"]
    if signal != expected:
        return [f"  {where}: {function}: signal {signal!r}, expected {expected!r}"]
    return []


def check_mux(mux: object, where: str) -> list[str]:
    if not isinstance(mux, dict) or mux.get("kind") not in MUX_KINDS:
        return [f"  {where}: unknown mux {mux!r}"]
    kind = mux["kind"]
    if sorted(mux) != sorted(("kind", *MUX_KINDS[kind])):
        return [f"  {where}: {kind} mux has keys {sorted(mux)}"]
    if kind == "af" and not (isinstance(mux["af"], int) and 0 <= mux["af"] <= 15):
        return [f"  {where}: AF {mux['af']!r} is not 0-15"]
    if kind != "iomuxc":
        return []
    issues = []
    for key in ("mux_register", "config_register"):
        if not (isinstance(mux[key], str) and REGISTER.fullmatch(mux[key])):
            issues.append(f"  {where}: {key} {mux[key]!r} is not a register")
    if not (isinstance(mux["mux_mode"], int) and 0 <= mux["mux_mode"] <= 15):
        issues.append(f"  {where}: mux_mode {mux['mux_mode']!r} is not 0-15")
    has_input = mux["input_register"] is not None
    if has_input != (mux["input_daisy"] is not None):
        issues.append(f"  {where}: input_register and input_daisy disagree")
    elif has_input and not REGISTER.fullmatch(str(mux["input_register"])):
        issues.append(f"  {where}: input_register {mux['input_register']!r}")
    return issues


def check_signal_db(family: str, data: dict, peripherals: set[str]) -> list[str]:
    """Check one `database/signal/<family>.json` against the shared schema."""
    if not isinstance(data, dict) or tuple(data) != TOP_KEYS:
        return [f"  top-level keys are {list(data)}, expected {list(TOP_KEYS)}"]
    if data["family"] != family:
        return [f"  family is {data['family']!r}, file is {family}"]

    issues: list[str] = []

    def keyed(records: list, keys: tuple[str, ...], what: str) -> list[dict]:
        good = []
        for i, record in enumerate(records):
            if isinstance(record, dict) and tuple(record) == keys:
                good.append(record)
            else:
                issues.append(f"  {what}[{i}]: keys are not {list(keys)}")
        return good

    packages = keyed(data["packages"], PACKAGE_KEYS, "packages")
    pads = keyed([p for p in data["pads"] if "dedicated" not in p], PAD_KEYS, "pads")
    for pad in (p for p in data["pads"] if "dedicated" in p):
        if tuple(pad) == (*PAD_KEYS, "dedicated") and pad["dedicated"] is True:
            pads.append(pad)
        else:
            issues.append(f"  invalid dedicated pad record: {pad!r}")
    signals = keyed(data["signals"], SIGNAL_KEYS, "signals")
    dma = keyed(data["dma"], DMA_KEYS, "dma")

    package_names = [p["name"] for p in packages]
    if len(set(package_names)) != len(package_names):
        issues.append("  duplicate package names")
    parts = [part for p in packages for part in p["parts"]]
    if len(set(parts)) != len(parts):
        issues.append("  a part number is listed under two packages")

    pad_names = [p["name"] for p in pads]
    if len(set(pad_names)) != len(pad_names):
        issues.append("  duplicate pad names")
    for pad in pads:
        bonded = pad["packages"]
        if not package_names:
            if bonded is not None:
                issues.append(f"  pad {pad['name']}: packages listed but none declared")
        elif not bonded or not set(bonded) <= set(package_names):
            issues.append(f"  pad {pad['name']}: packages {bonded!r} not declared")

    declared = set(pad_names)
    dedicated = {p["name"] for p in pads if p.get("dedicated")}
    missing = dedicated - {s["pad"] for s in signals}
    if missing:
        issues.append(f"  dedicated pads without a function: {sorted(missing)}")
    seen_signals: set[tuple[str, str]] = set()
    for s in signals:
        where = f"signal {s['pad']}/{s['function']}"
        if s["pad"] not in declared:
            issues.append(f"  {where}: pad is not declared")
        if (s["mux"] == {"kind": "dedicated"}) != (s["pad"] in dedicated):
            issues.append(f"  {where}: route and pad disagree on dedicated status")
        if (s["pad"], s["function"]) in seen_signals:
            issues.append(f"  {where}: listed twice")
        seen_signals.add((s["pad"], s["function"]))
        if s["pad"] in dedicated:
            expected = split_dedicated_function(family, s["function"], peripherals)
            if (s["peripheral"], s["signal"]) != expected:
                issues.append(f"  {where}: expected dedicated route {expected}")
        elif family.startswith("stm32") and s["function"].startswith("I2S"):
            expected = split_stm32_pin_function(s["function"], peripherals)
            if (s["peripheral"], s["signal"]) != expected:
                issues.append(f"  {where}: expected SPI/I2S route {expected}")
        else:
            issues += check_function(s, peripherals, where)
        issues += check_mux(s["mux"], where)

    seen_requests: set[tuple[str, int]] = set()
    for d in dma:
        where = f"dma {d['controller']}/{d['request']}"
        if not (isinstance(d["request"], int) and d["request"] >= 0):
            issues.append(f"  {where}: request is not a non-negative integer")
        if (d["controller"], d["request"]) in seen_requests:
            issues.append(f"  {where}: request number used twice")
        seen_requests.add((d["controller"], d["request"]))
        issues += check_function(d, peripherals, where)

    return issues


def check_ball_maps(data: dict) -> list[str]:
    """Check each pad's `packages` against the family's ball maps.

    A pad must sit on exactly one ball of every package that lists it, and on none
    of the others.
    """
    issues = []
    names = {p["name"] for p in data["packages"]}
    mapped = set()
    for path in sorted((PACKAGES_DIR / "ball-maps").glob("*.json")):
        ball_map = json.loads(path.read_text())
        if ball_map["family"] != data["family"]:
            continue
        # CubeMX names a package without its size.
        package = ball_map["package"]
        if package not in names:
            package = package.split("-")[0]
        if package not in names:
            issues.append(f"  {path.name}: package {package} not declared")
            continue
        mapped.add(package)
        balls = Counter(ball_map["balls"].values())
        for pad in data["pads"]:
            expected = int(package in (pad["packages"] or ()))
            if balls[pad["name"]] != expected:
                issues.append(
                    f"  pad {pad['name']}: on {balls[pad['name']]} balls of "
                    f"{path.name}, expected {expected}"
                )
    issues += [f"  package {name}: no ball map" for name in sorted(names - mapped)]
    return issues


def unmatched_summary(data: dict) -> str:
    """Function prefixes no chip dump names, for the report (not a failure)."""
    prefixes: Counter[str] = Counter(
        r["function"].split("_")[0]
        for r in (*data["signals"], *data["dma"])
        if r["peripheral"] is None
    )
    if not prefixes:
        return ""
    top = ", ".join(f"{p} {n}" for p, n in prefixes.most_common(6))
    return f"; unmatched: {sum(prefixes.values())} ({top})"


def test_signal_dbs():
    """Test every `database/signal/<family>.json`."""
    print("\n" + "=" * 70)
    print("Testing Signal Databases")
    print("=" * 70)

    signal_dir = OUTPUT_DIR / "signal"
    json_files = sorted(signal_dir.glob("*.json"))
    if not json_files:
        print("No signal databases found")
        return 0, 0

    passed = failed = 0
    for json_file in json_files:
        rel_path = json_file.relative_to(OUTPUT_DIR)
        family = json_file.stem
        try:
            data = json.loads(json_file.read_text())
            peripherals = family_peripherals(family)
        except (OSError, UnicodeError, json.JSONDecodeError, SystemExit) as e:
            print(f"❌ {rel_path}: {e}")
            failed += 1
            continue

        issues = check_signal_db(family, data, peripherals)
        issues = issues or check_ball_maps(data)
        if issues:
            print(f"❌ {rel_path}:")
            for issue in issues[:10]:
                print(issue)
            if len(issues) > 10:
                print(f"  ... and {len(issues) - 10} more issues")
            failed += 1
        else:
            print(
                f"✓ {rel_path}: {len(data['pads'])} pads, "
                f"{len(data['signals'])} signals, {len(data['dma'])} DMA requests"
                f"{unmatched_summary(data)}"
            )
            passed += 1

    return passed, failed


def check_dma_impls(source: str, rows: list[dict]) -> tuple[int, list[str]]:
    """Check each generated `dma_trait_impl!` against the signal database.

    Every impl must name a request row of its controller that belongs to its
    peripheral, an eDMA3 impl must sit on the channel of that number (its
    routing is fixed), and no (trait, peripheral, channel marker, controller)
    may repeat, since that would be a conflicting impl or a lost request.
    """
    issues: list[str] = []
    seen: set[tuple[str, str, str | None, str]] = set()
    impls = list(DMA_IMPL.finditer(source))
    if source.count("dma_trait_impl!(") != len(impls):
        issues.append("  some dma_trait_impl! invocations do not parse")
    by_slot = {(row["controller"], row["request"]): row for row in rows}
    for m in impls:
        trait, peri, marker = m["trait"], m["peri"], m["marker"]
        controller, request = m["controller"], int(m["request"])
        where = f"  {trait} for {peri}{f' [{marker}]' if marker else ''}"
        key = (trait, peri, marker, controller)
        if key in seen:
            issues.append(f"{where}: duplicate impl")
        seen.add(key)
        if controller not in DMA_CONTROLLERS:
            issues.append(f"{where}: unknown controller {controller}")
            continue
        row = by_slot.get((DMA_CONTROLLERS[controller], request))
        if row is None:
            issues.append(f"{where}: no {controller} request {request} in the database")
            continue
        # i.MX 95/952 name their ADC `ADC`, but the row is `ADC1_REQUEST`.
        owner = row["peripheral"] or row["function"].split("_")[0]
        if owner != peri and not (owner.startswith(peri) and row["peripheral"] is None):
            issues.append(f"{where}: request {request} belongs to {row['function']}")
        if controller == "Dma3" and m["channel"] != f"DMA3_CH{request}":
            issues.append(f"{where}: eDMA3 request {request} on {m['channel']}")
        if controller != "Dma3" and m["channel"] is not None:
            issues.append(f"{where}: routed controller names channel {m['channel']}")
    return len(impls), issues


def test_soc_lists():
    """Each chip-wide list is its cores' dumps merged, and every family has one."""
    import gen_soc

    passed = failed = 0
    dumps = gen_soc.core_dumps()
    for family in sorted(dumps.keys() | gen_soc.HEADERS.keys()):
        path = OUTPUT_DIR / "soc" / f"{family}.json"
        issues = []
        try:
            soc = json.loads(path.read_text())
        except (OSError, json.JSONDecodeError) as error:
            issues.append(str(error))
        else:
            if family in dumps and soc != gen_soc.merge(family, dumps[family]):
                issues.append("differs from the chip dumps; run gen_soc.py")
            for peripheral in soc["peripherals"]:
                if int(peripheral["base_address"], 16) == 0:
                    issues.append(f"{peripheral['name']} has no address")
        if issues:
            print(f"❌ soc/{family}.json: " + "; ".join(issues))
            failed += 1
        else:
            print(f"✓ soc/{family}.json ({len(soc['peripherals'])} peripherals)")
            passed += 1
    return passed, failed


def test_dma_impls():
    """Test the generated typed DMA request impls in both chip HALs."""
    print("\n" + "=" * 70)
    print("Testing Generated DMA Request Impls")
    print("=" * 70)

    passed = failed = 0
    for rel_path, family in HAL_PERIPHERAL_MAPS.items():
        try:
            source = (REPO / rel_path).read_text()
            rows = json.loads((OUTPUT_DIR / "signal" / f"{family}.json").read_text())[
                "dma"
            ]
        except (OSError, UnicodeError, json.JSONDecodeError, KeyError) as e:
            print(f"❌ {rel_path}: {e}")
            failed += 1
            continue
        count, issues = check_dma_impls(source, rows)
        if count == 0:
            issues.append("  no dma_trait_impl! invocations")
        if issues:
            print(f"❌ {rel_path}:")
            for issue in issues[:10]:
                print(issue)
            if len(issues) > 10:
                print(f"  ... and {len(issues) - 10} more issues")
            failed += 1
        else:
            print(f"✓ {rel_path}: {count} request impls")
            passed += 1

    return passed, failed


def check_interrupt_lines(source: str, data: dict, target) -> tuple[int, list[str]]:
    """Check each generated instance's line list against the chip dump.

    Independent of how the generator maps signals to fields: an instance must
    carry exactly the line numbers the dump attributes to its peripheral (the
    channels of one eDMA controller together), every bound peripheral must be
    instantiated, a direct line must sit below the steered range, and a steered
    line must name the IRQSTEER output, and that output's NVIC line, its source
    number implies.
    """
    issues: list[str] = []
    numbers = {irq["name"]: irq["value"] for irq in data["irqs"]}
    peripherals = {p["name"]: p for p in data["peripherals"]}
    steer = target.steer
    outputs: dict[int, int] = {}
    for periph in data["peripherals"]:
        if periph["block"].split("/")[0] == "irqsteer":
            for line in periph.get("irqs", []):
                outputs[int(line["signal"])] = numbers[line["name"]]

    # The line types: one per line of the PAC's table, and each entry's type
    # named for the line the core takes it on.
    types = {irq["value"]: irq["name"] for irq in usable_irqs(data)}
    listed = TYPELEVEL.search(source)
    if listed is None:
        issues.append("  no typelevel_interrupts! list")
    else:
        names = [n.strip() for n in listed["names"].split(",") if n.strip()]
        if names != [types[v] for v in sorted(types)]:
            issues.append(
                "  typelevel_interrupts! differs from the PAC's interrupt table"
            )

    # (macro, dump peripheral) -> line numbers the generated file carries.
    carried: dict[tuple[str, str], set[int]] = {}
    count = 0
    for m in IMPL_LINES.finditer(source):
        count += 1
        name = m["name"]
        entries = list(LINE_ENTRY.finditer(m["lines"]))
        if len(entries) != m["lines"].count("Line::"):
            issues.append(f"  {name} ({m['macro']}): a line has no `=> LINE_TYPE`")
        for entry in entries:
            number = int(entry["direct"] or entry["output"])
            if types.get(number) != entry["type"]:
                issues.append(
                    f"  {name} ({m['macro']}): line {number} is "
                    f"{types.get(number)}, not {entry['type']}"
                )
        dump = name if name in peripherals else re.sub(r"_CH\d+$", "", name)
        where = f"{name} ({m['macro']})"
        if dump not in peripherals:
            issues.append(f"  {where}: no dump peripheral {dump}")
            continue
        got = carried.setdefault((m["macro"], dump), set())
        for line in NVIC_LINE.findall(m["lines"]):
            number = int(line)
            if steer is not None and number >= steer.first:
                issues.append(
                    f"  {where}: direct line {number} is in the steered range"
                )
            got.add(number)
        for source_input, output, line in STEERED_LINE.findall(m["lines"]):
            source_input, output, line = int(source_input), int(output), int(line)
            if steer is None:
                issues.append(f"  {where}: steered line on a core without IRQSTEER")
                continue
            if output != source_input // steer.per_output:
                issues.append(
                    f"  {where}: input {source_input} is not on output {output}"
                )
            if outputs.get(output) != line:
                issues.append(
                    f"  {where}: output {output} drives {outputs.get(output)}, not {line}"
                )
            got.add(steer.base + source_input)

    for binding in target.bindings:
        for periph in data["peripherals"]:
            if periph["block"].split("/")[0] not in binding.blocks:
                continue
            if binding.only and periph["name"] not in binding.only:
                continue
            key = (binding.macro, periph["name"])
            if key not in carried:
                issues.append(f"  {periph['name']}: no {binding.macro} instance")
                continue
            want = {
                numbers[line["name"]]
                for line in periph.get("irqs", [])
                if line["signal"] not in binding.skip_lines
            }
            if carried[key] != want:
                missing = sorted(want - carried[key])
                extra = sorted(carried[key] - want)
                issues.append(
                    f"  {periph['name']} ({binding.macro}): missing {missing}, extra {extra}"
                )
    return count, issues


def test_interrupt_lines():
    """Test the interrupt lines of every generated driver instance."""
    print("\n" + "=" * 70)
    print("Testing Generated Interrupt Lines")
    print("=" * 70)

    targets = {Path(t.out).name: t for t in TARGETS}
    passed = failed = 0
    for rel_path in HAL_PERIPHERAL_MAPS:
        target = targets[Path(rel_path).stem]
        try:
            source = (REPO / rel_path).read_text()
            data = json.loads((OUTPUT_DIR / "chip" / f"{target.chip}.json").read_text())
        except (OSError, UnicodeError, json.JSONDecodeError) as e:
            print(f"❌ {rel_path}: {e}")
            failed += 1
            continue
        count, issues = check_interrupt_lines(source, data, target)
        if count == 0:
            issues.append("  no impl_*! invocations with a line list")
        if issues:
            print(f"❌ {rel_path}:")
            for issue in issues[:10]:
                print(issue)
            if len(issues) > 10:
                print(f"  ... and {len(issues) - 10} more issues")
            failed += 1
        else:
            print(f"✓ {rel_path}: {count} instances")
            passed += 1

    return passed, failed


def test_per_die_modules():
    """Every generated block with a per-die IR file is generated and mounted for that die."""
    print("\n" + "=" * 70)
    print("Testing Per-Die PAC Modules")
    print("=" * 70)

    passed = failed = 0
    for (crate, module), source in sorted(BLOCKS.items()):
        suffixes = PER_DIE_SUFFIXES[crate]
        if module.endswith(tuple(f"_{suffix}" for suffix in suffixes)):
            continue
        stem = Path(source).name.rsplit("_", 1)[0]
        own = {
            suffix: str(Path(source).parent / f"{stem}_{suffix}.yaml")
            for suffix in suffixes
            if (
                OUTPUT_DIR / "peri" / Path(source).parent / f"{stem}_{suffix}.yaml"
            ).exists()
        }
        mod_rs = (
            REPO / "crates" / crate / "src" / "peripherals" / "mod.rs"
        ).read_text()
        for suffix, die_ir in own.items():
            issues = []
            die_module = f"{module}_{suffix}"
            if BLOCKS.get((crate, die_module)) != die_ir:
                issues.append(
                    f"gen_blocks.BLOCKS lacks ({crate!r}, {die_module!r}): {die_ir}"
                )
            # Dies that fall back to this one share its mount.
            features = [
                die
                for die in suffixes
                if die == suffix
                or (die not in own and PER_DIE_FALLBACK.get(die) == suffix)
            ]
            cfg = ", ".join(f'feature = "{die}"' for die in features)
            if len(features) > 1:
                cfg = f"any({cfg})"
            mount = f'#[cfg({cfg})]\n#[path = "{die_module}.rs"]\npub mod {module};'
            if mount not in mod_rs:
                issues.append(
                    f"peripherals/mod.rs does not mount {die_module}.rs as {module}"
                    f" for {cfg}"
                )
            if issues:
                print(f"❌ {crate}::{module}: " + "; ".join(issues))
                failed += 1
            else:
                print(f"✓ {crate}::{module} has its {suffix} layout")
                passed += 1
    return passed, failed


def test_pin_impls():
    """Compare the generated pad inventory and signal routes to each chip's data."""
    passed = failed = 0
    for target in TARGETS:
        chip = json.loads((OUTPUT_DIR / "chip" / f"{target.chip}.json").read_text())
        database = json.loads(
            (OUTPUT_DIR / "signal" / f"{target.signal}.json").read_text()
        )
        source = (REPO / f"{target.out}.rs").read_text()
        singleton_body = source.split("::consortium_hal::peripherals! {", 1)[1].split(
            "}", 1
        )[0]
        singleton_names = Counter(re.findall(r"(\w+),", singleton_body))
        pads = {row["name"] for row in database["pads"] if not row.get("dedicated")}
        emitted_pads = Counter(re.findall(r"__pad!\(crate; (\w+),", source))
        instances = {p["name"] for p in chip["peripherals"]}
        expected = Counter()
        for row in database["signals"]:
            owner, key = row["peripheral"], row["signal"]
            if (
                owner not in instances
                or key is None
                or row["mux"]["kind"] == "dedicated"
            ):
                continue
            if key[0].isdigit():
                key = f"_{key}"
            mux = row["mux"]
            if mux["kind"] == "iomuxc":
                base = 0x543C0000 if target.signal == "mimx93" else 0x443C0000
                offset = int(mux["mux_register"], 16) - base
                config = int(mux["config_register"], 16) - base
                daisy = "None"
                if mux["input_register"]:
                    daisy_offset = int(mux["input_register"], 16) - base
                    daisy = f"Some(({daisy_offset:#x}, {mux['input_daisy']}))"
                sion = str(owner.startswith(("GPIO", "LPI2C", "I3C"))).lower()
                route = (
                    f"Iomuxc {{ mux: {offset:#x}, mode: {mux['mux_mode']}, "
                    f"input: {daisy}, config: {config:#x}, sion: {sion} }}"
                )
            elif mux["kind"] == "af":
                route = f"Af({mux['af']})"
            else:
                route = mux["kind"].capitalize()
            expected[row["pad"], owner, key, route] += 1

        actual = Counter(
            re.findall(r"__pin_for!\(crate; (\w+), (\w+), (\w+), (.+)\);", source)
        )
        if (
            emitted_pads != Counter(pads)
            or any(singleton_names[pad] != 1 for pad in pads)
            or actual != expected
        ):
            print(
                f"❌ {target.chip}: pad inventory or pin routes differ from signal data"
            )
            print(f"  missing routes: {list(expected - actual)[:5]}")
            print(f"  extra routes: {list(actual - expected)[:5]}")
            failed += 1
        else:
            print(
                f"✓ {target.chip}: {len(pads)} pad singletons, {len(actual)} typed routes"
            )
            passed += 1
    return passed, failed


def check_imx93_root_reader(linux):
    hal = REPO / "crates" / "consortium-hal-imx9" / "src"
    chip = json.loads((OUTPUT_DIR / "chip" / "mimx93_cm33.json").read_text())
    expected = {
        entry["name"]: (root["index"], root["sources"])
        for entry in chip["peripherals"]
        if (root := entry.get("clock_root"))
        and root["index"] is not None
        and len(root["sources"]) == 4
    }
    source = (hal / "peripherals" / "imx93.rs").read_text()
    emitted = {
        name: (int(index), re.findall(r'"([^"]+)"', parents))
        for name, index, parents in re.findall(
            r'Root\s*\{\s*instance:\s*"([^"]+)",\s*index:\s*(\d+),\s*parents:\s*\[([^\]]+)\]',
            source,
        )
    }
    if emitted != expected:
        print("mimx93: HAL functional roots differ from the chip clock topology")
        return False
    if linux:
        driver = Path(linux) / "drivers" / "clk" / "imx"
        sources = {
            "clk-composite-93.c": {
                "CCM_STAT_OFFSET": "STAT_OFFSET",
                **{
                    name: name
                    for name in (
                        "CCM_DIV_WIDTH",
                        "CCM_MUX_SHIFT",
                        "CCM_MUX_MASK",
                        "CCM_OFF_SHIFT",
                        "CCM_BUSY_SHIFT",
                    )
                },
            },
            "clk-fracn-gppll.c": {
                name: name for name in ("PLL_NUMERATOR", "PLL_DENOMINATOR", "PLL_DIV")
            },
        }
        reader = (hal / "clock" / "imx93.rs").read_text()
        for name, constants in sources.items():
            reference = (driver / name).read_text()
            for rust_name, linux_name in constants.items():
                rust = re.search(rf"const {rust_name}: u32 = (\w+);", reader)
                kernel = re.search(
                    rf"^#define\s+{linux_name}\s+(\w+)", reference, re.MULTILINE
                )
                if not rust or not kernel or int(rust[1], 0) != int(kernel[1], 0):
                    print(f"mimx93: {rust_name} disagrees with Linux {name}")
                    return False
    return True


def test_clock_topology():
    catalog = json.loads(CATALOG.read_text())
    linux = os.environ.get("CONSORTIUM_TEST_KERNEL")
    if linux:
        expected = extract(Path(linux), REPO / "data/clock/mimx93/fsl_clock.h")
        if catalog != expected:
            print(
                "Clock topology differs from Linux/MCUX; regenerate with clock_topology.py"
            )
            return 0, 1
    if not check_imx93_root_reader(linux):
        return 0, 1
    passed, failed = 1, 0
    for path in sorted((OUTPUT_DIR / "chip").glob("*.json")):
        chip = json.loads(path.read_text())
        nodes = chip.get("clock_nodes", [])
        roots = [entry.get("clock_root") for entry in chip["peripherals"]]
        gates = [entry.get("clock") for entry in chip["peripherals"]]
        if path.stem.startswith(("mimx937_", "mimx95_", "mimx952_")):
            annotate_clocks(chip, path.stem)
        clock_topology(chip, path.stem, catalog)
        if path.stem.startswith("stm32mp") and any(
            entry.get("clock", {}).get("kind") == "rcc" and not entry.get("clock_root")
            for entry in chip["peripherals"]
        ):
            print(f"{path.stem}: RCC gate without a kernel or bus clock")
            failed += 1
            continue
        if (
            nodes != chip.get("clock_nodes", [])
            or roots != [entry.get("clock_root") for entry in chip["peripherals"]]
            or gates != [entry.get("clock") for entry in chip["peripherals"]]
        ):
            print(f"{path.stem}: clock annotations differ from topology")
            failed += 1
        else:
            passed += 1
    return passed, failed


def check_scmi_config(path, agent, mu_bases, buffer_offset, buffer_size, window_base):
    # Join continued lines before reading the agent's mailbox and channel fields.
    source = re.sub(r"\\\r?\n[ \t]*", "", path.read_text())
    stanza = re.search(
        r"^SCMI_AGENT0\s+([^\n]+)\n(.*?)(?=^SCMI_AGENT\d+\s|\Z)",
        source,
        re.MULTILINE | re.DOTALL,
    )
    assert stanza, "missing SCMI_AGENT0"

    def fields(line):
        return {
            key: value.strip('"')
            for key, value in re.findall(r'(\w+)\s*=\s*("[^"]*"|[^,\s]+)', line)
        }

    assert fields(stanza[1])["name"] == agent["agent"], "agent name differs"
    (mailbox_line,) = re.findall(r"^MAILBOX\s+(.+)$", stanza[2], re.MULTILINE)
    mailbox = fields(mailbox_line)
    assert mailbox["type"] == "mu", "mailbox is no longer MU-backed"
    assert int(mailbox.get("sma", "0"), 0) == 0, "mailbox overrides internal MU SRAM"
    mu_index = int(mailbox["mu"], 0)
    assert mu_index == 9, f"M7 mailbox uses MU index {mu_index}, expected 9"
    if mu_bases:
        instance = agent["doorbell"].removeprefix("MU")
        peer = {"a": "B", "b": "A"}[agent["window"]]
        assert mu_bases[mu_index] == f"AON__MUI_A{instance}__MU{peer}", (
            f"MU index {mu_index} maps to {mu_bases[mu_index]}, expected peer of "
            f"{agent['doorbell']} window {agent['window']}"
        )

    actual = []
    for line in re.findall(r"^CHANNEL\s+(.+)$", stanza[2], re.MULTILINE):
        channel = fields(line)
        assert (channel["xport"], channel["rpc"]) == ("smt", "scmi"), (
            "channel is no longer SCMI over SMT"
        )
        actual.append(
            (int(channel["db"], 0), channel["type"], channel.get("check", "none"))
        )
    expected = [(c["db"], c["kind"], c["check"]) for c in agent["channels"]]
    assert sorted(actual) == sorted(expected), (
        f"channels {actual} differ from {expected}"
    )
    for channel in agent["channels"]:
        db = channel["db"]
        assert channel["shmem"] == {
            "base": window_base + buffer_offset + db * buffer_size,
            "length": buffer_size,
        }, f"SMT buffer on line {db} differs from the MU SRAM layout"


def check_ele_grants(path, ddr):
    """Check the existing shared DDR window against each profile, before merging ranges."""
    from parse_sm_nxp import logical_lines

    source = "\n".join(logical_lines(path))
    for owner, name, access, permission in (
        ("DOM0", "ELE", "DATA", "rw"),
        ("LM1", "M7", "EXEC", "full"),
    ):
        section = re.search(
            rf'^{owner}\s+name="{name}".*?(?=^(?:DOM|LM)\d+\s|\Z)',
            source,
            re.MULTILINE | re.DOTALL,
        )
        assert section, f"missing {owner} {name}"
        body = section[0]
        if name == "M7":
            assert re.search(r"^MU_ELE5\s+OWNER\b", body, re.MULTILINE), (
                "M7 does not own MU_ELE5"
            )
        assert re.search(rf"^{access}:\s+perm={permission}\b", body, re.MULTILINE), (
            f"{name}: unexpected {access} permission"
        )
        spans = re.findall(
            rf"^DDR\s+{access},\s*begin=(0x\w+),\s*end=(0x\w+)", body, re.MULTILINE
        )
        assert any(
            int(begin, 16) <= ddr["base"]
            and ddr["base"] + ddr["length"] <= int(end, 16) + 1
            for begin, end in spans
        ), f"{name}: shared DDR window exceeds grant"


def test_scmi_provenance():
    sm = REPO / "submodules" / "imx-sm"
    try:
        header = (sm / "devices/MIMX95/MIMX95_MU.h").read_text()
        table = re.search(r"#define\s+MU_BASE_PTRS\s+\{([^}]+)\}", header)
        assert table, "missing i.MX 95 MU_BASE_PTRS"
        mu_bases = [base.strip() for base in table[1].split(",")]
        mb_mu = sm / "sm/rpc/mb_mu"
        header = (mb_mu / "mb_mu_config.h").read_text()
        size = re.search(r"#define\s+SM_MB_MU_BUF_SIZE\s+(\d+)U", header)
        source = (mb_mu / "mb_mu.c").read_text()
        offset = re.search(
            r"s_muBases\[s_mbMuConfig\[inst\]\.mu\]\)\s*\+\s*(0x[0-9a-fA-F]+)U", source
        )
        assert size and offset, "missing MU buffer size or SRAM offset"
        buffer_size = int(size[1])
        buffer_offset = int(offset[1], 16)
    except (AssertionError, OSError) as error:
        print(f"SCMI provenance: {error}")
        return 0, 1

    passed = failed = 0
    for chip in ("mimx937", "mimx95", "mimx952"):
        database = yaml.safe_load((OUTPUT_DIR / "memory" / f"{chip}.yaml").read_text())
        (agent,) = database["platform"]["scmi"]
        (ddr,) = [r for r in database["memory"]["regions"] if r["name"] == "DDR"]
        (doorbell,) = [
            d
            for d in database["peripheral"]["doorbells"]
            if d["name"] == agent["doorbell"]
        ]
        (party,) = [
            p
            for p in doorbell["parties"]
            if (p["core"], p["window"]) == (agent["core"], agent["window"])
        ]
        for name in agent["source"]:
            try:
                (path,) = (sm / "configs").rglob(f"{name}.cfg")
                check_ele_grants(path, ddr)
                check_scmi_config(
                    path,
                    agent,
                    mu_bases if chip == "mimx95" else None,
                    buffer_offset,
                    buffer_size,
                    party["memory"],
                )
            except (AssertionError, IndexError, KeyError, OSError, ValueError) as error:
                print(f"{chip} SCMI source {name}: {error}")
                failed += 1
            else:
                passed += 1
    return passed, failed


#: Resources NXP's rpmsg configurations give the M7 that no CM7 singleton is:
#: the CPU, its fault reactions, the V2X mailboxes, and (i.MX 937/952) the
#: M7's address translation unit.
SM_NOT_SINGLETONS = re.compile(r"^(M7P|ATU_M7|V2X_\w+|FAULT_\w+)$")


def check_ele_mailboxes(family, committed):
    """Check all six windows against the independent i.MX 952 MCUX definitions."""
    chip = json.loads((OUTPUT_DIR / "chip" / f"{family}_cm7.json").read_text())
    instances = {
        p["name"]: p for p in chip["peripherals"] if p["name"].startswith("ELE_MU")
    }
    numbers = {irq["name"]: irq["value"] for irq in chip["irqs"]}
    assert len(instances) == 6, f"unexpected ELE windows: {list(instances)}"
    block = "mu/MU" if family == "mimx95" else "s3mu/S3MU"
    for index in range(6):
        name = f"ELE_MU{index}_MUA"
        assert instances[name]["block"] == block, f"{name}: wrong register block"
        assert (
            int(instances[name]["base_address"], 16) == 0x47520000 + index * 0x10000
        ), f"{name}: wrong system address"
        assert numbers[name] == 21 + index, f"{name}: wrong ELE vector"
        assert instances[name]["irqs"] == [{"signal": None, "name": name}], name
        assert committed["peripherals"][name] == f"MU_ELE{index}", name


def test_sm_names():
    """The System Manager name tables are reproducible from imx-sm and cover
    every peripheral resource the FRDM rpmsg configurations give the M7."""
    from parse_sm_nxp import FAMILIES, build

    passed = failed = 0
    for family, device in FAMILIES.items():
        try:
            committed = json.loads(
                (OUTPUT_DIR / "platform" / f"{family}-sm.json").read_text()
            )
            assert committed == build(family, device), (
                "differs from a fresh parse_sm_nxp.py"
            )
            check_ele_mailboxes(family, committed)
            resources = set(committed["resources"])
            for singleton, name in committed["peripherals"].items():
                assert name in resources, f"{singleton} maps to unknown {name}"
            reachable = set(committed["peripherals"].values()) | set(committed["pins"])
            for dma in committed["dma"].values():
                reachable |= {name for name in dma["channels"] if name}
                reachable |= {dma["mp"]} if dma["mp"] else set()
            board = f"{family.removeprefix('mi')}frdmrpmsg"
            text = (
                REPO / "submodules/imx-sm/configs/other" / f"{board}.cfg"
            ).read_text()
            lm1 = text[text.index("\nLM1") : text.index("\nLM2")]
            granted = re.findall(
                r"^([A-Z][A-Z0-9_]+)\s+(?:OWNER|ACCESS)", lm1, re.MULTILINE
            )
            orphans = [
                name
                for name in granted
                if name not in reachable and not SM_NOT_SINGLETONS.match(name)
            ]
            assert not orphans, (
                f"{board} gives the M7 {orphans}, which no singleton maps to"
            )
        except (AssertionError, KeyError, OSError, ValueError) as error:
            print(f"{family} System Manager names: {error}")
            failed += 1
        else:
            passed += 1
    return passed, failed


def test_trdc_provenance():
    """Compare the i.MX 93 PAC model and platform data against NXP sources."""
    mcux = REPO / "submodules" / "mcux-devices-imx" / "i.MX93"
    data = yaml.safe_load((OUTPUT_DIR / "memory" / "mimx93.yaml").read_text())
    controllers = data["platform"]["trdc"]
    try:
        mbc2 = (mcux / "periph" / "PERI_TRDC_MBC2.h").read_text()
        mbc4 = (mcux / "periph" / "PERI_TRDC_MBC4.h").read_text()
        ir = yaml.safe_load(
            (OUTPUT_DIR / "peri" / "imx9" / "trdc_mimx93.yaml").read_text()
        )
        assert ir == trdc_ir(mbc2, mbc4), "TRDC checker IR differs from MCUX headers"
        common = (mcux / "MIMX9352" / "MIMX9352_cm33_COMMON.h").read_text()
        for controller, instance in zip(controllers, (1, 2, 4), strict=True):
            for key, suffix in [("secure_base", ""), ("base", "_NS")]:
                base = re.search(
                    rf"TRDC{instance}_BASE{suffix}\s+\((0x\w+?)u\)", common
                )
                assert base and int(base[1], 16) == controller[key], (
                    f"{controller['name']}: MCUX {key} differs"
                )
        atf = os.environ.get("CONSORTIUM_TEST_IMX_ATF")
        if atf:
            check_imx_atf(controllers, Path(atf) / "plat" / "imx" / "imx93")
            print("✓ i.MX 93 TRDC policies match NXP TF-A")
    except (
        AssertionError,
        IndexError,
        KeyError,
        OSError,
        TypeError,
        ValueError,
    ) as error:
        print(f"i.MX 93 TRDC provenance: {error}")
        return 0, 1
    return 1, 0


def main():
    """Run all tests."""
    if not OUTPUT_DIR.exists():
        print(f"Error: output directory not found at {OUTPUT_DIR}")
        sys.exit(1)

    yaml_passed, yaml_failed = test_register_yamls()
    json_passed, json_failed = test_chip_jsons()
    soc_passed, soc_failed = test_soc_lists()
    signal_passed, signal_failed = test_signal_dbs()
    dma_passed, dma_failed = test_dma_impls()
    pin_passed, pin_failed = test_pin_impls()
    line_passed, line_failed = test_interrupt_lines()
    die_passed, die_failed = test_per_die_modules()
    clock_passed, clock_failed = test_clock_topology()
    scmi_passed, scmi_failed = test_scmi_provenance()
    sm_passed, sm_failed = test_sm_names()
    trdc_passed, trdc_failed = test_trdc_provenance()

    total_passed = (
        yaml_passed
        + json_passed
        + soc_passed
        + signal_passed
        + dma_passed
        + pin_passed
        + line_passed
        + die_passed
        + clock_passed
        + scmi_passed
        + sm_passed
        + trdc_passed
    )
    total_failed = (
        yaml_failed
        + json_failed
        + soc_failed
        + signal_failed
        + dma_failed
        + pin_failed
        + line_failed
        + die_failed
        + clock_failed
        + scmi_failed
        + sm_failed
        + trdc_failed
    )

    print("\n" + "=" * 70)
    print("Summary")
    print("=" * 70)
    print(f"Register YAMLs: {yaml_passed} passed, {yaml_failed} failed")
    print(f"Chip JSONs:    {json_passed} passed, {json_failed} failed")
    print(f"SoC lists:     {soc_passed} passed, {soc_failed} failed")
    print(f"Signal DBs:    {signal_passed} passed, {signal_failed} failed")
    print(f"DMA impls:     {dma_passed} passed, {dma_failed} failed")
    print(f"Pin impls:     {pin_passed} passed, {pin_failed} failed")
    print(f"Interrupts:    {line_passed} passed, {line_failed} failed")
    print(f"Per-die PACs:  {die_passed} passed, {die_failed} failed")
    print(f"Clock topology: {clock_passed} passed, {clock_failed} failed")
    print(f"SCMI provenance: {scmi_passed} passed, {scmi_failed} failed")
    print(f"SM names:      {sm_passed} passed, {sm_failed} failed")
    print(f"TRDC provenance: {trdc_passed} passed, {trdc_failed} failed")
    print(f"Total:         {total_passed} passed, {total_failed} failed")

    if total_failed == 0:
        print("\n✓ All tests passed!")
        return 0
    else:
        print(f"\n✗ {total_failed} file(s) have issues")
        return 1


if __name__ == "__main__":
    sys.exit(main())
