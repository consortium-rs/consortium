# Pin Assignment (Step 4 Design Note)

**Date:** 2026-11-05
**Status:** Decided on 2026-11-30: [option A](#decision-option-a); GPIO ownership granularity on 2026-12-03 ([below](#ownership-granularity)). Not implemented yet; see [Order](#order).
**Builds on:** the signal databases (`crates/consortium-data/database/signal/`), their
schema checks (`scripts/pac/test_output.py`), and manifest pin validation
(`consortium_cfg::Session`). These were steps 1–3 of the pin-data work.
**Roadmap items:** [P2.4 Typed pins and P2.5 Typed DMA requests](embassy-gap-roadmap.md#phase-2--metadata-and-code-generation).

## Where things stand

Steps 1–3 made pin and DMA data generated, checked, and enforced at the manifest:

- `just pac-regen` writes one `database/signal/<family>.json` per die family
  (`stm32mp21/23/25`, `mimx93/95/952`) with one schema for both vendors. A pad carries
  signals, and each signal carries a `mux`: an ST AF number, `additional`, `analog`, or an
  NXP IOMUXC tuple (mux register and mode, optional input-select register and daisy, and
  the pad-config register). ST pads also list the packages that bond them out. Each DMA
  request line is a (controller, request number) pair.
- `consortium_data::signal` embeds those files and resolves them from `[profile] chip`.
- `Session` checks each `[peripheral.<name>] pin.<signal> = "<pad>"`. The pad must carry
  `<NAME>_<SIGNAL>`, be bonded out in the package the part number implies, and be
  assigned once. This applies to **every owner**: an `ap` peripheral is checked exactly
  like a `cm33`/`cm7` one.

That last point is the property this note wants to keep. Today a pin is assigned in one
place, in one vocabulary (the vendor's signal and pad names), and validated one way,
whoever drives the peripheral. Step 4 decides what the assignment then _does_. The risk
is that it does something different, and is written somewhere different, depending on
the owner.

## Goal: one pin model, whoever owns the peripheral

The goal is for pin assignment to look the same to the user for every owner and every
chip:

1. **One place.** Pins are declared in `Consortium.toml` under the peripheral they serve.
   No second declaration in firmware source, a hand-written DTS fragment, or an SM config.
2. **One vocabulary.** Vendor signal names as keys and vendor pad names as values, as
   validation already requires.
3. **One validation.** The checks above, plus ownership conflicts: a pad given to an `ap`
   peripheral and to a `cm33` one is an error.
4. **Lowering differs; the contract does not.** Each owner gets the pads configured by
   whatever actually configures them on that chip. The user does not pick the mechanism.

## Who configures a pad today

The mechanism is decided by the chip and the owner, not by Consortium:

| Chip     | A-core (Linux) peripheral                                         | Controller-core peripheral                                                                                                                                                                                     |
| -------- | ----------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| STM32MP2 | Linux `&pinctrl` (`stm32-pinfunc.h`, `STM32_PINMUX(port, n, AF)`) | Either the M33 writes `GPIOx_MODER`/`AFR` itself, or Linux muxes on its behalf. RIF per-pin GPIO security decides who may (**to verify** against RM0457 and ST's BSP).                                         |
| i.MX 93  | Linux `fsl,imx93-iomuxc`                                          | The CM33 writes IOMUXC directly when TRDC lets it (**to verify**); otherwise Linux muxes.                                                                                                                      |
| i.MX 95  | Linux `scmi_iomuxc` (SCMI pinctrl protocol 0x19, via the SM)      | The System Manager owns IOMUXC. Its config gives pins to each logical machine (`PIN_<pad> OWNER` under `LM1 "M7"` in `imx-sm/configs/mx95evk.cfg`), and the M7 muxes them over SCMI or the SM does it at boot. |

So an Embassy-style "the driver writes the mux register" works on STM32MP2 and probably
on i.MX 93. It does not work as-is on i.MX 95, and it is never how the A-core side works.

## Decision: option A

**The manifest owns pins, and generated code and generated DTS apply them** (2026-11-30).

The deciding difference is who a firmware image is the whole of. On a single
microcontroller, which is the setting Embassy is built for, the firmware owns the entire
chip: every pad, clock and peripheral is its own, so the driver is the natural place to
mux a pin, and passing pad singletons to constructors costs nothing in coordination. In
an AMP system the controller core owns only a slice of the SoC. The pads it needs share
an IOMUXC or GPIO bank with Linux's. Who may write them is set by RIF (STM32MP2), TRDC
(i.MX 93) or the System Manager (i.MX 95, where the M7 cannot write IOMUXC at all), and
Linux's pin controller has to stay off them. A firmware driver that muxes its own pins
sees only its own slice, so it can neither keep Linux off those pads nor check that two
owners do not collide. The manifest is the one place that sees every owner, so it owns
the assignment, and each owner's pins are applied by whatever mechanism that chip and
owner actually require.

What follows from this:

- **Drivers keep `new(peri, …)`** and never take pins. There is no mux API for users to
  call.
- **Options B and C are rejected.** B duplicates the manifest in Rust and cannot work on
  i.MX 95. C's `new_with_pins` escape hatch is not offered: it would reintroduce a second
  place to assign a pin, outside validation. Firmware without a manifest (tests,
  `steal()` bring-up) can still call the HAL's internal apply path directly, at its own
  risk, as it does for other bring-up.
- **Pad singletons and per-driver pin traits are an implementation detail** of how
  generated `init()` applies a mux. They are not part of a driver's public constructor.
- **Lowering differs per owner, and the contract does not.** `ap` gets a DTS `pinctrl-0`
  group; STM32MP2 and i.MX 93 controller cores get register writes in generated
  `init()`; i.MX 95 gets an SM configuration fragment and/or SCMI pinctrl calls. Open
  questions 1–3 below settle which mechanism each chip uses. They no longer decide
  between options.
- **Pins chosen at runtime stay unsupported**, as they are today.

## Applying a pin: `assign_pins!`

Decided on 2026-11-30. Generated `init()` does **not** emit register writes itself. It
calls one macro that each chip HAL defines, with the same syntax on every chip, and the
HAL does the writes through its PAC. Generated code then stays free of MMIO addresses,
as it already is for doorbells and the time driver.

```rust
// Generated init(), STM32MP2 or i.MX 93 controller core: the core writes the mux itself.
let __p = ::consortium_hal_stm32mp2::init();
::consortium_hal_stm32mp2::assign_pins!(&__p.USART2, {
    TX: __p.PA2,
    RX: __p.PA3 => [PullUp],
});
let peripherals = Peripherals { USART2: __p.USART2 };
```

Each entry expands to one call of a generic function, which stays public for code that
prefers a function to a macro:

```rust
pub fn assign<T, S, P: PinFor<T, S>>(
    _owner: &Peri<'_, T>,      // the instance the pin serves; borrowed, not consumed
    pad: Peri<'static, P>,     // the pad; consumed
    config: &[PinConfig],      // consortium_pmi::PinConfig, the pad-config vocabulary
);
```

- **`PinFor<T, S>`** is generated by `gen_peripherals.py` from `database/signal`: one impl
  per (instance, signal, pad) row, carrying the mux as a constant (an AF number, or the
  IOMUXC mux mode, input-select register and daisy value). A pad that cannot carry the
  signal does not compile. That is a second check, built from the same data as manifest
  validation, and it also protects hand-written bring-up (tests, `steal()` paths).
- **The peripheral is borrowed (`&Peri`).** That ties the pins to a real instance
  without taking it, so the instance still moves into `Peripherals` afterwards.
- **The pad is consumed.** Pads become singletons in the HAL's `peripherals!` (today
  only GPIO _ports_ are). Assigning one pad twice is then a use-after-move error, which
  backs up the manifest's own duplicate check. Pads the manifest does not assign are
  what per-pad GPIO claims (open question 5) hand out.
- **Signal keys are the manifest's.** `pin.tx = "PA2"` becomes `TX: __p.PA2`, so
  lowering is a transliteration, and every peripheral uses one syntax instead of a
  per-driver signature. The macro is thin: it maps each key to a `signal::<KEY>` marker
  type and calls `assign`.
- **One `assign` per vendor.** STM32MP2 writes `MODER` (AF), `AFRL`/`AFRH`, `OTYPER`,
  `PUPDR` and `OSPEEDR`. i.MX 93 writes `SW_MUX_CTL_PAD_*`, the `SELECT_INPUT` daisy
  register and `SW_PAD_CTL_PAD_*`.
- **Pad config uses `consortium_pmi::PinConfig`** (`PullUp`, `OpenDrain`,
  `DriveStrength`, …). The manifest's pad-config fields (open question 4) can therefore
  map one-to-one, and the same values reach an SCMI backend unchanged.

**i.MX 95 / i.MX 952.** The M7 cannot write IOMUXC, so the same macro takes an applier:
`assign_pins!(via &mut pinctrl, &__p.LPUART3, { TX: __p.GPIO_IO14 })`. Here `pinctrl` is
the SCMI agent, and the HAL turns the same `PinFor` data into an SM pin identifier,
function and daisy/config settings. This needs two things that do not exist yet:

- a blocking form of `PinctrlProvider`, since generated MCU `init()` is synchronous and
  the trait is async only (`Client::blocking_call` is the primitive);
- the i.MX 95 SCMI binding (roadmap P6.1).

Open question 3 decides whether the call is needed at all.

**STM32MP2 RIF.** A pad that the RIF config does not give to CID2 ignores the writes
(RAZ/WI and an IAC event). The RIF check in
[STM32MP2 RCC and RIF](embassy-gap-roadmap.md#stm32mp2-rcc-and-rif) must therefore pass
before `assign` can be trusted.

## Options

The options as they were weighed. Option A was chosen; see [Decision](#decision-option-a).

Each option is judged against the goal: does the user get the same model for an `ap`
peripheral and a `cm7` one, on every chip?

### A. The manifest owns pins; generated code and generated DTS apply them

`consortium-cfg` lowers each validated assignment to its owner's mechanism:

- `ap`: a `pinctrl-0` group in the generated DTS (merge or overlay), using `STM32_PINMUX`
  or the i.MX `MX9x_PAD_*` macros built from the `mux` data.
- Controller core on STM32MP2 / i.MX 93: generated `init()` writes the AF or IOMUXC
  registers before handing out `Peripherals`, the same way it already brings up the NVIC
  and time driver.
- Controller core on i.MX 95: an SM configuration fragment (`PIN_<pad> OWNER` for the
  M7 LM), and/or SCMI pinctrl calls in generated `init()`.

Users never call a mux API. Drivers keep `new(peri, …)`. The HAL gains pad singletons
and `TxPin<T>`-style traits only as what generated code (and `steal()`-based bring-up)
uses to apply a mux. This is the most symmetric option: one declaration, every owner
lowered by codegen.

_Costs:_ DTS pinctrl rendering, SM config output, and an SCMI client in firmware — now
`consortium-pmi-scmi` (see [Platform Management](../pmi/index.md)), still without an
i.MX 95 binding.
Pins chosen at runtime are not supported (they are not today either).

### B. Embassy-style: drivers take pins

Constructors take pad singletons (`Uart::new(p.LPUART1, p.UART1_TXD, p.UART1_RXD, …)`),
type-checked by generated traits, and set the mux themselves.

This is familiar Rust ergonomics, with compile-time pin checking for firmware written by
hand. But it is **asymmetric**: firmware pins live in Rust while `ap` pins live in the
manifest, and the two are validated by different machinery (the type system against the
manifest checks). On i.MX 95 the driver cannot write IOMUXC at all. It also duplicates
the manifest: a pin declared in TOML and passed again in Rust can disagree.

### C. Both: manifest-driven by default, typed pins as an escape hatch

Option A, plus an opt-in `new_with_pins(…)` for firmware that does its own bring-up
(tests, `steal()` paths, chips or cores without a manifest). Generated code uses the same
traits, so there is one implementation of "apply this mux". The escape hatch is outside
the manifest's guarantees, and the docs must say so.

### D. Types only

Pad singletons and traits exist only as compile-time proof; nothing writes a mux and Linux
keeps doing everything. This is cheap, but it leaves controller-core pins to a hand-written
DTS. That breaks "one place".

## DMA requests are independent of this choice

`TxDma<T>`/`RxDma<T>`-style traits, generated from `dma` rows, and replacing the
hand-written `requests!` tables in both `dma.rs` files, are the same under every option.
Every hand-written entry already matches the generated data (i.MX 9 63 of 63 counting
i.MX 952; STM32MP2 138 of 138 since MP21 `LPTIM2_IC1` was settled). The STM32MP2 tables
lack USART/SPI/I2C/I3C/SAI, which the data now has. Landed first (2026-12-03): the tables are
gone, and the traits are generated from the rows.

## Open questions

Under option A these decide how each owner's pins are lowered, not whether the manifest
owns them.

1. ~~**STM32MP2 controller-core pins.**~~ Answered on 2026-11-30 from ST's CubeMX project
   for the STM32MP257F-DK (`references/stm32mp257f-dk`). OP-TEE gives each M33 pad to CID2
   through per-pin GPIO RIF (`RIF_IOPORT_PIN(n)`, e.g. PG9/PG10 for UART5). The M33 then
   writes `MODER`/`AFR` itself in its MSP code. Linux's DTS has no `pinctrl` for those
   pads, and the `m33_rproc` node carries none. So option A lowers an M33 pad to
   generated `init()` register writes, **plus** a CID2 assignment in the TF-A/OP-TEE RIF
   config, which Consortium emits through the [access-control IR](#access-control-ir).
2. **i.MX 93 IOMUXC from the CM33.** Is IOMUXC reachable under the default TRDC setup,
   and does Linux reclaim unclaimed pads the way `clk_disable_unused` closes LPCGs?
   _IOMUXC settled on hardware (2026-12-02):_ the CM33's write through the non-secure
   alias read back through both aliases, so i.MX 93 pads lower to generated `init()`
   register writes. Linux leaves unclaimed pads alone. GPIO needs one more step: every
   RGPIO pin resets non-secure (`PCNS` = all ones), and the secure CM33's accesses to a
   non-secure pin's data and direction bits are read-as-zero, write-ignored. The CM33
   may clear a pin's `PCNS` bit itself, after which it drives the pin. So a CM33-owned
   GPIO pin on i.MX 93 lowers to "clear its `PCNS` bit" in `init()`, with no TF-A change
   (roadmap [settled on hardware](embassy-gap-roadmap.md#settled-on-hardware-2026-12-02)).
   That holds only while the CM33 runs secure, which it does today. Under the planned
   non-secure user code (roadmap P6.3), the CM33's pins and Linux's are both
   non-secure, so a CM33-owned GPIO port is a TRDC grant per port instead.
3. **i.MX 95.** Does the SM mux an LM's pins at boot from the config, or must the M7 call
   SCMI pinctrl? _Emit vs check is decided (2026-11-30):_ Consortium **emits** the SM
   configuration through the [access-control IR](#access-control-ir). _Runtime muxing
   is settled from source (2026-12-01):_ NXP's MCUX SDK sets SM pins only over SCMI
   (`components/sm/pinctrl/sm_pinctrl.c`), so `assign_pins!(via …)` is the M7 path.
   The SM's SCMI pinctrl has **no functions or groups**: a pin is set with
   `PINCTRL_SETTINGS_CONFIGURE` (pin selector, pin id = mux register offset / 4) and
   NXP's OEM config types MUX (mode with SION), DAISY_ID (input register offset / 4),
   DAISY_CFG and CONFIG. `consortium_pmi::PinctrlProvider::set_function` therefore has
   nothing to name on this backend. The i.MX 95 applier uses `set_config` with
   `PinConfig::Vendor` entries for those types (numbers 192–195 per Linux's
   `nxp,imx95-scmi-pinctrl` binding; to confirm against `scmi_pinctrl.h`).
4. ~~**Pad config.**~~ Decided on 2026-11-30, [below](#pad-config).
5. ~~**GPIO pins.**~~ Decided on 2026-11-30: claimed per pin, [below](#gpio-pins).
6. ~~**Who wins on conflict with the board DTS.**~~ Decided on 2026-11-30: **it is an
   error.** Validation rejects a manifest pad that an enabled node in the base tree
   already uses (through its `pinctrl-*` groups), whatever that node's owner. Freeing the
   pad is done in the board DTS or by disabling that node, not by the manifest silently
   winning.

### Access-control IR

Decided on 2026-11-30. Pins, peripherals, DMA channels, doorbell lines and memory windows
are only usable by a core if the platform's access control gives them to it: RIF on
STM32MP2, TRDC on i.MX 93, the System Manager's logical machines on i.MX 95 and 952.
Consortium will eventually have to **emit** that configuration, so it is designed for
emission now rather than for checking.

`consortium-cfg` lowers the validated manifest into one platform-neutral IR. It is a
list of resources (peripheral instance, pad, DMA channel, doorbell channel, memory
window), each with its owner core and access attributes (secure/non-secure, privileged,
shared or exclusive). Per-family backends then render that IR:

| Family                                    | Backend output                                                                                                                                                                                              |
| ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| STM32MP2                                  | TF-A/OP-TEE device-tree fragments: RIFSC `st,protreg`, per-pin GPIO RIF, RCC RIF resources, RISAF/RISAB memory regions, HPDMA and IPCC channel RIF, in the shape of the reference project's `*-mx-rif.dtsi` |
| i.MX 93                                   | Code in generated `init()` (pad muxing, clock gates)                                                                                                                                                        |
| i.MX 95, i.MX 952 (i.MX 94 and 937 later) | System Manager configuration (`imx-sm` `configs/*.cfg`): resources, pins and clocks owned by each logical machine                                                                                           |

The IR is also what a check against an existing board configuration would compare
against, so emission and checking share one model. The `ap`'s Linux DTS (`pinctrl`
groups, disabled nodes) stays its own existing backend.

### Pad config

Decided on 2026-11-30, modelled on Cargo dependencies, which accept both
`dep = "1.0"` and `dep = { version = "1.0", … }`. A pin value is either a pad name or a
table whose `pad` field is required:

```toml
[peripheral.i2c1]
owner = "cm33"
pin.scl = "PG13"                                             # shorthand
pin.sda = { pad = "PI1", pull = "up", open_drain = true }   # with pad config
```

The table's other fields follow `consortium_pmi::PinConfig`: `pull` (`"up"`, `"down"`,
`"none"`), `open_drain`, `drive`, `slew` and `schmitt`, with vendor-specific settings
under a `vendor` sub-table. `assign_pins!` and an SCMI backend therefore receive them
unchanged. Fields a family's pads cannot express are validation errors for that
family. `SION` and the daisy input select stay derived from the signal database.

### GPIO pins

Decided on 2026-11-30. GPIO is claimed **per pin**, because STM32MP2 RIF assigns GPIO
per pin, so a whole-port claim cannot be turned into access control or conflict
checks. One `[peripheral.gpio]` section lists every GPIO pin, and each pin carries
its own owner and mode:

```toml
[peripheral.gpio]
pin.PA5 = { owner = "cm33", mode = "output", initial = "low" }
pin.PG4 = { owner = "ap", mode = "input", pull = "up" }
pin.PF2 = { owner = "cm33", mode = "analog" }
```

- `mode` is `"input"`, `"output"` or `"analog"`. Pad-config fields (`pull`,
  `open_drain`, `drive`, …) are the same as above, and `initial` sets an output's level
  before the pin is handed out.
- A pad listed here conflicts with the same pad used by any `pin.<signal>`, and two GPIO
  entries cannot share a pad.
- Generated `Peripherals` hands each controller-core-owned pin out individually,
  already in its mode, instead of a whole port. The per-port `[peripheral.gpioN]`
  entries (`examples/melt-pot/imx95/Consortium.toml`,
  `Consortium.example.mimx952.toml`) migrate to this form.
- Each pin's owner feeds the access-control IR: per-pin RIF on STM32MP2; on i.MX 93
  the pin's RGPIO `PCNS` bit while the CM33 runs secure, and a per-port TRDC grant
  under roadmap P6.3; the System Manager's per-port GPIO grant on i.MX 95/952. An
  `ap`-owned pin needs no DTS change beyond the conflict rule.

#### Ownership granularity

Decided on 2026-12-03: **GPIO pins are owned per pin on STM32MP2 and per port on i.MX.
Signal pins are owned per pad on every family.** The manifest stays per pin
everywhere; what differs is what `Session` rejects.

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
| i.MX 93     | TRDC, per block             | Per pad, by convention (IOMUXC is one TRDC block) | Per pin by `PCNS` while the CM33 runs secure; per port under P6.3                           |
| i.MX 95/952 | SM, per resource            | Per pad, enforced by the SM (`PIN_<pad>`)         | Per port (SM GPIO grant); the M7 and Linux are both non-secure, so `PCNS` cannot split them |

Evidence that a per-port rule cannot apply to STM32MP2: ST's RIF configuration for the
STM32MP257F-DK mixes CID1 and CID2 within a port. Port H carries the LEDs (UM3359 §7.9):
PH4 and PH5 (red, green) are CID1 and PH6 (orange, the STM32Cube verdict LED) is CID2;
port G alternates between CID1 (PG2, PG4, PG8) and CID2 (PG5, PG9, PG10, PG13).

`Session` therefore checks:

- **STM32MP2:** every pin, signal or GPIO, lowers to a per-pin RIF entry. A signal pin
  takes its peripheral's owner and security; it has no owner of its own. Pins of one
  port may have different owners.
- **i.MX:** pins used _as GPIO_ are grouped by their GPIO-mode port (from the signal
  database, since a pad's name does not always say which port it belongs to), and a
  port with two owners is an error. That includes GPIO-backed pins outside
  `[peripheral.gpio]`: the GPIO doorbell, and any chip select, reset or interrupt line a
  driver drives through the GPIO controller. Signal pins keep their per-pad check and
  ignore the port's owner. A controller-owned port is removed from Linux entirely
  (roadmap P6.5), so none of its pins can be a Linux GPIO.

The per-port rule is applied on i.MX 93 even while the CM33 runs secure, so a manifest
stays valid when P6.3 lands.

For the STM32MP2 RIF renderer rather than Phase 2:

1. **Shared pins.** The DK table leaves some pins with no CID (PG3, PG6, PG7, PG12),
   which looks like CID filtering disabled, i.e. reachable by every core. The manifest
   has no spelling for a shared pin; until it does, such a pin is not expressible.
2. **Secure A-core pins.** PH4 is CID1 _and_ secure: the A35's secure world (OP-TEE or
   TF-A), not Linux. An `ap` pin under a `secure = true` peripheral would lower to that;
   a GPIO pin has no way to say it yet.
3. **Bank clocks.** Each GPIO bank's clock is one RCC resource (RCC index 90 for GPIOA
   to 101 for GPIOZ), however its pins are split. _Answered from ST's DK project
   (`references/stm32mp257f-dk/stm32mp257f-dk.ioc`):_ a bank with M33 pins shares its
   RCC resource between both CIDs (`GPIOA/C/F/G/H/I/J_CFGR Cid=1&2`), a bank with only
   Linux pins gives it to CID1 (`GPIOB/D/E/Z Cid=1`), and GPIOK has no CID. The M33's
   generated `MX_GPIO_Init` enables no bank clock (its "GPIO Ports Clock Enable" block
   is empty), so it relies on the A-core side having turned them on. The renderer
   therefore gives a bank's RCC resource the union of its pins' owners, and generated
   `init()` does not touch bank clocks. Whether `Cid=1&2` is a static CID list or
   semaphore sharing is still to read from the generated TF-A/OP-TEE tree.

The privileged bit follows the owner (CID1 pins privileged, CID2 pins unprivileged in
ST's table) and is derived, not exposed.

## Order

1. ~~DMA traits from `database/signal` in both HALs, replacing `requests!`
   (option-independent).~~ Done 2026-12-03.
2. Pad singletons and `PinFor<T, S>` impls, generated by `gen_peripherals.py` from the
   same rows, plus one `assign` per vendor and the `assign_pins!` macro over it (see
   [Applying a pin](#applying-a-pin-assign_pins)).
3. Lowering in `consortium-cfg`, one owner at a time behind the same validated assignment:
   `ap` → DTS pinctrl; STM32MP2/i.MX 93 controller cores → `assign_pins!` in generated
   `init()`; i.MX 95 → `assign_pins!(via …)` over SCMI and/or SM config checks.
4. Pad-config fields ([Pad config](#pad-config)) and the per-pin `[peripheral.gpio]`
   section ([GPIO pins](#gpio-pins)) in the manifest schema, plus the base-DTS
   conflict error.
5. The access-control IR and its backends ([Access-control IR](#access-control-ir)), one
   family at a time.
