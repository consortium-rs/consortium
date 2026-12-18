# consortium-hal-imx9

Consortium HAL for the NXP i.MX 9 family: peripheral drivers over
[`consortium-pac-imx9`](../consortium-pac-imx9), with owned peripheral singletons.

## Layering

```text
consortium-hal              Peri, PeripheralType, peripherals!, narrow traits
  └── consortium-hal-imx9      (this crate) drivers + generated singletons
        └── consortium-pac-imx9    register blocks, Interrupt, vector table
```

Both neighbours are re-exported as `hal` and `pac`, so a firmware crate needs one
dependency. `interrupts`, `Interrupt`, and — behind `rt` — the `#[interrupt]` attribute
macro come straight from the PAC.

## Peripherals are owned, not addressed

`init()` hands out the chip's singletons once, and each driver constructor consumes the
one it drives:

```rust,ignore
use consortium_hal_imx9::i2c;
let p = consortium_hal_imx9::init();

let hw = i2c::HwConfig { clock_hz: 24_000_000, frequency: 100_000 };
// SAFETY: The clock and SCL rates match this instance's platform setup.
let i2c = unsafe { consortium_hal_imx9::i2c::I2c::new_blocking_raw(p.LPI2C1, hw, i2c::Config::default()) }?;
use consortium_hal_imx9::gpio::{self, Initial, Output, Polarity};
// SAFETY: The platform grants the controller ownership of GPIO_IO00.
let heartbeat = Output::new(unsafe { gpio::assign(p.GPIO_IO00, Polarity::ActiveHigh, Initial::Inactive, &[]) }?);
```

Safe driver constructors take an `Assigned` singleton with the platform's
hardware settings. A bare singleton from `init()` uses the raw constructor.
`init()` panics if called twice.

`peripherals::<NAME>::steal()` is the escape hatch for bring-up outside `init()`; it
carries the exclusivity obligation the safe path discharges.

## Drivers

Every driver is always compiled, as in Embassy; only the time driver is behind a
feature (on by default).

| Module           | Covers                                                          |
| ---------------- | --------------------------------------------------------------- |
| `adc`            | ADC                                                             |
| `bell`           | Firmware MU doorbell constructor                                |
| `can`            | FlexCAN                                                         |
| `dma`            | eDMA                                                            |
| `gpio`           | GPIO / pin handles                                              |
| `i2c`            | LPI2C                                                           |
| `i3c`            | I3C                                                             |
| `spi`            | LPSPI                                                           |
| `timer`, `lptmr` | General timers, LPTMR                                           |
| `timer_driver`   | Embassy time driver over LPIT1, installed by generated `init()` |
| `uart`           | LPUART, including IRQ-buffered `BufferedUart`                   |
| `watchdog`       | WDOG1–5                                                         |

`timer_driver` is what `consortium-cfg` brings up in the generated `init()` when the core
has a supported timer. `uart`'s `BufferedUart` is what
`consortium-ipc-transport-uart`'s chip features bind to.

## Chip selection

Select exactly one of `mimx93`, `mimx95`, or `mimx952`. The feature selects the
HAL singleton map and forwards the chip to the PAC and `consortium-core`.
Core uses it to select the MU register windows.

| Chip      | MU instances | Status                              |
| --------- | ------------ | ----------------------------------- |
| `mimx93`  | 2            | Hardware-validated                  |
| `mimx95`  | 8            | Hardware-validated                  |
| `mimx952` | 8            | MU doorbell; not hardware-validated |

`mimx952` is a separate die from i.MX 95, not a variant: its WAKEUP-domain instances
(LPUART3–8, CAN2/3, LPI2C3–8, TPM3–6, LPIT2, MU7/8) sit at other addresses, and it has no
CAN4/5. It shares i.MX 95's System Manager clock model, eDMA request numbers, and
LPIT1 rate, so the drivers take the i.MX 95 paths there.

Default is `mimx95`. **A dependent selecting `mimx93` or `mimx952` must set
`default-features = false`** to avoid enabling two chips.

## MU doorbells

On the i.MX95 CM7, `bell::mu::<consortium_core::Secondary, 7, _>(p.MU7_MUB)`
consumes the MU7 side-B singleton and returns a core `MuDoorbell<Secondary, 7>`.
The constructor checks the window and instance against the singleton. On i.MX93
it also opens the window's LPCG gate before register access.

## Interrupts are the application's

The application owns the vector table. CAN, I2C, I3C, SPI and UART use typed bindings,
which define the vector and let the async constructor enable its line.

```rust,ignore
consortium_hal_imx9::bind_interrupts!(struct UartIrqs {
    LPUART2 => uart::BufferedInterruptHandler<peripherals::LPUART2>;
});
let hw = uart::HwConfig { clock_hz: clock_hz, device: None };
// SAFETY: These settings match the platform setup for this UART.
let uart = unsafe { uart::BufferedUart::new_raw(p.LPUART2, UartIrqs, hw, uart::Config::default(), rx_ring) }?;
```

Enable the `rt` feature so the `#[interrupt]` macro and the PAC vector table are
available to that code. The MU doorbell (`consortium_core::bell::mu`) follows the same
convention — `MU1_B`/`MU2_B` on the i.MX93 CM33, `MU5_A`/`MU7_B`/`MU8_B` on the i.MX95
CM7 — but those vectors, like the LPIT1 time-driver vector, are generated by
`consortium-cfg` into `consortium.gen.rs`; peripheral vectors owned by the application are bound in its firmware.

## Generated code

`src/peripherals/<chip>.rs` is generated by `scripts/pac/gen_peripherals.py` from the
same `consortium-data` chip dumps that feed `gen_interrupts.py`, and mounted by
`lib.rs` as the private `chip` module.

It declares the singletons (`consortium_hal::peripherals!`) and invokes each driver's
`impl_<driver>!` macro with that instance's base and NVIC line. **The generated file is
data only** — the driver module owns the macro and therefore the logic. Re-run the
generator after changing a chip dump; do not hand-edit.

One wrinkle: i.MX9 eDMA channels have no chip-dump entry, so the generator synthesizes
`<CONTROLLER>_CH<n>` singletons from the layout table in `dma.rs`. (STM32MP2 dumps list
channels directly, so its HAL needs no equivalent.)

## Testing

```bash
cargo clippy -p consortium-hal-imx9 --all-targets -- -D warnings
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
use consortium_hal_imx9::watchdog::{Config, HwConfig, Watchdog};

let p = consortium_hal_imx9::init();
let hw = HwConfig { timeout_ticks: u16::MAX };
// SAFETY: The default timeout matches the platform configuration.
let mut watchdog = unsafe { Watchdog::new_raw(p.WDOG3, hw) };
watchdog.start(Config { timeout_ticks: 32_000, ..Config::default() }).unwrap();
// Feed periodically after checking that the application is healthy.
watchdog.feed();
```

Timeout values are clock ticks, not milliseconds; select them using the actual
watchdog clock. Window mode and early-warning interrupts are disabled. Dropping
an active watchdog does not stop it. A synchronization error leaves the handle
available, since hardware may already be running and still require feeding.
Synchronization waits use a bounded status-read budget, not an Embassy timer.

The driver supports both 16-bit and 32-bit command modes during takeover and
masks interrupts around unlock/program/refresh sequences. Supply a critical-section
implementation that masks local interrupts. A watchdog locked by a previous owner
rejects reconfiguration with `Error::Locked` but can still be fed.

Register sequencing follows [NXP's RTWDOG driver](https://github.com/nxp-mcuxpresso/mcux-sdk/blob/main/drivers/rtwdog/fsl_rtwdog.c).
