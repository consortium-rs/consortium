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

"""Parse NXP MCUX CMSIS headers into chiptool IR YAML and chip JSON."""

import argparse
import re
import sys
from pathlib import Path
from typing import Any

import yaml
from common import (
    calc_bit_size_from_mask,
    extract_description,
    safe_hex_to_int,
    strip_suffix,
    write_json,
    write_yaml,
)
from parse_sm_nxp import ele_mailboxes
from trdc import trdc_ir

DATA_DIR = Path(__file__).resolve().parents[2] / "data"
OUTPUT_DIR = (
    Path(__file__).resolve().parents[2] / "crates" / "consortium-data" / "database"
)

FAMILY_REPRESENTATIVES = {
    "imx93_cm33": ("MIMX9352_cm33", "MIMX9352_cm33_COMMON.h"),
    "imx95_cm7": ("MIMX9596_cm7", "MIMX9596_cm7_COMMON.h"),
    "imx952_cm7": ("MIMX9529_cm7", "MIMX9529_cm7_COMMON.h"),
    "imx937_cm7": ("MIMX9375_cm7", "MIMX9375_cm7_COMMON.h"),
}

IMX9_PERI_OUTPUT_DIR = OUTPUT_DIR / "peri" / "imx9"
#: i.MX9 families in the order their register layouts are deduplicated: a later
#: family's block that matches an earlier family's layout reuses that file.
IMX9_FAMILY_SUFFIXES = {
    "imx93": "mimx93",
    "imx95": "mimx95",
    "imx952": "mimx952",
    "imx937": "mimx937",
}


def imx9_peripheral_yaml_path(block_name: str, family: str) -> Path:
    suffix = IMX9_FAMILY_SUFFIXES[family]
    return IMX9_PERI_OUTPUT_DIR / f"{block_name.lower()}_{suffix}.yaml"


def consolidate_identical_imx9_peripherals() -> None:
    """Deduplicate i.MX9 register YAMLs across families by layout.

    The parser writes one `<block>_<family>.yaml` per family. For each block,
    a family whose layout matches an earlier family's (in
    `IMX9_FAMILY_SUFFIXES` order) drops its file and reuses that one, so a
    `_mimx95` file can also describe i.MX 952. Only a genuinely different layout
    keeps a file of its own: the second (or third) version of the block.

    A layout i.MX 93 and i.MX 95 share is written as `_v1`, whether or not a
    later family also matches it; a file named for a family holds the layout
    that family introduced.

    Layouts are compared with descriptions removed, and the earliest family's
    text is kept, so a vendor rewording alone never forks a block.
    """
    suffixes = list(IMX9_FAMILY_SUFFIXES.values())
    stems: dict[str, dict[str, Path]] = {}
    for path in sorted(IMX9_PERI_OUTPUT_DIR.glob("*.yaml")):
        for suffix in suffixes:
            if path.name.endswith(f"_{suffix}.yaml"):
                stem = path.name.removesuffix(f"_{suffix}.yaml")
                stems.setdefault(stem, {})[suffix] = path
                break

    for stem, by_family in sorted(stems.items()):
        layouts: list[tuple[str, Any]] = []
        reuses: dict[str, str] = {}
        for suffix in suffixes:
            path = by_family.get(suffix)
            if path is None:
                continue
            layout = drop_yaml_descriptions(yaml.safe_load(path.read_text()))
            match = next((owner for owner, seen in layouts if seen == layout), None)
            if match is not None:
                path.unlink()
                reuses[suffix] = match
                continue
            layouts.append((suffix, layout))

        if reuses.get("mimx95") == "mimx93":
            shared = by_family["mimx93"]
            shared_path = IMX9_PERI_OUTPUT_DIR / f"{stem}_v1.yaml"
            shared_path.write_bytes(shared.read_bytes())
            shared.unlink()
            print(f"Wrote {shared_path}")


def natural_sort_key(path: Path) -> list[Any]:
    parts = re.split(r"(\d+)", path.name)
    return [int(part) if part.isdigit() else part for part in parts]


def yaml_block_name(data: dict[str, Any]) -> str:
    blocks = [key.split("/", 1)[1] for key in data if key.startswith("block/")]
    if len(blocks) != 1:
        raise ValueError(f"expected exactly one block in YAML, found {blocks}")
    return blocks[0]


def replace_yaml_strings(value: Any, replacements: list[tuple[Any, str]]) -> Any:
    if isinstance(value, dict):
        return {
            replace_yaml_strings(key, replacements): replace_yaml_strings(
                item, replacements
            )
            for key, item in value.items()
        }
    if isinstance(value, list):
        return [replace_yaml_strings(item, replacements) for item in value]
    if isinstance(value, str):
        for old, new in replacements:
            value = (
                old.sub(new, value) if hasattr(old, "sub") else value.replace(old, new)
            )
    return value


def drop_yaml_descriptions(value: Any) -> Any:
    if isinstance(value, dict):
        return {
            key: drop_yaml_descriptions(item)
            for key, item in value.items()
            if key != "description"
        }
    if isinstance(value, list):
        return [drop_yaml_descriptions(item) for item in value]
    return value


def numbered_template_replacements(block: str) -> list[tuple[Any, str]]:
    replacements: list[tuple[Any, str]] = [(block, re.sub(r"\d+", "N", block))]

    # GIC redistributor register names carry the redistributor index in addition
    # to the enclosing block name, e.g. `NOC_GICRLPI5_GICR5_CTLR`.
    if block.startswith(("NOC_GICRLPI", "NOC_GICRSGI")):
        match = re.search(r"(\d+)$", block)
        if match:
            replacements.append((re.compile(rf"GICR{match.group(1)}_"), "GICRN_"))

    return replacements


def consolidate_numbered_imx9_peripherals() -> None:
    """Collapse repeated numbered i.MX9 blocks into _n templates when shaped alike."""
    groups: dict[tuple[str, str], list[Path]] = {}
    for path in sorted(IMX9_PERI_OUTPUT_DIR.glob("*.yaml")):
        match = re.match(r"(.+)_(v1|mimx93|mimx937|mimx95|mimx952)\.yaml$", path.name)
        if not match:
            continue

        stem, suffix = match.groups()
        template_stem = re.sub(r"\d+", "n", stem)
        if template_stem == stem:
            continue

        groups.setdefault((template_stem, suffix), []).append(path)

    for (template_stem, suffix), paths in sorted(groups.items()):
        if len(paths) < 2:
            continue

        normalized = []
        for path in sorted(paths, key=natural_sort_key):
            data = yaml.safe_load(path.read_text())
            block = yaml_block_name(data)
            normalized.append(
                replace_yaml_strings(data, numbered_template_replacements(block))
            )

        structural = [drop_yaml_descriptions(data) for data in normalized]
        if any(data != structural[0] for data in structural[1:]):
            continue

        template_path = IMX9_PERI_OUTPUT_DIR / f"{template_stem}_{suffix}.yaml"
        write_yaml(normalized[0], template_path)
        for path in paths:
            path.unlink()
        print(f"Wrote {template_path}")


class NXPPeripheralParser:
    """Parse a single PERI_*.h file for register definitions."""

    def __init__(self, peri_header_path: Path):
        self.peri_header_path = peri_header_path
        with open(peri_header_path) as f:
            self.content = f.read()

        # Extract peripheral name from filename (PERI_LPUART.h → LPUART)
        match = re.search(r"PERI_(\w+)\.h", peri_header_path.name)
        self.peripheral_name = match.group(1) if match else "UNKNOWN"

        self.block_name = self.peripheral_name
        self.block_data: dict[str, Any] = {"description": "", "items": []}
        self.fieldsets: dict[str, dict[str, Any]] = {}

    @staticmethod
    def _item_size(item: dict[str, Any]) -> int:
        """Return the address span occupied by a register item."""
        array = item.get("array")
        if isinstance(array, dict):
            stride = int(array.get("stride", 4))
            return (int(array.get("len", 1)) - 1) * stride + min(stride, 4)
        return 4

    @classmethod
    def _prune_overlapping_items(
        cls, items: list[dict[str, Any]]
    ) -> list[dict[str, Any]]:
        """Drop alternate register views that overlap in chiptool IR."""
        by_name_offset: dict[tuple[str, int], dict[str, Any]] = {}
        order: list[tuple[str, int]] = []

        for item in items:
            key = (item["name"], int(item["byte_offset"]))
            if key not in by_name_offset:
                by_name_offset[key] = item
                order.append(key)
                continue

            existing = by_name_offset[key]
            if cls._item_size(item) > cls._item_size(existing):
                by_name_offset[key] = item

        compacted: list[dict[str, Any]] = []
        for key in order:
            item = by_name_offset[key]
            start = int(item["byte_offset"])
            end = start + cls._item_size(item) - 1

            if any(
                max(start, int(existing["byte_offset"]))
                <= min(
                    end,
                    int(existing["byte_offset"]) + cls._item_size(existing) - 1,
                )
                for existing in compacted
            ):
                continue

            compacted.append(item)

        return compacted

    @staticmethod
    def _prune_overlapping_fields(fields: list[dict[str, Any]]) -> list[dict[str, Any]]:
        """Drop alternate bitfield views that overlap in chiptool IR."""
        pruned: list[dict[str, Any]] = []
        used_bits: set[int] = set()

        for field in sorted(fields, key=lambda f: (f["bit_offset"], f["name"])):
            offset = int(field["bit_offset"])
            size = int(field["bit_size"])
            bits = set(range(offset, offset + size))

            if used_bits & bits:
                continue

            pruned.append(field)
            used_bits.update(bits)

        return pruned

    def parse_array_counts(self) -> dict[str, int]:
        """Extract #define FOO_COUNT N declarations."""
        counts = {}
        for match in re.finditer(r"#define\s+(\w+)\s+(\d+)u?", self.content):
            name = match.group(1)
            count = int(match.group(2))
            counts[name] = count
        return counts

    def parse_struct(self):
        """Extract typedef struct definition."""
        # Find struct matching Type suffix
        pattern = r"typedef\s+struct\s*\{(.*?)\}\s*(\w+_Type)\s*;"
        match = re.search(pattern, self.content, re.DOTALL)
        if not match:
            return

        struct_body = match.group(1)
        struct_name = match.group(2)

        # Verify struct name matches peripheral
        if self.peripheral_name not in struct_name:
            return

        array_counts = self.parse_array_counts()
        current_offset = 0
        lines = struct_body.split("\n")
        i = 0

        while i < len(lines):
            line = lines[i]
            line_stripped = line.strip()
            i += 1

            if not line_stripped or line_stripped.startswith(("/*", "//")):
                continue

            # Check for nested struct declaration: struct { ... } NAME[array];
            struct_match = re.match(r"struct\s*\{", line_stripped)
            if struct_match:
                # Extract struct array step from comment
                array_step = None
                step_match = re.search(r"array\s+step:\s*0x([0-9a-fA-F]+)", line)
                if step_match:
                    array_step = int(step_match.group(1), 16)

                struct_base_offset = current_offset
                offset_match = re.search(r"offset:\s*0x([0-9a-fA-F]+)", line)
                if offset_match:
                    struct_base_offset = int(offset_match.group(1), 16)
                    current_offset = struct_base_offset

                # Collect all nested structs and top-level fields until the closing brace of the outer struct
                nested_structs: list[
                    tuple[str, list[str], int]
                ] = []  # (struct_name, body, offset)
                top_level_fields: list[
                    str
                ] = []  # Fields at the top level of the array struct
                outer_brace_depth = 0
                current_nested_body: list[str] = []
                current_nested_name: str = ""
                current_nested_offset = 0

                while i < len(lines):
                    nested_line = lines[i]
                    i += 1

                    nested_stripped = nested_line.strip()

                    # Check for inner struct declaration
                    inner_struct_match = re.match(r"struct\s*\{", nested_stripped)
                    if inner_struct_match:
                        inner_offset_match = re.search(
                            r"offset:\s*0x([0-9a-fA-F]+)", nested_line
                        )
                        if inner_offset_match:
                            current_nested_offset = int(inner_offset_match.group(1), 16)
                        else:
                            current_nested_offset = 0
                        current_nested_body = []
                        outer_brace_depth += 1
                        continue

                    # Check for closing brace of inner struct: } NAME;
                    if outer_brace_depth > 0 and nested_stripped.startswith("}"):
                        struct_member_match = re.match(
                            r"\}\s*(\w+)\s*;", nested_stripped
                        )
                        if struct_member_match:
                            current_nested_name = struct_member_match.group(1)
                            nested_structs.append(
                                (
                                    current_nested_name,
                                    current_nested_body,
                                    current_nested_offset,
                                )
                            )
                            outer_brace_depth -= 1
                            current_nested_body = []
                            continue

                    # Check for closing brace of outer array struct: } NAME[array];
                    if outer_brace_depth == 0 and nested_stripped.startswith("}"):
                        outer_struct_match = re.search(
                            r"\}\s*(\w+)(?:\[(\w+)\])?\s*;", nested_line
                        )

                        # Initialize array length - will be updated if this is an array struct
                        struct_array_len = 1

                        if outer_struct_match:
                            struct_member_name = outer_struct_match.group(1)
                            struct_array_name = outer_struct_match.group(2)

                            # Determine if this struct is an array
                            if struct_array_name:
                                struct_array_len = array_counts.get(
                                    struct_array_name, 1
                                )

                            # Process each nested struct in the array
                            for (
                                nested_name,
                                nested_body,
                                nested_offset,
                            ) in nested_structs:
                                for nested_line_str in nested_body:
                                    nested_stripped = nested_line_str.strip()
                                    if not nested_stripped:
                                        continue

                                    field_match = re.match(
                                        r"(__IO|__I|__O)?\s*(uint8_t|uint16_t|uint32_t|uint64_t)\s+(\w+)(?:\[(\w+)\])?\s*;",
                                        nested_stripped,
                                    )
                                    if not field_match:
                                        continue

                                    qualifier = field_match.group(1) or ""
                                    field_type = field_match.group(2)
                                    field_name = field_match.group(3)

                                    if field_name.startswith("RESERVED"):
                                        continue

                                    field_offset_match = re.search(
                                        r"offset:\s*0x([0-9a-fA-F]+)", nested_line_str
                                    )
                                    if field_offset_match:
                                        absolute_field_offset = int(
                                            field_offset_match.group(1), 16
                                        )
                                        field_offset = (
                                            absolute_field_offset - nested_offset
                                        )
                                    else:
                                        field_offset = 0

                                    if (
                                        qualifier not in ("__IO", "__I", "__O")
                                        and not field_offset_match
                                    ):
                                        continue

                                    description = extract_description(nested_line_str)
                                    reg_name = f"{nested_name}_{field_name}"
                                    reg_offset = (
                                        absolute_field_offset
                                        if field_offset_match
                                        else struct_base_offset + field_offset
                                    )

                                    item: dict[str, Any] = {
                                        "name": reg_name,
                                        "byte_offset": reg_offset,
                                    }

                                    if struct_array_len > 1 and array_step:
                                        item["array"] = {
                                            "len": struct_array_len,
                                            "stride": array_step,
                                        }

                                    if description:
                                        item["description"] = description

                                    self.block_data["items"].append(item)

                            # Process top-level fields in the array struct
                            for top_line_str in top_level_fields:
                                top_stripped = top_line_str.strip()
                                if not top_stripped:
                                    continue

                                field_match = re.match(
                                    r"(__IO|__I|__O)?\s*(uint8_t|uint16_t|uint32_t|uint64_t)\s+(\w+)(?:\[(\w+)\])?\s*;",
                                    top_stripped,
                                )
                                if not field_match:
                                    continue

                                qualifier = field_match.group(1) or ""
                                field_type = field_match.group(2)
                                field_name = field_match.group(3)

                                if field_name.startswith("RESERVED"):
                                    continue

                                field_offset_match = re.search(
                                    r"offset:\s*0x([0-9a-fA-F]+)", top_line_str
                                )
                                if field_offset_match:
                                    absolute_field_offset = int(
                                        field_offset_match.group(1), 16
                                    )
                                    field_offset = (
                                        absolute_field_offset - struct_base_offset
                                    )
                                else:
                                    continue

                                if (
                                    qualifier not in ("__IO", "__I", "__O")
                                    and not field_offset_match
                                ):
                                    continue

                                description = extract_description(top_line_str)
                                reg_offset = struct_base_offset + field_offset

                                item = {
                                    "name": f"{struct_member_name}_{field_name}",
                                    "byte_offset": reg_offset,
                                }

                                if struct_array_len > 1 and array_step:
                                    item["array"] = {
                                        "len": struct_array_len,
                                        "stride": array_step,
                                    }

                                if description:
                                    item["description"] = description

                                self.block_data["items"].append(item)

                        # Update offset after struct
                        if array_step and struct_array_len > 0:
                            current_offset = (
                                struct_base_offset + struct_array_len * array_step
                            )
                        else:
                            current_offset = struct_base_offset + 0x80  # Default step
                        break
                    else:
                        if outer_brace_depth > 0:
                            current_nested_body.append(nested_line)
                        else:
                            # Top-level field in the array struct
                            top_level_fields.append(nested_line)
                continue

            # Handle non-array struct: struct { ... } NAME;
            if line_stripped.startswith("}") and "{" not in line_stripped:
                struct_match = re.search(r"\}\s*(\w+)\s*;", line_stripped)
                if struct_match:
                    struct_name = struct_match.group(1)

                    # This closes a struct - but we need to know if it had nested structs
                    # For simple cases without nesting, we just skip (handled by field parsing)
                    continue

            # Parse regular field: __IO uint32_t NAME; or uint8_t RESERVED[N];
            field_match = re.match(
                r"(__IO|__I|__O)?\s*(uint8_t|uint16_t|uint32_t|uint64_t)\s+(\w+)(?:\[(\w+)\])?\s*;",
                line_stripped,
            )
            if not field_match:
                continue

            qualifier = field_match.group(1) or ""
            field_type = field_match.group(2)
            field_name = field_match.group(3)
            array_name = field_match.group(4)

            # Skip reserved fields
            if field_name.startswith("RESERVED"):
                # Track gap
                type_size = {"uint8_t": 1, "uint16_t": 2, "uint32_t": 4, "uint64_t": 8}[
                    field_type
                ]
                if array_name:
                    array_len = array_counts.get(array_name, 0)
                    current_offset += array_len * type_size
                else:
                    current_offset += type_size
                continue

            # Determine access - allow fields without qualifier if they have explicit offset info
            offset_match_here = re.search(r"offset:\s*0x([0-9a-fA-F]+)", line)
            if qualifier not in ("__IO", "__I", "__O") and not offset_match_here:
                continue

            # Extract byte offset from comment
            byte_offset = current_offset
            offset_match = re.search(r"offset:\s*0x([0-9a-fA-F]+)", line)
            if offset_match:
                byte_offset = int(offset_match.group(1), 16)
                current_offset = byte_offset

            description = extract_description(line)

            item: dict[str, Any] = {
                "name": field_name,
                "byte_offset": byte_offset,
            }

            # Handle arrays
            if array_name:
                array_len = array_counts.get(array_name, 0)
                if array_len > 0:
                    type_size = {
                        "uint8_t": 1,
                        "uint16_t": 2,
                        "uint32_t": 4,
                        "uint64_t": 8,
                    }[field_type]
                    item["array"] = {
                        "len": array_len,
                        "stride": type_size,
                    }
                    current_offset = byte_offset + array_len * type_size
            else:
                type_size = {"uint8_t": 1, "uint16_t": 2, "uint32_t": 4, "uint64_t": 8}[
                    field_type
                ]
                current_offset = byte_offset + type_size

            if description:
                item["description"] = description

            self.block_data["items"].append(item)

    def parse_bitfield_macros(self):
        """Extract MASK and SHIFT defines for bitfields."""
        # NXP uses _MASK and _SHIFT naming
        mask_defs: dict[str, int] = {}
        shift_defs: dict[str, int] = {}
        descriptions: dict[str, str] = {}

        # Find all _MASK defines
        for match in re.finditer(
            r"#define\s+(\w+)_MASK\s+\((0x[0-9a-fA-F]+)U?\)", self.content
        ):
            name = match.group(1)
            mask_val = safe_hex_to_int(match.group(2))
            if mask_val is not None:
                mask_defs[name] = mask_val

                # Extract description from preceding comment
                line_start = self.content.rfind("\n", 0, match.start()) + 1
                line_end = match.end()
                context = self.content[max(0, line_start - 200) : line_end + 100]

                # Look for /*! FIELDNAME - description */ comment
                desc_match = re.search(r"/\*!\s*(\w+)\s*-\s*(.*?)\s*\*/", context)
                if desc_match:
                    descriptions[name] = desc_match.group(2).strip()
                else:
                    descriptions[name] = ""

        # Find all _SHIFT defines
        for match in re.finditer(r"#define\s+(\w+)_SHIFT\s+\((\d+)U?\)", self.content):
            name = match.group(1)
            shift_val = int(match.group(2))
            shift_defs[name] = shift_val

        # Group by register (PERIPH_REG)
        fieldsets_dict: dict[str, list[dict[str, Any]]] = {}

        for field_name, mask_val in mask_defs.items():
            if field_name not in shift_defs:
                continue

            bit_offset = shift_defs[field_name]
            description = descriptions.get(field_name, "")

            # Extract register name (PERIPH_REG_FIELD → PERIPH_REG)
            parts = field_name.rsplit("_", 1)
            if len(parts) != 2:
                continue

            reg_name = parts[0]
            field_short = parts[1]

            # Skip purely numeric field names (array indices, not real fields)
            if field_short.isdigit():
                continue

            if reg_name not in fieldsets_dict:
                fieldsets_dict[reg_name] = []

            # NXP masks are pre-shifted; unshift before calculating bit size
            unshifted_mask = mask_val >> bit_offset
            bit_size = calc_bit_size_from_mask(unshifted_mask)

            field: dict[str, Any] = {
                "name": field_short,
                "bit_offset": bit_offset,
                "bit_size": bit_size,
            }

            if description:
                field["description"] = description

            fieldsets_dict[reg_name].append(field)

        # Convert to fieldsets
        for reg_name, fields in fieldsets_dict.items():
            # reg_name already includes block name (e.g., LPUART_VERID)
            # so use it directly
            self.fieldsets[reg_name] = {
                "description": "",
                "fields": self._prune_overlapping_fields(fields),
            }

    def parse(self):
        """Parse the peripheral file."""
        self.parse_struct()
        self.parse_bitfield_macros()

    def emit_yaml(self, family: str):
        """Write YAML output."""
        if not self.block_data["items"]:
            return

        # Link fieldsets to items
        for item in self.block_data["items"]:
            reg_name = item["name"]
            # Fieldsets are named BLOCKNAME_REGNAME
            fieldset_name = f"{self.block_name}_{reg_name}"
            # Check both with and without block name prefix since NXP stores them as BLOCKNAME_REGNAME
            if fieldset_name in self.fieldsets:
                item["fieldset"] = fieldset_name

        self.block_data["items"] = self._prune_overlapping_items(
            self.block_data["items"]
        )

        data = {f"block/{self.block_name}": self.block_data}
        # fieldsets are already named BLOCKNAME_REGNAME, so add them with fieldset/ prefix
        data.update({f"fieldset/{name}": fs for name, fs in self.fieldsets.items()})

        yaml_path = imx9_peripheral_yaml_path(self.block_name, family)
        write_yaml(data, yaml_path)
        print(f"Wrote {yaml_path}")


class NXPCommonParser:
    """Parse *_COMMON.h file for IRQs and base addresses."""

    def __init__(self, common_header_path: Path):
        self.common_header_path = common_header_path
        with open(common_header_path) as f:
            self.content = f.read()

        self.irqs: list[dict[str, Any]] = []
        self.instances: dict[str, tuple[str, int]] = {}  # name → (type, address)

    def parse_irq_enum(self):
        """Extract IRQ enum."""
        # Find enum block
        match = re.search(
            r"typedef\s+enum\s+IRQn\s*\{(.*?)\}\s*(?:IRQn_Type|IRQn)\s*;",
            self.content,
            re.DOTALL,
        )
        if not match:
            return

        enum_body = match.group(1)

        for line in enum_body.split("\n"):
            line = line.strip()
            if not line or line.startswith("/*"):
                continue

            # Match: NAME_IRQn = VALUE, /*!< description */
            entry_match = re.match(
                r"(\w+_IRQn)\s*=\s*(-?\d+)\s*,?\s*(?:/\*\*<?\s*(.*?)\s*\*/)?", line
            )
            if not entry_match:
                continue

            name_with_suffix = entry_match.group(1)
            value = int(entry_match.group(2))
            description = entry_match.group(3) or ""

            # The 937/95/952 CM7 headers name these slots Reserved, but their
            # descriptions identify the ELE Side A lines (IMX95RM, IRQ 21-26).
            ele = re.match(r"AONMIX Sentinel MU([0-5]) SideA ", description)
            if ele and self.common_header_path.name in (
                "MIMX9596_cm7_COMMON.h",
                "MIMX9529_cm7_COMMON.h",
                "MIMX9375_cm7_COMMON.h",
            ):
                if value != 21 + int(ele[1]):
                    raise ValueError(f"unexpected ELE MU{ele[1]} interrupt {value}")
                name_with_suffix = f"ELE_MU{ele[1]}_MUA_IRQn"

            # Skip auxiliary constants and reserved entries
            if "NotAvail" in name_with_suffix or "RESERVED" in name_with_suffix.upper():
                continue

            # Skip negative values (ARM core exceptions)
            if value < 0:
                continue

            name = strip_suffix(name_with_suffix, "_IRQn")
            self.irqs.append(
                {
                    "name": name,
                    "value": value,
                    "description": description.strip(),
                }
            )

    def parse_base_addresses(self):
        """Extract base addresses and instance casts."""
        # Find _BASE and _BASE_NS defines
        bases: dict[str, int] = {}

        for match in re.finditer(
            r"#define\s+(\w+_BASE(?:_NS)?)\s+\((0x[0-9a-fA-F]+)u?\)", self.content
        ):
            name = match.group(1)
            addr = safe_hex_to_int(match.group(2))
            if addr is not None:
                bases[name] = addr

        # Find instance casts: NAME or NAME_NS -> (TYPE_Type *) BASE
        for match in re.finditer(
            r"#define\s+(\w+)(?:_NS)?\s+\(\((\w+)_Type\s*\*\)\s*(\w+_BASE(?:_NS)?)\)",
            self.content,
        ):
            instance_name = match.group(1)
            block_type = match.group(2)
            base_macro = match.group(3)

            # Resolve base address - try _NS variant first, then fallback to non-NS
            base_addr = None
            if base_macro in bases:
                base_addr = bases[base_macro]
            elif base_macro.endswith("_NS"):
                # Try without _NS suffix
                base_no_ns = base_macro[:-3]  # Remove _NS
                if f"{base_no_ns}_BASE_NS" in bases:
                    base_addr = bases[f"{base_no_ns}_BASE_NS"]
                elif f"{base_no_ns}_BASE" in bases:
                    base_addr = bases[f"{base_no_ns}_BASE"]
            else:
                # Try with _NS suffix
                base_with_ns = f"{base_macro}_NS"
                if base_with_ns in bases:
                    base_addr = bases[base_with_ns]

            if base_addr is not None:
                # Normalize instance name (remove _NS suffix for canonical name)
                canonical_name = instance_name.replace("_NS", "")
                self.instances[canonical_name] = (block_type, base_addr)

    def parse(self):
        """Parse the common file."""
        self.parse_irq_enum()
        self.parse_base_addresses()


class NXPChipParser:
    """Parse chip header file to get included peripherals."""

    def __init__(self, chip_header_path: Path, common_parser: NXPCommonParser):
        self.chip_header_path = chip_header_path
        with open(chip_header_path) as f:
            self.content = f.read()

        self.common = common_parser

        # Extract chip name and core from path
        match = re.search(r"(MIMX\d+)_(\w+)\.h", chip_header_path.name)
        if match:
            self.chip_name = match.group(1)
            self.core = match.group(2).lower()
        else:
            self.chip_name = "UNKNOWN"
            self.core = "cm33"

    def get_included_peripherals(self) -> list[str]:
        """Extract list of included PERI_*.h files."""
        peripherals = []
        for match in re.finditer(r'#include\s+"PERI_(\w+)\.h"', self.content):
            peripherals.append(match.group(1))
        return peripherals

    def emit_json(self, family: str):
        """Write chip descriptor JSON for `family` (e.g. `imx95`)."""

        # Build peripherals list from instances
        peripherals = []
        for instance_name, (block_type, base_addr) in self.common.instances.items():
            peripherals.append(
                {
                    "name": instance_name,
                    "base_address": f"0x{base_addr:08x}",
                    "block": f"{block_type.lower()}/{block_type}",
                }
            )

        chip_json = {
            "name": self.chip_name,
            "family": family,
            "core": self.core,
            "irqs": self.common.irqs,
            "peripherals": sorted(peripherals, key=lambda x: x["name"]),
        }

        # The bundled file is keyed by family + core, with the canonical `mimx`
        # prefix: e.g. `mimx95_cm7.json`.
        json_path = OUTPUT_DIR / "chip" / f"m{family}_{self.core}.json"
        write_json(chip_json, json_path)
        print(f"Wrote {json_path}")


def main():
    parser = argparse.ArgumentParser(description="Parse NXP MCUX CMSIS headers")
    parser.add_argument(
        "--family", choices=list(FAMILY_REPRESENTATIVES.keys()), help="Family to parse"
    )
    parser.add_argument("--all", action="store_true", help="Parse all families")
    args = parser.parse_args()

    families_to_parse = (
        FAMILY_REPRESENTATIVES.keys()
        if args.all
        else ([args.family] if args.family else [])
    )

    if not families_to_parse:
        print("Error: specify --family or --all")
        sys.exit(1)

    for family in families_to_parse:
        family_dir = DATA_DIR / family
        if not family_dir.exists():
            print(f"Warning: {family_dir} not found")
            continue

        # Parse all PERI_*.h files
        print(f"Parsing {family}...")

        # Determine which i.MX9 subfamily this input represents.
        subfamily = family.split("_")[0]

        peri_files = sorted(family_dir.glob("PERI_*.h"))
        for peri_file in peri_files:
            peri_parser = NXPPeripheralParser(peri_file)
            peri_parser.parse()
            peri_parser.emit_yaml(subfamily)

        if subfamily == "imx93":
            mbc2 = (family_dir / "PERI_TRDC_MBC2.h").read_text()
            mbc4 = (family_dir / "PERI_TRDC_MBC4.h").read_text()
            write_yaml(
                trdc_ir(mbc2, mbc4), imx9_peripheral_yaml_path("trdc", subfamily)
            )

        # Parse chip descriptor(s)
        chip_header, common_header_name = FAMILY_REPRESENTATIVES[family]
        chip_header_path = family_dir / f"{chip_header}.h"
        common_header_path = family_dir / common_header_name

        if chip_header_path.exists() and common_header_path.exists():
            common_parser = NXPCommonParser(common_header_path)
            common_parser.parse()

            if family == "imx95_cm7":
                # SM's MIMX95_MU.h casts MU_ELE0 to MU_Type. Keep i.MX 952's
                # independent MCUX S3MU definitions for the SM mapping check.
                for name, address in ele_mailboxes("MIMX95").items():
                    common_parser.instances.setdefault(name, ("MU", address))

            chip_parser = NXPChipParser(chip_header_path, common_parser)
            chip_parser.emit_json(subfamily)

    consolidate_identical_imx9_peripherals()
    consolidate_numbered_imx9_peripherals()


if __name__ == "__main__":
    main()
