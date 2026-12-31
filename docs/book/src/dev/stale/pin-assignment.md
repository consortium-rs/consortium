# Pin Assignment (Design Note)

> **Archived.** Completed implementation plan. See [current guidance](../../content/reference/support/pins.md).

**Date:** 2026-11-05, restructured 2026-12-05
**Status:** Decided. The manifest owns pins ([below](#decision-the-manifest-owns-pins));
GPIO ownership granularity settled on 2026-12-03; the manifest/runtime boundary,
`HwConfig` carried by `Assigned` singletons, named GPIO and the unified applier on
2026-12-05. The HAL APIs and pad
generator are implemented. See the [implementation plan](#implementation-plan)
for manifest lowering and board validation.
**History:** superseded designs and the options weighed are in the
[HAL changelog](../changelog/support.md) (Nov 30, Dec 1 and Dec 5 entries for SUP-A6).
**Builds on:** the signal databases (`crates/consortium-data/database/signal/`), their
schema checks (`scripts/pac/test_output.py`), and manifest pin validation
(`consortium_cfg::Session`). These were steps 1–3 of the pin-data work.
**Roadmap items:** [SUP-A6 and SUP-C0.3 Typed pins](references/embassy-gap.md#metadata-and-code-generation),
with SUP-A6's GPIO modes and SUP-D1 GPIO edge interrupts.

## Where things stand

Steps 1–3 made pin and DMA data generated, checked, and enforced at the manifest:

- `just pac-regen` writes one `database/signal/<family>.json` per die family
  (`stm32mp21/23/25`, `mimx93/95/952`) with one schema for both vendors. A pad carries
  signals, and each signal carries a `mux`: an ST AF number, `additional`, `analog`, or an
  NXP IOMUXC tuple (mux register and mode, optional input-select register and daisy, and
  the pad-config register). ST pads also list the packages that bond them out. Each DMA
  request line is a (controller, request number) pair.
- `consortium_data::signal` embeds those files and resolves them from `[profile] chip`.
- the resolver checks each `[peripheral.<name>] pin.<signal> = "<pad>"`. The pad must carry
  `<NAME>_<SIGNAL>`, be bonded out in the package the part number implies, and be
  assigned once. This applies to **every owner**: an `ap` peripheral is checked exactly
  like a `cm33`/`cm7` one.
- Typed DMA requests (SUP-A1), generated from the same rows, landed on 2026-12-03.

The HAL generator reads the signal data to emit pad singletons and routes.
`consortium-cfg` still has to lower this data into generated code and DTS `pinctrl`. i.MX sources carry no package data, so pads missing from
smaller packages (i.MX 95 VT's GPIO_IO35–37) pass validation.

## Goal: one pin model, whoever owns the peripheral

1. **One place.** Pins are declared in `Consortium.toml`. No second declaration in
   firmware source, a hand-written DTS fragment, or an SM config.
2. **One vocabulary.** Vendor signal names as keys, vendor pad names as values, and
   Linux's generic pin-configuration names for pad settings.
3. **One validation.** The checks above, plus ownership conflicts: a pad given to an `ap`
   peripheral and to a `cm33` one is an error.
4. **Lowering differs; the contract does not.** Each owner gets its pads configured by
   whatever configures them on that chip. The user does not pick the mechanism.

## Decision: the manifest owns pins

**The manifest owns pins, and generated code and generated DTS apply them** (option A,
2026-11-30).

The deciding difference is who a firmware image is the whole of. On a single
microcontroller, which is the setting Embassy is built for, the firmware owns the entire
chip: every pad, clock and peripheral is its own, so the driver is the natural place to
mux a pin. In an AMP system the controller core owns only a slice of the SoC. The pads it
needs share an IOMUXC or GPIO bank with Linux's. Who may write them is set by RIF
(STM32MP2), TRDC (i.MX 93) or the System Manager (i.MX 95, where the M7 cannot write
IOMUXC at all), and Linux's pin controller has to stay off them. A firmware driver that
muxes its own pins sees only its own slice, so it can neither keep Linux off those pads
nor check that two owners do not collide. The manifest is the one place that sees every
owner, so it owns the assignment.

What follows from this:

- **Drivers keep `new(peri, …)`** and never take signal pins. There is no mux API for
  users to call. Firmware without a manifest (tests, `steal()` bring-up) can call the
  HAL's apply path directly, at its own risk.
- **Pad singletons and per-driver pin traits are an implementation detail** of how pads
  are applied, not part of a driver's public constructor. GPIO is the exception users
  see: they build GPIO drivers from named pins ([GPIO pins](#gpio-pins)).
- **Lowering differs per owner.** `ap` gets DTS; controller cores get
  [`assign_pins!`](#applying-a-pin-assign_pins) in generated code, which reaches the pads
  however that chip allows.
- **Pins chosen at runtime stay unsupported.**

## Manifest and runtime configuration

Decided on 2026-12-05. Consortium aims to give a Linux peripheral and a controller-core
peripheral the same experience, so the line between what the manifest says and what code
says follows Linux:

> **The manifest holds what Linux applies at probe time from the device tree.
> Whatever Linux userspace can change later (an ioctl, sysfs, `ip link`, libgpiod)
> belongs in the driver's runtime `Config`.**

A setting that DT provides but userspace can override, such as RS-485 timing or a
watchdog timeout, is a **boot default** in the manifest. The rule sorts every candidate
field into one of three places:

1. **Pad config**, on the pin: pulls, output type, speed. In Linux
   these are the `pinctrl-0` group, not the driver node, so they go on
   `pin.<signal> = { pad, … }` ([Pad config](#pad-config)) with one vocabulary for every
   driver. No driver grows its own `*_pull` or `gpio_speed` field.
2. **Peripheral properties**, on `[peripheral.<name>]`. Which keys are allowed depends
   on the block's kind, which the resolver takes from the chip database by instance name
   (no user-written `kind` field). The candidates so far:

   | Block    | Manifest fields                                                                | Linux DT                                                                                                                                        |
   | -------- | ------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- |
   | I2C      | `frequency`; possibly SCL rise/fall times                                      | `clock-frequency`, `i2c-scl-{rising,falling}-time-ns`                                                                                           |
   | I3C      | `frequency` (I3C SCL), `i2c_frequency` (SCL for legacy I2C devices on the bus) | `i3c-scl-hz`, `i2c-scl-hz`                                                                                                                      |
   | UART     | `swap_rx_tx` (STM32MP2 only); RS-485 DE timing as a boot default               | `rx-tx-swap`, `rs485-rts-delay`                                                                                                                 |
   | Watchdog | `timeout`, as a boot default                                                   | `timeout-sec`                                                                                                                                   |
   | ADC      | `clock`; named channels, like [GPIO](#gpio-pins)                               | `channel@N { label }`                                                                                                                           |
   | CAN      | none: the bitrate is set at runtime                                            | (`ip link`)                                                                                                                                     |
   | SPI      | none on the controller; per device, see [Bus devices](#bus-devices)            | mode, bit order, rate and CS polarity are child-device properties (`spi-cpol`, `spi-cpha`, `spi-lsb-first`, `spi-max-frequency`, `spi-cs-high`) |

   Checked against Linux's bindings (kernel tree of 2026-11-26):
   - **I3C** has no open-drain rate property. `i2c-scl-hz` is the SCL rate for legacy
     I2C devices on the bus, and Silvaco's master (`nxp,imx95-i3c`) derives its
     open-drain timing internally, so the open-drain rate is runtime `Config`. STM32MP2's
     I3C has no mainline binding; the manifest fields apply to controller cores alike.
   - **UART** inversion is in neither `st,stm32-uart` nor `fsl-lpuart` (`fsl_lpuart.c`
     uses `TXINV` only to send a break), so `invert_tx`/`invert_rx` are runtime
     `Config`. `rx-tx-swap` is allowed for `st,stm32h7-uart` (STM32MP2's) but not listed
     by `fsl-lpuart`, so the resolver rejects `swap_rx_tx` on i.MX.

   Settings of the devices on a bus belong to those devices ([Bus devices](#bus-devices)).

3. **Runtime config**: everything else, in the driver's `Config`, as today.

### `HwConfig` and `Assigned`

Each driver's configuration splits in two:

- **`HwConfig`** holds the manifest's peripheral properties for one instance (the I2C
  bus rate and kernel clock, the UART swap, the watchdog's boot timeout, …).
- **`Config`** is runtime and user-owned. `SetConfig` changes only this half.

The `HwConfig` is **intrinsic to the singleton** (decided on 2026-12-05). Generated
`Peripherals` does not hand out a bare `Peri` plus a separate constant; it hands out an
`Assigned` singleton that already carries its manifest values, so the constructor takes
no `HwConfig` argument:

```rust
// .gen.rs
pub struct Peripherals {
    pub LPI2C1: Assigned<'static, peripherals::LPI2C1>,   // the singleton + its HwConfig
    pub SPI1: Assigned<'static, peripherals::SPI1>,
    pub SPI1_IMU: spi::Device<'static>,                   // a bus device, below
    pub MY_OUTPUT: gpio::Assigned<'static, OutputMode>,   // a GPIO pin
}

// user code
let i2c = I2c::new(p.LPI2C1, Irqs, i2c::Config::default())?;
let bus = Spi::new(p.SPI1, Irqs, spi::Config::default())?;
```

- **One type in `consortium-hal`:** `Assigned<'d, T, H = <T as Instance>::Hw>`, a
  `Peri<'d, T>` together with its manifest values `H`. Each driver's `Instance` names its
  `Hw` (`i2c::HwConfig` for an I2C instance). GPIO uses an explicit hardware type:
  `gpio::Assigned<'d, M>` pairs an erased pad with `gpio::PinHw<M>` (mode, polarity,
  `initial`, and pad config). A bus device field, such as `spi::Device<'d>`, carries
  the device settings and its assigned GPIO or controller chip select.
- **Values cannot cross instances.** With a separate constant, nothing stopped
  `I2c::new(p.LPI2C1, Irqs, LPI2C2_HW, …)`; here LPI2C1's values reach only LPI2C1's
  driver. Users do not build an `Assigned`, just as Linux userspace cannot undo what
  probe applied from DT.
- **Generated code builds it** through `#[doc(hidden)] pub const unsafe fn
Assigned::new(peri, hw)`, whose obligation is that `hw` is what the manifest says
  and the platform was configured to match (pins applied, clock and grant in place).
  `.gen.rs` is compiled in the user's crate, so the constructor cannot be private; it
  writes the call as an `unsafe` block with a `SAFETY:` comment, as the workspace lint
  requires.
- **Controller clock rates.** STM32MP2 drivers that need the kernel rate read it
  through RCC. The i.MX drivers that take `clock_hz` use a resolved board rate or
  an explicit `expect`. When the chip map lacks a clock record, use
  `clock = { expect = 24_000_000, check = false }` on the peripheral to supply the
  nominal rate without a live check.
- **STM32MP2 FDCAN message RAM.** Generated assignments use three fixed,
  word-aligned slices of the shared 10 KiB CAN SRAM, indexed by FDCAN instance.
  The board's other users of CAN SRAM must respect those slices.
- **`reborrow()`** copies `H` (`H: Copy`) along with the borrow, so a driver can be
  dropped and rebuilt from the same field. The field is no longer zero-sized: a few
  bytes per peripheral.

**Constructors take `Assigned` by default; the raw singleton is `unsafe`.** Every
driver's safe constructors (`new`, `new_blocking`, GPIO's `Output::new`, …) take an
`Assigned`. Bring-up without a manifest (tests, `steal()` paths, a core with no
generated code) uses the raw form, which takes the bare `Peri` and an explicit
`HwConfig`:

```rust
// SAFETY: LPI2C1 is granted to this core, its pins are applied, and its kernel clock is
// 24 MHz.
let i2c = unsafe {
    I2c::new_raw(p.LPI2C1, Irqs, i2c::HwConfig { clock_hz: 24_000_000, frequency: 400_000 }, i2c::Config::default())
};
```

Safe constructors spell their argument `impl IntoAssigned<Assigned = Assigned<'d, T>>`,
a sealed trait only `Assigned` implements, so passing a bare `Peri` is a trait error
whose message says the constructor wants the generated field and names the `unsafe`
`*_raw` form, rather than a plain type mismatch (implemented on 2026-12-05).

`new_raw` and `new_blocking_raw` are `unsafe` with the same obligation as
`Assigned::new`, so `HwConfig` itself is an ordinary public struct: building one is
harmless, and the guarantee lives where it is paired with hardware.

Signal-pin pad config is manifest-owned too, but it is **not** part of any driver's `HwConfig`.
Drivers never take signal pins, and on i.MX 95 the M7 cannot write IOMUXC at all, so pad
config travels with its pad: through `assign_pins!` on controller cores and a DTS
`pinctrl` group for `ap`.

### Bus devices

Decided on 2026-12-05. A device on an SPI, I2C, I3C or UART bus is declared under its
bus, as Linux declares it as a child node of the controller:

```toml
[peripheral.spi1]
owner = "cm33"
pin.sck  = "PZ0"
pin.miso = "PZ1"
pin.mosi = "PZ2"

[peripheral.spi1.device.imu]
cs        = { pin = "PZ3" }     # or { hw = 0 }: the controller's own chip select
mode      = 3                   # spi-cpol + spi-cpha
bit_order = "msb"               # "lsb": spi-lsb-first
frequency = 8_000_000           # spi-max-frequency
cs_active = "low"               # "high": spi-cs-high

[peripheral.i2c2.device.eeprom]
address    = 0x50
compatible = "atmel,24c02"      # ap only: the Linux driver to bind
```

Each device has an **identity**, which is always in the manifest because it is a
resource the resolver checks for conflicts, and **settings**, which are in the manifest
because Linux reads them from the child node at probe time:

| Bus  | Identity (required)                                                | Settings                                                 | Linux DT                                                                    |
| ---- | ------------------------------------------------------------------ | -------------------------------------------------------- | --------------------------------------------------------------------------- |
| SPI  | `cs`: a pad (`cs-gpios`) or a controller chip-select index (`reg`) | `mode` (0–3), `bit_order`, `frequency`, `cs_active`      | `spi-cpol`, `spi-cpha`, `spi-lsb-first`, `spi-max-frequency`, `spi-cs-high` |
| I2C  | `address`, 7- or 10-bit (`reg`)                                    | none: the bus rate is the controller's                   | —                                                                           |
| I3C  | `static_address` and/or `pid`; optional `assigned_address`         | none                                                     | `reg = <static-addr pid-hi pid-lo>`, `assigned-address`                     |
| UART | none: at most one device per port                                  | `baud`, `max_baud` (not `speed`, which is the pad grade) | `current-speed`, `max-speed` (serdev)                                       |

- **`compatible`** names the Linux driver and is accepted only for `ap`. Linux's
  `spidev.c` refuses a bare `"spidev"`, so a raw SPI device on `ap` needs one of the
  compatibles `spidev.c` lists. Under `spidev`, userspace can change mode and rate per
  transfer, so there the settings are boot defaults.
- **Controller cores:** generated `.gen.rs` hands out one `Assigned` device field per
  device (`p.SPI1_IMU`), carrying its settings and its chip-select pad as an assigned
  output, already inactive. The user builds the device over the bus:

  ```rust
  let bus = spi::SharedBus::new(Spi::new(p.SPI1, Irqs, spi::Config::default())?);
  let imu = SpiDevice::new(&bus, p.SPI1_IMU);
  ```

  The device applies its settings before each transaction, so devices with different
  modes share one bus, as `embedded-hal-bus`'s `SpiDevice` does. An I2C or I3C device
  field carries its address the same way. On i.MX a GPIO chip-select transaction
  uses an unrouted native PCS internally, so the controller assignment reserves
  that index. The assignment also initializes the idle polarity of each native
  PCS before devices share the controller.

- **`ap`:** each device lowers to a child node (`imu@N`, `eeprom@50`) of the controller,
  with its identity in `reg` (or `cs-gpios`), its settings as the properties above, and
  `compatible`.
- **Validation:** `mode` is 0–3; a chip-select pad is a GPIO-backed pin, so it takes the
  per-port rule on i.MX and conflicts with any `[gpio]` entry or `pin.<signal>` on the
  same pad; a hardware chip-select index must exist on that controller; no two devices
  share a chip select, an I2C address, or an I3C address or PID on one bus; a UART has at
  most one device; `compatible` is `ap`-only.

### Timers by function

The single `timer` module is split by function, as Linux splits `st,stm32-timers` into
`pwm`, `timer` (trigger) and `counter` child nodes. A timer instance declares
`function = "pwm" | "capture" | "encoder" | "one-pulse" | …`, one function per
instance for now. The time driver's instance (TIM2, LPIT1) is reserved, and validation
rejects a manifest entry for it.

## Pad config

Modelled on Cargo dependencies, which accept both `dep = "1.0"` and
`dep = { version = "1.0", … }`. A pin value is either a pad name or a table whose `pad`
field is required:

```toml
[peripheral.i2c1]
owner = "cm33"
pin.scl = "PG13"                                                                  # shorthand
pin.sda = { pad = "PI1", bias = "pull-up", drive = "open-drain", speed = "low" }  # with pad config
```

Field names follow Linux's generic pin configuration where the families agree, which is
what the `ap` lowering emits and what `PinConfig` already models. Edge rate and drive
strength are the exception:

| Field     | Values                                       | `PinConfig`                            | Linux pinconf                               |
| --------- | -------------------------------------------- | -------------------------------------- | ------------------------------------------- |
| `bias`    | `"pull-up"`, `"pull-down"`, `"disable"`      | `PullUp`/`PullDown`/`BiasDisable`      | `bias-*`                                    |
| `drive`   | `"push-pull"`, `"open-drain"`                | `PushPull`/`OpenDrain`                 | `drive-push-pull`/`drive-open-drain`        |
| `speed`   | `"low"`, `"medium"`, `"high"`, `"very-high"` | `SlewRate` (+ `DriveStrength` on i.MX) | `slew-rate` (STM32MP2); the pad word (i.MX) |
| `schmitt` | `true`/`false`                               | `InputSchmitt`                         | `input-schmitt-*`                           |
| `vendor`  | sub-table, e.g. i.MX `dse = 1..6`            | `Vendor` or `DriveStrength`            | —                                           |

**`speed` is one portable grade** (decided on 2026-12-05). STM32MP2 has a single
control, `OSPEEDR`, whose four speeds set edge rate and drive together, so the grade
maps one to one. i.MX pads have two independent fields, `DSE` (six drive strengths,
bits 6:1 of `SW_PAD_CTL`) and `FSEL1` (slew, bits 8:7), so each grade maps to a fixed
(`FSEL1`, `DSE`) pair, and a board that needs a particular strength (impedance
matching, EMI) overrides it with `vendor.dse`, which keeps the grade's slew. `vendor.dse`
is an error on STM32MP2.

The i.MX presets, from MCUX's field tables (`PERI_IOMUXC*.h`) and the pad words in
Linux's i.MX 93 and i.MX 95 board trees:

| `speed`     | i.MX 93 `FSEL1`      | i.MX 95 `FSEL1` | i.MX 952 `FSEL1`     | `DSE` |
| ----------- | -------------------- | --------------- | -------------------- | ----- |
| `low`       | `0b00` slow          | `0b10` fast     | `0b10` slightly fast | X1    |
| `medium`    | `0b01` slightly slow | `0b10` fast     | `0b10` slightly fast | X2    |
| `high`      | `0b10` slightly fast | `0b10` fast     | `0b11` fast          | X4    |
| `very-high` | `0b11` fast          | `0b11` fast     | `0b11` fast          | X4    |

- i.MX 95 documents only fast slew (`0b00`/`0b01` reserved, `0b10` and `0b11` both
  fast) and i.MX 952 leaves `0b00`/`0b01` undescribed, so on those dies the grade
  mostly moves `DSE`.
- `high` on i.MX 93 is `FSEL1 = 0b10`, `DSE = X4`, the pad word Linux's boards use
  most (`0x31e` without its pull-up bit: 19 pads on the i.MX 93 EVK; on i.MX 95 the same
  word is `high` too, used by 35 pads on the 19x19 EVK).
- No grade reaches X5 or X6. i.MX 95 rates them for 1.8 V `NVCC` only, and the
  manifest does not know a pad group's supply voltage, so they are reachable only
  through `vendor.dse`, whose documentation carries that obligation. Linux's boards use
  X6 for SD clocks (`0x13fe`, `0x57e`).
- The table is derived from the headers, not from the reference manuals' pad
  electrical tables; read those before the board runs of SUP-C.

This is how a muxed pin, such as an I2C `sda`, gets its speed: on the pin, in the same
vocabulary GPIO uses. `assign_pins!` and an SCMI backend receive the
values unchanged. The `ap` lowering writes generic pinconf properties on STM32MP2; i.MX
`pinctrl` groups take one raw `SW_PAD_CTL` word per pad (the second cell of
`MX9x_PAD_*`), so the i.MX backend encodes the fields into that word. Fields a family's
pads cannot express are validation errors for that family. `SION` and the daisy input select stay derived from the signal
database.

## GPIO pins

GPIO is claimed **per pin**, because STM32MP2 RIF assigns GPIO per pin, so a whole-port
claim cannot be turned into access control or conflict checks. One top-level `[gpio]`
section lists every GPIO pin, keyed by pad. It is top-level because every
`[peripheral.<name>]` is one instance with one owner, while each GPIO pin has its own:

```toml
[gpio]
PB1 = { owner = "cm33", name = "my_output", mode = "output", active = "low", initial = "inactive", speed = "medium", bias = "disable", drive = "push-pull" }
PC1 = { owner = "ap", name = "emergency_stop", active = "low", bias = "pull-up", use.key = { code = "KEY_ESC", debounce = 20 } }
PD3 = { owner = "cm33", name = "door_open", mode = "input", interrupt = "both" }
PE4 = { owner = "cm33", name = "i_can_do_both", mode = "flex" }
PF2 = { owner = "cm33", mode = "analog" }
PG4 = { owner = "ap", name = "modem_reset" }
```

- **`name`** is optional but recommended. It becomes the generated identifier
  (`MY_OUTPUT`; an unnamed pin is called by its pad, `PF2`) and, for `ap`, the line's
  entry in `gpio-line-names`. Names are unique across the manifest. ADC and DAC channels
  are named the same way, under their instance.
- **`mode`** is `"input"`, `"output"`, `"flex"` or `"analog"`. **`active`** (`"high"`,
  the default, or `"low"`) sets polarity, and **`initial`** (`"active"`/`"inactive"`)
  sets an output's level, in active terms, before the pin is handed out. A
  controller GPIO with no mode is a flex pin that starts as an input, or an input if
  it sets `interrupt`.
- **Pad config** uses the [fields above](#pad-config).
- **`interrupt`** is `"rising"`, `"falling"` or `"both"`; absent means none. The HAL picks
  the mechanism (STM32MP2 EXTI, i.MX RGPIO's own interrupt logic), so neither the
  manifest nor generated code names EXTI. A pin with no `interrupt` claims no EXTI
  line. On STM32MP2, EXTI line _n_ serves one port's pin _n_ at a time, so two pins
  with the same number (PA1 and PC1) cannot both set `interrupt`; the resolver rejects it,
  and the line's owner joins the [access-control IR](#access-control-ir). The CM0+ uses
  EXTI2 and every other core EXTI1, so their lines do not collide. The edge is the
  hardware edge (SUP-D1): a controller pin waits only for edges it covers. `interrupt`
  is refused on a controller `"flex"` pin and on the CM0+, which has no typed binding.
- **`use`** names the pin's Linux consumer, as a table with exactly one key: the
  consumer kind, whose value holds that kind's settings. `use.key = { code, debounce }`
  (a Linux input event code, and ms) lowers an `ap` pin to a `gpio-keys` node; a later
  `use.led = { … }` lowers to `gpio-leds`. In Rust it is an externally tagged enum
  (`enum Use { Key(KeyUse), Led(LedUse) }`, field `#[serde(rename = "use")]` since
  `use` is a keyword), not a map, so each kind's settings are typed and two kinds on
  one pin cannot parse. `use` is `ap`-only. A key implies its interrupt, so `interrupt`
  must be absent.
- A pad listed here conflicts with the same pad used by any `pin.<signal>`, and two GPIO
  entries cannot share a pad.
- The per-port `[peripheral.gpioN]` entries (`examples/melt-pot/imx95/Consortium.toml`,
  `Consortium.example.mimx952.toml`) migrate to this form.

### Controller-core pins: users build the driver

Generated `Peripherals` hands each controller-core-owned pin out individually under its
name, already muxed to GPIO with its pad config applied, and the **user** builds the
driver, choosing when it is initialized:

```rust
let out = Output::new(p.MY_OUTPUT);          // mode = "output"
let both = Flex::new(p.I_CAN_DO_BOTH);       // mode = "flex"
let level = Input::new_blocking(p.SENSOR);   // mode = "input"
let door = Input::new(p.DOOR_OPEN, Irqs);    // mode = "input" with interrupt
```

- The field carries the manifest's mode, polarity, `initial` and pad config, so no
  constructor takes settings. Its type is `gpio::Assigned<'d, M>`, the GPIO form of
  [`Assigned`](#hwconfig-and-assigned), whose mode `M` is a type parameter, so a constructor that does
  not match the manifest's `mode` does not compile.
- `Input<'d, M>` follows the HAL's mode convention, as I2C, SPI and UART do: `new`
  exists only on `Input<'d, Async>`, which only a pin with `interrupt` can build, and
  takes its line from the generated `Irqs`. `new_blocking` builds `Input<'d, Blocking>`.
  No type names EXTI (unlike Embassy-stm32's `ExtiInput`). `Output` and `Flex` have no
  async form and keep `new`.
- **Polarity is a Consortium API:** GPIO handles offer `set_active`/`set_inactive`/
  `is_active`, which apply `active`, on controller cores and on the A-core alike. It is
  independent of `embedded-hal`, whose impls keep acting on the physical level
  (`set_high` drives the pad high whatever `active` says).

### `ap` pins lower to DT only

Generated AP `init()` does not request or configure the line. The AP may host several
endpoints (for example processes on a Zenoh or ROS graph), any of which may own the line,
so the generated AP module is not its consumer.

- Without `use`, an `ap` pin contributes its `gpio-line-names` entry, and `Session`
  rejects `mode`, `initial`, `interrupt` and pad config on it, since nothing would apply
  them.
- With `use`, the consumer node carries them: `active` becomes the phandle's
  `GPIO_ACTIVE_LOW` flag and pad config a `pinctrl` group on that node.

### Ownership granularity

Decided on 2026-12-03: **GPIO pins are owned per pin on STM32MP2 and per port on i.MX.
Signal pins are owned per pad on every family.** The manifest stays per pin everywhere;
what differs is what the resolver rejects.

The two families put access control in different places:

- **STM32MP2.** GPIOA–Z are _RIF-aware_ peripherals (RM0457, "IAC and RCC indexes for
  RIF-aware peripherals"): each bank holds its own per-pin secure, privileged and CID
  settings, rather than one RIFSC (RISUP) entry per instance as UART, I2C or SPI have.
  The alternate-function mux (`MODER`, `AFRL`/`AFRH`) is in the same bank. So a signal
  pin and a GPIO pin are the same thing to RIF, one pin's entry, and the core that owns
  it is the one that muxes it.
- **i.MX.** RGPIO is TrustZone-aware per pin (`PCNS`, `PCNP`) but has no domain ID. The
  domain firewall is TRDC (set by the System Manager on i.MX 95/952), whose granule is
  a whole GPIO instance. The mux is in IOMUXC, a separate block, so a pad muxed to a
  peripheral function does not involve the GPIO port at all.

| Family      | Peripheral instance         | Signal pin (mux)                                  | GPIO pin                                                                                    |
| ----------- | --------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| STM32MP2    | RIFSC (RISUP), per instance | Per pin, GPIO RIF                                 | Per pin, GPIO RIF                                                                           |
| i.MX 93     | TRDC, per block             | Per pad, by convention (IOMUXC is one TRDC block) | Per pin by `PCNS` while the CM33 runs secure; per port under SUP-C2                         |
| i.MX 95/952 | SM, per resource            | Per pad, enforced by the SM (`PIN_<pad>`)         | Per port (SM GPIO grant); the M7 and Linux are both non-secure, so `PCNS` cannot split them |

Evidence that a per-port rule cannot apply to STM32MP2: ST's RIF configuration for the
STM32MP257F-DK mixes CID1 and CID2 within a port. Port H carries the LEDs (UM3359 §7.9):
PH4 and PH5 (red, green) are CID1 and PH6 (orange, the STM32Cube verdict LED) is CID2;
port G alternates between CID1 (PG2, PG4, PG8) and CID2 (PG5, PG9, PG10, PG13).

The resolver therefore checks:

- **STM32MP2:** every pin, signal or GPIO, lowers to a per-pin RIF entry. A signal pin
  takes its peripheral's owner and security; it has no owner of its own. Pins of one
  port may have different owners.
- **i.MX:** pins used _as GPIO_ are grouped by their GPIO-mode port (from the signal
  database, since a pad's name does not always say which port it belongs to), and a
  port with two owners is an error. That includes GPIO-backed pins outside `[gpio]`:
  the GPIO doorbell, and any chip select, reset or interrupt line a driver drives
  through the GPIO controller. Signal pins keep their per-pad check and ignore the
  port's owner. A controller-owned port is removed from Linux entirely (roadmap SUP-C0.4),
  so none of its pins can be a Linux GPIO.

The per-port rule is applied on i.MX 93 even while the CM33 runs secure, so a manifest
stays valid when SUP-C2 lands. Each pin's owner feeds the access-control IR: per-pin RIF on
STM32MP2; on i.MX 93 the pin's RGPIO `PCNS` bit while the CM33 runs secure, and a
per-port TRDC grant under SUP-C2; the System Manager's per-port GPIO grant on i.MX 95/952.

For the STM32MP2 RIF renderer:

1. **Shared and secure pins are out of scope** (2026-12-05). ST's DK table has pins
   with no CID (PG3, PG6, PG7, PG12) and a CID1 secure pin (PH4, the A35's secure
   world); the manifest has no spelling for either, and none is planned.
2. **Bank clocks.** Each GPIO bank's clock is one RCC resource (RCC index 90 for GPIOA
   to 101 for GPIOZ), however its pins are split. ST's DK project
   (`references/stm32mp257f-dk/stm32mp257f-dk.ioc`) shares the RCC resource of a bank
   with M33 pins between both CIDs (`GPIOA/C/F/G/H/I/J_CFGR Cid=1&2`), gives a bank with
   only Linux pins to CID1 (`GPIOB/D/E/Z Cid=1`), and leaves GPIOK with no CID. The
   M33's generated `MX_GPIO_Init` enables no bank clock. The renderer therefore gives a
   bank's RCC resource the union of its pins' owners, and generated `init()` does not
   touch bank clocks. Whether `Cid=1&2` is a static CID list or semaphore sharing is
   still to read from the generated TF-A/OP-TEE tree.

The privileged bit follows the owner (CID1 pins privileged, CID2 pins unprivileged in
ST's table) and is derived, not exposed.

## Applying a pin: `assign_pins!`

Generated code does **not** emit register writes or SCMI calls itself. It calls one macro
that each chip HAL defines, with the **same syntax on every controller core**, and the
HAL reaches the pads however that chip allows. Generated code stays free of MMIO
addresses and of platform-management details, as it already is for doorbells and the
time driver.

```rust
// Generated init(), any controller core.
let __p = ::consortium_hal_stm32mp2::init();
::consortium_hal_stm32mp2::assign_pins!(&__p.USART2, {
    TX: __p.PA4,
    RX: __p.PA10 => [PinConfig::PullUp],
}).unwrap_or_else(|error| error.panic_for("peripheral.usart2"));
let peripherals = Peripherals { USART2: __p.USART2, /* … */ };
```

Each entry expands to one call of a generic function, which stays public for code that
prefers a function to a macro:

```rust
pub fn assign<T, S, P: PinFor<T, S>>(
    _owner: &Peri<'_, T>,      // the instance the pin serves; borrowed, not consumed
    pad: Peri<'static, P>,     // the pad; consumed
    config: &[PinConfig],      // the pad-config vocabulary
) -> Result<(), PadError>;
```

- **`PinFor<T, S>`** is generated by `gen_peripherals.py` from `database/signal`: one impl
  per (instance, signal, pad) row, carrying the mux as a constant (an AF number, or the
  IOMUXC mux mode, input-select register and daisy value, as offsets from the block base:
  the i.MX rows store the secure alias). A pad that cannot carry the signal does not
  compile: a second check, built from the same data as manifest validation.
- **The peripheral is borrowed (`&Peri`),** so the instance still moves into
  `Peripherals` afterwards.
- **The pad is consumed.** Pads become singletons in the HAL's `peripherals!` (today
  only GPIO _ports_ are). Assigning one pad twice is a use-after-move error. A GPIO pin
  is the pad singleton wrapped with its manifest settings and handed out by name.
- **Signal keys are the manifest's.** `pin.tx = "PA4"` becomes `TX: __p.PA4`, so
  lowering is a transliteration. The macro maps each key to a `signal::<KEY>` marker and
  calls `assign`. A failure carries the signal, pad identity and underlying error.
  Generated code can report a refusal as `peripheral.usart2.pin.tx: not granted`.
- **`PinConfig` moves to `consortium-hal`** (and `consortium-pmi` re-exports it), so the
  HAL depends on nothing above it.

### Appliers

`assign` hands each pad to a `PadApplier`, a small blocking trait in `consortium-hal`
(`apply(pad, mux, configs) -> Result<…>`):

| Chip                         | Applier                                                                                                                                                             |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| STM32MP2                     | Built in: writes `MODER` (AF), `AFRL`/`AFRH`, `OTYPER`, `PUPDR`, `OSPEEDR`                                                                                          |
| i.MX 93 (CM33 secure, today) | Built in: writes `SW_MUX_CTL_PAD_*`, `SELECT_INPUT` and `SW_PAD_CTL_PAD_*`, and clears a GPIO pin's `PCNS`. Under SUP-C2 the generated secure stage runs it instead |
| i.MX 95/952                  | Installed by generated `init()`: the SCMI agent, sending `PINCTRL_SETTINGS_CONFIGURE`                                                                               |

On i.MX 95/952 the planned generated `init()` builds the SCMI agent from the
chip-database record (the System Manager's MU lines and SMT window, roadmap SUP-B2).
It constructs MU5 through `consortium_hal_imx9::bell::mu` and installs the agent
before `assign_pins!`. The applier uses `Client::blocking_call` during synchronous
MCU initialization. The same installed agent later serves SUP-C0.1's clock requests.
See the [i.MX 95/952 plan](sup-c3-imx95.md).

- **Every `assign` returns a `Result`.** The register appliers never fail; the SCMI one
  can be denied or time out. Generated `init()` stays infallible and panics with the
  SCMI status: a pin the manifest assigned that the System Manager refuses is a
  configuration error.
- **No applier installed** (hand-written i.MX 95 bring-up that skipped it) is an error,
  never a silent no-op.
- **`assign_with(&mut applier, …)`** stays public as the test seam and for setups with no
  generated code.
- **After `init()`** a blocking SCMI call can take milliseconds, so the installed applier
  cannot sit behind a critical section. Generated `init()` takes the agent back once
  pins and clocks are applied and hands it on for runtime use.

### Per-family facts

- **STM32MP2.** OP-TEE gives each M33 pad to CID2 through per-pin GPIO RIF
  (`RIF_IOPORT_PIN(n)`, e.g. PG9/PG10 for UART5), and the M33 writes `MODER`/`AFR`
  itself. Linux's DTS has no `pinctrl` for those pads. A pad that the RIF config does not
  give to CID2 ignores the writes (RAZ/WI and an IAC event), so the
  [RIF renderer](#access-control-ir) must exist before controller-core lowering ships.
- **i.MX 93.** The CM33's IOMUXC write through the non-secure alias reads back through
  both aliases, and Linux leaves unclaimed pads alone (hardware, 2026-12-02). Every RGPIO
  pin resets non-secure (`PCNS` = all ones); the secure CM33's accesses to a non-secure
  pin's data and direction bits are read-as-zero, write-ignored, and the CM33 may clear
  the bit itself. That holds while the CM33 runs secure; under SUP-C2, a CM33-owned GPIO
  port is a TRDC grant per port instead.
- **i.MX 95/952.** NXP's MCUX SDK sets SM pins only over SCMI
  (`components/sm/pinctrl/sm_pinctrl.c`). The SM's SCMI pinctrl has **no functions or
  groups**: a pin is set with `PINCTRL_SETTINGS_CONFIGURE` (pin selector, pin id = mux
  register offset / 4) and NXP's OEM config types MUX (mode with SION), DAISY_ID (input
  register offset / 4), DAISY_CFG and CONFIG, sent as `PinConfig::Vendor` entries
  (192–195 per Linux's `nxp,imx95-scmi-pinctrl` binding; to confirm against
  `scmi_pinctrl.h`). Consortium also **emits** the SM configuration that gives the M7
  its pins, through the access-control IR.
- **Board DTS conflicts are errors.** Validation rejects a manifest pad that an enabled
  node in the base tree already uses (through its `pinctrl-*` groups), whatever that
  node's owner. Freeing it is done in the board DTS or by disabling that node.

## Access-control IR

Decided on 2026-11-30. Pins, peripherals, DMA channels, doorbell lines and memory windows
are only usable by a core if the platform's access control gives them to it: RIF on
STM32MP2, TRDC on i.MX 93, the System Manager's logical machines on i.MX 95 and 952.
Consortium will eventually have to **emit** that configuration, so it is designed for
emission now rather than for checking.

`consortium-cfg` lowers the validated manifest into one platform-neutral IR. It is a
list of resources (peripheral instance, pad, GPIO pin, EXTI line, DMA channel, doorbell
channel, memory window), each with its owner core and access attributes
(secure/non-secure, privileged, shared or exclusive). Per-family backends then render
that IR:

| Family                                    | Backend output                                                                                                                                                                                              |
| ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| STM32MP2                                  | TF-A/OP-TEE device-tree fragments: RIFSC `st,protreg`, per-pin GPIO RIF, RCC RIF resources, RISAF/RISAB memory regions, HPDMA and IPCC channel RIF, in the shape of the reference project's `*-mx-rif.dtsi` |
| i.MX 93                                   | Ops in the generated secure stage (pad muxing, clock gates, `NSE`/`PCNS`)                                                                                                                                   |
| i.MX 95, i.MX 952 (i.MX 94 and 937 later) | System Manager configuration (`imx-sm` `configs/*.cfg`): resources, pins and clocks owned by each logical machine                                                                                           |

Until [SUP-D](../toolchain/tch-a-yocto-integration.md) the STM32MP2 and
i.MX 95/952 outputs are snippets with a report, not complete files: the entries the
board's `*-rif.dtsi` or `.cfg` must contain, which the user adds to their own file. A
RIF firewall keeps its setup in one list property and the SM configuration is one file
per board, so neither can take an include. SUP-D generates the complete files as the
board's file plus the manifest's edits.

The IR is also what a check against an existing board configuration would compare
against, so emission and checking share one model. The `ap`'s Linux DTS (`pinctrl`
groups, `gpio-line-names`, consumer nodes, disabled nodes) stays its own backend.

## Implementation plan

Step IDs are those of the [roadmap](../roadmap/index.md). Each
family's lowering lands once, in its final place, as that page requires.

### SUP-A6: HAL side, with GPIO modes

_Done on 2026-12-05 (PR #97); the physical board run of these items moves to `SUP-C`._

The HAL work is testable on the host. The STM32MP2 ADC clock is configured at the
platform level because it is shared between ADC instances. The i.MX ADC driver takes the
bus-clock selection through `HwConfig`. GPIO analog mode is available on STM32MP2,
where MODER can disable the digital path. The i.MX signal rows expose digital GPIO
routes. Board verification remains pending.

1. **Pad singletons and `PinFor`.** `gen_peripherals.py` adds one singleton per bonded
   pad to each chip's `peripherals!`, `signal::<KEY>` markers, and one `PinFor<T, S>`
   impl per signal row with the mux as block offsets. `just pac-test` checks every impl
   against its row; `tests/pin_trybuild.rs` in each HAL covers a pad that cannot carry
   the signal and a pad assigned twice.
2. **Vocabulary and appliers.** Move `PinConfig` to `consortium-hal` (re-exported by
   `consortium-pmi`), add `PadApplier`, `assign`/`assign_with` and each HAL's
   `assign_pins!`, and write the STM32MP2 and i.MX 93 register appliers. Fake-MMIO tests
   check each register sequence; a recording applier checks the macro's expansion.
3. **GPIO modes.** `Output`, `Flex`, `Input<'d, Blocking>` and analog over
   `gpio::Assigned<'d, M>`, which carries mode (as a type parameter), polarity, `initial` and pad config;
   logical writes on `Output` and `Flex`, and logical reads on the digital handles. The whole-port
   `Gpio::new(p.GPIO2).pin(0)` API goes away. Trybuild covers a constructor that does not
   match the mode.
4. **`HwConfig` and `Assigned`.** Add `Assigned<'d, T, H>` to `consortium-hal` with
   `Instance::Hw` per driver, make every safe constructor take it, and move the bare-`Peri`
   forms to `unsafe` `new_raw`/`new_blocking_raw` taking an explicit `HwConfig`; I2C first,
   as the reference driver, then I3C, UART, ADC and the watchdog. Re-express
   `gpio::Assigned` as `Assigned` with `gpio::PinHw<M>`. Add device settings types and a
   bus-sharing `SpiDevice` (and the I2C/I3C device handles) over `spi::Device` and its
   kin. Trybuild covers passing a raw `Peri` to a safe constructor. This changes every constructor SUP-A4 just changed, which is accepted:
   there was no `HwConfig` decision then.

### SUP-B1.4: schema and validation

5. **Manifest schema** in `consortium-data`: the table form of `pin.<signal>` with
   the pad-config fields; per-kind peripheral properties, validated against
   the block kind from the chip database; `device.<name>` entries under SPI, I2C, I3C
   and UART instances; the top-level `[gpio]` section; `function` on timer instances.
6. **the resolver checks:** name uniqueness and identifier validity; pad-config fields per
   family; the EXTI line rule; the `ap`-only `use` and the
   fields an `ap` pin without `use` may not carry; per-port GPIO ownership on i.MX and
   per-pin on STM32MP2; the reserved time-driver timer; the bus-device rules
   ([Bus devices](#bus-devices)); the board-DTS conflict error.
   Diagnostic snapshots cover the rejection cases.
7. **The access-control IR** gains pads, GPIO pins (chip selects included) and EXTI lines.
8. **Migration:** the melt-pot and example manifests' `[peripheral.gpioN]` entries move to
   `[gpio]`.

SUP-B2 (the i.MX 95 binding) is the i.MX 95 applier's prerequisite.

### SUP-C0.3: lowering, one family at a time

9. **STM32MP2 (SUP-C1.5).** Shared codegen lands here, as the first family:
   - generated controller `init()`: `assign_pins!` per owned peripheral, named GPIO
     fields in `Peripherals`, `Assigned` peripheral fields replacing the
     `*_FREQUENCY`/`*_CLOCK_HZ` constants, and one `Assigned` device field per bus device;
   - the `ap` DTS backend: `pinctrl` groups with generic pinconf, `gpio-line-names`,
     `gpio-keys`/`gpio-leds` nodes, and bus-device child nodes;
   - the RIF renderer's per-pin GPIO and EXTI entries, together with SUP-C1.6.

   Snapshot tests under `crates/consortium-cfg/tests/`. **Board run on the DK:** an
   M33-owned UART on manifest pads, the orange LED (PH6) as a named active-low output,
   and a named input.

10. **i.MX 93 (SUP-C2).** The same `assign` runs as ops in the generated secure stage
    (SUP-C2), with `PCNS` and the per-port TRDC grant; the `ap` backend encodes pad config
    into the `MX93_PAD_*` word. **Board run:** a CM33-owned LPUART and GPIO pin through
    the stage.
11. **i.MX 95/952 (SUP-C3.2).** Generated `init()` installs the SCMI applier from SUP-B2's
    record; `assign_pins!` is unchanged. The SM `.cfg` emitter (SUP-C3.5) grants the M7 its
    pins. **Board run:** the first SCMI pin configuration, on pads the emitted
    configuration grants.

### SUP-D1: edges

12. **`Input<'d, Async>` with SUP-D1:** the STM32MP2 EXTI PAC block, RGPIO edges on i.MX,
    and generated `Irqs` entries for pins with `interrupt`; landed 2026-12-19 (see the
    [plan](sup-d1-gpio-edges.md)). **Board run** on each family: one edge per press, no
    re-entry.

The timer split by function lands with SUP-E1.6 timer parity; item 5 already accepts and
validates `function`.

## Follow-up

- **i.MX speed presets** are header-derived; confirm them against the reference
  manuals' pad electrical tables as tracked in [Support](../roadmap/archive/2026/support.md#sup-c-one-family-at-a-time).
