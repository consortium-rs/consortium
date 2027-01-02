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

"""Parse STM32MP CMSIS headers into chiptool IR YAML and chip JSON."""

import re
import sys
from pathlib import Path
from typing import Any

from common import (
    calc_bit_size_from_mask,
    evaluate_expr,
    extract_description,
    mask_ranges,
    safe_hex_to_int,
    strip_suffix,
    write_json,
    write_yaml,
)

DATA_DIR = Path(__file__).resolve().parents[2] / "data"
OUTPUT_DIR = (
    Path(__file__).resolve().parents[2] / "crates" / "consortium-data" / "database"
)

FAMILY_REPRESENTATIVES = {
    "stm32mp21_cm33": "stm32mp215fxx_cm33.h",
    "stm32mp23_cm33": "stm32mp235fxx_cm33.h",
    "stm32mp25_cm33": "stm32mp257fxx_cm33.h",
    "stm32mp25_cm0p": "stm32mp257fxx_cm0.h",
}

#: The family whose register layouts are written as `<block>_v1.yaml`. It
#: declares every block the others do.
REFERENCE_FAMILY = "stm32mp25_cm33"

#: Families that share the reference die. STM32MP23 is the MP25 die with
#: instances fused off (RM0457 covers both), and the CM0+ sees the same
#: peripherals; their headers may only omit what the reference declares.
SUBSET_FAMILIES = {"stm32mp23_cm33", "stm32mp25_cm0p"}

#: Families on a die of their own (STM32MP21, RM0506), mapped to the suffix of
#: the IR files written for each block whose layout differs from the reference.
OWN_FAMILIES = {"stm32mp21_cm33": "stm32mp21"}

# A few CMSIS structs glue their qualifier straight onto `TypeDef` instead of
# using the usual `_TypeDef` suffix (e.g. `FDCAN_GlobalTypeDef`,
# `IPCC_CommonTypeDef`), so the generic `_TypeDef` matcher skips them and their
# instances never reach the chip descriptor. Map each malformed type name to the
# canonical block name so it is emitted like every other peripheral. FDCAN's
# bitfield macros are prefixed `FDCAN_<REG>`, so the block must be `FDCAN` (not
# `FDCAN_Global`) for register/fieldset linking to resolve. Types absent from
# this map keep the historical behavior of being skipped.
CAMEL_TYPEDEF_BLOCKS = {
    "FDCAN_Global": "FDCAN",
}

# CMSIS describes these RIF arrays as nested typedefs. The scalar register
# parser does not see them, so supply the offsets and strides from the CM33
# header. RIMC and RIFSC_ID already use RIFSC-relative register offsets.
RIF_SUBBLOCKS = {
    "RISC": [
        ("PER", "RISC_Comp", 0x100, 128, 8),
        ("RIMC", "RIMC", 0xC00, None, None),
        ("ID", "RIFSC_ID", 0xFB0, None, None),
    ],
    "RISAF": [
        ("IAR", "RISAF_Illegal", 0x20, 2, 8),
        ("REG", "RISAF_Region", 0x40, 15, 0x40),
    ],
    "RISAB": [("CID", "RISAB_PageComp", 0x800, 7, 0x20)],
}

# The field macros for these registers are named after the containing IP,
# not after the nested CMSIS typedef.
FIELDSET_ALIASES = {
    "DMA_Channel": {"CCIDCFGR": "DMA_CCIDCFGR", "CSEMCR": "DMA_CSEMCR"},
    "RISC_Comp": {"CIDCFGR": "RISC_PERCIDCFGR", "SEMCR": "RISC_PERSEMCR"},
    "RISAF_Illegal": {"IAESR": "RISAF_IAESR", "IADDR": "RISAF_IADDR"},
    "RISAF_Region": {
        "CFGR": "RISAF_REGCFGR",
        "STARTR": "RISAF_REGSTARTR",
        "ENDR": "RISAF_REGENDR",
        "CIDCFGR": "RISAF_REGCIDCFGR",
        "ACFGR": "RISAF_REGZCFGR",
        "ASTARTR": "RISAF_REGZSTARTR",
        "AENDR": "RISAF_REGZENDR",
        "ANESTR": "RISAF_REGZNESTR",
        "BCFGR": "RISAF_REGZCFGR",
        "BSTARTR": "RISAF_REGZSTARTR",
        "BENDR": "RISAF_REGZENDR",
        "BNESTR": "RISAF_REGZNESTR",
    },
}


def normalize_block_name(type_name: str) -> str | None:
    """Map a CMSIS `*TypeDef` struct/cast name to its canonical block name.

    Returns the block name for the well-formed `<Block>_TypeDef` spelling and
    for the malformed CamelCase variants listed in `CAMEL_TYPEDEF_BLOCKS`, or
    `None` for an unrecognized CamelCase variant that should be skipped.
    """
    if type_name.endswith("_TypeDef"):
        return strip_suffix(type_name, "_TypeDef")
    return CAMEL_TYPEDEF_BLOCKS.get(strip_suffix(type_name, "TypeDef"))


class STM32HeaderParser:
    def __init__(self, header_path: Path):
        self.header_path = header_path
        with open(header_path) as f:
            self.content = f.read()

        # Extract family and core from path
        parts = header_path.parent.name.split("_")
        self.family_prefix = parts[0]  # stm32mp25, stm32mp21, etc.
        self.core = parts[1]  # cm33, cm0p

        # Extract chip variant from filename (e.g., stm32mp215fxx → mp215f)
        match = re.search(r"stm32(mp\d[a-z]?)xx", header_path.stem)
        self.chip_variant = match.group(1) if match else "unknown"

        self.irqs: list[dict[str, Any]] = []
        self.blocks: dict[str, dict[str, Any]] = {}
        self.fieldsets: dict[str, dict[str, Any]] = {}
        self.peripherals: list[dict[str, Any]] = []

    @staticmethod
    def _is_aggregate_alias(field_name: str, field_names: set[str]) -> bool:
        """Return true for CMSIS aggregate aliases covered by concrete fields."""
        if field_name.endswith("x"):
            return True
        if field_name == "LPUART":
            return True
        if field_name == "CCC" and {"RNW", "ADD"}.issubset(field_names):
            return True
        return any(
            other.startswith(field_name) and other[len(field_name) :].isdigit()
            for other in field_names
            if other != field_name
        )

    @classmethod
    def _prune_overlapping_fields(
        cls, fields: list[dict[str, Any]]
    ) -> list[dict[str, Any]]:
        """Drop aggregate/alternate CMSIS aliases that cannot be represented in chiptool IR."""
        field_names = {field["name"] for field in fields}
        remove: set[int] = set()

        for i, field in enumerate(fields):
            field_mask = field.get("_mask", 0)
            if not field_mask:
                continue

            for j, other in enumerate(fields):
                if i == j:
                    continue

                other_mask = other.get("_mask", 0)
                if not other_mask or not (field_mask & other_mask):
                    continue

                # Two names for exactly the same bits: a mode-dependent alias
                # (`PPSCTRL`/`PPSCMD`), a duplicate from another register
                # variant (`DTID`/`DTIDA`), or a value constant spelled with the
                # field's own mask (`VLC`/`VLC_VLANTAGREPLACE`). chiptool allows
                # one, so keep whichever the header defines first; `fields` is
                # in definition order.
                if field_mask == other_mask:
                    if i > j:
                        remove.add(i)
                        break
                    continue

                if cls._is_aggregate_alias(field["name"], field_names):
                    remove.add(i)
                    break

                if cls._is_aggregate_alias(other["name"], field_names):
                    continue

                same_offset = cls._first_bit(field) == cls._first_bit(other)
                narrower = field["bit_size"] < other["bit_size"]
                if same_offset and narrower:
                    remove.add(i)
                    break

        pruned = []
        for i, field in enumerate(fields):
            if i in remove:
                continue
            field.pop("_mask", None)
            pruned.append(field)

        pruned.sort(key=lambda f: (cls._first_bit(f), f["name"]))
        return pruned

    @staticmethod
    def _split_capture_compare(
        fields: list[dict[str, Any]],
    ) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
        """Separate a capture/compare mode register into its two views.

        A timer `CCMRx` holds different fields in the same bits depending on
        whether a channel is an input (`ICxPSC`, `ICxF`) or an output (`OCxFE`,
        `OCxPE`, `OCxM`, `OCxCE`). chiptool forbids overlapping fields, so the
        register keeps the output view and the input view becomes its own
        fieldset; fields of neither mode (`CCxS`) appear in both. Registers
        without such a collision come back unchanged with an empty input view.
        """

        def mode(field: dict[str, Any]) -> str | None:
            match = re.match(r"(IC|OC)\d", field["name"])
            return match.group(1) if match else None

        inputs = [f for f in fields if mode(f) == "IC"]
        outputs = [f for f in fields if mode(f) == "OC"]
        collide = any(
            i.get("_mask", 0) & o.get("_mask", 0) for i in inputs for o in outputs
        )
        if not collide:
            return fields, []
        shared = [f for f in fields if mode(f) is None]
        output_view = [f for f in fields if mode(f) != "IC"]
        # The shared fields go in both views, and pruning pops each field's
        # `_mask`, so the input view gets its own copies.
        input_view = [dict(f) for f in shared] + inputs
        return output_view, input_view

    @staticmethod
    def _first_bit(field: dict[str, Any]) -> int:
        """Lowest bit of a field, whether its offset is regular or split."""
        offset = field["bit_offset"]
        return offset[0]["start"] if isinstance(offset, list) else offset

    def strip_preprocessor(self):
        """Remove #if/#else/#endif conditionals, keeping all branches."""
        # Simple approach: remove #if/#endif lines but keep content
        lines = []
        skip_depth = 0
        for line in self.content.split("\n"):
            stripped = line.strip()
            if stripped.startswith("#if"):
                skip_depth += 1
                continue
            elif stripped.startswith("#elif"):
                skip_depth = max(0, skip_depth - 1)
                skip_depth += 1
                continue
            elif stripped.startswith("#else"):
                # For #else, we want to keep the else branch
                skip_depth = max(0, skip_depth - 1)
                continue
            elif stripped.startswith("#endif"):
                skip_depth = max(0, skip_depth - 1)
                continue

            lines.append(line)

        self.content = "\n".join(lines)

    def parse_irq_enum(self):
        """Extract IRQ enum entries."""
        # Find enum block
        match = re.search(
            r"typedef\s+enum\s*\{(.*?)\}\s*IRQn_Type\s*;", self.content, re.DOTALL
        )
        if not match:
            return

        enum_body = match.group(1)

        for line in enum_body.split("\n"):
            line = line.strip()
            if not line or line.startswith(("/*", "//")):
                continue

            # Match: NAME_IRQn = VALUE, /*!< description */
            entry_match = re.match(
                r"(\w+_IRQn)\s*=\s*(-?\d+)\s*,?\s*(?:/\*!<\s*(.*?)\s*\*/)?", line
            )
            if not entry_match:
                continue

            name_with_suffix = entry_match.group(1)
            value = int(entry_match.group(2))
            description = entry_match.group(3) or ""

            # Skip reserved entries
            if "RESERVED" in name_with_suffix.upper() or "MAX_IRQ" in name_with_suffix:
                continue

            # Skip negative values (ARM core exceptions)
            if value < 0:
                continue

            name = strip_suffix(name_with_suffix, "_IRQn")
            self.irqs.append(
                {"name": name, "value": value, "description": description.strip()}
            )

    def parse_peripheral_structs(self):
        """Extract typedef struct definitions."""
        # Find all struct blocks. Accept both the usual `<Block>_TypeDef`
        # spelling and CamelCase variants like `FDCAN_GlobalTypeDef` (see
        # `normalize_block_name`).
        pattern = r"typedef\s+struct\s*\{(.*?)\}\s*(\w+TypeDef)\s*;"

        for match in re.finditer(pattern, self.content, re.DOTALL):
            struct_body = match.group(1)
            struct_name_with_suffix = match.group(2)
            struct_name = normalize_block_name(struct_name_with_suffix)
            if struct_name is None:
                continue

            items = []
            current_offset = 0

            for line in struct_body.split("\n"):
                line_stripped = line.strip()
                if not line_stripped or line_stripped.startswith(("/*", "//")):
                    continue

                # Parse field declaration
                # Patterns:
                # __IO uint32_t FIELD;
                # __IO uint32_t FIELD[N];
                # uint32_t RESERVED[N];

                # Extract qualifier and type
                qualifier_match = re.match(
                    r"(__IO|__I|__O)?\s*(uint32_t|uint8_t|uint16_t|uint64_t)\s+(\w+)(?:\[(\d+)\])?\s*;",
                    line_stripped,
                )
                if not qualifier_match:
                    continue

                qualifier = qualifier_match.group(1) or ""
                field_type = qualifier_match.group(2)
                field_name = qualifier_match.group(3)
                array_len = qualifier_match.group(4)

                # Skip reserved fields
                if field_name.startswith("RESERVED"):
                    # Track the gap in offset
                    if array_len:
                        type_size = {
                            "uint8_t": 1,
                            "uint16_t": 2,
                            "uint32_t": 4,
                            "uint64_t": 8,
                        }[field_type]
                        current_offset += int(array_len) * type_size
                    else:
                        type_size = {
                            "uint8_t": 1,
                            "uint16_t": 2,
                            "uint32_t": 4,
                            "uint64_t": 8,
                        }[field_type]
                        current_offset += type_size
                    continue

                # Only fields with an access qualifier are real registers.
                if qualifier not in ("__IO", "__I", "__O"):
                    continue

                # Extract byte offset from comment
                byte_offset = current_offset
                offset_match = re.search(r"Address offset:\s*0x([0-9a-fA-F]+)", line)
                if offset_match:
                    byte_offset = int(offset_match.group(1), 16)
                    current_offset = byte_offset

                # Get description
                description = extract_description(line)

                item: dict[str, Any] = {
                    "name": field_name,
                    "byte_offset": byte_offset,
                }

                if array_len:
                    type_size = {
                        "uint8_t": 1,
                        "uint16_t": 2,
                        "uint32_t": 4,
                        "uint64_t": 8,
                    }[field_type]
                    item["array"] = {
                        "len": int(array_len),
                        "stride": type_size,
                    }
                    current_offset = byte_offset + int(array_len) * type_size
                else:
                    type_size = {
                        "uint8_t": 1,
                        "uint16_t": 2,
                        "uint32_t": 4,
                        "uint64_t": 8,
                    }[field_type]
                    current_offset = byte_offset + type_size

                if description:
                    item["description"] = description

                items.append(item)

            if items:
                self.blocks[struct_name] = {
                    "description": "",
                    "items": items,
                }

    def parse_bitfield_macros(self):
        """Extract bitfield definitions from _Pos and _Msk macros."""
        # Collect all _Pos defines
        pos_defs: dict[str, int] = {}
        msk_defs: dict[str, int] = {}
        descriptions: dict[str, str] = {}

        # Find all _Pos and _Msk defines
        for match in re.finditer(r"#define\s+(\w+)_Pos\s+\((\d+)U?\)", self.content):
            name = match.group(1)
            pos_defs[name] = int(match.group(2))

        for match in re.finditer(
            r"#define\s+(\w+)_Msk\s+\((0x[0-9a-fA-F]+)UL\s*<<\s*\w+_Pos\)", self.content
        ):
            name = match.group(1)
            mask_val = safe_hex_to_int(match.group(2))
            if mask_val is not None:
                msk_defs[name] = mask_val

        # Extract descriptions from alias macros (e.g., #define FIELD FIELD_Msk /*!< description */)
        for field_name in msk_defs:
            # Look for: #define FIELDNAME FIELDNAME_Msk /*!< description */
            alias_pattern = rf"#define\s+{re.escape(field_name)}\s+{re.escape(field_name)}_Msk\s+(.*?\*/)"
            alias_match = re.search(alias_pattern, self.content)
            if alias_match:
                descriptions[field_name] = extract_description(
                    f"/* {alias_match.group(1)}"
                )
            else:
                # Fall back to _Msk line (may just be hex value like /*!< 0x000000FF */)
                msk_pattern = (
                    rf"#define\s+{re.escape(field_name)}_Msk\s+.*?(\/\*.*?\*\/)"
                )
                msk_match = re.search(msk_pattern, self.content, re.DOTALL)
                if msk_match:
                    descriptions[field_name] = extract_description(msk_match.group(1))

        # Group by register (PERIPH_REG)
        fieldsets_dict: dict[str, list[dict[str, Any]]] = {}

        for field_name, bit_offset in pos_defs.items():
            if field_name not in msk_defs:
                continue

            mask_val = msk_defs[field_name]
            description = descriptions.get(field_name, "")

            # Extract the register name from the longest known block/register
            # prefix. Splitting at the last underscore loses registers whose
            # fields contain underscores (for example
            # `I3C_TIMINGR0_SCLL_PP`).
            known = []
            for block_name, block_data in self.blocks.items():
                for item in block_data["items"]:
                    prefix = f"{block_name}_{item['name']}_"
                    if field_name.startswith(prefix):
                        known.append(
                            (len(prefix), prefix[:-1], field_name[len(prefix) :])
                        )

            if known:
                _, reg_name, field_ident = max(known)
            else:
                parts = field_name.rsplit("_", 1)
                if len(parts) != 2:
                    continue
                reg_name, field_ident = parts

            if reg_name not in fieldsets_dict:
                fieldsets_dict[reg_name] = []

            # Calculate bit size from unshifted mask
            bit_size = calc_bit_size_from_mask(mask_val)

            # A mask with gaps (`TIM_SMCR_TS` is bits 4-6 and 20-21) is a split
            # field: chiptool takes it as a list of inclusive bit ranges. A
            # single offset would claim the gap and collide with its neighbours.
            ranges = mask_ranges(mask_val << bit_offset)
            offset: int | list[dict[str, int]] = (
                bit_offset
                if len(ranges) <= 1
                else [{"start": start, "end": end} for start, end in ranges]
            )

            # Some registers (e.g. GPIO_ADVCFGRL/H) name each per-pin nibble with a
            # bare number (macro `GPIO_ADVCFGRL_0_Pos`), which cannot be a Rust ident.
            # Prefix digit-leading field names with the register's last token so the
            # generated PAC compiles (e.g. `0` -> `ADVCFGRL0`).
            if field_ident and field_ident[0].isdigit():
                field_ident = f"{reg_name.rsplit('_', 1)[-1]}{field_ident}"

            field: dict[str, Any] = {
                "name": field_ident,
                "bit_offset": offset,
                "bit_size": bit_size,
                "_mask": mask_val << bit_offset,
            }

            if description:
                field["description"] = description

            fieldsets_dict[reg_name].append(field)

        # Convert to fieldsets
        for reg_name, fields in fieldsets_dict.items():
            fields, input_view = self._split_capture_compare(fields)
            self.fieldsets[reg_name] = {
                "description": "",
                "fields": self._prune_overlapping_fields(fields),
            }
            if input_view:
                self.fieldsets[f"{reg_name}_INPUT"] = {
                    "description": f"{reg_name} as read in input-capture mode",
                    "fields": self._prune_overlapping_fields(input_view),
                }

    def parse_base_addresses_and_instances(self):
        """Extract base addresses and instance casts."""
        # Build symbol table for address resolution
        symbols: dict[str, int] = {}

        # A TrustZone core (CM33) names every window twice and we take the
        # non-secure alias: `NAME_BASE_NS` and `#define NAME_NS ((T *) NAME_BASE_NS)`.
        # A core without TrustZone (the MP25 CM0+) has one window, spelled
        # `NAME_BASE` and `#define NAME ((T *) NAME_BASE)`.
        suffix = "_NS" if re.search(r"#define\s+\w+_BASE_NS\s", self.content) else ""

        # Known anchors
        symbols[f"PERIPH_BASE{suffix}"] = 0x40000000
        symbols["MPU_AXI_BUS_MEMORY_BASE"] = 0x50000000

        # Parse all base-address defines
        for match in re.finditer(
            rf"#define\s+(\w+)_BASE{suffix}\s+\((.*?)\)", self.content
        ):
            name = match.group(1)
            expr = match.group(2)
            val = evaluate_expr(expr, symbols)
            if val is not None:
                symbols[f"{name}_BASE{suffix}"] = val

        # Parse instance casts (NAME[_NS] -> (TYPE_TypeDef *) NAME_BASE[_NS])
        instances: dict[str, tuple[str, int]] = {}

        for match in re.finditer(
            rf"#define\s+(\w+){suffix}\s+\(\((\w+TypeDef)\s*\*\)\s*(\w+_BASE{suffix})\)",
            self.content,
        ):
            instance_name = match.group(1)
            block_type = normalize_block_name(match.group(2))
            base_macro = match.group(3)

            if block_type is not None and base_macro in symbols:
                base_addr = symbols[base_macro]
                instances[instance_name] = (block_type, base_addr)

        # Build peripherals list from instances
        for instance_name, (block_type, base_addr) in instances.items():
            self.peripherals.append(
                {
                    "name": instance_name,
                    "base_address": f"0x{base_addr:08x}",
                    "block": f"{block_type.lower()}/{block_type}",
                }
            )

    def link_blocks_to_fieldsets(self):
        """Link block items to their fieldsets."""
        for block_name, block_data in self.blocks.items():
            aliases = FIELDSET_ALIASES.get(block_name, {})
            for item in block_data["items"]:
                reg_name = item["name"]
                fieldset_name = aliases.get(reg_name, f"{block_name}_{reg_name}")

                if fieldset_name in self.fieldsets:
                    item["fieldset"] = fieldset_name

    def block_layouts(self) -> dict[str, dict[str, Any]]:
        """Each register block as its IR document: the block plus its fieldsets."""
        layouts = {}
        for block_name, block_data in self.blocks.items():
            data = {f"block/{block_name}": block_data}
            for item in block_data.get("items", []):
                if "fieldset" in item:
                    fs_name = item["fieldset"]
                    if fs_name in self.fieldsets:
                        data[f"fieldset/{fs_name}"] = self.fieldsets[fs_name]
            layouts[block_name.lower()] = data
        for parent, children in RIF_SUBBLOCKS.items():
            if parent.lower() not in layouts:
                continue
            layout = layouts[parent.lower()]
            items = list(layout[f"block/{parent}"]["items"])
            if parent == "RISAF":
                # The scalar parser skips IAR, so it otherwise places the
                # key registers over the illegal-access records.
                items = [
                    {**item, "byte_offset": 0x30} if item["name"] == "KEYR" else item
                    for item in items
                ]
            for name, child, offset, count, stride in children:
                child_layout = layouts.get(child.lower())
                if child_layout is None:
                    # The CM0+ header omits some subblocks it cannot access.
                    continue
                item = {"name": name, "byte_offset": offset, "block": child}
                if count is not None:
                    item["array"] = {"len": count, "stride": stride}
                items.append(item)
                if count is None:
                    # The standalone CMSIS layouts use RIFSC-relative offsets.
                    # Rebase only the embedded copy to the subblock's start.
                    child_key = f"block/{child}"
                    child_block = child_layout[child_key]
                    child_layout = {
                        **child_layout,
                        child_key: {
                            **child_block,
                            "items": [
                                {**reg, "byte_offset": reg["byte_offset"] - offset}
                                for reg in child_block["items"]
                            ],
                        },
                    }
                layout.update(child_layout)
            layout[f"block/{parent}"] = {
                "description": layout[f"block/{parent}"]["description"],
                "items": sorted(items, key=lambda item: item["byte_offset"]),
            }
        return layouts

    def emit_chip(self):
        """Write the chip JSON. Register IR is written by `emit_blocks`."""
        chip_name = f"{self.family_prefix}_{self.chip_variant}_{self.core}"
        chip_json = {
            "name": chip_name,
            "family": self.family_prefix,
            "core": self.core,
            "irqs": self.irqs,
            "peripherals": sorted(self.peripherals, key=lambda x: x["name"]),
        }

        # The bundled file is keyed by family + core (the chip-variant segment is
        # dropped): e.g. `stm32mp25_cm33.json`.
        json_path = OUTPUT_DIR / "chip" / f"{self.family_prefix}_{self.core}.json"
        write_json(chip_json, json_path)
        print(f"Wrote {json_path}")

    def parse(self):
        """Run full parsing pipeline."""
        self.strip_preprocessor()
        self.parse_irq_enum()
        self.parse_peripheral_structs()
        self.parse_bitfield_macros()
        self.parse_base_addresses_and_instances()
        self.link_blocks_to_fieldsets()
        self.emit_chip()


def drop_descriptions(value: Any) -> Any:
    if isinstance(value, dict):
        return {
            key: drop_descriptions(item)
            for key, item in value.items()
            if key != "description"
        }
    if isinstance(value, list):
        return [drop_descriptions(item) for item in value]
    return value


def _named(items: list[dict[str, Any]]) -> dict[str, dict[str, Any]]:
    return {item["name"]: item for item in items}


def is_layout_subset(layout: dict[str, Any], reference: dict[str, Any]) -> bool:
    """Whether every register, field and enum in `layout` is in `reference`, unchanged.

    The reference may carry more (registers for instances this part does not
    bond out), but nothing the part declares may sit elsewhere or differ.
    """
    for key, value in layout.items():
        ref = reference.get(key)
        if ref is None:
            return False
        for list_key in ("items", "fields", "variants"):
            if list_key in value:
                ref_items = _named(ref.get(list_key, []))
                if any(
                    ref_items.get(n) != i for n, i in _named(value[list_key]).items()
                ):
                    return False
        rest = {
            k: v for k, v in value.items() if k not in ("items", "fields", "variants")
        }
        ref_rest = {
            k: v for k, v in ref.items() if k not in ("items", "fields", "variants")
        }
        if rest != ref_rest:
            return False
    return True


def emit_blocks(layouts: dict[str, dict[str, dict[str, Any]]]) -> None:
    """Write one IR file per block layout, `_v1` from `REFERENCE_FAMILY`.

    Families in `SUBSET_FAMILIES` must declare a subset of the reference: the
    same die, whose header omits what the part does not bond out. They reuse
    `_v1`. Every block of a family in `OWN_FAMILIES` whose layout differs from
    the reference (descriptions ignored) is written as `<block>_<family>.yaml`;
    an identical one reuses `_v1`. Anything else fails the run.
    """
    peri = OUTPUT_DIR / "peri" / "stm32mp"
    reference = layouts[REFERENCE_FAMILY]
    for block, data in sorted(reference.items()):
        path = peri / f"{block}_v1.yaml"
        write_yaml(data, path)
        print(f"Wrote {path}")

    errors = []
    for family, blocks in layouts.items():
        if family == REFERENCE_FAMILY:
            continue
        for block, data in sorted(blocks.items()):
            ref = reference.get(block)
            if ref is None:
                errors.append(f"{family}: block {block} is not in {REFERENCE_FAMILY}")
                continue
            layout, ref_layout = drop_descriptions(data), drop_descriptions(ref)
            if layout == ref_layout:
                continue
            if family in SUBSET_FAMILIES and is_layout_subset(layout, ref_layout):
                continue
            if family in OWN_FAMILIES:
                path = peri / f"{block}_{OWN_FAMILIES[family]}.yaml"
                write_yaml(data, path)
                print(f"Wrote {path}")
                continue
            how = (
                "beyond omissions" if family in SUBSET_FAMILIES else "and has no own IR"
            )
            errors.append(
                f"{family}: block {block} differs from {REFERENCE_FAMILY} {how}"
            )
    if errors:
        sys.exit("\n".join(errors))


def main():
    layouts = {}
    for family, header_file in FAMILY_REPRESENTATIVES.items():
        header_path = DATA_DIR / family / header_file
        if not header_path.exists():
            sys.exit(f"{header_path} not found; run `just pac-prepare`")

        print(f"Parsing {family}...")
        p = STM32HeaderParser(header_path)
        p.parse()
        layouts[family] = p.block_layouts()
    emit_blocks(layouts)


if __name__ == "__main__":
    main()
