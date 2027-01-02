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

"""Generate Embassy-style peripheral singletons from chip JSON databases.

Reads `crates/consortium-data/database/chip/<chip>.json` and, for each target,
emits `<crate>/src/peripherals/<chip>.rs` containing:

  * a `consortium_hal::peripherals!` invocation declaring one zero-sized
    singleton type per peripheral the core can reach, plus the `Peripherals`
    struct that owns them, and
  * a `typelevel` module with one type per line of the chip PAC's interrupt
    table (`consortium_hal::typelevel_interrupts!`), which `bind_interrupts!`
    binds to driver handlers.
  * one `impl_<driver>!` invocation per driver-supported instance, binding that
    singleton to its MMIO base and to every interrupt line it raises, as a
    `{ field: Line::... => LINE_TYPE, }` list. The driver's `Lines` struct is
    built from the values, and `consortium_hal::impl_signals!` implements
    `InterruptSignal` from the types: a direct line's own, or a steered
    source's IRQSTEER output's. Each driver module defines the macro, so the
    generated file carries data only -- never driver logic.
  * on i.MX 93, the `LPCG` table `clock::lpcg` reads: each peripheral's
    CCM clock-gate offset, from the dump's `clock` records.
  * on i.MX 95/952, the `SCMI_CLOCKS` table `clock::scmi` reads: each
    peripheral's System Manager clock id and whether its root is shared.
  * on STM32MP2, one RCC gate descriptor per gated singleton and a kernel
    clock binding for each known root.
  * pad singletons, signal markers and typed pin routes from the signal database.
  * one `crate::dma::dma_trait_impl!` invocation per DMA request a driven
    peripheral raises, read from `database/signal/<family>.json`. It implements
    the driver module's request trait (`uart::TxDma<T>`, `timer::Dma<T, C>`, ...)
    on the channels that can serve the request, so a wrong channel is a compile
    error rather than a silent stall.

The HAL's `lib.rs` mounts the active chip's file as a private `chip` module and
re-exports `peripherals` and `Peripherals` from it, so the singletons land at
`consortium_hal_<family>::peripherals::<NAME>` the way Embassy's do.

Driver bindings are available with their chip, the time drivers included: generated
`init()` installs the global `embassy-time-driver`, so no Cargo feature gates one.
The chip HAL's `bell` module supplies the singleton
bindings for the register models in `consortium-core`.

Run from the repository root:

    python3 scripts/pac/gen_peripherals.py
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass, field
from pathlib import Path

from gen_interrupts import usable_irqs

ROOT = Path(__file__).resolve().parents[2]
CHIP_DIR = ROOT / "crates" / "consortium-data" / "database" / "chip"
SIGNAL_DIR = ROOT / "crates" / "consortium-data" / "database" / "signal"


@dataclass(frozen=True)
class Binding:
    """One driver's rule for turning dump peripherals into `Instance` impls."""

    #: `macro_rules!` path the generated file invokes, e.g. `crate::i2c::impl_i2c`.
    macro: str
    #: Dump block kinds (the part of `block` before the `/`) this driver claims.
    blocks: tuple[str, ...]
    #: Interrupt signal (the dump `irqs` record's `signal`; `None` for the line
    #: named after the peripheral alone) to the driver's `Lines` field. A bound
    #: peripheral raising a signal neither mapped here nor in `skip_lines`
    #: fails the run, so a new line is never dropped silently.
    lines: dict[str | None, str] = field(default_factory=lambda: {None: "irq"})
    #: Signals with no field yet, skipped on purpose.
    skip_lines: tuple[str | None, ...] = ()
    #: Expand each matched peripheral into one binding per channel, keyed by
    #: block kind to `(controller class, channel count)`. The class is passed as
    #: a macro argument when non-empty; the channel index always is. A channel
    #: signal (`7`, or a pair `6_7`) becomes that channel's `ch` line; `lines`
    #: maps the controller-wide rest (`ERROR`).
    channels: dict[str, tuple[str, int]] = field(default_factory=dict)
    #: Extra per-instance argument, looked up by peripheral name and falling
    #: back to `variant_default`. Used for facts the dump does not carry, such
    #: as which STM32 timers have a 32-bit counter.
    variants: dict[str, str] = field(default_factory=dict)
    variant_default: str = ""
    #: When non-empty, only peripherals with these names are bound. Used for
    #: drivers that need hardware some instances of a block kind lack, such as
    #: the time driver's two capture/compare channels.
    only: tuple[str, ...] = ()


@dataclass(frozen=True)
class DmaTraits:
    """Which request traits one dump block kind's DMA rows implement."""

    #: Signal-database `signal` (the function after the peripheral; `None` when
    #: the function is the bare peripheral) to `(module::Trait, marker)` pairs.
    #: A marker is the trait's extra type parameter, such as a timer channel; a
    #: row expands into one impl per pair.
    signals: dict[str | None, tuple[tuple[str, str | None], ...]]
    #: Signals with no trait yet, skipped on purpose. Any other signal fails the
    #: run, so new data is never dropped silently.
    skip: tuple[str, ...] = ()


@dataclass(frozen=True)
class DmaTable:
    """A family's DMA request lowering."""

    #: Block kind to the traits its rows implement. Rows of other block kinds
    #: (no HAL driver) are skipped.
    blocks: dict[str, DmaTraits]
    #: Signal-database controller to the `dma_trait_impl!` controller argument.
    #: Rows of other controllers (no channel singletons here) are skipped.
    controllers: dict[str, str]
    #: Function name to `(peripheral, signal)`, for rows the signal parser
    #: deliberately leaves unattributed.
    aliases: dict[str, tuple[str, str | None]] = field(default_factory=dict)


@dataclass(frozen=True)
class Steer:
    """How a core's IRQSTEER combiner numbers its steered sources.

    MCUX numbers the sources past the core's last NVIC line (`first` on) from
    the same counter as its NVIC lines, and the IRQSTEER peripheral's own dump
    lines are its outputs. Source `n` is input `n - base`. `base` is not
    `first`: on the FRDM-IMX95 MU7_A (244), MSGINTR1 (246) and MSGINTR2 (247)
    assert inputs 10, 12 and 13, so inputs 0-5 have no MCUX number (SUP-A3,
    December 3, 2026). Each output serves 64 inputs: Linux's
    `irq-imx-irqsteer.c` sizes one output per 64 interrupts for the same IP.
    """

    #: First source number that is steered rather than an NVIC line.
    first: int
    #: Source number of input 0.
    base: int
    #: Inputs per IRQSTEER output.
    per_output: int = 64


@dataclass(frozen=True)
class Target:
    #: Chip-dump stem under `database/chip/`.
    chip: str
    #: Output path stem, relative to the repository root.
    out: str
    #: Driver bindings to apply.
    bindings: tuple[Binding, ...]
    #: Signal-database stem under `database/signal/`.
    signal: str = ""
    #: DMA request lowering, when the family has one.
    dma: DmaTable | None = None
    #: IRQSTEER source numbering, on cores that have one.
    steer: Steer | None = None


# eDMA channels are the unit of ownership, but the i.MX9 dumps list only the
# controller, so each one is expanded into `<CONTROLLER>_CH<n>` singletons here.
# The class and channel count must match the layout table in
# `consortium-hal-imx9/src/dma.rs`; the driver still does the base arithmetic.
IMX9_DMA_CHANNELS = {
    "dma": ("Dma3", 31),
    "dma4": ("Dma4", 64),
    "dma5": ("Dma5", 64),
}

IMX9_BINDINGS = (
    Binding(
        "crate::adc::impl_adc",
        ("adc",),
        lines={"EOC": "eoc", "WD": "wd", "ER": "er"},
    ),
    Binding("crate::can::impl_can", ("can",), lines={None: "irq", "ERROR": "error"}),
    Binding(
        "crate::dma::impl_dma_channel",
        ("dma", "dma4", "dma5"),
        lines={"ERROR": "error"},
        channels=IMX9_DMA_CHANNELS,
    ),
    # RGPIO raises two lines per port, each fed by the pins whose `ICR.IRQS`
    # selects it.
    Binding("crate::gpio::impl_gpio", ("rgpio",), lines={"0": "int0", "1": "int1"}),
    Binding("crate::i2c::impl_i2c", ("lpi2c",)),
    # The CM7's interrupt combiner (i.MX 95/952). Its outputs are its own
    # lines, but every steered `Line` already carries its output's NVIC line,
    # so the binding takes only the base.
    Binding(
        "crate::irqsteer::impl_irqsteer",
        ("irqsteer",),
        lines={},
        skip_lines=tuple(str(output) for output in range(12)),
    ),
    # i.MX 93 and 952 add a wake-up line, under two names for one signal
    # ("wakeup irq after double sync" in both).
    Binding(
        "crate::i3c::impl_i3c",
        ("i3c",),
        lines={None: "irq", "WAKEUP": "wakeup", "RAW_IRQ_GLUE": "wakeup"},
    ),
    Binding("crate::lptmr::impl_lptmr", ("lptmr",)),
    Binding("crate::spi::impl_spi", ("lpspi",)),
    Binding("crate::timer::impl_tpm", ("tpm",)),
    Binding("crate::timer_driver::impl_lpit", ("lpit",)),
    Binding("crate::uart::impl_uart", ("lpuart",)),
    Binding("crate::watchdog::impl_watchdog", ("wdog",)),
)


def tx_rx(module: str) -> dict[str | None, tuple[tuple[str, str | None], ...]]:
    return {"TX": ((f"{module}::TxDma", None),), "RX": ((f"{module}::RxDma", None),)}


# eDMA3 requests are wired one-to-one to channels, so `Dma3` rows name the
# channel; eDMA4/eDMA5 rows are implemented for every channel of the controller.
# i.MX 95/952 have three eDMA5 instances (`EDMA5_2..4`) and one DMA5 request
# table, so a DMA5 request is implemented for all of them.
IMX9_DMA = DmaTable(
    blocks={
        "adc": DmaTraits({"REQUEST": (("adc::Dma", None),)}),
        "can": DmaTraits({None: (("can::RxDma", None),)}),
        "i3c": DmaTraits(
            {
                "TO_BUS_REQUEST": (("i3c::TxDma", None),),
                "FROM_BUS_REQUEST": (("i3c::RxDma", None),),
            },
        ),
        "lpi2c": DmaTraits(tx_rx("i2c")),
        "lpspi": DmaTraits(tx_rx("spi")),
        "lptmr": DmaTraits({"REQUEST": (("lptmr::Dma", None),)}),
        "lpuart": DmaTraits(tx_rx("uart")),
        # One TPM request serves a channel pair.
        "tpm": DmaTraits(
            {
                "REQUEST0_REQUEST2": (
                    ("timer::Dma", "crate::timer::Ch0"),
                    ("timer::Dma", "crate::timer::Ch2"),
                ),
                "REQUEST1_REQUEST3": (
                    ("timer::Dma", "crate::timer::Ch1"),
                    ("timer::Dma", "crate::timer::Ch3"),
                ),
                "OVERFLOW_REQUEST": (("timer::OverflowDma", None),),
            },
        ),
    },
    controllers={"DMA3": "Dma3", "DMA4": "Dma4", "DMA5": "Dma5"},
)

# i.MX 95/952 name the SAR ADC `ADC` in the chip dump, while MCUX calls its
# request `ADC1Request`; the signal parser refuses to split that across a
# CamelCase boundary, so the row arrives unattributed.
IMX95_DMA = DmaTable(
    blocks=IMX9_DMA.blocks,
    controllers=IMX9_DMA.controllers,
    aliases={"ADC1_REQUEST": ("ADC", "REQUEST")},
)

STM32MP2_TIM_WIDTHS = {"TIM2": "Bits32", "TIM5": "Bits32"}

# A general-purpose timer raises one global line. The advanced timers
# (TIM1/8/20) split it four ways: break, update, trigger/commutation and
# capture/compare.
STM32MP2_TIM_LINES = {
    None: "irq",
    "UP": "up",
    "CC": "cc",
    "BRK": "brk",
    "TRG_COM": "trg_com",
}

STM32MP2_BINDINGS = (
    Binding("crate::adc::impl_adc", ("adc",)),
    Binding("crate::can::impl_can", ("fdcan",), lines={"IT0": "it0", "IT1": "it1"}),
    Binding(
        "crate::dma::impl_dma_channel",
        ("dma_channel",),
        lines={None: "ch"},
        variants={f"LPDMA_Channel{channel}": "Lpdma" for channel in range(4)},
    ),
    # GPIO edges reach the core through EXTI, not the port (SUP-D1).
    Binding("crate::gpio::impl_gpio", ("gpio",)),
    Binding("crate::i2c::impl_i2c", ("i2c",)),
    Binding("crate::i3c::impl_i3c", ("i3c",)),
    Binding("crate::lptim::impl_lptim", ("lptim",)),
    Binding("crate::spi::impl_spi", ("spi",)),
    # Counter width is not in the dump: TIM2 and TIM5 are the 32-bit timers.
    Binding(
        "crate::timer::impl_tim",
        ("tim",),
        lines=STM32MP2_TIM_LINES,
        variants=STM32MP2_TIM_WIDTHS,
        variant_default="Bits16",
    ),
    # The time driver needs two capture/compare channels (half-period and
    # alarm) on the one vector it is bound to, so the basic timers (TIM6/7),
    # the single-channel ones (TIM10/11/13/14/16/17), and the advanced timers
    # (TIM1/8/20, whose capture/compare flags raise a separate `_CC` vector)
    # cannot back it.
    Binding(
        "crate::timer_driver::impl_tim_driver",
        ("tim",),
        lines=STM32MP2_TIM_LINES,
        variants=STM32MP2_TIM_WIDTHS,
        variant_default="Bits16",
        only=("TIM2", "TIM3", "TIM4", "TIM5", "TIM12", "TIM15"),
    ),
    Binding("crate::uart::impl_uart", ("usart",)),
    # The IWDG early-wakeup line, and the reset-request line some instances
    # also raise toward this core.
    Binding(
        "crate::watchdog::impl_watchdog",
        ("iwdg",),
        lines={None: "irq", "RST": "rst"},
    ),
)


# Each controller can route every request in its own request table.
STM32MP2_DMA = DmaTable(
    blocks={
        "adc": DmaTraits({None: (("adc::Dma", None),)}),
        # `EVC` has no driver use, and its meaning is not checked against RM0457.
        "i2c": DmaTraits(tx_rx("i2c"), skip=("EVC",)),
        "i3c": DmaTraits(
            {
                **tx_rx("i3c"),
                "CMD": (("i3c::CmdDma", None),),
                "STAT": (("i3c::StatusDma", None),),
            },
        ),
        "lptim": DmaTraits(
            {
                "IC1": (("lptim::Dma", "crate::lptim::Ch1"),),
                "IC2": (("lptim::Dma", "crate::lptim::Ch2"),),
                "UE": (("lptim::UpdateDma", None),),
            },
        ),
        "spi": DmaTraits(tx_rx("spi")),
        "tim": DmaTraits(
            {
                "CH1": (("timer::Dma", "crate::timer::Ch1"),),
                "CH2": (("timer::Dma", "crate::timer::Ch2"),),
                "CH3": (("timer::Dma", "crate::timer::Ch3"),),
                "CH4": (("timer::Dma", "crate::timer::Ch4"),),
                "UP": (("timer::UpDma", None),),
                "TRIG": (("timer::TriggerDma", None),),
                "COM": (("timer::ComDma", None),),
            },
        ),
        "usart": DmaTraits(tx_rx("uart")),
    },
    controllers={"HPDMA": "Hpdma", "LPDMA": "Lpdma"},
)

TARGETS = (
    Target(
        "mimx95_cm7",
        "crates/consortium-hal-imx9/src/peripherals/imx95",
        IMX9_BINDINGS,
        "mimx95",
        IMX95_DMA,
        Steer(first=240, base=234),
    ),
    Target(
        "mimx93_cm33",
        "crates/consortium-hal-imx9/src/peripherals/imx93",
        IMX9_BINDINGS,
        "mimx93",
        IMX9_DMA,
    ),
    # i.MX 952 is its own die: its WAKEUP-domain instances sit at other
    # addresses than i.MX 95's, so it gets its own singleton map and interrupt
    # table rather than borrowing i.MX 95's.
    Target(
        "mimx952_cm7",
        "crates/consortium-hal-imx9/src/peripherals/imx952",
        IMX9_BINDINGS,
        "mimx952",
        IMX95_DMA,
        # Measured on i.MX 95 only; i.MX 952 is assumed to number them alike.
        Steer(first=240, base=234),
    ),
    Target(
        "stm32mp25_cm33",
        "crates/consortium-hal-stm32mp2/src/peripherals/stm32mp25",
        STM32MP2_BINDINGS,
        "stm32mp25",
        STM32MP2_DMA,
    ),
    # MP23 is the MP25 die with fewer instances: it keeps the PAC's `stm32mp257`
    # interrupt table (identical numbering) but gets its own singleton map, so a
    # peripheral MP23 lacks (I2C3, FDCAN3, ...) is a compile error, not a bus fault.
    Target(
        "stm32mp23_cm33",
        "crates/consortium-hal-stm32mp2/src/peripherals/stm32mp23",
        STM32MP2_BINDINGS,
        "stm32mp23",
        STM32MP2_DMA,
    ),
    Target(
        "stm32mp21_cm33",
        "crates/consortium-hal-stm32mp2/src/peripherals/stm32mp21",
        STM32MP2_BINDINGS,
        "stm32mp21",
        STM32MP2_DMA,
    ),
)


def hex_literal(address: str) -> str:
    """Render a base address as an underscore-grouped Rust hex literal."""
    value = int(address, 16)
    return f"0x{value >> 16:04x}_{value & 0xFFFF:04x}"


class Lines:
    """Renders a chip's interrupt numbers as `Line` expressions."""

    def __init__(self, chip: dict, steer: Steer | None) -> None:
        self.numbers = {irq["name"]: irq["value"] for irq in chip["irqs"]}
        #: NVIC line number to its name in the chip PAC's `Interrupt` enum, which
        #: is also its type's name in `typelevel`.
        self.types = {irq["value"]: irq["name"] for irq in usable_irqs(chip)}
        self.steer = steer
        self.outputs: dict[int, int] = {}
        if steer is None:
            return
        steerer = [
            p for p in chip["peripherals"] if p["block"].split("/")[0] == "irqsteer"
        ]
        if len(steerer) != 1:
            raise SystemExit(f"{chip['name']}: want one IRQSTEER, found {len(steerer)}")
        for line in steerer[0].get("irqs", []):
            self.outputs[int(line["signal"])] = self.numbers[line["name"]]
        if sorted(self.outputs) != list(range(len(self.outputs))):
            raise SystemExit(f"{chip['name']}: IRQSTEER outputs {sorted(self.outputs)}")

    def render(self, name: str) -> str:
        """`<Line expression> => <line type>` for interrupt `name`.

        The type is the PAC line the core takes the source on: its own, or for
        a steered source its IRQSTEER output's.
        """
        number = self.numbers[name]
        if self.steer is None or number < self.steer.first:
            return f"Line::Nvic({number}) => {self.line_type(name, number)}"
        source = number - self.steer.base
        output = source // self.steer.per_output
        if output not in self.outputs:
            raise SystemExit(f"{name}: steered source {number} has no IRQSTEER output")
        line = self.outputs[output]
        return (
            f"Line::steered({source}, {output}, {line}) => {self.line_type(name, line)}"
        )

    def line_type(self, name: str, number: int) -> str:
        """The PAC's name for NVIC line `number`, which `name` arrives on."""
        if number not in self.types:
            raise SystemExit(
                f"{name}: line {number} is not in the chip PAC's interrupt table"
            )
        return self.types[number]


def line_list(fields: dict[str, str]) -> str:
    """A `{ field: line, ... }` macro argument, in field order of first use."""
    if not fields:
        return "{}"
    return "{ " + ", ".join(f"{k}: {v}" for k, v in fields.items()) + " }"


def channel_span(signal: str) -> range | None:
    """Channels a DMA line serves: `7` serves 7, `6_7` serves 6 and 7."""
    parts = signal.split("_")
    if not all(part.isdigit() for part in parts) or len(parts) > 2:
        return None
    first, last = int(parts[0]), int(parts[-1])
    return range(first, last + 1)


def peripheral_lines(
    peripheral: dict, binding: Binding, lines: Lines, channelled: bool
) -> tuple[dict[str, str], dict[int, str]]:
    """A bound peripheral's lines: fields by name, and channel lines by index.

    Raises on a signal the binding neither maps nor skips, on two lines for one
    field, and on a channel served by two lines.
    """
    fields: dict[str, str] = {}
    channel_lines: dict[int, str] = {}
    where = f"{peripheral['name']} ({binding.macro})"
    for record in peripheral.get("irqs", []):
        signal, name = record["signal"], record["name"]
        span = channel_span(signal) if channelled and signal is not None else None
        if span is not None:
            for channel in span:
                if channel in channel_lines:
                    raise SystemExit(f"{where}: channel {channel} has two lines")
                channel_lines[channel] = lines.render(name)
            continue
        if signal in binding.skip_lines:
            continue
        if signal not in binding.lines:
            raise SystemExit(
                f"{where}: no `Lines` field for interrupt signal {signal!r} "
                f"({name}); map or skip it in the binding"
            )
        key = binding.lines[signal]
        if key in fields:
            raise SystemExit(f"{where}: two lines for field `{key}`")
        fields[key] = lines.render(name)
    return fields, channel_lines


def singleton_names(peripherals: list[dict], target: Target) -> list[str]:
    """Every singleton the chip declares, including synthesized DMA channels."""
    expansions = {
        kind: count
        for binding in target.bindings
        for kind, (_, count) in binding.channels.items()
    }
    names: list[str] = []
    for peripheral in peripherals:
        kind = peripheral["block"].split("/")[0]
        count = expansions.get(kind)
        if count is None:
            names.append(peripheral["name"])
        else:
            names.extend(
                f"{peripheral['name']}_CH{channel}" for channel in range(count)
            )
    return names


def dma_lines(
    rows: list[dict], kinds: dict[str, str], singletons: set[str], table: DmaTable
) -> list[str]:
    """`dma_trait_impl!` invocations.

    Raises on a signal of a driven block that the table neither maps nor skips,
    and on an eDMA3 request with no channel of its number.
    """
    impls: list[str] = []
    seen: set[tuple[str, str, str | None, str]] = set()
    for row in sorted(rows, key=lambda r: (r["controller"], r["request"])):
        peripheral, signal = row["peripheral"], row["signal"]
        if peripheral is None and row["function"] in table.aliases:
            peripheral, signal = table.aliases[row["function"]]
        if peripheral is None or peripheral not in kinds:
            continue
        traits = table.blocks.get(kinds[peripheral])
        controller = table.controllers.get(row["controller"])
        if traits is None or controller is None:
            continue
        if controller == "Lpdma" and "LPDMA_Channel0" not in singletons:
            continue
        if signal in traits.skip:
            continue
        if signal not in traits.signals:
            raise SystemExit(
                f"{row['function']}: no request trait for signal {signal!r} of "
                f"block `{kinds[peripheral]}`; map or skip it in the DMA table"
            )
        for trait, marker in traits.signals[signal]:
            key = (trait, peripheral, marker, controller)
            if key in seen:
                raise SystemExit(f"{row['function']}: duplicate {key}")
            seen.add(key)
            target = peripheral if marker is None else f"{peripheral}[{marker}]"
            arguments = [trait, target, controller]
            if controller == "Dma3":
                channel = f"DMA3_CH{row['request']}"
                if channel not in singletons:
                    raise SystemExit(f"{row['function']}: no eDMA3 channel {channel}")
                arguments.append(channel)
            arguments.append(str(row["request"]))
            impls.append(f"crate::dma::dma_trait_impl!({', '.join(arguments)});")
    return impls


#: `EXTICR` port selection values per STM32MP2 die, in port order: MP23 and MP25
#: (one die) number A-K then Z (`0x0B`), MP21 has no J or K and numbers Z `0x09`.
#: RM0457 Rev 5 §34.7.22; STM32CubeMP2 `EXTI_GPIOx` (SUP-D1).
EXTI_PORTS = {
    "stm32mp25": "ABCDEFGHIJKZ",
    "stm32mp23": "ABCDEFGHIJKZ",
    "stm32mp21": "ABCDEFGHIZ",
}

#: The EXTI controller a core takes GPIO edges through. The CM33 uses EXTI1 for
#: every port, as Linux does (`st,syscfg = <&exti1 0x60 0xff>`); the CM0+ reaches
#: only EXTI2 and has no generated map.
EXTI_CONTROLLER = {"cm33": "EXTI1"}


def pin_lines(
    signals: dict, peripherals: list[dict], family: str, chip: dict
) -> list[str]:
    """Pad identities, typed signal routes, and GPIO matches from the databases."""
    banks = {
        p["name"]: hex_literal(p["base_address"])
        for p in peripherals
        if p["block"].split("/")[0] in {"gpio", "rgpio"}
    }
    instances = {p["name"] for p in peripherals}
    stm32 = family.startswith("stm32")
    irq_names = {irq["name"] for irq in usable_irqs(chip)}
    routes = []
    gpio = []
    markers = set()
    for row in signals["signals"]:
        owner, signal = row["peripheral"], row["signal"]
        if (
            owner not in instances
            or signal is None
            or row["mux"]["kind"] == "dedicated"
        ):
            continue
        marker = signal if not signal[0].isdigit() else f"_{signal}"
        markers.add(marker)
        pad = row["pad"]
        mux = row["mux"]
        kind = mux["kind"]
        if kind == "iomuxc":
            base = 0x543C0000 if signals["family"] == "mimx93" else 0x443C0000
            mux_offset = int(mux["mux_register"], 16) - base
            config = int(mux["config_register"], 16) - base
            input_select = "None"
            if mux["input_register"] is not None:
                offset = int(mux["input_register"], 16) - base
                input_select = f"Some(({offset:#x}, {mux['input_daisy']}))"
            is_gpio = owner in banks
            sion = str(is_gpio or owner.startswith(("LPI2C", "I3C"))).lower()
            expr = (
                f"Iomuxc {{ mux: {mux_offset:#x}, mode: {mux['mux_mode']}, "
                f"input: {input_select}, config: {config:#x}, sion: {sion} }}"
            )
            if is_gpio:
                pin = int(re.search(r"\d+$", signal).group())
                gpio.append(
                    f"    crate::gpio::impl_gpio_pin!({pad}, {owner}, {pin}, {marker});"
                )
        elif kind == "af":
            expr = f"Af({mux['af']})"
        else:
            expr = {"analog": "Analog", "additional": "Additional"}[kind]
        routes.append(
            f"    ::consortium_hal::__pin_for!(crate; {pad}, {owner}, {marker}, {expr});"
        )

    out = [
        "/// Signal keys from the chip's pad database.",
        "#[allow(non_camel_case_types)]",
        "pub mod signal {",
    ]
    out.extend(f"    pub enum {marker} {{}}" for marker in sorted(markers))
    out.extend(["}", "", "#[rustfmt::skip]", "mod pad_bindings {"])
    for pad in signals["pads"]:
        if pad.get("dedicated"):
            continue
        name = pad["name"]
        bank = "None"
        if stm32 and f"GPIO{name[1]}" in banks:
            port = f"GPIO{name[1]}"
            pin = int(name[2:])
            bank = f"Some(({banks[port]}, {pin}))"
            exti = EXTI_CONTROLLER[chip["core"].lower()]
            line = f"{exti}_{pin}"
            if line not in irq_names:
                raise SystemExit(f"{name}: {chip['name']} has no {line} line")
            selection = EXTI_PORTS[family].index(name[1])
            gpio.append(
                f"    crate::gpio::impl_gpio_pin!({name}, {port}, {pin}, {line}, {selection:#04x});"
            )
        out.append(f"    ::consortium_hal::__pad!(crate; {name}, {bank});")
    out.extend(routes)
    out.extend(gpio)
    out.extend(["}", ""])
    return out


def rcc_lines(peripherals: list[dict], target: Target) -> list[str]:
    """STM32MP2 gate descriptors and driver clock nodes."""
    records = [p for p in peripherals if p.get("clock", {}).get("kind") == "rcc"]
    gates = {}
    for p in records:
        record = p["clock"]
        offset = record["offset"]
        bits = (record["enable"], record["lp_enable"], record["reset"])
        if gates.setdefault(offset, bits) != bits:
            raise SystemExit(
                f"{p['name']}: conflicting bits for shared RCC offset {offset:#x}"
            )
    indices = {offset: i for i, offset in enumerate(sorted(gates))}
    rcc = next(p for p in peripherals if p["name"] == "RCC")
    singletons = set(singleton_names(peripherals, target))
    out = [
        '#[cfg(all(target_arch = "arm", target_os = "none"))]',
        f"pub(crate) const RCC_BASE: usize = {hex_literal(rcc['base_address'])};",
        '#[cfg(all(target_arch = "arm", target_os = "none"))]',
        f"pub(crate) const RCC_GATE_COUNT: usize = {len(indices)};",
        "",
        "#[rustfmt::skip]",
        "mod rcc_bindings {",
        "    use super::peripherals::*;",
        "    use crate::rcc::{Clock, Gate, impl_gate};",
        "",
    ]

    def bit(value: int | None) -> str:
        return "None" if value is None else f"Some({value})"

    for p in records:
        name, gate = p["name"], p["clock"]
        offset = gate["offset"]
        gate = (
            f"Gate::new({indices[offset]}, {offset:#06x}, {gate['enable']}, "
            f"{bit(gate['lp_enable'])}, {bit(gate['reset'])})"
        )
        root = p.get("clock_root", {})
        clock = None
        if root.get("index") is not None:
            clock = f"Clock::Flexgen({root['index']})"
        elif root.get("name") in {"timg1", "timg2"}:
            clock = f"Clock::TimerGroup({root['name'][-1]})"
        elif root.get("name") in {
            "ck_ker_adc1",
            "ck_ker_adc12",
            "ck_ker_adc2",
            "ck_ker_adc3",
        }:
            second = root["name"] in {"ck_ker_adc2", "ck_ker_adc3"}
            clock = f"Clock::AdcKernel {{ second: {str(second).lower()} }}"
        elif root.get("name") == "ck_ker_dts":
            clock = "Clock::Dts"
        elif root.get("name") == "ck_ker_rtc":
            clock = "Clock::Rtc"
        elif root.get("name") == "icn_ls_mcu":
            clock = "Clock::LsMcu"
        elif root.get("name") in {"icn_apb1", "icn_apb2", "icn_apb3", "icn_apb4"}:
            clock = f"Clock::Apb({root['name'][-1]})"
        elif root.get("name") == "lsi":
            clock = "Clock::Lsi"

        instances = (
            [name]
            if name in singletons
            else sorted(
                (n for n in singletons if n.startswith(f"{name}_CH")),
                key=lambda n: int(n.rsplit("CH", 1)[1]),
            )
        )
        for instance in instances:
            clock_arg = f", {clock}" if clock is not None else ""
            out.append(f"    impl_gate!({instance}, {gate}{clock_arg});")
    out.extend(["}", ""])
    out.extend(
        [
            "pub(crate) fn gpio_gate(base: usize) -> Option<crate::rcc::Gate> {",
            "    match base {",
        ]
    )
    cm0_banks = set()
    if target.chip == "stm32mp25_cm33":
        cm0 = json.loads((CHIP_DIR / "stm32mp25_cm0p.json").read_text())
        cm0_banks = {
            p["name"]
            for p in cm0["peripherals"]
            if p["block"].split("/")[0] == "gpio" and "clock" not in p
        }
    for p in records:
        if p["block"].split("/")[0] != "gpio":
            continue
        name, base = p["name"], hex_literal(p["base_address"])
        guard = ""
        if name in cm0_banks:
            guard = " if !crate::claim::is_cortex_m0_plus()"
        out.append(f"        {base}{guard} => Some(peripherals::{name}::RCC),")
    out.extend(["        _ => None,", "    }", "}", ""])
    return out


def rif_lines(peripherals: list[dict]) -> list[str]:
    """Bind the singleton names to the vendor's RIFSC peripheral indices."""
    rifsc = next(p for p in peripherals if p["name"] == "RISC")
    out = [
        '#[cfg(all(target_arch = "arm", target_os = "none"))]',
        f"pub(crate) const RIFSC_BASE: usize = {hex_literal(rifsc['base_address'])};",
        "",
    ]
    # `uid` reads the device ID from the BSEC fuse value registers (SUP-D2).
    if bsec := next((p for p in peripherals if p["name"] == "BSEC"), None):
        out += [
            '#[cfg(all(target_arch = "arm", target_os = "none"))]',
            f"pub(crate) const BSEC_BASE: usize = {hex_literal(bsec['base_address'])};",
            "",
        ]
    out += [
        "mod rif_bindings {",
        "    use super::peripherals::*;",
        "",
    ]
    for p in peripherals:
        name = p["name"]
        if entry := p.get("rifsc"):
            out.append(f"    crate::rif::impl_peripheral!({name}, {entry['index']});")
    return out + ["}", ""]


def render(chip: dict, target: Target, signals: dict | None) -> str:
    name = chip["name"]
    family = chip["family"]
    core = chip["core"]
    peripherals = sorted(chip["peripherals"], key=lambda p: p["name"])
    lines_of = Lines(chip, target.steer)

    out: list[str] = []
    out.append("// Generated by scripts/pac/gen_peripherals.py -- do not edit by hand.")
    out.append(f"// Source: {family} ({core}) peripheral map `{name}`.")
    out.append("//")
    out.append(
        "// Mounted by `lib.rs` as the private `chip` module for the selected chip"
    )
    out.append("// feature, which re-exports `peripherals` and `Peripherals`.")
    out.append("")
    out.append("::consortium_hal::peripherals! {")
    for singleton in singleton_names(peripherals, target):
        out.append(f"    {singleton},")
    if signals is not None:
        out.extend(
            f"    {pad['name']}," for pad in signals["pads"] if not pad.get("dedicated")
        )
    out.append("}")
    out.append("")
    if signals is not None:
        out.extend(pin_lines(signals, peripherals, family, chip))
    out.append(
        "/// One type per line of the chip PAC's interrupt table, re-exported as"
    )
    out.append("/// `interrupt::typelevel` for `bind_interrupts!`.")
    out.append("pub mod typelevel {")
    out.append("    ::consortium_hal::typelevel_interrupts! {")
    out.append("        crate;")
    for irq in usable_irqs(chip):
        out.append(f"        {irq['name']},")
    out.append("    }")
    out.append("}")
    out.append("")

    # Group the emitted bindings by driver so the file reads as a table.
    for binding in target.bindings:
        lines: list[str] = []
        for peripheral in peripherals:
            kind = peripheral["block"].split("/")[0]
            if kind not in binding.blocks:
                continue
            name = peripheral["name"]
            if binding.only and name not in binding.only:
                continue
            base = hex_literal(peripheral["base_address"])
            channelled = kind in binding.channels
            fields, channel_lines = peripheral_lines(
                peripheral, binding, lines_of, channelled
            )

            if channelled:
                controller, count = binding.channels[kind]
                extra = sorted(set(channel_lines) - set(range(count)))
                if extra:
                    raise SystemExit(f"{name}: lines for missing channels {extra}")
                for channel in range(count):
                    arguments = [f"{name}_CH{channel}", base]
                    if controller:
                        arguments.append(controller)
                    arguments.append(str(channel))
                    # A channel's own (or pair's) line first, then the
                    # controller-wide ones.
                    own = (
                        {"ch": channel_lines[channel]}
                        if channel in channel_lines
                        else {}
                    )
                    arguments.append(line_list(own | fields))
                    lines.append(f"{binding.macro}!({', '.join(arguments)});")
                continue

            arguments = [name, base]
            if kind == "rgpio":
                clock = (
                    f"Some(<crate::peripherals::{name} as crate::claim::Claimable>::CLOCK_KEY)"
                    if peripheral.get("clock", {}).get("kind") == "lpcg"
                    else "None"
                )
                arguments.append(clock)
            variant = binding.variants.get(name, binding.variant_default)
            if variant:
                arguments.append(variant)
            arguments.append(line_list(fields))
            lines.append(f"{binding.macro}!({', '.join(arguments)});")
        if not lines:
            continue
        out.append("mod " + binding.macro.split("::")[1] + "_bindings {")
        if any("Line::" in line for line in lines):
            out.append("    use ::consortium_hal::line::Line;")
            out.append("")
        out.extend(f"    {line}" for line in lines)
        out.append("}")
        out.append("")

    if family.startswith("stm32"):
        exti = EXTI_CONTROLLER[core.lower()]
        (base,) = (
            hex_literal(p["base_address"]) for p in peripherals if p["name"] == exti
        )
        out.append(f"/// {exti}, through which this core takes GPIO edges (SUP-D1).")
        out.append(f"pub(crate) const EXTI: usize = {base};")
        out.append("")
        out.extend(rcc_lines(peripherals, target))
        out.extend(rif_lines(peripherals))

    if family.startswith("imx"):
        mailbox = "MU_RT__S3MUA" if family == "imx93" else "ELE_MU5_MUA"
        (base,) = (
            hex_literal(p["base_address"]) for p in peripherals if p["name"] == mailbox
        )
        out.append("/// ELE mailbox for the controller core (non-secure view on M33).")
        out.append(f"pub(crate) const ELE_BASE: usize = {base};")
        out.append("")

    # i.MX 93 LPCG offsets, read by `clock::lpcg` for every driver and doorbell
    # that opens its own gate. Synthesized eDMA channels resolve through their
    # controller's entry there, so only dump peripherals are listed.
    gates = [
        (p["name"], p["clock"]["offset"])
        for p in peripherals
        if p.get("clock", {}).get("kind") == "lpcg"
    ]
    if gates:
        out.append(
            "/// CCM-relative LPCG offset by singleton name, from the chip dump's"
        )
        out.append("/// `clock` records (MCUX `clock_ip_name_t`).")
        out.append("pub(crate) const LPCG: &[(&str, u32)] = &[")
        out.extend(f'    ("{n}", {o:#06x}),' for n, o in gates)
        out.append("];")
        out.append("")
        offsets = dict(gates)
        out.append("crate::claim::lpcg_keys! {")
        for instance in singleton_names(peripherals, target):
            source = (
                instance if instance in offsets else re.sub(r"_CH\d+$", "", instance)
            )
            if source in offsets:
                out.append(f"    {instance} => {offsets[source]:#06x},")
        out.extend(["}", ""])

        out.append(
            "/// i.MX 93 functional roots from the chip dump's clock_root records."
        )
        out.append("pub(crate) const CLOCK_ROOTS: &[crate::clock::imx93::Root] = &[")
        for peripheral in peripherals:
            root = peripheral.get("clock_root")
            if not root or root["index"] is None or len(root["sources"]) != 4:
                continue
            sources = ", ".join(f'"{source}"' for source in root["sources"])
            name, index = peripheral["name"], root["index"]
            out.extend(
                [
                    "    crate::clock::imx93::Root {",
                    f'        instance: "{name}",',
                    f"        index: {index},",
                    f"        parents: [{sources}],",
                    "    },",
                ]
            )
        out.extend(["];", ""])

    # i.MX 95/952 System Manager clock ids (SUP-C3.3), read by `clock::scmi`
    # for the rate snapshot and, for the roots an instance has to itself, by
    # the claim seam. A shared root (BUSAON behind LPIT1) is read, never gated.
    clocks = [
        (p["name"], p["clock"]["id"], bool(p["clock"].get("shared")))
        for p in peripherals
        if p.get("clock", {}).get("kind") == "scmi"
    ]
    if clocks:
        out.append(
            "/// System Manager clock id by singleton name, and whether the root"
        )
        out.append("/// is shared, from the chip dump's `clock` records.")
        out.append("pub(crate) const SCMI_CLOCKS: &[(&str, u32, bool)] = &[")
        out.extend(f'    ("{n}", {i}, {str(sh).lower()}),' for n, i, sh in clocks)
        out.append("];")
        out.append("")
        out.append("crate::claim::scmi_keys! {")
        out.extend(f"    {n} => {i}," for n, i, sh in clocks if not sh)
        out.extend(["}", ""])

    # The core's own System Manager root (SUP-D5.1): the rate SysTick counts,
    # read into the snapshot and never gated.
    core = chip.get("core_clock")
    if core is not None and core["kind"] == "scmi":
        out.append(
            f"/// System Manager clock id of this core's own root (`{core['root']}`),"
        )
        out.append("/// from the chip dump's `core_clock` record.")
        out.append(f"pub(crate) const SCMI_CORE_CLOCK: u32 = {core['id']};")
        out.append("")

    if target.dma is not None and signals is not None:
        kinds = {p["name"]: p["block"].split("/")[0] for p in peripherals}
        singletons = set(singleton_names(peripherals, target))
        impls = dma_lines(signals["dma"], kinds, singletons, target.dma)
        if impls:
            out.append("mod dma_requests {")
            out.extend(f"    {line}" for line in impls)
            out.append("}")
            out.append("")

    return "\n".join(out)


def main() -> None:
    for target in TARGETS:
        chip = json.loads((CHIP_DIR / f"{target.chip}.json").read_text())
        signals = None
        if target.signal:
            signals = json.loads((SIGNAL_DIR / f"{target.signal}.json").read_text())
        path = ROOT / f"{target.out}.rs"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(render(chip, target, signals))
        print(f"wrote {target.out}.rs ({len(chip['peripherals'])} peripherals)")


if __name__ == "__main__":
    main()
