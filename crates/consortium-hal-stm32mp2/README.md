# consortium-hal-stm32mp2

Consortium HAL for the ST STM32MP2 family: peripheral drivers over
[`consortium-pac-stm32mp2`](../consortium-pac-stm32mp2), with owned peripheral
singletons.

## Layering

```text
consortium-hal                  Peri, PeripheralType, peripherals!, narrow traits
  └── consortium-hal-stm32mp2      (this crate) drivers + generated singletons
        └── consortium-pac-stm32mp2    register blocks, Interrupt, vector table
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

Every driver is always compiled, as in Embassy; only the time driver is behind a
feature (on by default).

| Module           | Covers                                                       |
| ---------------- | ------------------------------------------------------------ |
| `adc`            | ADC                                                          |
| `can`            | FDCAN                                                        |
| `dma`            | DMA (channels come from the chip dump)                       |
| `gpio`           | GPIO / pin handles                                           |
| `i2c`            | I2C                                                          |
| `i3c`            | I3C                                                          |
| `spi`            | SPI                                                          |
| `timer`, `lptim` | General timers, LPTIM                                        |
| `timer_driver`   | Embassy time driver over TIM2 (feature `time-driver-gp-tim`) |
| `uart`           | USART, including IRQ-buffered `BufferedUart`                 |
| `watchdog`       | IWDG1–4 (MP21), IWDG1–5 (MP25)                               |

`timer_driver` is what `consortium-cfg` brings up in the generated `init()` when the core
has a supported timer. `uart`'s `BufferedUart` is what
`consortium-ipc-transport-uart`'s chip features bind to.

## Chip selection

`stm32mp21x`, `stm32mp23x`, or `stm32mp25x` — **exactly one**.

| Feature      | Singleton map | PAC chip     | Notes                |
| ------------ | ------------- | ------------ | -------------------- |
| `stm32mp21x` | STM32MP21     | `stm32mp21`  | IPCC1 only; no HSEM  |
| `stm32mp23x` | STM32MP25     | `stm32mp257` | Shares MP25's layout |
| `stm32mp25x` | STM32MP25     | `stm32mp257` | Default              |

MP23 and MP25 share one interrupt and peripheral layout, which is why both map to the
same generated file and the same PAC chip. Enabling several is a duplicate-definition
error.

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

## Interrupts are the application's

The application owns the vector table. CAN, I2C, I3C, SPI and UART use typed bindings,
which define the vector and let the async constructor enable its line.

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
`impl_<driver>!` macro with that instance's base and NVIC line. **The generated file is
data only** — the driver module owns the macro and therefore the logic. Re-run the
generator after changing a chip dump; do not hand-edit.

## Secure aliases

The singletons carry only the **non-secure** alias of each peripheral window. That is
why `consortium-cfg` rejects `[peripheral.*]` entries with `secure = true`: there is no
singleton to hand out for the secure view.

## Testing

```bash
cargo clippy -p consortium-hal-stm32mp2 --all-targets -- -D warnings
just check-ipc-m8    # thumbv8m.main-none-eabihf, the CM33 target
```

Keep this crate firmware-friendly: `no_std`, narrow `unsafe` blocks each explaining the
hardware or aliasing invariant, and chip-specific detail here rather than pushed up into
`consortium-hal`'s shared traits.

## License

Apache-2.0. See [LICENSE](../../LICENSE).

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
