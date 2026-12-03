#!/usr/bin/env python3
"""Generate Embassy-style peripheral singletons from chip JSON databases.

Reads `crates/consortium-data/database/chip/<chip>.json` and, for each target,
emits `<crate>/src/peripherals/<chip>.rs` containing:

  * a `consortium_hal::peripherals!` invocation declaring one zero-sized
    singleton type per peripheral the core can reach, plus the `Peripherals`
    struct that owns them, and
  * one `impl_<driver>!` invocation per driver-supported instance, binding that
    singleton to its MMIO base and NVIC line. Each driver module defines the
    macro, so the generated file carries data only -- never driver logic.
  * on i.MX 93, the `LPCG` table `clock::lpcg` reads: each peripheral's
    CCM clock-gate offset, from the dump's `clock` records.
  * one `crate::dma::dma_trait_impl!` invocation per DMA request a driven
    peripheral raises, read from `database/signal/<family>.json`. It implements
    the driver module's request trait (`uart::TxDma<T>`, `timer::Dma<T, C>`, ...)
    on the channels that can serve the request, so a wrong channel is a compile
    error rather than a silent stall.

The HAL's `lib.rs` mounts the active chip's file as a private `chip` module and
re-exports `peripherals` and `Peripherals` from it, so the singletons land at
`consortium_hal_<family>::peripherals::<NAME>` the way Embassy's do.

The bindings are feature-gated to match the module they bind into, so a HAL
built with `default-features = false` still compiles. Doorbell peripherals (MU,
HSEM, IPCC) are deliberately absent: their drivers live in `consortium-core`'s
`bell` module, which depends on the HAL, so it binds the singletons itself
rather than inverting the dependency.

Run from the repository root:

    python3 scripts/pac/gen_peripherals.py
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CHIP_DIR = ROOT / "crates" / "consortium-data" / "database" / "chip"
SIGNAL_DIR = ROOT / "crates" / "consortium-data" / "database" / "signal"


@dataclass(frozen=True)
class Binding:
    """One driver's rule for turning dump peripherals into `Instance` impls."""

    #: `macro_rules!` path the generated file invokes, e.g. `crate::i2c::impl_i2c`.
    macro: str
    #: Cargo feature gating the module that defines `macro`.
    feature: str
    #: Dump block kinds (the part of `block` before the `/`) this driver claims.
    blocks: tuple[str, ...]
    #: Interrupt-name suffixes to try, in order, when the peripheral's own name
    #: is not itself an interrupt name. `""` means "the bare peripheral name".
    irq_suffixes: tuple[str, ...] = ("",)
    #: Expand each matched peripheral into one binding per channel, keyed by
    #: block kind to `(controller class, channel count)`. The class is passed as
    #: a macro argument when non-empty; the channel index always is.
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

    #: Cargo feature gating the driver module that declares the traits.
    feature: str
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
    Binding("crate::adc::impl_adc", "adc", ("adc",), ("", "_EOC")),
    Binding("crate::can::impl_can", "can", ("can",)),
    Binding(
        "crate::dma::impl_dma_channel",
        "dma",
        ("dma", "dma4", "dma5"),
        ("_0",),
        channels=IMX9_DMA_CHANNELS,
    ),
    Binding("crate::gpio::impl_gpio", "gpio", ("rgpio",), ("_0",)),
    Binding("crate::i2c::impl_i2c", "i2c", ("lpi2c",)),
    Binding("crate::i3c::impl_i3c", "i3c", ("i3c",)),
    Binding("crate::lptmr::impl_lptmr", "timer", ("lptmr",)),
    Binding("crate::spi::impl_spi", "spi", ("lpspi",)),
    Binding("crate::timer::impl_tpm", "timer", ("tpm",)),
    Binding("crate::timer_driver::impl_lpit", "time-driver-lpit", ("lpit",)),
    Binding("crate::uart::impl_uart", "uart", ("lpuart",)),
    Binding("crate::watchdog::impl_watchdog", "watchdog", ("wdog",)),
)


def tx_rx(module: str) -> dict[str | None, tuple[tuple[str, str | None], ...]]:
    return {"TX": ((f"{module}::TxDma", None),), "RX": ((f"{module}::RxDma", None),)}


# eDMA3 requests are wired one-to-one to channels, so `Dma3` rows name the
# channel; eDMA4/eDMA5 rows are implemented for every channel of the controller.
# i.MX 95/952 have three eDMA5 instances (`EDMA5_2..4`) and one DMA5 request
# table, so a DMA5 request is implemented for all of them.
IMX9_DMA = DmaTable(
    blocks={
        "adc": DmaTraits("adc", {"REQUEST": (("adc::Dma", None),)}),
        "can": DmaTraits("can", {None: (("can::RxDma", None),)}),
        "i3c": DmaTraits(
            "i3c",
            {
                "TO_BUS_REQUEST": (("i3c::TxDma", None),),
                "FROM_BUS_REQUEST": (("i3c::RxDma", None),),
            },
        ),
        "lpi2c": DmaTraits("i2c", tx_rx("i2c")),
        "lpspi": DmaTraits("spi", tx_rx("spi")),
        "lptmr": DmaTraits("timer", {"REQUEST": (("lptmr::Dma", None),)}),
        "lpuart": DmaTraits("uart", tx_rx("uart")),
        # One TPM request serves a channel pair.
        "tpm": DmaTraits(
            "timer",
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

STM32MP2_BINDINGS = (
    Binding("crate::adc::impl_adc", "adc", ("adc",)),
    Binding("crate::can::impl_can", "can", ("fdcan",), ("_IT0",)),
    # STM32MP2 dumps list every HPDMA/LPDMA channel as its own peripheral at
    # its own page, so no synthesis is needed and the IRQ name matches exactly.
    Binding("crate::dma::impl_dma_channel", "dma", ("dma_channel",)),
    Binding("crate::gpio::impl_gpio", "gpio", ("gpio",)),
    Binding("crate::i2c::impl_i2c", "i2c", ("i2c",)),
    Binding("crate::i3c::impl_i3c", "i3c", ("i3c",)),
    Binding("crate::lptim::impl_lptim", "lptim", ("lptim",)),
    Binding("crate::spi::impl_spi", "spi", ("spi",)),
    # Counter width is not in the dump: TIM2 and TIM5 are the 32-bit timers.
    Binding(
        "crate::timer::impl_tim",
        "timer",
        ("tim",),
        ("", "_UP"),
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
        "time-driver-gp-tim",
        ("tim",),
        ("", "_UP"),
        variants=STM32MP2_TIM_WIDTHS,
        variant_default="Bits16",
        only=("TIM2", "TIM3", "TIM4", "TIM5", "TIM12", "TIM15"),
    ),
    Binding("crate::uart::impl_uart", "uart", ("usart",)),
    Binding("crate::watchdog::impl_watchdog", "watchdog", ("iwdg",)),
)


# Every HPDMA channel can serve every HPDMA request. LPDMA rows are skipped:
# the dumps give this core no LPDMA channel singletons.
STM32MP2_DMA = DmaTable(
    blocks={
        "adc": DmaTraits("adc", {None: (("adc::Dma", None),)}),
        # `EVC` has no driver use, and its meaning is not checked against RM0457.
        "i2c": DmaTraits("i2c", tx_rx("i2c"), skip=("EVC",)),
        "i3c": DmaTraits(
            "i3c",
            {
                **tx_rx("i3c"),
                "CMD": (("i3c::CmdDma", None),),
                "STAT": (("i3c::StatusDma", None),),
            },
        ),
        "lptim": DmaTraits(
            "lptim",
            {
                "IC1": (("lptim::Dma", "crate::lptim::Ch1"),),
                "IC2": (("lptim::Dma", "crate::lptim::Ch2"),),
                "UE": (("lptim::UpdateDma", None),),
            },
        ),
        "spi": DmaTraits("spi", tx_rx("spi")),
        "tim": DmaTraits(
            "timer",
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
        "usart": DmaTraits("uart", tx_rx("uart")),
    },
    controllers={"HPDMA": "Hpdma"},
)

TARGETS = (
    Target(
        "mimx95_cm7",
        "crates/consortium-hal-imx9/src/peripherals/imx95",
        IMX9_BINDINGS,
        "mimx95",
        IMX95_DMA,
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


def resolve_irq(
    name: str, irqs: dict[str, int], suffixes: tuple[str, ...]
) -> int | None:
    """First interrupt number matching `name` + one of `suffixes`, if any."""
    for suffix in suffixes:
        number = irqs.get(f"{name}{suffix}")
        if number is not None:
            return number
    return None


def irq_argument(number: int | None) -> str:
    return "None" if number is None else f"Some({number})"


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
) -> dict[str, list[str]]:
    """`dma_trait_impl!` invocations grouped by gating feature.

    Raises on a signal of a driven block that the table neither maps nor skips,
    and on an eDMA3 request with no channel of its number.
    """
    grouped: dict[str, list[str]] = {}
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
            target = peripheral if marker is None else f"{peripheral} [{marker}]"
            arguments = [trait, target, controller]
            if controller == "Dma3":
                channel = f"DMA3_CH{row['request']}"
                if channel not in singletons:
                    raise SystemExit(f"{row['function']}: no eDMA3 channel {channel}")
                arguments.append(channel)
            arguments.append(str(row["request"]))
            grouped.setdefault(traits.feature, []).append(
                f"crate::dma::dma_trait_impl!({', '.join(arguments)});"
            )
    return grouped


def render(chip: dict, target: Target, signals: dict | None) -> str:
    name = chip["name"]
    family = chip["family"]
    core = chip["core"]
    peripherals = sorted(chip["peripherals"], key=lambda p: p["name"])
    irqs = {irq["name"]: irq["value"] for irq in chip["irqs"]}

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
            irq = resolve_irq(name, irqs, binding.irq_suffixes)

            if kind in binding.channels:
                controller, count = binding.channels[kind]
                for channel in range(count):
                    arguments = [f"{name}_CH{channel}", base]
                    if controller:
                        arguments.append(controller)
                    arguments.append(str(channel))
                    # Channel vectors are consecutive from channel 0's.
                    arguments.append(
                        irq_argument(None if irq is None else irq + channel)
                    )
                    lines.append(f"{binding.macro}!({', '.join(arguments)});")
                continue

            arguments = [name, base]
            if binding.variant_default:
                arguments.append(binding.variants.get(name, binding.variant_default))
            arguments.append(irq_argument(irq))
            lines.append(f"{binding.macro}!({', '.join(arguments)});")
        if not lines:
            continue
        out.append(f'#[cfg(feature = "{binding.feature}")]')
        out.append("mod " + binding.macro.split("::")[1] + "_bindings {")
        out.extend(f"    {line}" for line in lines)
        out.append("}")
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

    if target.dma is not None and signals is not None:
        kinds = {p["name"]: p["block"].split("/")[0] for p in peripherals}
        singletons = set(singleton_names(peripherals, target))
        grouped = dma_lines(signals["dma"], kinds, singletons, target.dma)
        for feature in sorted(grouped):
            out.append(f'#[cfg(all(feature = "dma", feature = "{feature}"))]')
            out.append(f"mod dma_{feature.replace('-', '_')}_requests {{")
            out.extend(f"    {line}" for line in grouped[feature])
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
