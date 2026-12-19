# consortium-hal-stm32mp2

Consortium HAL for the ST STM32MP2 family: peripheral drivers over
[`consortium-pac-stm32mp2`](../consortium-pac-stm32mp2), with owned peripheral
singletons.

## Place in the architecture

**Support.** Every driver for one chip family, over its PAC. It depends on the kernel
(`consortium-core`, `consortium-hal`) and its own PAC, and implements the kernel's seams
on its own types so other layers can take its drivers without naming the chip:

| Kernel seam                        | Implemented here by                                 |
| ---------------------------------- | --------------------------------------------------- |
| `interrupt::InterruptController`   | `nvic::Nvic`, exposed as `interrupt::Controller`    |
| `bus::can::{CanTx, CanRx}`         | `can::CanTx<'_, Async>`, `can::CanRx<'_, Async>`    |
| `embedded-io-async` `Read`/`Write` | `uart::Uart`, `uart::BufferedUart` and their halves |

Its constructors claim their clock gates through the kernel's `claim` seam, whose backend
(a PMI backend, or this crate's own register path) generated `init()` installs.

No transport, PMI backend or expansion crate depends on it. They meet it only in a
composition root (generated `init()`, the firmware crate), which passes its drivers in.

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.

## Layering

```text
consortium-core, consortium-hal   kernel: Peri, peripherals!, Line, Irq, seams
  └── consortium-hal-stm32mp2      (this crate) drivers, nvic, generated singletons
        └── consortium-pac-stm32mp2  register blocks, Interrupt, vector table
```

Both neighbours are re-exported as `hal` and `pac`, so a firmware crate needs one
dependency. `interrupts`, `Interrupt`, and — behind `rt` — the `#[interrupt]` attribute
macro come straight from the PAC.

## Peripherals are owned, not addressed

`init()` hands out the chip's singletons once, and each driver constructor consumes the
one it drives:

```rust,ignore
use consortium_hal_stm32mp2::i2c;
let p = consortium_hal_stm32mp2::init();

let hw = i2c::HwConfig { frequency: 100_000 };
// SAFETY: The clock and SCL rates match this instance's platform setup.
let i2c = unsafe { consortium_hal_stm32mp2::i2c::I2c::new_blocking_raw(p.I2C1, hw, 64_000_000, i2c::Config::default()) }?;
```

Safe driver constructors take an `Assigned` singleton with the platform's
hardware settings. A bare singleton from `init()` uses the raw constructor.
`init()` panics if called twice.

`peripherals::<NAME>::steal()` is the escape hatch for bring-up outside `init()`; it
carries the exclusivity obligation the safe path discharges.

## Drivers

Every driver is always compiled, as in Embassy, the time driver included: a binary pays
only for what it constructs.

| Module           | Covers                                              |
| ---------------- | --------------------------------------------------- |
| `adc`            | ADC                                                 |
| `can`            | FDCAN                                               |
| `dma`            | DMA (channels come from the chip dump)              |
| `gpio`           | GPIO / pin handles                                  |
| `i2c`            | I2C                                                 |
| `i3c`            | I3C                                                 |
| `spi`            | SPI                                                 |
| `timer`, `lptim` | General timers, LPTIM                               |
| `timer_driver`   | Embassy time driver and firmware registration macro |
| `uart`           | USART, including IRQ-buffered `BufferedUart`        |
| `watchdog`       | IWDG1–4 (MP21), IWDG1–5 (MP25)                      |

When the manifest reserves a supported timer, the generated firmware module invokes
`time_driver!` to register it. Generated `init()` checks the timer's RIF grant,
claims its gate, and starts the timer using its kernel clock.

The wired transports take these drivers through kernel seams, with no chip code of their
own: `uart`'s `Uart`, `BufferedUart` and their halves implement `embedded-io-async` for
`consortium-ipc-transport-uart`, and `can`'s async halves implement
`consortium_hal::bus::can` for `consortium-ipc-transport-fdcan`. The CAN halves keep the
`CAN_SRAM` base as an address rather than a pointer, so they are `Send` under `std`.

## Chip selection

`stm32mp21x`, `stm32mp23x`, or `stm32mp25x` — **exactly one**.

| Feature      | Singleton map | PAC chip     | Notes               |
| ------------ | ------------- | ------------ | ------------------- |
| `stm32mp21x` | STM32MP21     | `stm32mp21`  | IPCC1 only; no HSEM |
| `stm32mp23x` | STM32MP23     | `stm32mp257` | Shares MP25's die   |
| `stm32mp25x` | STM32MP25     | `stm32mp257` | Default             |

MP23 and MP25 are one die with one interrupt numbering (RM0457), which is why both map
to the same PAC chip. MP23 mounts its own singleton map, without the instances its
datasheet rules out (I2C3–6, FDCAN3, TIM20, LPDMA, IPCC2). Enabling several is a
duplicate-definition error.

**A dependent selecting a non-default chip must set `default-features = false`** —
otherwise `stm32mp25x` comes along too and the PAC's `Interrupt` enum becomes
ambiguous. The HAL forwards the chip feature to `consortium-core` to select
the doorbell register windows.

## IPCC and HSEM doorbells

`bell::ipcc::<consortium_core::Secondary, 1, _>(p.IPCC1)` constructs an IPCC1
doorbell for processor bank 2. The constructor checks the instance against the
singleton. IPCC2 is also available on STM32MP25. On STM32MP23 and STM32MP25,
`bell::hsem::<S, 1>(p.HSEM)` constructs an HSEM doorbell for interrupt bank `S`.
Both use the register window and security alias from `consortium-core`.

## RCC clocks

Assigned UART, SPI, I2C, I3C, CAN and timer drivers obtain their kernel rate
from their singleton's `frequency()`. It prefers an installed
`rcc::Snapshot` and reads RCC for nodes absent from the snapshot. Set the
board's HSE rate in `rcc::Inputs` for clocks sourced from the external crystal.
Raw constructors take the kernel rate explicitly in hertz.

Gated singletons expose a `RCC` descriptor. The firmware-side
`rcc::enable` and `rcc::disable` share a local reference count for each
hardware gate, and the last release restores the enable state from before the first acquisition.

## Resource isolation

Safe constructors for RIFSC-backed peripherals, including the time driver, check
the singleton's live CID filter before setup. DMA constructors check the
channel's own `CCIDCFGR`. A static grant must match the running core. Semaphore
mode is rejected because these constructors require a static grant. Disabled CID
filtering is accepted and emits a warning with `defmt` enabled.

Constructors report refusal as `ConfigError::NotOwned` or
`rif::NotOwned`. Firmware can inspect the current filter with
`rif::cid_of(index)` or `dma::cid_of(&channel)`. The unsafe raw constructors
require the caller to arrange access.

## Interrupt controller

`nvic` drives the Cortex-M NVIC: free functions (`enable`, `set_priority`, `pend`, …)
over any `IrqNumber` (the PAC's `Interrupt` enum or the kernel's `Irq`), and `nvic::Nvic`,
this crate's implementation of the kernel's `InterruptController`. `interrupt::Controller`
names it for every generated line type, so a binding's `enable()` and `set_priority()`
reach the NVIC without the kernel naming it. Generated code calls `<hal>::nvic::…`.

## Interrupts are the application's

The application owns the vector table. Every driver with an async path (ADC, CAN, DMA,
GPIO edges, I2C, I3C, LPTIM, SPI and UART) uses typed bindings, which define the vector
and let the async constructor enable its line.

```rust,ignore
consortium_hal_stm32mp2::bind_interrupts!(struct UartIrqs {
    USART2 => uart::BufferedInterruptHandler<peripherals::USART2>;
});
let hw = uart::HwConfig { swap_rx_tx: false, device: None };
// SAFETY: These settings match the platform setup for this UART.
let uart = unsafe { uart::BufferedUart::new_raw(p.USART2, UartIrqs, hw, clock_hz, uart::Config::default(), rx_ring) }?;
```

Enable the `rt` feature so the `#[interrupt]` macro and the PAC vector table are
available to that code. The IPCC and HSEM doorbells
(`consortium_core::bell`) follow the same convention — the non-secure
`HSEM` and `IPCC1_RX`/`IPCC2_RX` vectors go to `bell::service_interrupt::<H>()` — but
those vectors, like the TIM2
time-driver vector, are generated by `consortium-cfg` into `consortium.gen.rs`; peripheral vectors owned by the application are bound in its firmware.

## Generated code

`src/peripherals/<chip>.rs` is generated by `scripts/pac/gen_peripherals.py` from the
same `consortium-data` chip dumps that feed `gen_interrupts.py`, and mounted by
`lib.rs` as the private `chip` module.

It declares the singletons (`consortium_hal::peripherals!`) and invokes each driver's
`impl_<driver>!` macro with that instance's base and interrupt lines. **The generated file is
data only** — the driver module owns the macro and therefore the logic. Re-run the
generator after changing a chip dump; do not hand-edit.

## Secure aliases

The singletons carry only the **non-secure** alias of each peripheral window. That is
why `consortium-cfg` rejects `[peripheral.*]` entries with `secure = true`: there is no
singleton to hand out for the secure view.

## Testing

```bash
cargo clippy -p consortium-hal-stm32mp2 --all-targets -- -D warnings
just test hal host   # every chip feature, with the trybuild suites
just check-ipc-m8    # thumbv8m.main-none-eabihf, the CM33 target
```

Keep this crate firmware-friendly: `no_std`, narrow `unsafe` blocks each explaining the
hardware or aliasing invariant, and chip-specific detail here rather than pushed up into
`consortium-hal`'s shared traits.

## Watchdog

The `watchdog` module exposes an owned `Watchdog` with `new`, `start`, `feed`,
and `is_running`. Construction does not modify hardware. Start explicitly after
setting up the peripheral's access permissions, clocks and reset routing:

```rust,ignore
use consortium_hal_stm32mp2::watchdog::{Config, HwConfig, Watchdog};

let p = consortium_hal_stm32mp2::init();
let hw = HwConfig { reload: 4095 };
// SAFETY: The default timeout matches the platform configuration.
let mut watchdog = unsafe { Watchdog::new_raw(p.IWDG3, hw) };
watchdog.start(Config::default()).unwrap();
// Feed periodically after checking that the application is healthy.
watchdog.feed();
```

Timeout values are clock ticks, not milliseconds; select them using the actual
watchdog clock. Window mode and early-warning interrupts are disabled. Dropping
an active watchdog does not stop it. A synchronization error leaves the handle
available, since hardware may already be running and still require feeding.
Synchronization waits use a bounded status-read budget, not an Embassy timer.

IWDG cannot be disabled after starting until reset. Supported instances are
IWDG1–4 on MP21 and IWDG1–5 on MP25 (also the MP23 map). The separate WWDG
peripheral is not covered. The register API is regenerated with the rest of the PAC
by `just pac-regen`.

Register sequencing follows [STM32CubeMP2's IWDG driver](https://github.com/STMicroelectronics/STM32CubeMP2/blob/main/Drivers/STM32MP2xx_HAL_Driver/Src/stm32mp2xx_hal_iwdg.c).

## License

Apache-2.0. See [LICENSE](../../LICENSE).
