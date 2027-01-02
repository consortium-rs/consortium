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

"""Compact i.MX 93 TRDC checker layouts from the nested MCUX register arrays."""

import re


def register(header, name):
    """Read a nested u32 register's offset, strides, and array lengths."""
    declaration = re.search(
        rf"uint32_t {name}((?:\[\w+\])*)\s*;[^\n]*?offset: (0x\w+)"
        r"(?:, array step: ([^,]*?(?:0x\w+)(?:, index\d+\*0x\w+)*))?",
        header,
    )
    if not declaration:
        raise ValueError(f"missing TRDC register {name}")
    dimensions, offset, steps = declaration.groups()
    counts = [count(header, macro) for macro in re.findall(r"\[(\w+)\]", dimensions)]
    return (
        int(offset, 16),
        [int(step, 16) for step in re.findall(r"0x\w+", steps or "")],
        counts,
    )


def count(header, macro):
    return int(re.search(rf"^#define {macro}\s+(\d+)u$", header, re.MULTILINE)[1])


def trdc_ir(mbc2, mbc4):
    """Fold the vendor's repeated per-DID declarations into nested PAC blocks."""

    def item(name, offset, *, array=None, **kwargs):
        result = dict(name=name, byte_offset=offset, **kwargs)
        if array:
            length, stride = array
            result["array"] = {"len": length, "stride": stride}
        return result

    def register_array(header, name, output, base, **kwargs):
        offset, steps, (length,) = register(header, name)
        return item(output, offset - base, array=(length, steps[-1]), **kwargs)

    def fieldset(source, fields):
        result = []
        for name in fields:
            mask = int(
                re.search(
                    rf"^#define TRDC_MBC2_{source}_{name}_MASK\s+\((0x\w+)[uU]\)",
                    mbc2,
                    re.MULTILINE,
                )[1],
                16,
            )
            shift = (mask & -mask).bit_length() - 1
            result.append(
                {
                    "name": name,
                    "bit_offset": shift,
                    "bit_size": (mask >> shift).bit_length(),
                }
            )
        return {"fields": result}

    mbc_base, (mbc_stride, _), _ = register(mbc2, "MBC_MEM_GLBCFG")
    cfg0, _, _ = register(mbc2, "MBC_DOM0_MEM0_BLK_CFG_W")
    cfg1, _, _ = register(mbc2, "MBC_DOM1_MEM0_BLK_CFG_W")
    domain_stride = cfg1 - cfg0

    ir = {}
    for size, header in ((2, mbc2), (4, mbc4)):
        hwcfg, _, _ = register(header, "TRDC_HWCFG0")
        mrc_base, (mrc_stride,), _ = register(header, "MRC_GLBCFG")
        mbc_count = count(header, f"TRDC_MBC{size}_MBC_INDEX_COUNT")
        mrc_count = count(header, f"TRDC_MBC{size}_MRC_INDEX_COUNT")
        ir[f"block/TrdcMbc{size}"] = {
            "items": [
                item("HWCFG0", hwcfg, access="Read", fieldset="Hwcfg"),
                item("MBC", mbc_base, block="Mbc", array=(mbc_count, mbc_stride)),
                item(
                    "MRC", mrc_base, block=f"Mrc{size}", array=(mrc_count, mrc_stride)
                ),
            ]
        }

        first, (*_, region_stride, word_stride), (regions, words) = register(
            header, "MRC_DOM0_RGD_W"
        )
        second, _, _ = register(header, "MRC_DOM1_RGD_W")
        nse, _, _ = register(header, "MRC_DOM0_RGD_NSE")
        ir[f"block/Mrc{size}"] = {
            "items": [
                item("GLBCFG", 0, access="Read", fieldset="RegionCount"),
                register_array(
                    header, "MRC_GLBAC", "GLBAC", mrc_base, fieldset="Glbac"
                ),
                item(
                    "DOMAIN",
                    first - mrc_base,
                    block=f"MrcDomain{size}",
                    array=(16, second - first),
                ),
            ]
        }
        ir[f"block/MrcDomain{size}"] = {
            "items": [
                item("REGION", 0, block="Region", array=(regions, region_stride)),
                item("NSE", nse - first),
            ]
        }
        assert words == 2 and word_stride == 4

    ir["block/Mbc"] = {
        "items": [
            register_array(
                mbc2,
                "MBC_MEM_GLBCFG",
                "GLBCFG",
                mbc_base,
                access="Read",
                fieldset="Glbcfg",
            ),
            register_array(mbc2, "MBC_MEMN_GLBAC", "GLBAC", mbc_base, fieldset="Glbac"),
            item(
                "DOMAIN", cfg0 - mbc_base, block="MbcDomain", array=(16, domain_stride)
            ),
        ]
    }
    # The accessors expose the largest register array among the two MCUX layouts.
    # The applicable port's GLBCFG (or the chip database) bounds usable words.
    domain = []
    for port in range(4):
        for kind in ("CFG", "NSE"):
            name = f"MBC_DOM0_MEM{port}_BLK_{kind}_W"
            first = register_array(mbc2, name, f"MEM{port}_{kind}", cfg0)
            second = register_array(mbc4, name, f"MEM{port}_{kind}", cfg0)
            assert first["byte_offset"] == second["byte_offset"]
            first["array"]["len"] = max(first["array"]["len"], second["array"]["len"])
            if kind == "CFG":
                first["fieldset"] = "BlockConfig"
            domain.append(first)
    ir["block/MbcDomain"] = {
        "description": "Domain block registers. The port's GLBCFG bounds the implemented words.",
        "items": domain,
    }
    ir["block/Region"] = {
        "items": [
            item("START", 0, fieldset="RegionStart"),
            item("END", 4, fieldset="RegionEnd"),
        ]
    }
    ir["fieldset/Hwcfg"] = fieldset("TRDC_HWCFG0", ("NDID", "NMBC", "NMRC"))
    ir["fieldset/Glbcfg"] = fieldset("MBC_MEM_GLBCFG", ("NBLKS", "SIZE_LOG2"))
    ir["fieldset/Glbac"] = fieldset(
        "MBC_MEMN_GLBAC",
        [
            world + permission
            for world in ("NU", "NP", "SU", "SP")
            for permission in "XWR"
        ],
    )
    ir["fieldset/BlockConfig"] = fieldset(
        "MBC_DOM0_MEM0_BLK_CFG_W", ("MBACSEL0", "NSE0")
    )
    for field, name in zip(
        ir["fieldset/BlockConfig"]["fields"], ("MBACSEL", "NSE"), strict=True
    ):
        field.update(name=name, array={"len": 8, "stride": 4})
    ir["fieldset/RegionCount"] = fieldset("MRC_GLBCFG", ("NRGNS",))
    ir["fieldset/RegionStart"] = fieldset("MRC_DOM0_RGD_W", ("MRACSEL", "STRT_ADDR"))
    ir["fieldset/RegionEnd"] = fieldset("MRC_DOM0_RGD_W", ("VLD", "NSE", "END_ADDR"))
    return ir


def check_imx_atf(controllers, source):
    """Check the controller bases, CM33 policies and allocated slots against TF-A."""
    config = (source / "trdc_config.h").read_text()
    driver = (source / "trdc.c").read_text()
    for controller in controllers:
        name = controller["name"]
        base = re.search(rf"#define\s+{name}_BASE\s+U\((0x\w+)\)", config)
        assert base and int(base[1], 16) == controller["base"], (
            f"{name}: TF-A base differs"
        )
        table = name.lower()
        resumes = bool(re.search(rf"\bvoid\s+{table}_reinit\(", driver))
        assert resumes == controller["reinitialized_on_resume"], (
            f"{name}: TF-A reinit differs"
        )
        glbac_table = re.search(
            rf"{table}_mbc_glbac\[\]\s*=\s*\{{(.*?)\}};", config, re.DOTALL
        )[1]
        mbc_table = re.search(
            rf"{table}_mbc\[\]\s*=\s*\{{(.*?)\}};", config, re.DOTALL
        )[1]
        for mbc in controller["mbcs"]:
            index = mbc["index"]
            slots = {6, 7}
            slots.update(
                int(slot)
                for slot in re.findall(rf"\{{\s*{index},\s*(\d+),", glbac_table)
            )
            assert set(mbc["reserved_glbac"]) == slots, (
                f"{name} MBC{index}: TF-A GLBAC slots differ"
            )
            for mem in mbc["memories"]:
                row = (
                    rf"\{{\s*{index},\s*{mem['did']},\s*{mem['port']},\s*"
                    rf"MBC_BLK_ALL,\s*{mem['boot_glbac']},\s*true\s*\}}"
                )
                assert re.search(row, mbc_table), (
                    f"{name} MBC{index} {mem['name']}: TF-A policy differs"
                )
