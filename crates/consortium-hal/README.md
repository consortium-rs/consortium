# consortium-hal

Shared HAL vocabulary for Consortium chip support crates: the peripheral singleton
machinery, interrupt lines and bindings, bus seams, and a handful of narrow traits.

`no_std`, no hardware access of its own, and no architecture dependency. It is part of
Consortium's contract kernel (see the development notes' Architecture page): the chip
HALs implement its interfaces, and other layers consume them.

## Scope

This crate is deliberately small. It holds only what the chip HALs
([`consortium-hal-imx9`](../consortium-hal-imx9),
[`consortium-hal-stm32mp2`](../consortium-hal-stm32mp2)) and their generated code
need to **agree** on.

Every register layout, clock tree, and driver lives in a chip HAL, because that is
where the differences are — and a shared trait that tried to abstract an i.MX 9 clock
tree and an STM32MP2 one behind one interface would either leak the difference or
lie about it. So this crate abstracts the _shape_ of a chip HAL, not the chip.

## Peripherals are owned, not addressed

The load-bearing idea: a driver takes ownership of a peripheral, not an address.

`peripherals!` declares a chip's zero-sized singleton markers and the `Peripherals`
struct that hands them out **once**. Each driver constructor consumes the one it
drives:

```rust,ignore
let p = consortium_hal_imx9::init();
use consortium_hal_imx9::{gpio, i2c};
let hw = i2c::HwConfig { clock_hz: 24_000_000, frequency: 100_000 };
// SAFETY: These rates match the I2C instance's platform setup.
let i2c = unsafe { i2c::I2c::new_blocking_raw(p.LPI2C1, hw, i2c::Config::default()) }?;
let heartbeat = gpio::Output::new(unsafe { gpio::assign(
    p.GPIO_IO00, gpio::Polarity::ActiveHigh, gpio::Initial::Inactive, &[],
) }?);
```

A safe driver constructor takes an `Assigned` singleton with its hardware settings.
Raw constructors pair a bare singleton with the platform configuration under an
explicit safety contract.

`peripherals::<NAME>::steal()` is the escape hatch for bring-up outside `init()` (a
second-stage loader, a test harness). It carries the exclusivity obligation the safe
path discharges.

Per-instance driver state hangs off the marker rather than a named `static`, so an
application binds an interrupt as
`LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>` in `bind_interrupts!` instead of
naming a global (see `interrupt`).

### Two deliberate divergences from Embassy

`peripherals!` is `embassy_hal_internal::peripherals!` minus two things, and both
removals are load-bearing:

| Removed                                  | Why                                                                                                                                                                                                                                                                                      |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Per-type `defmt::Format` derive          | Consortium chips have hundreds of peripherals, and the derive emits a `.defmt.*` link section per type. On a `defmt`-enabled host build that overruns the Mach-O section limit and the HAL stops compiling on macOS. The markers are zero-sized and never formatted, so nothing is lost. |
| `#[unsafe(no_mangle)]` on the once-guard | Two chip HALs can land in one binary — the `consortium-cfg` UI tests link both — and an unmangled guard symbol would collide.                                                                                                                                                            |

## Traits

| Trait             | Answers                                             |
| ----------------- | --------------------------------------------------- |
| `Peripheral`      | What is this instance called in generated metadata? |
| `ClockControl`    | Enable and reset the peripheral clock.              |
| `InterruptSource` | Which interrupt line does it raise?                 |
| `MonotonicTimer`  | Read ticks and program the next alarm.              |

`MonotonicTimer` is what a chip HAL's Embassy time driver is built on (STM32MP2 TIM2,
i.MX9 LPIT1). `consortium-cfg` emits its bring-up into the generated `init()` when
the core has a supported timer.

## Interrupt controllers

The kernel names lines (`line::Line`, `line::Irq`) and binds them to handlers
(`interrupt::typelevel`), but drives no controller. Each type-level line carries
`type Controller: interrupt::InterruptController`, and each chip HAL provides that
controller as `interrupt::Controller`: on Cortex-M, the chip HAL's `nvic` module, which
also offers masking, pending and priority for lines known only as runtime numbers. A
RISC-V HAL would provide its PLIC or CLIC in the same place.

## Bus seams

`bus` holds what a device handle or a wired transport needs from a bus driver. `bus::can`
is the frame-link seam (`CanFrame`, `CanTx`, `CanRx`) that `consortium-ipc-transport-fdcan`
takes: each chip HAL implements it on its own async CAN halves, so they reach the
transport with no adapter.

## `Peri` and `PeripheralType`

Both are re-exported from `embassy_hal_internal`, so chip HALs and their dependents —
the PMI backends, generated code — can name a singleton handle without
taking an Embassy dependency of their own.

## Implementing a chip HAL

1. Depend on this crate and on your generated PAC (with `default-features = false`, so
   the PAC's default chip is not pulled in alongside yours).
2. Invoke `consortium_hal::peripherals!` with the chip's singletons. Don't hand-write
   this: `scripts/pac/gen_peripherals.py` emits it from the `consortium-data` chip
   dumps into `src/peripherals/<chip>.rs`, which `lib.rs` mounts as a private `chip`
   module.
3. Each driver module owns an `impl_<driver>!` macro that the generated file invokes
   with an instance's base and NVIC line. **The generated file stays data only** — the
   driver keeps the logic. Re-run the generator rather than editing it after a chip
   dump changes.
4. Expose `init() -> Peripherals` that calls `Peripherals::take()` once.
5. Provide the CPU's interrupt controller as `interrupt::Controller` (an
   `InterruptController` implementation), which `typelevel_interrupts!` names.
6. Implement this crate's seams on your drivers where other layers take them, such as
   `bus::can` on the async CAN halves.
7. Keep chip-specific detail in the chip HAL; add to this crate only what two chip
   HALs must agree on.

## License

Apache-2.0. See [LICENSE](../../LICENSE).
