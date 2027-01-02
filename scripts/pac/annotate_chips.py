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

"""Annotate the chip dumps with each peripheral's interrupts, clock gate and RIF unit.

Runs after the IR corrections (`patches/ir/`) and before anything else reads
`crates/consortium-data/database/chip/<chip>_<core>.json`, and rewrites each dump
in place, adding three optional keys per peripheral:

  * `irqs`: every NVIC line of this core that the peripheral raises, as
    `{"signal": <str | null>, "name": <interrupt name>}`. `signal` is the part of
    the line's name after the peripheral (`FDCAN1_IT1` -> `IT1`, `DMA4_0_1` ->
    `0_1`) and `null` when the line is named after the peripheral alone. One
    line may be listed under several peripherals when they share it.
  * `clock`: the gate this core opens to clock the peripheral, when it has one
    it can reach. Its `kind` selects the rest:

      - `rcc` (STM32MP2): the peripheral's `RCC_<X>CFGR` register as `register`
        and byte `offset`, and the bit positions of its `enable`, `reset` and
        `lp_enable` fields (`reset`/`lp_enable` may be `null`). Read from this
        chip's own CMSIS header, because the RCC layout differs between dies.
      - `lpcg` (i.MX 93): the CCM LPCG `index` from MCUX's `clock_ip_name_t`,
        and its CCM-relative `offset` (`0x8000 + index * 0x40`).
      - `scmi` (i.MX 937/95/952): the System Manager clock `id` of the
        peripheral's own clock root (`CLOCK_ROOT_<X> + CLOCK_NUM_SRC`).

    `shared` is true when another peripheral of the same map uses the same gate,
    so whoever enables it must count users before disabling it.
  * `core_clock` (i.MX 937/95/952, on the chip, not a peripheral): the System
    Manager clock `id` and `root` of the core itself (`M7`), which SysTick
    counts. Its rate is read, never gated (SUP-D5.1).
  * `rifsc` (STM32MP2): the RIFSC entry that decides which core may use the
    peripheral, as the `id` ST's device-tree bindings name it and its `index` in
    the RISUP table. Read from ST's ResourcesManager header.

Interrupt attribution is rule-based, with a per-family table of exceptions.
A line that no rule attributes and no table skips stops the run, so new vendor
data is never dropped silently: attribute it in `IRQ_ALIASES` or, when no
peripheral of this map owns it, list it in `IRQ_UNOWNED`.

Run from the repository root, after `prepare.sh` has staged `./data`:

    python3 scripts/pac/annotate_chips.py
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass, field
from pathlib import Path

from clock_topology import CATALOG
from parse_stm32 import FAMILY_REPRESENTATIVES

ROOT = Path(__file__).resolve().parents[2]
CHIP_DIR = ROOT / "crates" / "consortium-data" / "database" / "chip"
DATA_DIR = ROOT / "data"
ST_RESOURCES = ROOT / "submodules/STM32CubeMP2/Utilities/ResourcesManager"

# ---------------------------------------------------------------------------
# Interrupt attribution
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class IrqTable:
    """A family's exceptions to the attribution rules."""

    #: Interrupt name to `(peripheral, signal)` owners, for lines whose name
    #: does not start with their owner's.
    aliases: dict[str, tuple[tuple[str, str | None], ...]] = field(default_factory=dict)
    #: `(pattern, peripheral template, signal template)`: a full-match regular
    #: expression whose groups fill the templates (`{1}`, `{2}`, ...). An owner
    #: that the map does not contain makes the line unowned, not an error,
    #: because the pattern describes a whole family of blocks.
    patterns: tuple[tuple[str, str, str | None], ...] = ()
    #: Lines no peripheral of this map owns: core, debug, power and interconnect
    #: lines, and blocks the dumps do not describe. Full-match regular
    #: expressions.
    unowned: tuple[str, ...] = ()


STM32MP2_IRQS = IrqTable(
    aliases={
        # The FDCAN clock calibration unit is the `FDCAN_CCU` block.
        "FDCAN_CAL": (("FDCAN_CCU", None),),
        # DCMI and PSSI share one block and one line.
        "DCMI_PSSI": (("DCMI", "PSSI"), ("PSSI", None)),
        "FMC": (("FMC_Common_R", None),),
        "SERF": (("SERC", None),),
        "RAMCFG": tuple(
            (f"RAMCFG_{ram}", None)
            for ram in (
                "SRAM1",
                "SRAM2",
                "SYSRAM",
                "VDERAM",
                "RETRAM",
                "BKPSRAM",
                "LPSRAM1",
                "LPSRAM2",
                "LPSRAM3",
            )
        ),
        "USBH_WAKEUP": (("USBH_EHCI", "WAKEUP"), ("USBH_OHCI", "WAKEUP")),
        "USB3DR": (("USB3", None),),
        "USB3DR_WAKEUP": (("USB3", "WAKEUP"),),
        "USB3DR_BC": (("USB3", "BC"),),
        "CSI2HOST": (("CSI", None),),
        "ETHSW": (("ETHSW_DEIP", None),),
        "ETHSW_MSGBUF": (("ETHSW_ACMMSG", None),),
        "ETHSW_FSC": (("ETHSW_DEIP", "FSC"),),
        "HSEM_S": (("HSEM", "S"),),
    },
    unowned=(
        "PVD",
        "PVM",
        "FPU",
        "VDEC",
        "VENC",
        "GPU",
        "IS2M",
        "BUSPERFM",
        "DDRCTRL",
        "DDRPHYC",
        "DFI_ERR",
        r"VDD(CPU|CORE|GPU)_VD",
        r"CPU\d_SEV",
        r"CPU2_WAKEUP_PIN",
        r"nCTIIRQ\d",
        r"CTI_IRQ\d",
        "COMBOPHY_WAKEUP",
        r"OTG(_WAKEUP)?",
        r"DBG_AUTH_(HOST|ACK)",
    ),
)

IMX9_IRQS = IrqTable(
    aliases={
        # ADC lines on i.MX 93, where the instance is `ADC1`.
        "ADC_ER": (("ADC1", "ER"), ("ADC", "ER")),
        "ADC_WD": (("ADC1", "WD"), ("ADC", "WD")),
        "ADC_EOC": (("ADC1", "EOC"), ("ADC", "EOC")),
        "FlexSPI1": (("FLEXSPI", None), ("XSPI1", None)),
        "TEMPMON": (("TMU", None),),
        "LCDIFv3": (("LCDIF", None),),
        "DSI": (("MIPI_DSI", None),),
        "CSI": (("MIPI_CSI_CSR", None),),
        "ML": (("NPU", None),),
        "ENET_MAC0_Rx_Tx_Done1": (("ENET", "MAC0_Rx_Tx_Done1"),),
        "ENET_MAC0_Rx_Tx_Done2": (("ENET", "MAC0_Rx_Tx_Done2"),),
        "ENET_1588": (("ENET", "1588"),),
        "ENET_QOS_PMT": (("ENET_QOS", "PMT"),),
        # "USB-1 (USB 2.0 Controller)"; i.MX 95 calls that controller `USBC`.
        "USB1": (("USB__USB_OTG1", None), ("USB_OTG1", None), ("USBC", None)),
        "USB2": (("USB__USB_OTG2", None), ("USB_OTG2", None)),
        "USB1_WAKEUP": (("USB__USBNC_OTG1", "WAKEUP"), ("USBNC_OTG1", "WAKEUP")),
        "USB2_WAKEUP": (("USB__USBNC_OTG2", "WAKEUP"), ("USBNC_OTG2", "WAKEUP")),
        "AUDIO_XCVR_0": (("WAKEUP__AUDIO_XCVR", "0"),),
        "AUDIO_XCVR_1": (("WAKEUP__AUDIO_XCVR", "1"),),
        "OCRAM_MECC_0": (("OCRAM_MECC1", "0"),),
        "OCRAM_MECC_1": (("OCRAM_MECC1", "1"),),
        "IRQSTEER_0": (("IRQSTEER", "0"),),
        "DISP_IRQSTEER0": (("DPU_IRQSTEER", "0"),),
        "SYS_CTR1": (("AON__SYS_CTR1__SYS_CTR_COMPARE", None),),
        "XSPI_SLV": (("WAKEUP__XSPI_RESPONDER", None),),
        "CCM": (("CCM_CTRL", None),),
        "ISI": (("CAMERA__ISI", None), ("ISI", None)),
        "BBNSM_NONSECURE": (("BBNSM", "NONSECURE"), ("BBSM__BBNSM", "NONSECURE")),
        "MU_C1": (("CAMERA__MUI_A1__MUA", None),),
    },
    patterns=(
        # `MU<n>_A`/`MU<n>_B` are the A/B windows of MU<n>.
        (r"MU(\d+)_([AB])", "MU{1}_MU{2}", None),
        # eDMA5 instances are named `EDMA5_<n>`, their lines `DMA5_<n>_...`.
        (r"DMA5_(\d)_(.+)", "EDMA5_{1}", "{2}"),
        (r"IRQSTEER_(\d+)", "IRQSTEER", "{1}"),
        (r"DISP_IRQSTEER(\d+)", "DPU_IRQSTEER", "{1}"),
        (r"ISI_(\d+)", "CAMERA__ISI", "{1}"),
        (r"MU_C(\d+)", "CAMERA__MUI_A{1}__MUA", None),
        (r"MU_D(\d+)", "DISPLAY__MUI_A{1}__MUA", None),
        (r"GPT(\d+)", "WAKEUP__GPT{1}", None),
        (r"XSPI1_(\d+)", "XSPI1", "{1}"),
        (r"I3C(\d)_RAW_IRQ_GLUE", "I3C{1}", "RAW_IRQ_GLUE"),
        (r"EDGELOCK_(TRUST|APP|RT)_MUA_(RX|TX)", "MU_{1}__S3MUA", "{2}"),
    ),
    unowned=(
        "DAP",
        r"CTI_\w+",
        "PMU",
        r"CACHE_ECC(_PARITY)?_ERR",
        r"EDGELOCK_\w+",
        r"ELE_GROUP\d",
        r"V2X_\w+",
        r"TRDC_\w+",
        "PS_PARITY_ERR",
        r"TCM_(ECC|ERR)",
        r"MTR_(MASTER_ERR|MSTR)",
        r"DRAM_\w+",
        "DEBUG_WAKEUP",
        r"\w+_RST_SRC(_\d)?",
        r"(SYSREQRST|LOCKUP)_CM(33|7)",
        "DBG_TRACE",
        "JTAGC",
        r"GIC600_\d",
        "CM33_ECC_MCM",
        "DISPLAY_MIX",
        "INTG_BOOTROM_DEBUG_CTRL",
        r"FCCU\d",
        "STCU",
        "M7MIX",
        r"ERM_\w+",
        "OCRAM_C",
        "LP_HDSK_GSKT",
        # The vendor comment names a subsystem, not one of the map's instances:
        # "AONMIX TRDC" (i.MX 93 has six TRDCs), the CM33 MCM and SFA (no
        # block in the map), "CAMERAMIX CSI1/CSI2" (not tied to a controller),
        # and the ISP's context interrupt.
        "TRDC",
        "CM33_MCM",
        "SFA",
        r"CSI\d",
        "ISP",
        r"NOC_\w+",
        r"PXP_\d",
        # i.MX 937's header keeps these i.MX 952 lines but defines no such
        # instance, and imx-sm's i.MX 937 configurations grant neither.
        "WDOG6",
        "LPSPI9",
    ),
)

IRQ_TABLES = {"stm32mp2": STM32MP2_IRQS, "imx9": IMX9_IRQS}


def fill(template: str | None, match: re.Match[str]) -> str | None:
    if template is None:
        return None
    return template.format(None, *match.groups())


def attribute(
    irq: str, names: dict[str, str], table: IrqTable
) -> list[tuple[str, str | None]] | None:
    """Owners of `irq` as `(peripheral, signal)`, `[]` if unowned, `None` if unknown.

    `names` maps each peripheral's upper-cased name to its spelling in the dump.
    """
    upper = irq.upper()
    if irq in table.aliases:
        owners = [(p, s) for p, s in table.aliases[irq] if p.upper() in names]
        return [(names[p.upper()], s) for p, s in owners]
    if upper in names:
        return [(names[upper], None)]
    # Longest peripheral name followed by `_`.
    best = None
    for key in names:
        if upper.startswith(key + "_") and (best is None or len(key) > len(best)):
            best = key
    if best is not None:
        return [(names[best], irq[len(best) + 1 :])]
    for pattern, owner, signal in table.patterns:
        match = re.fullmatch(pattern, irq)
        if match:
            peripheral = fill(owner, match)
            if peripheral.upper() in names:
                return [(names[peripheral.upper()], fill(signal, match))]
            return []
    for pattern in table.unowned:
        if re.fullmatch(pattern, irq):
            return []
    return None


def annotate_irqs(chip: dict, table: IrqTable) -> list[str]:
    """Add `irqs` to each peripheral of `chip`; return the unknown lines."""
    names = {p["name"].upper(): p["name"] for p in chip["peripherals"]}
    owned: dict[str, list[dict]] = {}
    unknown: list[str] = []
    for irq in chip["irqs"]:
        owners = attribute(irq["name"], names, table)
        if owners is None:
            unknown.append(irq["name"])
            continue
        for peripheral, signal in owners:
            owned.setdefault(peripheral, []).append(
                {"signal": signal, "name": irq["name"]}
            )
    for peripheral in chip["peripherals"]:
        peripheral.pop("irqs", None)
        if peripheral["name"] in owned:
            peripheral["irqs"] = owned[peripheral["name"]]
    return unknown


# ---------------------------------------------------------------------------
# Clock gates
# ---------------------------------------------------------------------------

# STM32MP2: a peripheral's `RCC_<stem>CFGR`, where the stem is not simply its
# name. Peripherals whose stem is their name, or their name less a
# `_Channel<n>`/`_Block_<x>`/`_Filter<n>`/`_DIGEST` sub-block suffix, need no
# entry. A stem the chip's RCC lacks means the peripheral has no gate there,
# so one table serves every die.
RCC_STEMS = {
    # ADC1/ADC2 share `ADC12CFGR` on MP23/25; MP21 gates each on its own.
    "ADC1": ("ADC12", "ADC1"),
    "ADC2": ("ADC12", "ADC2"),
    "ADC12_COMMON": ("ADC12",),
    "ADC1_COMMON": ("ADC1",),
    "ADC2_COMMON": ("ADC2",),
    "ADC3_COMMON": ("ADC3",),
    "FDCAN1": ("FDCAN",),
    "FDCAN2": ("FDCAN",),
    "FDCAN3": ("FDCAN",),
    "FDCAN_CCU": ("FDCAN",),
    "OCTOSPI1": ("OSPI1",),
    "OCTOSPI2": ("OSPI2",),
    "OCTOSPIM": ("OSPIIOM",),
    "ETHSW_DEIP": ("ETHSW",),
    "ETHSW_ACM": ("ETHSWACM",),
    "ETHSW_ACMMSG": ("ETHSWACMMSG",),
    "USB3": ("USB3DRD",),
    "USBH_EHCI": ("USBH",),
    "USBH_OHCI": ("USBH",),
    "UCPD1": ("UCPD",),
    "VREFBUF": ("VREF",),
    "STGENC": ("STGEN",),
    "STGENR": ("STGEN",),
    "FMC_Bank1_R": ("FMC",),
    "FMC_Bank1E_R": ("FMC",),
    "FMC_Bank3_R": ("FMC",),
    "FMC_Common_R": ("FMC",),
    # MP21 gates DCMI and PSSI (one block) together; MP25 has no such gate.
    "DCMI": ("DCMIPSSI",),
    "PSSI": ("DCMIPSSI",),
    # The CSI-2 host: `CSICFGR` on MP21, `CSI2CFGR` on MP25.
    "CSI": ("CSI", "CSI2"),
}

RCC_SUFFIX = re.compile(r"_(Channel\d+|Block_[AB]|Filter\d+|DIGEST)$")


@dataclass
class RccLayout:
    """One die's RCC per-peripheral registers, from its CMSIS header."""

    #: `<stem>CFGR` register name to byte offset.
    offsets: dict[str, int]
    #: Register name to `{field: bit}`.
    fields: dict[str, dict[str, int]]


def rcc_layout(header: Path) -> RccLayout:
    text = header.read_text()
    end = text.index("} RCC_TypeDef;")
    body = text[text.rindex("typedef struct", 0, end) : end]
    offsets = {
        m.group(1): int(m.group(2), 16)
        for m in re.finditer(
            r"uint32_t\s+(\w+CFGR)\s*;\s*/\*!<[^*]*?Address offset:\s*(0x[0-9A-Fa-f]+)",
            body,
        )
    }
    fields: dict[str, dict[str, int]] = {}
    for m in re.finditer(r"#define\s+RCC_(\w+CFGR)_(\w+)_Pos\s+\((\d+)U?\)", text):
        fields.setdefault(m.group(1), {})[m.group(2)] = int(m.group(3))
    return RccLayout(offsets, fields)


def rcc_gate(name: str, layout: RccLayout) -> dict | None:
    """The `rcc` clock record for peripheral `name`, if its die gates it."""
    stems = RCC_STEMS.get(name) or (RCC_SUFFIX.sub("", name),)
    for stem in stems:
        register = f"{stem}CFGR"
        if register not in layout.offsets:
            continue
        found = layout.fields.get(register, {})
        # The peripheral's own `<stem>EN`; a register with sub-clock enables
        # (ETH's MAC/TX/RX) names it so. GPIO spells it `GPIOxEN`, the only one.
        enable = [f for f in found if f.endswith("EN") and not f.endswith("LPEN")]
        if f"{stem}EN" in enable:
            enable = [f"{stem}EN"]
        if len(enable) != 1:
            raise SystemExit(f"{register}: expected one enable field, found {enable}")
        reset = [f for f in found if f.endswith("RST")]
        if f"{stem}RST" in reset:
            reset = [f"{stem}RST"]
        lp_enable = [f for f in found if f.endswith("LPEN")]
        if f"{stem}LPEN" in lp_enable:
            lp_enable = [f"{stem}LPEN"]
        return {
            "kind": "rcc",
            "register": register,
            "offset": layout.offsets[register],
            "enable": found[enable[0]],
            "reset": found[reset[0]] if len(reset) == 1 else None,
            "lp_enable": found[lp_enable[0]] if len(lp_enable) == 1 else None,
        }
    return None


# i.MX 93: MCUX `clock_ip_name_t` entries whose name is not, case-insensitively,
# the instance's. Both MU windows of one side share a gate.
LPCG_ALIASES = {
    "Edma1": ("DMA3",),
    "Edma2": ("DMA4",),
    "Mu_A": ("MU1_MUA", "MU2_MUA"),
    "Mu_B": ("MU1_MUB", "MU2_MUB"),
    "Flexspi1": ("FLEXSPI",),
    "Enet1": ("ENET",),
}

#: First LPCG register block within `CCM_CTRL`, and the stride between gates.
LPCG_BASE = 0x8000
LPCG_STRIDE = 0x40


def lpcg_indices(header: Path) -> dict[str, int]:
    """Instance name (upper-cased) to LPCG index, from MCUX `fsl_clock.h`."""
    text = header.read_text()
    start = text.index("typedef enum _clock_lpcg")
    body = text[start : text.index("}", start)]
    indices: dict[str, int] = {}
    for m in re.finditer(r"kCLOCK_(\w+)\s*=\s*(\d+)", body):
        for instance in LPCG_ALIASES.get(m.group(1), (m.group(1),)):
            indices[instance.upper()] = int(m.group(2))
    return indices


#: Families whose System Manager owns every clock.
SCMI_FAMILIES = {"mimx937", "mimx95", "mimx952"}

# i.MX 937/95/952: SM clock roots whose name is not the instance's.
# LPIT1, EDMA5_2 and WDOG5 have no dedicated root and run from their domain's
# bus clock: LPIT1 from the always-on bus (DEV_SM_CLK_BUSAON), EDMA5_2's IPS
# interface (p. 389; its AXI master port is on WAKEUPAXI, which one `clock`
# record cannot also carry) and WDOG5's int/ipg clocks (p. 396; its counter
# may instead take OSC_24M or OSC_32K) from the Wakeup bus (IMX95RM Rev. 7).
# i.MX 937 has no public manual, so its use of these buses is inferred.
SCMI_ALIASES = {
    "FLEXSPI": "FLEXSPI1",
    "LPIT1": "BUSAON",
    "EDMA5_2": "BUSWAKEUP",
    "WDOG5": "BUSWAKEUP",
}

# Domain bus roots: shared by every module of the domain, so read but never
# gated, and the controller core holds no SET right on them.
SCMI_BUS_ROOTS = {"BUSAON", "BUSWAKEUP"}


# i.MX 95/952: the System Manager root clocking each core, read by SysTick's
# `CLKSOURCE = 1` (SUP-D5.1). `M7SYSTICK` is the external reference, not used.
SCMI_CORE_ROOTS = {"cm7": "M7"}


def scmi_roots(header: Path) -> dict[str, int]:
    """Root name to SM clock id, from imx-sm `devices/<SoC>/drivers/fsl_clock.h`."""
    text = header.read_text()
    sources = int(re.search(r"#define\s+CLOCK_NUM_SRC\s+(\d+)", text).group(1))
    return {
        m.group(1): int(m.group(2)) + sources
        for m in re.finditer(r"#define\s+CLOCK_ROOT_(\w+)\s+(\d+)U\b", text)
        if not m.group(1).startswith(("RESERVED", "NUM"))
    }


def mark_shared(peripherals: list[dict], key) -> None:
    users: dict[object, int] = {}
    for p in peripherals:
        if "clock" in p:
            users[key(p["clock"])] = users.get(key(p["clock"]), 0) + 1
    for p in peripherals:
        if "clock" in p:
            p["clock"]["shared"] = users[key(p["clock"])] > 1


def annotate_clocks(chip: dict, stem: str) -> None:
    """Add `clock` to each peripheral of `chip` that this core can gate."""
    soc = stem.split("_")[0]
    peripherals = chip["peripherals"]
    names = {p["name"] for p in peripherals}
    for p in peripherals:
        p.pop("clock", None)
    chip.pop("core_clock", None)
    if stem.startswith("stm32mp2"):
        if "RCC" not in names:
            return  # The STM32MP25 CM0+ reaches no RCC.
        layout = rcc_layout(DATA_DIR / stem / FAMILY_REPRESENTATIVES[stem])
        for p in peripherals:
            gate = rcc_gate(p["name"], layout)
            if gate is not None:
                p["clock"] = gate
        mark_shared(peripherals, lambda c: c["register"])
    elif soc == "mimx93":
        if "CCM_CTRL" not in names:
            return
        indices = lpcg_indices(DATA_DIR / "clock" / "mimx93" / "fsl_clock.h")
        for p in peripherals:
            index = indices.get(p["name"].upper())
            if index is not None:
                p["clock"] = {
                    "kind": "lpcg",
                    "index": index,
                    "offset": LPCG_BASE + index * LPCG_STRIDE,
                }
        mark_shared(peripherals, lambda c: c["index"])
    else:
        # The System Manager owns every clock and is reached over SCMI, so the
        # core's map need not contain the CCM.
        roots = scmi_roots(DATA_DIR / "clock" / soc / "fsl_clock.h")
        for p in peripherals:
            root = SCMI_ALIASES.get(p["name"], p["name"]).upper()
            if root in roots:
                p["clock"] = {"kind": "scmi", "id": roots[root], "root": root}
        mark_shared(peripherals, lambda c: c["id"])
        for p in peripherals:
            clock = p.get("clock")
            if clock and clock["root"] in SCMI_BUS_ROOTS:
                clock["shared"] = True
        core = SCMI_CORE_ROOTS.get(stem.split("_")[-1])
        if core is not None:
            # Read for its rate only: the core's own root is never gated.
            chip["core_clock"] = {"kind": "scmi", "id": roots[core], "root": core}


def annotate_rifsc(chip: dict, stem: str) -> None:
    """Add `rifsc` to each STM32MP2 peripheral that a RIFSC RISUP entry protects.

    `id` is the name ST's RIF device-tree bindings use, and OP-TEE's copy of them
    spells alike (`STM32MP25_RIFSC_<X>_ID`). MP23 shares MP25's. Two instances
    with one `id` have one entry, so one core owns both.
    """
    for p in chip["peripherals"]:
        p.pop("rifsc", None)
    if not stem.startswith("stm32mp2"):
        return
    die = "stm32mp21" if stem.startswith("stm32mp21") else "stm32mp25"
    header = (ST_RESOURCES / f"res_mgr_{die}xxxx.h").read_text()
    indices = {
        name: int(index)
        for name, index in re.findall(
            rf"^#define\s+{die.upper()}_RIFSC_(\w+)_ID\s+(\d+)\b", header, re.MULTILINE
        )
    }
    aliases = {f"FDCAN{i}": "FDCAN" for i in range(1, 4)}
    if die == "stm32mp25":
        aliases.update({"ADC1": "ADC12", "ADC2": "ADC12"})
    for p in chip["peripherals"]:
        name = aliases.get(p["name"], p["name"])
        if name in indices:
            p["rifsc"] = {
                "id": f"{die.upper()}_RIFSC_{name}_ID",
                "index": indices[name],
            }


def sm_source(name: str) -> str:
    """A System Manager clock source as a clock node name. The oscillators
    take the names `consortium_data::oscillator` gives them."""
    name = name.lower()
    return {"osc24m": "osc_24m", "osc32k": "osc_32k"}.get(name, name)


def sm_roots(soc: str) -> dict[str, dict]:
    """i.MX 95/952 clock roots from imx-sm: each `CLOCK_ROOT_<NAME>` index
    (`fsl_clock.h`) and its four mux sources (`g_clockRootMux` in
    `fsl_clock.c`), keyed by root name as the SCMI gate records it."""
    header = (DATA_DIR / "clock" / soc / "fsl_clock.h").read_text()
    source = (DATA_DIR / "clock" / soc / "fsl_clock.c").read_text()
    indices = {
        name: int(index)
        for name, index in re.findall(r"#define\s+CLOCK_ROOT_(\w+)\s+(\d+)U\b", header)
    }
    table = re.search(
        r"g_clockRootMux\[[^]]+\]\[[^]]+\]\s*=\s*\{(.*?)\};", source, re.DOTALL
    )
    if not table:
        raise ValueError(f"{soc}: no g_clockRootMux table in fsl_clock.c")
    sources: dict[str, dict[int, str]] = {}
    for root, slot, src in re.findall(
        r"\[CLOCK_ROOT_(\w+)\]\[(\d+)\]\s*=\s*CLOCK_SRC_(\w+)", table[1]
    ):
        sources.setdefault(root, {})[int(slot)] = sm_source(src)
    roots = {}
    for root, slots in sources.items():
        if root not in indices:
            raise ValueError(f"{soc}: mux row for unknown root {root}")
        roots[root] = {
            "name": root.lower(),
            "index": indices[root],
            "sources": [slots[slot] for slot in sorted(slots)],
        }
    if not roots:
        raise ValueError(f"{soc}: no clock roots in g_clockRootMux")
    return roots


def clock_topology(chip: dict, stem: str, catalog: dict) -> None:
    soc = stem.split("_")[0]
    # Linux binds MP23 RCC to the MP25 driver and uses the MP25 clock IDs.
    topology = catalog.get("stm32mp25" if soc == "stm32mp23" else soc, {})
    roots = topology.get("roots", {})
    nodes = set(topology.get("nodes", []))
    if soc in SCMI_FAMILIES:
        text = (DATA_DIR / "clock" / soc / "fsl_clock.h").read_text()
        nodes.update(
            sm_source(name)
            for name in re.findall(r"#define\s+CLOCK_SRC_(\w+)\s+\d+U\b", text)
            if not name.startswith("RESERVED")
        )
        # The System Manager's clock id is the root itself, so the root is
        # the gate's node: attach its mux sources so a manifest can select
        # one (`[clock.lpuart7] source = "osc_24m"`).
        roots = {
            name: root
            for name, root in sm_roots(soc).items()
            if any(
                p.get("clock", {}).get("kind") == "scmi" and p["clock"]["root"] == name
                for p in chip["peripherals"]
            )
        }
        for peripheral in chip["peripherals"]:
            gate = peripheral.get("clock", {})
            if gate.get("kind") == "scmi" and gate["root"] in roots:
                roots[peripheral["name"].upper()] = roots[gate["root"]]
    for peripheral in chip["peripherals"]:
        peripheral.pop("clock_root", None)
        name = peripheral["name"].upper()
        root = roots.get(name)
        gate = peripheral.get("clock", {})
        if (
            soc.startswith("stm32mp")
            and root
            and root["name"].startswith("icn_")
            and not gate
        ):
            root = None
        if soc.startswith("stm32mp") and gate.get("kind") == "rcc":
            register = gate["register"].removesuffix("CFGR")
            root = root or roots.get(register) or roots.get(name.split("_")[0])
            # RM0506/RM0457 and OP-TEE's clk-stm32mp2{1,5}.c include
            # these links even when Linux gets the clocks via SCMI.
            flexgen = {
                "USBH": 4,
                "USB3DRD": 4,
                "DCMIPP": 29,
                "STGEN": 33,
                "UCPD": 35,
                "OSPI1": 48,
                "OSPI2": 49,
                "FMC": 50,
            }.get(register)
            if flexgen is not None:
                root = {"name": f"ck_flexgen_{flexgen:02}", "index": flexgen}
            elif register in {"HSEM", "IPCC1", "IPCC2"}:
                root = {"name": "icn_ls_mcu", "index": None}
            elif register in {"BSEC", "GICV2M"}:
                root = {
                    "name": "icn_apb3" if register == "BSEC" else "icn_apb4",
                    "index": None,
                }
            elif register == "RTC":
                root = {
                    "name": "ck_ker_rtc",
                    "index": None,
                    "sources": ["lse", "lsi", "ck_rtc_hse"],
                }
            kind = peripheral["block"].split("/")[0]
            if kind in {"gpio", "dma", "dma_channel", "lpdma"}:
                root = {"name": "icn_ls_mcu", "index": None}
            elif kind == "iwdg":
                root = {"name": "lsi", "index": None}
        if root:
            peripheral["clock_root"] = root
    if nodes:
        chip["clock_nodes"] = sorted(nodes)
    else:
        chip.pop("clock_nodes", None)


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------


def family_of(stem: str) -> str:
    return "stm32mp2" if stem.startswith("stm32mp2") else "imx9"


def add_lpdma_channels(chip: dict) -> None:
    """Expand the LPDMA instance left by the SKU filters into channel pages."""
    peripherals = chip["peripherals"]
    parent = next((p for p in peripherals if p["name"] == "LPDMA"), None)
    if parent is None:
        return
    names = {p["name"] for p in peripherals}
    irqs = {irq["name"] for irq in chip["irqs"]}
    for channel in range(4):
        name = f"LPDMA_Channel{channel}"
        if name in irqs and name not in names:
            # STM32CubeMP2 DMA_Channel instances start at 0x50 with stride 0x80.
            address = int(parent["base_address"], 16) + 0x50 + 0x80 * channel
            peripherals.append(
                {
                    "name": name,
                    "base_address": f"0x{address:08x}",
                    "block": "dma_channel/DMA_Channel",
                }
            )
    peripherals.sort(key=lambda p: p["name"])


def main() -> None:
    failures: list[str] = []
    catalog = json.loads(CATALOG.read_text())
    for path in sorted(CHIP_DIR.glob("*.json")):
        chip = json.loads(path.read_text())
        family = family_of(path.stem)
        if family == "stm32mp2":
            add_lpdma_channels(chip)
        unknown = annotate_irqs(chip, IRQ_TABLES[family])
        failures.extend(f"{path.stem}: unattributed interrupt {n}" for n in unknown)
        annotate_clocks(chip, path.stem)
        clock_topology(chip, path.stem, catalog)
        annotate_rifsc(chip, path.stem)
        path.write_text(json.dumps(chip, indent=2) + "\n")
    if failures:
        raise SystemExit(
            "\n".join(failures)
            + "\nattribute each in IRQ_TABLES (aliases/patterns) or mark it unowned"
        )


if __name__ == "__main__":
    main()
