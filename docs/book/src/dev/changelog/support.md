# Support Changelog (`SUP`)

## Jan 2, 2027

- **SUP-C3.2.1.** _Started, best effort._ `consortium-pac-imx9` has a `mimx937` feature
  with its own interrupt table and its own layouts for CCM, eDMA5 and IOMUXC. Everything
  comes from MCUX headers, because NXP has published no reference manual. The PAC compiles
  for Cortex-M7 and has never run. IRQSTEER's numbering base is taken from i.MX 95 and 952.
  [Full list of inferred values](toolchain.md#tch-i21-imx-937).

## SUP-0

Changes since 2026-10-05. Re-verified on 2026-11-30. Since `SUP-0`, the HAL drivers themselves have barely
changed. The work landed in data, platform plumbing and new chips:

- **Signal databases** ([#58](https://github.com/consortium-rs/consortium/pull/58), [#59](https://github.com/consortium-rs/consortium/pull/59), [#60](https://github.com/consortium-rs/consortium/pull/60)): per-family pin, mux, package and DMA-request data
  (`database/signal/<family>.json`, `consortium_data::signal`), checked against CubeMX,
  plus manifest pin validation in `Session`. This is the data half of SUP-A6/SUP-A1; see
  those items.
- **Platform management** ([#66](https://github.com/consortium-rs/consortium/pull/66), [#69](https://github.com/consortium-rs/consortium/pull/69)): `consortium-pmi` provider traits and the
  `consortium-pmi-scmi` agent. This is the client half of SUP-B2; see that item.
- **Type-A doorbells** ([#40](https://github.com/consortium-rs/consortium/pull/40), [#41](https://github.com/consortium-rs/consortium/pull/41), [#42](https://github.com/consortium-rs/consortium/pull/42), [#65](https://github.com/consortium-rs/consortium/pull/65)): IPCC, MU and HSEM share one wait/ISR protocol in
  `consortium_core::bell`, with each block supplying only its register model.
- **i.MX 952** ([#63](https://github.com/consortium-rs/consortium/pull/63), [#64](https://github.com/consortium-rs/consortium/pull/64), [#77](https://github.com/consortium-rs/consortium/pull/77), [#82](https://github.com/consortium-rs/consortium/pull/82)): its own singleton map, interrupt table, eight
  layout-specific PAC blocks, signal database, and MU7/MU8 addresses. eDMA request
  numbers and LPIT1's rate follow i.MX 95. Not run on hardware.
- **STM32MP2 LPTIM write ordering** ([#62](https://github.com/consortium-rs/consortium/pull/62)): `CFGR`/`CFGR2`/`CCMR1` are written with
  `ENABLE` clear, and `ARR`/`RCR`/`CCRx`/`DIER` with it set, each waiting for its
  `*OK` flag (RM0457). On 2026-11-30 the interrupt handler stopped writing `DIER`
  itself: it latches and clears the flags, then masks its own NVIC line, which
  `wait_event` unmasks again. That removes a read-modify-write race with task-side
  `dier_modify` and the `DIEROK` spin inside the vector, while keeping one interrupt per
  wait, so a fast-recurring event cannot tail-chain the handler and starve the task. _Residue:_ the `DIEROK` wait is a fixed poll count (`SYNC_POLLS`)
  that gives up silently, not SUP-0.2's `Timeout`.
- **i.MX 95 LPIT1 rate** ([#73](https://github.com/consortium-rs/consortium/pull/73)): measured at 400/3 MHz on the FRDM-IMX95, not the
  24 MHz assumed before; `LPIT1_RATE` is now one constant for every family. It is still
  a reference-board constant rather than a register read (SUP-C0.2).
- Since 2026-11-30 the HAL table and the generated signal database agree
  on `LPTIM2_IC1 = 114` (patch `STM32CubeMP2/0002-mp21-hpdma-lptim2-ic1-request.diff`),
  so MP21 request numbers are unique like MP23/25's. The value is inferred from the
  numbering; confirm it against the RM0506 HPDMA request table before relying on MP21
  LPTIM2 capture DMA.

## SUP-A to SUP-G

### Nov 5, 2026

- **SUP-C0.3.** _Progress._ The pin and mux data is generated
  (`database/signal/<family>.json`, `consortium_data::signal`), and manifest pin
  assignments are validated for every owner.

### Nov 7, 2026

- **SUP-B2.** _Progress._ `consortium-pmi-scmi` is an SCMI agent (BASE, CLOCK,
  PINCTRL, POWER, RESET) over any `Region` and `Doorbell`, with `blocking_call` for
  synchronous bring-up, tested against a scripted platform. Still missing: the i.MX 95
  binding (the SM's MU lines and SMT window as a chip-database record), any caller in
  `hal-imx9` or `consortium-cfg`, and hardware validation. `clock.rs` stays inert on
  i.MX 95 and i.MX 952.

### Nov 30, 2026

- **SUP-C0.1.** _Decision for STM32MP2._ From RM0457 §21.7 (RCC RIF function) and ST's
  CubeMX reference project for the STM32MP257F-DK (`references/stm32mp257f-dk`, A35 trusted
  domain, M33 non-secure as CID2). See [STM32MP2 RCC and RIF](../stale/references/hal-decisions.md#stm32mp2-rcc-and-rif).
- **SUP-C0.2.** _Decision for STM32MP2._ Read the live registers, as ST's own M33 HAL
  does. Its UART driver works out the baud divisor through `HAL_RCCEx_GetPeriphCLKFreq`, which
  reads `RCC->XBARxCFGR[ch]` and the PLL registers, and `SystemCoreClockUpdate` does
  the same for the MCU clock, in production boot, from the non-secure M33, in a RIF
  configuration where those resources are CID1 and secure. The RM says a denied access
  is RAZ, so that firmware working implies reads of these registers are not filtered.
- **SUP-C0.3.** _Decision._ [Pin Assignment option A](../stale/pin-assignment.md#decision-the-manifest-owns-pins).
  The manifest owns pins, and constructors do **not** take them, unlike Embassy: in an
  AMP system the controller core owns only part of the SoC, so pins are applied by
  each owner's mechanism (DTS `pinctrl` for `ap`, generated `init()` on STM32MP2 and
  i.MX 93 controller cores, SM config or SCMI on i.MX 95). This item is therefore
  redefined: generate pad singletons and pin traits as the apply path used by
  generated `init()`, plus per-owner lowering in `consortium-cfg`, rather than
  Embassy's `pin_trait_impl!` on public constructors.
- **SUP-C0.3.** _Options weighed._ Before the decision, the pads were configured as
  follows: on STM32MP2 either the M33 wrote `MODER`/`AFR` itself or Linux muxed on its
  behalf; on i.MX 93 the CM33 wrote IOMUXC if TRDC allowed it; on i.MX 95 the System
  Manager owns IOMUXC. Three alternatives to option A were rejected:
  - **B, drivers take pins** (`Uart::new(p.LPUART1, p.UART1_TXD, …)`, Embassy-style):
    firmware pins would live in Rust and `ap` pins in the manifest, validated by
    different machinery, a pin could be declared twice and disagree, and on i.MX 95 the
    driver cannot write IOMUXC at all.
  - **C, option A plus a `new_with_pins` escape hatch:** a second place to assign a pin,
    outside validation.
  - **D, types only:** pad singletons as compile-time proof with nothing writing a mux,
    which leaves controller-core pins to a hand-written DTS and breaks "one place".
- **SUP-C0.3.** _Original GPIO and pad-config schema (superseded on Dec 5)._ GPIO was
  `[peripheral.gpio] pin.PA5 = { owner = "cm33", mode = "output", initial = "low" }`,
  with generated `init()` handing each pin out already built in its mode. Pad config
  used `pull = "up" | "down" | "none"`, `open_drain`, `drive` (strength), `slew` and
  `schmitt`.
- **SUP-C0.3.** _Original `assign_pins!` (superseded on Dec 5)._ `assign` returned `()` and
  took `consortium_pmi::PinConfig`; on i.MX 95 the macro took the SCMI agent explicitly,
  `assign_pins!(via &mut pinctrl, &__p.LPUART3, { TX: __p.GPIO_IO14 })`, and a blocking
  `PinctrlProvider` was to be added for it.
- **SUP-C0.3.** _Status._ Validation only. `consortium-data` needs `std`, so no HAL
  reads the data, and `consortium-cfg` lowers no pin into generated code or DTS
  `pinctrl`. i.MX sources carry no package data, so pads missing from smaller
  packages (i.MX 95 VT's GPIO_IO35–37) pass validation.
- **SUP-A1.** _Status._ Every hand-written entry matches the generated data: i.MX 9
  63 of 63 (counting i.MX 952) and STM32MP2 \\(73 + 65\\), once MP21 `LPTIM2_IC1` was
  settled (`SUP-0`). No test enforces the match, so the hand tables can drift until
  the traits replace them. This is the recommended next step, since it does not
  depend on the pin decision.

### Dec 1, 2026

- **SUP-C0.3.** _Generator note._ The i.MX `database/signal` rows store IOMUXC
  registers at the **secure** alias (i.MX 93: `0x543C_xxxx`), while the chip maps give
  `IOMUXC1` at the non-secure `0x443C_0000`. Generated pin data should carry offsets
  from the block base, not these absolute addresses.
- **SUP-A3.** _Scope._ Also fix the generator's lookup of paired eDMA lines (all
  i.MX 95 DMA4/DMA5 and i.MX 93 DMA4 channels currently get `None`, as does i.MX 93
  ADC1), and include the [IRQSTEER driver](../stale/references/hal-decisions.md#imx-95952-irqsteer) so steered i.MX 95/952
  sources get lines too.

### Dec 2, 2026

- **SUP-C0.2.** _Confirmed on hardware._ the M33 on an STM32MP257F-DK read
  `XBAR0CFGR` = `0x40` (PLL4, enabled) and `FINDIV0CFGR` = `0x42` \\((\div 3)\\), so
  `CK_ICN_HS_MCU` = \\(\dfrac{1200}{3} = 400\\) MHz, matching the TF-A `st,flexgen` entry; and
  channel 9 as `HSI_KER` \\((\div 1)\\) = 64 MHz (see
  [settled on hardware](../stale/references/hal-decisions.md#settled-on-hardware-2026-12-02)). Keep
  the manifest's `[peripheral] clock` as the override, and as a cross-check where the
  board is known.
  The kernel rate is the **board's**, not the chip's: the reference CubeMX config
  clocks TIM1/TIM2 at 200 MHz, while `timer_driver::bringup` hard-codes
  `TIM2_CLOCK_HZ = 64 MHz` for the boards validated so far. A live read removes that
  assumption.
- **SUP-C2.** _Route (confirmed on hardware)._ The secure stage sets DID2's `NSE` bits
  itself. TF-A gives TRDC's own registers to every domain as secure-privileged
  read-write (global policy 7) and locks neither the other policies nor the per-block
  words; the CM33's master assignment passes its TrustZone state through (`SA` = 2).
  The CM33 set and restored `NSE` for one block of its own record (see
  [TRDC from the CM33](../stale/references/hal-decisions.md#trdc-from-the-cm33)). So the access rules come from
  Consortium's secure stage, not a TF-A change, with one gap: TF-A rewrites `TRDC_W`
  (WAKEUPMIX: AIPS2/3, GPIO2–4) and `TRDC_N` (NICMIX: OCRAM) from its table when those
  domains power back up (`trdc_w_reinit`, `trdc_n_reinit`), so after a Linux suspend
  those grants revert to secure-only. `TRDC_A` (AONMIX: TCM, AIPS1 peripherals such as
  MU1, LPIT1, LPUART1/2, IOMUXC, CCM, and GPIO1) is never rewritten. Closing the gap
  needs either TF-A's table (emitted through the
  [access-control IR](../stale/pin-assignment.md#access-control-ir)) or user code's resources
  kept in AONMIX. <br />
  _Order inside the secure stage:_ mux pads and open clock gates (IOMUXC and CCM stay
  secure-only), set `NSE` for user code's TCM blocks, peripherals, GPIO ports and
  shared-memory blocks (a block with `NSE` set refuses secure accesses, so the stage
  finishes with each block first), program the SAU and `NVIC_ITNS`, load `MSP_NS` and
  `VTOR_NS`, then `BXNS`. The two images ship as one ELF, user code embedded in the
  secure stage's image, so remoteproc loads it as today.
- **SUP-C2.** _Prototype on hardware._ The melt-pot bring-up firmware ran its
  Embassy code non-secure behind a hand-written stage
  (`examples/melt-pot/imx93/mcu/src/secure.s`, see the
  [engineering log](../verification/log/dec-2-imx93-trustzone.md)). Three facts the table
  above did not predict: NXP's kernel boots the CM33 from the ELF's `.interrupts`
  section, the CM33's OCRAM accesses are checked in `TRDC_N` MBC3 `mem1` (Linux's
  in `mem0`), and a denied OCRAM access is dropped silently while a denied
  peripheral access is a precise BusFault.
  Design for the generated stage, its build integration and the CMSE direction:
  [Secure Stage (i.MX 93)](../stale/secure-stage.md).
  Until the generated stage lands the i.MX 93 firmware runs entirely secure.

### Dec 3, 2026

- **SUP-A2.** _Done, register versions deferred:_ `scripts/pac/annotate_chips.py`
  adds `irqs` (every NVIC line, with its signal) and `clock` (`rcc`/`lpcg`/`scmi`,
  with `shared`) to each chip-dump peripheral, `consortium_data::chipmap` exposes
  them, and the i.MX 93 HAL's hand-written LPCG table is now generated from them.
  An unaccounted interrupt line fails `pac-regen`; `pac-test` checks the i.MX 93
  offsets against Linux's `clk-imx93.c`. Facts it turned up, for the consumers:

  - **STM32MP21's RCC is not MP25's.** It gates ADC1/ADC2 separately, has
    `HASH1/2`, `RNG1/2`, `DCMIPSSI` and `OTG` gates and no `HSEM` one, and 20-odd
    registers (`IWDGxCFGR`, `CRYPxCFGR`, `HSICFGR`, …) sit at other offsets. The
    clock data reads each die's header. The PAC used to map every STM32MP2 die
    onto whichever family's IR was parsed last; it now mounts MP21's own `rcc`
    and `i3c` under `stm32mp21`, and `parse_stm32.py` writes an
    `_stm32mp21.yaml` for each of the 15 MP21 blocks whose layout differs from
    MP25's (BSEC, CRC, CRYP, DCMIPP, HASH, I3C, LTDC, PKA, PWR, RCC, RISAF,
    RNG, SAES, SYSCFG, TAMP). TIM2CFGR, which the time driver writes, sits at
    `0x704` on both dies, so nothing shipped was miswired.
  - **The STM32MP25 CM0+ reaches no RCC**, so its peripherals carry no gate;
    whoever owns them (the M33 or the A35) must clock them.
  - **i.MX 95/952 peripherals on bus roots have no clock of their own.** GPIO,
    LPIT, TPM1/3, WDOG, eDMA and MU run from `BUSAON`/`BUSWAKEUP` (and 952's
    I3C1/2 have only their `*SLOW` roots), so SUP-C0.1's "one SCMI call per owned
    clock" has nothing to request for them; whether `init()` should request the
    bus root is SUP-C0.1's call.
  - Lines the vendor comment ties to a subsystem rather than an instance
    (i.MX 93 "AONMIX TRDC", 952 "CAMERAMIX CSI1/CSI2") are left unowned rather
    than guessed. IRQSTEER-steered i.MX 95/952 sources are not NVIC lines and
    stay with SUP-A3.

- **SUP-A1.** _Status._ Done, and verified on all three boards
  ([Dec 3 log](../verification/log/dec-3-dma-irq.md)), which also found and fixed wrong STM32MP2
  PAC DMA channel offsets. As in Embassy, the traits are channel-side
  (`impl i2c::TxDma<I2C1> for <channel>`), declared by each driver module and
  implemented only in the generated `peripherals/<chip>.rs`. i.MX eDMA3 routing is
  fixed, so request _n_ is implemented for `DMA3_CH<n>` alone; eDMA4/eDMA5 and the
  STM32MP2 HPDMA route any request, so their impls are blanket over the controller's
  channels. Drivers with DMA paths are generic over their instance (`Pwm<TPM1>`,
  `I2c<I2C1>`) and take `&mut DmaChannel<D>` with `D: Dma<T, C>`-style bounds; a timer
  channel whose request depends on it is a marker type (`timer::Ch0`, `lptim::Ch1`).
  The hand tables, `TimerId`/`LptimId`, and `lptim::Error::DmaUnavailable` are gone:
  LPTIM5's missing capture request is a compile error. `just pac-test` checks every
  generated impl against its signal row; `tests/dma_trybuild.rs` in each HAL covers a
  wrong channel. Unmapped: STM32MP2 I2C `EVC` (no driver path uses it). i.MX 95/952
  have three eDMA5 instances and one request table, so every eDMA5 channel gets the
  impls; assumed from the single table, not checked in the reference manual.
- **SUP-A3.** _Status._ Implemented, one hardware question open
  ([Dec 3 log](../verification/log/dec-3-dma-irq.md#imx-95-interrupt-lines-and-irqsteer-p27)).
  Each driver's `Instance::IRQ` is now `const LINES: Lines`, a struct with one
  `Option<consortium_hal::line::Line>` per signal the block raises (FlexCAN `irq`/
  `error`, RGPIO `int0`/`int1`, eDMA `ch`/`error`, STM32MP2 TIM `irq`/`up`/`cc`/`brk`/
  `trg_com`, FDCAN `it0`/`it1`, …). A `Line` is `Nvic(n)` or
  `Steered { input, output, line }`. `gen_peripherals.py` fills every field from the
  chip dump's `irqs` records through per-binding signal tables and fails on a signal
  no table maps, and `just pac-test` checks each generated line against the dump.
  The paired `eDMA` lines resolve (i.MX 95 `EDMA5*2` channels are direct, lines 128–159),
  and `LPSPI9` on i.MX 952 is steered rather than the bogus NVIC 954. SUP-A5 generates
  `IRQSTEER` vectors for driver bindings. The time driver takes TIM2/LPIT1's direct
  line and generated Type-A doorbells require a direct line. On the FRDM-IMX95 the
  generated direct line of `EDMA5_2_CH2` fired, and forcing two inputs on each of the
  10 `IRQSTEER` outputs reached exactly that output's vector. The i.MX 93 `eDMA3` and
  STM32MP25 `HPDMA3` lines fired too. Steered source `_n*` is input \\(n - 234\\), not
  \\(n - 240\\): `MU7_A` (244), `MSGINTR1` (246) and `MSGINTR2` (247) asserted inputs 10, 12
  and 13. The generator and `consortium-data` use the measured rule; i.MX 952 is
  assumed to number alike.

### Dec 4, 2026

- **SUP-A4.** _Steps 1 and 2._ The `consortium-hal` interrupt machinery (`bind_interrupts!`,
  `mode`, host tests for the expansion; both HALs mount `pub mod interrupt` with
  `enable_line`/`disable_line`) and the generator (`typelevel_interrupts!` and the line
  types in `impl_*!`, all six maps regenerated, the `pac-test` cross-check).
- **SUP-A4.** _I2C._ Done in both HALs and in one commit with its step 4 share, since removing
  `i2c::on_interrupt` breaks the generated vectors. Its spurious-call audit passed: both
  handlers act only on flags that are enabled and asserted. `SetConfig` comes from
  `embassy-embedded-hal` 0.6.0, whose crates.io release still depends on
  `embassy-hal-internal` 0.4, so the lockfile carries both 0.4 and 0.5.

### Dec 5, 2026

- **SUP-A1.** _Progress._ Request numbers are generated into
  `database/signal/<family>.json`, and match all 42 hand-written i.MX 9 entries. The
  traits are not generated yet; see [Pin Assignment](../stale/pin-assignment.md#where-things-stand). <br />
- **SUP-A4.** _Status._ Implemented ([plan](../stale/sup-a4-typed-interrupts.md)), and passed on MP25
  and i.MX 93 ([Dec 5 log](../verification/log/dec-5-typed-interrupts.md)); the i.MX 95 `I2C` check
  waits for SUP-C, because the board's System Manager does not grant the M7 `LPI2C1`. Embassy's model is forked into `consortium-hal`, the
  generated maps declare one type per line, and every driver with an async path
  (`ADC`, `CAN`, `DMA`, `I2C`, `I3C`, `LPTIM`/`LPTMR`, `SPI`, `UART`) takes a binding and enables its
  own line, steered ones included. `GPIO` edges wait for SUP-D1.
- **SUP-A4.** _Status._ Implemented with SUP-A4; the reborrow round trip passed on MP25
  and i.MX 93 ([Dec 5 log](../verification/log/dec-5-typed-interrupts.md)). Every driver
  takes `Peri<'d, T>`, `Drop` disables the block and its line (split halves
  refcounted), and CAN and I3C also implement `SetConfig`.
- **SUP-A5.** _Progress._ Completed. Extend the generated Irqs binding to manifest-owned UART, `SPI`, `CAN`, `I3C`, `DMA`, low-power timers, and `ADC`. `UART` supports both plain and buffered receive modes.
  Emit one vector per shared CPU line and one error handler per `eDMA` controller. Generated `IRQSTEER` vectors read pending inputs once and dispatch their typed handlers.
  Set CPU priorities during generated bring-up. `Async` constructors enable their interrupt sources.
- **SUP-D3.** _Discovery:_ The MP2 time driver assumes TIM2 at 64 MHz, and on the DK
  Embassy time ran about 3× fast
  ([log](../verification/log/dec-5-typed-interrupts.md#stm32mp25-the-time-base-runs-about-3-fast)).
  The time driver should take its rate from this model.
- **SUP-A4.** _Status._ Implemented in both HALs: every driver with an async path takes
  a binding, every constructor takes `Peri<'d, T>`, and the melt-pot checks bind
  through `bind_interrupts!`. The hardware run passed on MP25 and i.MX 93: an async
  I2C driver from the generated `Irqs`, and a reborrow round trip with `set_config`
  ([Dec 5 log](../verification/log/dec-5-typed-interrupts.md)). On i.MX 95 the DMA check passed through `bind_interrupts!`,
  but the System Manager does not grant the M7 LPI2C1, so the I2C check moves to
  SUP-C3.6. A re-run without it passed the IRQSTEER check through `bind_interrupts!`.
- **SUP-C0.3.** _Decision._ The manifest holds what Linux applies at probe time from the
  device tree; whatever Linux userspace can change later goes in the driver's runtime
  `Config` ([Manifest and runtime configuration](../stale/pin-assignment.md#manifest-and-runtime-configuration)).
  Pad config (pulls, output type, slew, drive strength) goes on the pin, for muxed
  signals and GPIO alike, with Linux generic-pinconf names (`bias`, `drive`, `slew`, …);
  SPI mode, bit order and rate are child-device settings and stay runtime. Each driver's
  configuration splits into a generated, manifest-owned `HwConfig` and a user `Config`;
  pad config is not part of `HwConfig` and travels with `assign_pins!`. Timers split by
  function. GPIO pins are named (`gpio-line-names` on `ap`), `interrupt` defaults to none
  and claims no EXTI line, and `use = "key"` with `code`/`debounce` lowers an `ap` pin to
  `gpio-keys` ([GPIO pins](../stale/pin-assignment.md#gpio-pins)).
- **SUP-C0.3.** _Status._ The manifest schema is on hold until the
  open GPIO points ([GPIO pins](../stale/pin-assignment.md#gpio-pins)) settle; pad singletons, `PinFor` and
  `assign` do not wait for it.
- **SUP-C0.3.** _Decision._ GPIO polarity is a Consortium API (`set_active`/`set_inactive`/
  `is_active`) on controller cores and the A-core alike, independent of `embedded-hal`.
  An `ap` GPIO pin lowers to DT only (its `gpio-line-names` entry, or its `use` consumer
  node): generated AP `init()` does not touch the line, since the AP may host several
  endpoints that could own it ([GPIO pins](../stale/pin-assignment.md#gpio-pins)).
- **SUP-C0.3.** _Decision._ GPIO moves to a top-level `[gpio]` section. Generated
  `Peripherals` hands out each controller-core pin by name, and the user builds the
  driver (`Output::new(p.MY_OUTPUT)`, `Input`, `Flex`), which takes the manifest's
  settings from the field and fails to compile against a different `mode`
  ([GPIO pins](../stale/pin-assignment.md#gpio-pins)).
- **SUP-C0.3.** _Decision._ An input with an interrupt is `Input<'d, Async>`, built by
  `Input::new(p.PIN, Irqs)`, with `Input::new_blocking` for a plain input, following
  the HAL's mode convention; no type names EXTI. This settles the last open GPIO point,
  so the manifest schema is no longer on hold.
- **SUP-C0.3.** _Decision._ `assign_pins!` has one syntax on every controller core. It hands
  each pad to a `PadApplier` (`consortium-hal`): built-in register writes on STM32MP2
  and i.MX 93, and on i.MX 95/952 the SCMI agent, which generated `init()` builds and
  installs, since the HAL cannot depend on `consortium-pmi-scmi` without a cycle through
  `consortium-core`'s chip features. `PinConfig` moves to `consortium-hal`, and every
  `assign` returns a `Result` ([Appliers](../stale/pin-assignment.md#appliers)).
- **SUP-C0.3.** _Plan._ The design note now carries only the current design, with an
  [implementation plan](../stale/pin-assignment.md#implementation-plan) mapped to roadmap
  items SUP-A6, SUP-B1.4, SUP-C0.3 and SUP-D1; the entries above hold what it replaced.
- **SUP-C0.3.** _Decision._ The `HwConfig` constructor is both `unsafe` (the values must
  match the manifest) and `#[doc(hidden)]`. A GPIO pin's consumer is a typed table,
  `use.key = { code = "KEY_ESC", debounce = 20 }`, replacing the flat
  `use = "key", code = …, debounce = …` fields ([GPIO pins](../stale/pin-assignment.md#gpio-pins)).
- **SUP-C0.3.** _Decision._ Pad config's `slew` and `drive_strength` become one portable
  `speed = "low" | "medium" | "high" | "very-high"`: one to one onto STM32MP2's
  `OSPEEDR`, and a fixed (`FSEL1`, `DSE`) pair per grade on i.MX, where `vendor.dse`
  overrides the strength ([Pad config](../stale/pin-assignment.md#pad-config)).
- **SUP-C0.3.** _Checked._ Against Linux's bindings: I3C has no open-drain rate property
  (`i2c-scl-hz` is the legacy-I2C rate), so the manifest takes `frequency` and
  `i2c_frequency` and the open-drain rate is runtime; UART inversion is in neither
  `st,stm32-uart` nor `fsl-lpuart`, so it is runtime; `rx-tx-swap` exists only for
  STM32MP2. i.MX `speed` presets are proposed from MCUX's `FSEL1`/`DSE` tables and
  Linux's board pad words (i.MX 95 documents only fast slew; X5/X6 stay behind
  `vendor.dse`), pending the reference manuals
  ([Pad config](../stale/pin-assignment.md#pad-config)).
- **SUP-C0.3.** _Decision._ The named GPIO pin type is `gpio::Assigned<'d, M>`. Shared and
  secure STM32MP2 pins are out of scope.
- **SUP-C0.3.** _Decision._ Devices on SPI, I2C, I3C and UART buses are
  `[peripheral.<bus>.device.<name>]` entries. Their identity (SPI chip select, I2C
  address, I3C static address/PID, one device per UART) and their probe-time settings
  (SPI mode, bit order, rate, CS polarity; serdev `baud`/`max_baud`) are in the manifest, lowered to
  a child node on `ap` and to a device field plus device `HwConfig` in `.gen.rs` on
  controller cores ([Bus devices](../stale/pin-assignment.md#bus-devices)).
- **SUP-C0.3.** _Decision._ `HwConfig` is intrinsic to the singleton: generated
  `Peripherals` hands out `Assigned<'d, T, H = T::Hw>` (`consortium-hal`), a `Peri` with
  its manifest values, built only by generated code through
  `#[doc(hidden)] unsafe Assigned::new`. Safe constructors take `Assigned`; the bare
  `Peri` forms become `unsafe` `new_raw`/`new_blocking_raw` with an explicit `HwConfig`,
  which is now an ordinary struct. This supersedes the earlier same-day decisions that
  generated code emits `*_HW` constants passed to the constructor and that
  `HwConfig`'s own constructor is `unsafe` and hidden
  ([`HwConfig` and `Assigned`](../stale/pin-assignment.md#hwconfig-and-assigned)).
- **SUP-C0.3.** _Diagnostics._ Custom compile errors (`#[diagnostic::on_unimplemented]`):
  a bare `Peri` passed to a safe constructor (through the sealed `IntoAssigned`), a DMA
  channel that cannot serve a request (i.MX eDMA3 routing; STM32MP2 requests a
  peripheral lacks), and a missing or mismatched `bind_interrupts!` entry. An async
  method on a `Blocking` driver keeps rustc's own message, since a method-level bound
  repeats the custom one three times per call; a reborrow escaping its scope is a
  borrow-check error, documented on `Assigned::reborrow` instead.
- **SUP-A.** _Complete_ (PR #97). With SUP-A6 landed, every step of the
  [roadmap](../roadmap/archive/2026/support.md#sup-a-typed-hal)'s `SUP-A` is done: SUP-A1 to SUP-A6. Typed
  pins stay open for their schema (SUP-B1.4) and lowering (SUP-C0.3). Carried to the
  `SUP-C` board runs: a physical run of the pins and GPIO modes, and the generated
  i.MX 95 IRQSTEER dispatch check. `SUP-B` is next.
- **SUP-A4.** _Driver pass._ SPI done 2026-12-05, in both HALs, as `Spi<'d, M>` (both erased; no DMA methods yet).
  Its spurious-call audit passed: both handlers act only on flags that are enabled and
  asserted. A frequency below the slowest divider is now
  `ConfigError::FrequencyOutOfRange`; it used to clamp and run faster than asked. A
  frequency above the fastest still runs at the fastest, which stays within the request.
  The i.MX 952 LPSPI9, steered through `IRQSTEER_11`, links with its binding. I3C and
  CAN done 2026-12-05, in both HALs, as `I3c<'d, M>` and `Can<'d, M>` (erased), with the
  FDCAN glue. Neither has a steered instance on any chip. Their spurious-call audits
  passed: the I3C handlers act only on enabled, asserted sources, and the CAN handlers
  do that and, like UART's, also return unless an async driver is live, since a disabled
  FlexCAN or an M_CAN left in `INIT` is not a register file worth reading. CAN keeps its
  line and half count in `State` because its halves split; the last half dropped
  disables the controller and the line. I3C's `clock_hz` moved out of `Config` into the
  constructor, and `set_timeout` became `Config::timeout`, as for SPI. A CAN bit rate
  the prescaler cannot reach is now `ConfigError::BitrateOutOfRange`; it used to clamp.
  The i.MX error and wakeup lines and the MP2 `it1` line stay unbound, because no
  handler services them. DMA, LPTIM/LPTMR and ADC done 2026-12-05; i.MX eDMA errors go
  to a controller-level handler, and a shared error source stays enabled until its last
  channel drops. The mode parameter then lost its default on every driver: `new` lives
  only on `Async` and `new_blocking` only on `Blocking`. GPIO, watchdog and timers (the
  `'d` only tier) done 2026-12-05; a dropped timer stops its counter, and MP2
  `Timer::free` needs an owned singleton. Step 3 is complete.
- **SUP-A4.** _Examples and docs._ melt-pot's `dma_check.rs` on all three boards binds through `bind_interrupts!`, and
  the i.MX 95 `irq_check.rs` binds its ten IRQSTEER output vectors the same way.
  AGENTS.md, both HAL `lib.rs` docs, the HAL index, the roadmap and the gap analysis
  describe the finished state.
- **SUP-A4.** _Hardware run_ ([log](../verification/log/dec-5-typed-interrupts.md)). MP25 and i.MX 93 passed: the DMA vectors
  bound through `bind_interrupts!` ran once each, and an async I2C driver built from the
  generated `Irqs` resolved a NACK probe through its interrupt. Its line was masked
  before construction and after each drop, and it did the same after a reborrow and
  `set_config` to 400 kHz. On i.MX 95 the DMA check passed, but the M7's first LPI2C1
  access was a BusFault: the RPMsg System Manager configuration does not grant it. That
  check moves to SUP-C3.6. A re-run without it passed the IRQSTEER check: all ten output
  vectors, bound through `bind_interrupts!`, ran once for their forced inputs.

### Dec 7, 2026

- **SUP-B2.** _Done_ (PR #100). The i.MX 95 System Manager binding: the chip database's
  `platform.scmi` record for i.MX 95 and i.MX 952, its reservation (`CFG0702`, which
  also compares the SMT buffers with firmware memory through the peripheral aliases),
  and the SCMI agent changes (SMT CRC32, vendor statuses, 32-bit window access, reply
  fence). On the FRDM-IMX95 BASE passed (`HIL S1`), and the M7 agent's clock, pin and
  peripheral rights matched `mx95frdmrpmsg` (`HIL S2`)
  ([Dec 7 log](../verification/log/dec-7-imx95-scmi.md)).
- **CI.** `just test hal host` runs each chip HAL's tests and trybuild suites once per
  chip feature; `host-tests.yml` runs it and `just test pmi host`. The i.MX 9 LPCG
  table test skips `impl_gpio_pin!`, which names a pad, not a block.
- **SUP-B.** _Complete_ (PR #100): SUP-B1's pipeline (SUP-B1.0–B1.5), SUP-B2 and the CI
  item (SUP-B3) of the [roadmap](../roadmap/archive/2026/support.md#sup-b-shared-seams). `SUP-C` is next.
- **SUP-C1.1.** The RCC clock reader: `hal-stm32mp2::rcc::Clocks` computes the PLL,
  flexgen crossbar and oscillator rates from the live registers, with formulas cited
  from RM0457 and RM0506, and `gen_peripherals.py` emits each instance's RCC `Gate`
  from the chip dump's `clock.rcc` record (PR #101).

### Dec 8, 2026

- **SUP-C1.0.** Firmware constructs MU, IPCC, and HSEM doorbells through the chip HALs.
  The HALs forward their chip feature to `consortium-core`, which provides the
  register models and Linux UIO constructor. Generated MCU code and the i.MX95
  SCMI example use the new constructors.

  Details:

  Each chip HAL depends on `consortium-core` and forwards
  its selected chip feature to core and its PAC. This removes the dependency edge
  that prevented the HAL from using PMI providers. Core's chip features select
  the doorbell register layouts and base tables.

  | Entry point                                               | Use                                                                                                                                 |
  | --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
  | `consortium_hal_imx9::bell::mu::<S, N, _>(p.MU7_MUB)`     | The singleton's `MuWindow` type binds the MU window. The constructor checks the instance number and opens its LPCG gate on i.MX 93. |
  | `consortium_hal_stm32mp2::bell::ipcc::<S, N, _>(p.IPCC1)` | The singleton's `IpccWindow` type identifies the IPCC instance. IPCC2 is available on STM32MP25.                                    |
  | `consortium_hal_stm32mp2::bell::hsem::<S, 1>(p.HSEM)`     | The singleton identifies HSEM. The type selects the interrupt bank. Available on STM32MP23 and STM32MP25.                           |
  | `BellA::new_mapped(base)`                                 | Linux passes the UIO-mapped virtual address. The HAL constructors use the register model's `BellHw::PHYS_BASE` on firmware.         |

  The register models, `BellA`, `LineWait`, and both interrupt service entry points
  remain in `consortium-core::bell`. Generated MCU code calls the HAL constructor
  and uses the same core doorbell type in `impl_channel!` and the generated
  `service_interrupt::<H>()` call. App manifests select the chip on
  `consortium-core` or through the `consortium-runtime-app` chip feature.

  The six-chip HAL host matrix, core bell tests, cfg snapshots and generated-code
  compile checks passed. The i.MX93, i.MX95, i.MX95 SCMI and STM32MP25 melt-pot
  firmware targets passed `cargo check --locked` in `just linux-full`. Cargo
  dependency trees for the three Linux applications omitted the chip HALs and PACs.
  The register sequences were preserved. Board verification is tracked in SUP-C1.8,
  SUP-C2.9 and SUP-C3.6.

  A possible follow-up is to derive the `BASE` tables from the HAL's generated map.
  That would require a window marker type to preserve the firmware ISR's
  `BellHw::PHYS_BASE`.

- **SUP-C1.2.** RIF registers and the CID check.

  `scripts/pac` generates RIFSC, RISAF, RISAB and IAC accessors from ST's CM33 headers,
  including the nested register arrays and typed DMA channel `CCIDCFGR`. The HAL's
  RIFSC peripheral indices come from ST's ResourcesManager tables for each die.

  Safe constructors for RIFSC-backed peripherals and DMA channels read the live CID
  filter once before setup. With filtering enabled they require the local static CID
  (CID2 on M33 and CID3 on CM0+). A different static CID or semaphore filtering returns
  `NotOwned`. Disabled CID filtering is accepted with a warning when `defmt` is
  enabled. The check covers CID filtering. Secure and privileged access and resources
  with their own protection, such as GPIO pins and IPCC channels, follow their
  platform-specific configuration.

  `rif::cid_of(index)` and `dma::cid_of(&channel)` expose these reads to the SUP-C1.8
  board probe. The generated STM32 time-driver setup checks TIM2's grant before the
  first RCC write.

  The STM32MP21/23/25 HAL host tests and Cortex-M33 compile checks passed. The
  STM32MP25 firmware cross-check and the Cortex-M0+ HAL check with its
  critical-section atomic fallback also passed. Board verification is tracked in SUP-C1.8.

### Dec 9, 2026

- **SUP-C2.1.** The reset routine: the `consortium-pmi-cmse` crate with the secure
  stage's reset path (`reset.rs`, `__stage.rs`), including revoke-first (PR #103).
- **SUP-C2.2.** TRDC geometry: the i.MX 93 TRDC PAC block and its `consortium-data`
  record (`trdc_mimx93.yaml`, the memory map), the database schema for it, and a
  `pac-test` check of the recorded policies against NXP TF-A's `trdc_config.h`
  (`scripts/pac/trdc.py`) (PR #103).

### Dec 10, 2026

- **SUP-C1.3a.** The claim seam. `consortium-hal::claim` holds `ClaimBackend` (gate and
  ungate only, `PadApplier` as supertrait), `ClaimError`, `ClockKey` and `Claims<N>`,
  a backend slot with per-key reference counts that each chip HAL keeps as a static.
  STM32MP2 drivers (ADC, CAN, DMA, I2C, I3C, LPTIM, SPI, TIM, UART, IWDG), its time
  driver and its IPCC/HSEM doorbells claim their RCC gate; the built-in backend opens
  `EN` and `LPEN`, so a clock stays on in WFI. Safe constructors check the RIF CID
  first (`claim::check`), and a refusal is `ConfigError::NotGranted(ClaimError)` or a
  `ClaimError`, so raw constructors became fallible. `hal-imx9` replaces
  `pinctrl::install_applier`/`take_applier` with `claim::install`/`take`.
  Host-tested on every chip feature, with Cortex-M33/M7/M0+ checks; not run on a board.
  [The plan](../stale/sup-c1-stm32mp2.md#sup-c13-clock-resolution-and-generated-claims).

  Details:

  - `consortium-hal::claim::Claims<N>` is the slot and counter, shared code. Each chip
    HAL keeps one static (32 keys) behind `claim::install`/`take`. Installing or taking
    is refused while a claim is held, since its release would reach the wrong backend.
    A backend runs outside the critical section, and a claim made meanwhile is `Busy`.
  - On STM32MP2 the key is the RCC gate's index, and `claim::enable::<T>()` returns a
    `Claim` guard that drivers keep as a field, so it is released after their `Drop`
    has stopped the block. Split halves (UART, CAN) each hold a reference. The time
    driver and the doorbells claim for the program's lifetime.
  - The CID check is `claim::check::<T>()`, called by safe constructors before the
    gate claim. Raw constructors claim the gate without it. DMA channels keep their
    `CCIDCFGR` check.
  - The built-in backend sets `LPEN` with `EN`, and restores both bits it found: a
    gate closed in sleep would stop an async driver or the time driver in WFI.
    `bringup`'s hard-coded RCC write is gone.
  - Raw constructors that were infallible now return `Result<_, ClaimError>`. The
    doorbell constructors stay infallible and panic on a refusal, which the built-in
    backend never gives.
  - GPIO bank gates are claimed in SUP-C1.5a with the pins, which also generates i.MX 93's
    `Claimable` keys. i.MX 95/952 keys come with SUP-C3.3; SUP-C1.3a only moves `hal-imx9`'s
    pad slot.
  - Host tests: the seam's fake backend (counts, a refusal, fallback, install/take
    while held, re-entry), `EN`/`LPEN` restore, and every chip feature's suite, plus
    Cortex-M33/M7/M0+ checks and the MP25 melt-pot firmware under both manifests.

- **SUP-C1.3b.** The chip database resolves STM32MP2
  kernel and bus clocks through flexgen outputs, dividers and muxes. Board declarations
  feed the generated RCC snapshot and grant no ownership. `CFG0811` rejects a
  controller-core rate request or source on every family, and `CFG0812` catches derived
  rates outside the documented STM32MP2 limits. Generated STM32MP2 `init()` checks live
  rates and declared PLL settings after installing the snapshot. The Linux fragment
  emits the HSE frequency and mode when the manifest declares it.
- **SUP-C1.4.** The generated firmware module invokes
  `time_driver!` once to register its Embassy driver. After installing the clock
  snapshot, generated `init()` checks TIM2's RIF grant, claims the clock gate, and
  starts the driver with `TIM2::frequency()`. It sets the priority and enables the
  same NVIC vector it generates for the timer. The melt-pot manifests declare the
  DK's 40 MHz HSE so the live reader can resolve TIM2 even with a Linux tree that
  exposes HSE through SCMI. Linux trees with a `clk_hse` node receive the oscillator
  override in the generated fragment.

  The HAL always compiles the driver. Firmware registers it with the macro, and the
  manifest controls generated registration. The `time-driver-gp-tim` feature and the
  STM32MP2 `Config::time_driver` field have been removed.

- **`consortium-pmi` merged into `consortium-hal`** as `consortium_hal::pmi`, beside
  `claim`: drivers claim gates through one, user code calls providers through the
  other. `consortium-pmi-scmi` and the `mcu-scmi` firmware use the new path, and
  `consortium-hal` gained a `std` feature for `MaybeSend`. The backends stay separate
  crates, split by mechanism (SCMI, CMSE), not chip.
- **Rates are user code's** (decided 2026-12-10). The planned A-core
  `assigned-clock-rates` lowering is dropped. A firmware that needs a rate asks its
  A-core over its own IPC channel or, on i.MX 95/952, calls `set_rate` through
  `consortium-pmi-scmi`; the i.MX 95 snippet keeps the M7's `exclusive` clock right
  for that. A standard path comes only on demand.

### Dec 11, 2026

- **Decisions.** Boot-firmware inputs are staged in `dist/` and built by the BSP.
  Shared and secure STM32MP2 pins are rejected until `SUP-D4`. i.MX 93 CM33
  suspend is unsupported and documented until `SUP-D3`. New board runs: `SUP-C1.9`
  (STM32MP235 on the STM32MP257F-DK with an MP235 image), `SUP-C1.10` (STM32MP215,
  blocked: no on-board debugger), `SUP-C3.7` (i.MX 952, blocked: no FRDM board). See the
  [roadmap's decisions](../roadmap/archive/2026/index.md#decisions).
- **SUP-C1.5a.** GPIO bank clocks go through the claim seam: an assigned pin holds a
  claim on its bank's clock when the chip supplies a key (`claim::BankClock`), so a
  bank shared by several pins and functions is counted. i.MX 93's bank keys are
  generated; i.MX 95/952 banks and the STM32MP25 CM0+'s GPIOZ have none, so their pins
  claim only the pad. A refused pad panics with its manifest entry
  (`peripheral.usart2.pin.tx: not granted`).
- **SUP-C1.5b.** Generated pin lowering (`emit/rust/assignment.rs`): one `assign_pins!`
  per owned driver, named GPIO fields, and `Assigned` peripheral and bus-device fields
  carrying each instance's `HwConfig`, replacing `*_CLOCK_HZ`/`*_FREQUENCY`. STM32MP2
  FDCAN instances get fixed, word-aligned slices of the shared CAN SRAM. The melt-pot
  checks use the generated fields. Host-tested (UI tests, trybuild); the board run is
  SUP-C1.8.
- **SUP-C2.3.** The secure stage is resolved: `Function::SecureStage` for the i.MX 93
  CM33 (opt out with `[remoteproc.cm33] secure_stage = false`), its TCM blocks owned
  by `Owner::Platform(SecureStage)`, and `Session` checks that every resource user code
  touches maps to a grantable TRDC block, that no block holds two owners' resources,
  and that resources in TF-A-reinitialized domains get the suspend warning
  (`tests/diag/imx93_trdc_*`). `CFG0811` gains its i.MX 93 case
  (`imx93_clock_claim`). `MemoryLayout` moves the vector and flash origins up two code
  TCM blocks and adds `S_CODE`/`S_RAM`; the melt-pot `memory.x` follows. Host-tested.
- **SUP-C2.4.** `emit::platform::imx93` plans the grant table and renders it as a
  `__consortium_secure_stage!` macro in the CM33's `consortium.gen.rs`: the read-only
  CCM policy and grant, TCM, SAU (with the NSC region as the last 32 bytes of
  `S_CODE`), `NSACR`, `SHCSR`, `NVIC_ITNS` for every owned and doorbell line, OCRAM
  windows, then one clock row per LPCG key and TRDC word (MU1 and MU2 share key
  `0x8500` across `TRDC_A` and `TRDC_W`), and one pad row per owned pad. Nothing
  invokes the macro yet. Host-tested (`imx93_secure_stage` snapshot, artifact
  snapshots).
- **SUP-C2.5.** The CMSE services and the claim backend. [The
  plan](../stale/sup-c2-imx93.md#sup-c25-the-services-and-the-cmse-backend).

  - `stage!` now also emits `__pmi_cmse_version`, `__pmi_cmse_clock_enable`,
    `__pmi_cmse_clock_disable` and `__pmi_cmse_pad_claim`. Each is an `SG; B.W` veneer
    in `.nsc` (four 8-byte veneers fill the 32-byte slot) and a wrapper that raises
    `PRIMASK_S`, calls the body, restores `r4`–`r12` and `lr`, zeroes `r1`–`r3`,
    `r12` and `APSR_nzcvqg`, then `bxns lr` (`services.rs`).
  - The bodies count references per gate (count plus the gate bits found, restored on
    the last release) and per TRDC block (one byte each), from gate and row tables the
    macro builds in const context. A request that would saturate or underflow a count
    changes nothing (status 3). Enable opens the LPCG, then grants; disable revokes,
    then restores the LPCG. Pad claims match all four words and write CTL, daisy, mux,
    then the GPIO port's `PCNS`.
  - Found on the way: CCM's read-only non-secure grant (SUP-C2.4) also refuses the
    services' own secure LPCG writes, because a block with `NSE` set refuses secure
    accesses. The services return CCM's block to its boot state (secure, GLBAC0) around
    each write.
  - Fixed from SUP-C2.4: GPIO pad rows cleared `PCNS.NSE<n>`, which would have left the
    pin secure-only. They now set it.
  - The counts live in `.s3_state`, which the generated `memory.x` places at the base
    of `S_RAM` (NOLOAD, zeroed by the reset stage after revoke-first), with
    `__s_stack_base` at its end.
  - `__pmi_cmse_version()` answers `ABI_VERSION << 24` and 24 bits of an FNV-1a hash
    of the table, computed by the macro. SUP-C2.6's `init()` check needs the generator
    to compute the same hash.
  - `consortium_pmi_cmse::Cmse` (`mimx93` feature, depends on `consortium-hal`) is the
    non-secure side: `ClaimBackend` over the entry points (status 1 is
    `ClaimError::NotGranted`, others `Denied(status)`), a `PadApplier` whose
    `encode_pad` packs the route and `PinConfig`s into the four words, and a
    `ClockProvider` whose `set_rate` is `Unsupported`. `rate` is `Unsupported` too
    until SUP-C2.6's CCM reader.
  - Evidence: a host model of the bodies over a fake register file (grant, refuse,
    shared gate, shared block, ordering, no side effects on refusal); `tests/elf.rs`
    links a CM33 fixture image and checks the veneers, the clearing sequence before
    every `bxns`, and that no secure function has a coprocessor or FP encoding;
    `consortium-cfg` checks `encode_pad` against the generator's pad rows for every
    combination of pad settings and the rows' const invariants. Not run on a board
    (SUP-C2.9).

- **SUP-C2.6.** CCM reading and the backends in `init()`. [The
  plan](../stale/sup-c2-imx93.md#sup-c26-reading-ccm-and-the-backends-in-init).

  - `hal-imx9::clock` (`clock/imx93.rs`) reads each functional root's `CLOCK_ROOT`
    mux and divider over the live PLL and SYS PLL PFD rates. `Clocks::snapshot()`
    is installed by generated `init()`, and `frequency()` returns the snapshot when
    one is installed and the live read otherwise. `just pac-test` checks the roots
    against the chip clock topology and, with `CONSORTIUM_TEST_KERNEL`, the register
    constants against Linux's `clk-composite-93.c` and `clk-fracn-gppll.c`.
  - LPIT1's time driver takes its rate from CCM on i.MX 93; `LPIT1_RATE` remains the
    i.MX 95/952 value. A manifest no longer has to state the functional rate of an
    i.MX 93 controller driver whose root the reader knows.
  - Every i.MX 9 constructor claims its gate with `claim::enable::<T>()` (MU
    doorbells included) and keeps the `Claim` until its last handle drops; MU and
    LPIT1 hold theirs for good. `clock::ungate` is gone. With no backend installed,
    an i.MX 93 claim is `ClaimError::NoBackend`, and i.MX pads are
    `PadError::NoApplier`.
  - `hal-imx9::claim::Registers` is the built-in register backend (`ungate` and the
    secure IOMUXC applier), for the all-secure opt-out
    (`[remoteproc.cm33] secure_stage = false`) only.
  - Generated CM33 `init()` links `__consortium_secure_stage!()`, checks
    `__pmi_cmse_version()` against the hash the generator computes
    (`Plan::expected_version`, the same `consortium_pmi_cmse` function the macro runs),
    installs `Cmse` before pins, the doorbell and the time driver, claims pins, then
    installs the snapshot and starts the time driver. User code gets the handle as
    `Peripherals::PLATFORM`; its `ClockProvider::rate` reads the live CCM rate. So
    `consortium-cfg` now depends on `consortium-pmi-cmse`.
  - The reset stage also grants ANATOP read-only (the audio and video PLLs the reader
    needs), with CCM's policy, in the same MBC.
  - GPIO pads changed order from SUP-C2.5: a GPIO pad claim now requires its bank's
    clock to be held (pins claim their bank first, SUP-C1.5a) and lifts the bank's
    TRDC `NSE` bit around the secure `PCNS` write, as the clock services do for CCM.
    Pad rows carry the bank's TRDC word and mask (`gpio_trdc`).
  - Melt-pot i.MX 93 links the generated stage. `i2c_check` lost its `CLOCK_ROOT`
    write and hand-written gate, and `Consortium.dma.toml` declares its two eDMA
    channels so their grants and bindings are generated. The prototype
    (`secure.s`, `secure.rs`) is no longer compiled; SUP-C2.9 deletes it.
  - Evidence: HAL host tests on every chip feature, `pac-test`, the PMI and cfg
    suites, and `csti check` of both melt-pot i.MX 93 manifests. Not run on a board
    (SUP-C2.9).

### Dec 12, 2026

- **SUP-C1.6.** The RIF snippet and report. [The
  plan](../stale/sup-c1-stm32mp2.md#sup-c16-the-rif-snippet).

  - `consortium-cfg::emit::platform::stm32mp2` maps every grant to its RIF unit: RIFSC
    for peripherals, GPIO pins, EXTI lines, HPDMA channels, IPCC channels (one entry per
    processor), HSEM semaphores, RISAB pages for SRAM windows (adjacent ones merged)
    and RISAL for LPSRAM. DDR windows are only reported, because the RISAF region
    numbers are the board's. `csti build` stages `stm32mp2-rif.dtsi.snippet` and
    `README.md` in `dist/platform/`, and the top-level README points to them.
  - `CFG0706` is a grant no unit can express, and `CFG0707` is two owners for one entry
    or page (FDCAN1 and FDCAN2, or two windows in one LPSRAM). Both point at the manifest.
  - Data: `annotate_chips.py` adds `rifsc` (`id`, `index`) to each STM32MP2 peripheral,
    read by `PeripheralEntry::rifsc` and by the HAL generator; the memory database
    names each SRAM's `rif` unit. `just pac-test` checks that every driven block has an
    entry unless it filters by itself.
  - The melt-pot manifests against the DK reference: it gives everything
    `Consortium.bringup.toml` claims to the right core, except that the shared window
    must be carved out of `cm33_sram2`. For `Consortium.toml`, PD1 is the
    A-core's, and SPI1, PD9 and PD11 sit behind a semaphore; for `Consortium.dma.toml`,
    TIM3 is the A-core's.
  - _Fixed:_ `parse_signals_stm32.py` dropped the pad listed after each signal-less
    ball, so every STM32MP2 package missed pads (24 on VFBGA424, PG9 among them), and
    13 pads were missing altogether. The signal databases and HAL pin maps are
    regenerated, and the parser now fails on a lost pad. MP21's SRAM1 base and length
    were also wrong in the memory database.
  - Evidence: snapshot and diagnostic tests, the reference comparison, `pac-test`, the
    HAL suites on every chip feature, and a `csti build` of the MP25 bring-up manifest.
    No entry has been merged into an OP-TEE build or run on a board (SUP-C1.8).

- **SUP-C1.7.** The Linux emitter matches controller-owned peripherals and the
  time driver by translated register address. It disables each matching node,
  removes its pinctrl states and reserves the controller’s STM32 GPIO lines.
  AP signal assignments generate a default pinctrl state. AP GPIOs contribute
  line names and optional key or LED consumers. HPDMA masks clear owned bits,
  while i.MX eDMA masks set them. Both preserve existing board masks.
  - The melt-pot DK snapshot agrees with `references/dts/stm32mp257f-dk.dts`
    on TIM2, SPI1 and its I2S1 alias being disabled, and I2C1 being enabled.
    The DMA manifest gives TIM3 and I2C1 to the CM33, so its fragment disables
    both blocks that the reference enables.
  - Checked the snapshots and compiled the wrappers with `dtc` against
    OpenSTLinux in `just linux-full`. The board run belongs to SUP-C1.8.

- **SUP-C2.7.** Generated i.MX 93 `init()` checks clock expectations and board
  rates using CCM and its PLL sources. It shares the STM32MP2 `ClockCheck` policy
  and diagnoses checked expectations for unreadable clocks.
  - The Linux fragment emits `fsl,pins` for AP peripherals and GPIO consumers,
    including input daisy selection, SION and pad control. The ownership snapshot
    covers controller exclusion and merging an existing eDMA mask.
  - Compiled the generated wrappers with `dtc` against the fixture and the
    FRDM-IMX93 Linux tree. SUP-C2.9 measures whether early CM33 startup needs
    the Linux clock guard.

  - _Fixed the same day, with SUP-C1.7's pin groups:_ the generated pinctrl state
    replaces the board's, so a pad now keeps the settings the board gave it there,
    except those the manifest names. Before, a partly configured i.MX 93 pad got drive
    strength 0 (no drive), because Linux writes the whole pad-control word; a pad the
    board does not route now starts from `0x11e`. STM32 I2C pads the board does not
    route default to open-drain.

- **SUP-C2.8.** Secure-stage checks on the firmware ELF, and breadcrumb decoding.
  - `consortium-builder`'s `compile/secure_stage.rs` runs on the deployed image of every
    layout with a secure stage, and `--skip-remoteproc-check` does not relax it. It
    checks where `.interrupts`, `.nsc` and `.vector_table` sit, and that no other section
    runs in, or loads into, `S_CODE` or `S_RAM`. remoteproc copies to the physical
    address, so `.data`'s load address counts.
  - The CMSE checks read what the stage programs. The non-secure-callable regions come
    from the `__s_sau` table and must be exactly `.nsc`, which must hold only `SG`
    veneers that an `__pmi_cmse_*` symbol names. The `MSPLIM` value is the literal
    `__s_reset` loads, and must be the end of `.s_state`.
  - `consortium_dbg::breadcrumb` decodes the stage's markers and saved fault registers.
    `HostRing` returns `HostError::SecureStage` in place of `MagicMismatch`, and also
    when a fault in a CMSE service overwrites the header of an open ring. The generated
    console logs a marker that outlives one poll, and melt-pot's i.MX 93 application
    prints it in `HIL A4` and its trace, which `run.sh` already shows.
  - Step 3 with no fault reads as "secure stage complete". The stage writes it just
    before granting OCRAM, so a hang in that last grant looks the same.
  - Melt-pot's CM33 no longer writes its two prototype markers after the handover. They
    overwrote the stage's last step.
  - Evidence: a fixture ELF per failure, the rename rule run through the Arm objcopy,
    `just test dbg host`, and `csti build` of the bring-up and DMA manifests in debug
    and release. Not run on a board (SUP-C2.9).

### Dec 14, 2026

- **SUP-C3.1.** The SCMI agent in generated `init()`. [The
  plan](../stale/sup-c3-imx95.md#sup-c31-the-agent-in-init).

  - `consortium-cfg`'s `analysis::scmi` reads each controller core's agent from its
    `Function::ScmiAgent`: the record's MU window singleton (`MU5_MUA`), the `a2p`
    line, its completion, its check, and the SMT buffer at the core's peripheral
    alias (`0x44611000` on the i.MX 95/952 M7). A core whose chip map cannot name the
    singleton gets no agent. A doorbell-completed agent's line joins the doorbell
    vector table, so `init()` emits the `MU5_A` vector and its NVIC enable as for an
    IPC doorbell.
  - `emit::rust::scmi` builds the agent right after `<hal>::init()`, before the time
    driver, the IPC doorbells and any driver: `bell::mu(__p.MU5_MUA)`, an
    `UncachedRegion` over the buffer, `Smt::with_check`, and a `Client`. One
    blocking, polled BASE `PROTOCOL_VERSION` bounded by `Timeout::DEFAULT` follows,
    and a board that does not answer panics with
    `SCMI agent M7: System Manager did not answer on MU5_MUA`. The client is then
    switched to the record's completion, put in a `SharedClient`, and its
    `ScmiClaims` handle installed with `claim::install`. `Peripherals::PLATFORM` is the
    `ScmiPlatform` handle, typed as the generated `PlatformProvider` alias.
  - `consortium-pmi-scmi::shared` (decision 4): `SharedClient` holds the client in a
    critical-section mutex, and each request leases it for one exchange. A request
    while the other user holds it is `ClaimError::Busy` through the seam and
    `Error::ChannelBusy` from a provider, and a cancelled provider call returns the
    lease on drop. `ScmiClaims` forces `Completion::Poll` for its blocking calls and
    restores the client's completion after.
  - Decision 2's blocking helpers: `Client::blocking_protocol_version`,
    `blocking_clock_enable` and `blocking_clock_disable`, plus
    `Client::set_completion` and `Status::raw`. `consortium-hal`'s `ClaimError` gains
    `Failed` for a transport or protocol fault, which is not a refusal; a non-success
    status is `Denied(status)`.
  - `ScmiClaims::clock_enable`/`clock_disable` already send `CLOCK_CONFIG_SET`. They
    stay inert on i.MX 95/952 until SUP-C3.3 generates each instance's System Manager
    clock key, along with the rate snapshot and check. Its `PadApplier` answers
    `PadError::NoApplier`, as an empty slot does, until SUP-C3.2.
  - Melt-pot's i.MX 95 `mcu` depends on `consortium-pmi-scmi`, and `mcu-scmi` drops its
    hand-written `MU5_A` vector and NVIC enable for the generated ones. Its BASE and
    rights checks still build their own clients, because the CRC pass writes the
    window raw.
  - Evidence: `fake_server.rs` cases for the bring-up probe and its timeout, polled
    claims that restore the doorbell completion, refusals, timeouts and busy leases,
    cancellation, and reference counting through an installed `Claims` slot;
    generated-module snapshots for i.MX 95 and i.MX 952; both melt-pot M7 firmwares
    checked and linked for `thumbv7em-none-eabihf` with the regenerated module. Not run
    on a board (SUP-C3.6).

- **SUP-C3.2.** Pins over SCMI. [The plan](../stale/sup-c3-imx95.md#sup-c32-pins-over-scmi).

  - `ScmiClaims` is now the pad applier `assign_pins!` goes through on the i.MX 95/952
    M7. Generated `init()` installs it with `.with_iomuxc(<hal>::pinctrl::IOMUXC)`, and
    `consortium-cfg` no longer refuses controller pins, GPIOs and SPI GPIO chip-selects
    on that family, so `assign_pins!` is emitted as on STM32MP2, after the agent.
  - NXP's OEM types, checked against the System Manager's own source rather than a
    `scmi_pinctrl.h` (the numbers live in `sm/rpc/scmi/rpc_scmi_pinctrl.c` at the
    `imx-sm` submodule's `eec2328`) and Linux's `pinctrl-imx-scmi.c`: `MUX` 192,
    `CONFIG` 193, `DAISY_ID` 194, `DAISY_CFG` 195 (and `EXT` 196, which i.MX 95/952
    routes do not use). The System Manager accepts none of the spec's standard types.
    `consortium-pmi-scmi::iomuxc::Route` turns a `Mux::Iomuxc` row into pin id = mux
    offset / 4, `MUX` = mode with `SION` at bit 4, daisy id = (input offset − daisy
    base) / 4, and sends pad control, daisy, then the mux last, as the i.MX 93 register
    backend writes them.
  - The daisy base differs by die (`0x408` on i.MX 95, `0x460` on i.MX 952, matching
    Linux and the lowest input offset in each generated map), so it comes from the chip
    HAL: `consortium-hal::pinctrl::IomuxcLayout` holds it and the pad-control encoder,
    and `hal-imx9::pinctrl::IOMUXC` supplies both. The encoder is the i.MX 93 one, made
    public as `pinctrl::pad_control`; the System Manager's `MIMX95` `fsl_iomuxc.h` has
    the same bit layout.
  - `CONFIG` replaces the whole pad-control word, so settings that touch some bits read
    it first with `PINCTRL_SETTINGS_GET` (`Client::blocking_pin_setting`); a route with
    no settings sends no `CONFIG`, as Linux does for `NO_PAD_CTL`.
  - The splitter (`client::pinctrl::settings_messages`) is a pure function: at most 11
    pairs a message on the System Manager's 104-byte requests, which is also its own
    `PINCTRL_MAX_CONFIGS_T`, and never a `DAISY_ID` split from the `DAISY_CFG` after it,
    because the System Manager forgets the id at the end of the message. A window too
    small to keep them together is refused before anything is sent. The async
    `PinctrlProvider::set_config` uses the same encoding.
  - Errors: a status is `PadError::Denied(status)`, a timeout `TimedOut`, a held lease
    or a busy channel `ApplierBusy`, and a transport or protocol fault the new
    `PadError::Failed`. Without a layout the backend still answers `NoApplier`.
    `ProtocolError::UnexpectedSetting` reports a `SETTINGS_GET` reply of another type.
  - Evidence: `fake_server.rs` cases for LPUART3 RX on `GPIO_IO15` (read, then
    `CONFIG`/`DAISY_ID`/`DAISY_CFG`/`MUX` in one message), a route with no settings,
    refusals, timeouts and busy leases, messages of 104 bytes (one) and 108 (split
    11 + 1), the daisy pair kept together, and a route through an installed `Claims`
    slot; `iomuxc` unit tests; i.MX 95/952 snapshots with pins; the i.MX 95 `mcu`
    firmware checked and linked for `thumbv7em-none-eabihf` from a copy of
    `Consortium.dma.toml` that assigns LPUART3's pads. The melt-pot manifests assign no
    M7 pins, so their regenerated modules change only by the layout. Not run on a board
    (SUP-C3.6).

### Dec 15, 2026

- **SUP-C3.3.** Clocks over SCMI. [The plan](../stale/sup-c3-imx95.md#sup-c33-clocks-over-scmi).

  - `gen_peripherals.py` writes `SCMI_CLOCKS` into the i.MX 95 and i.MX 952 singleton
    maps, `(singleton, System Manager clock id, shared)` from the chip dump's `clock`
    records, and a `scmi_keys!` block that makes each id an instance's
    `Claimable::CLOCK_KEY`. Driver constructors claim through `clock::key`, so
    `claim::enable::<T>()` now sends `CLOCK_CONFIG_SET` on these chips: LPUART3
    (142) and CAN1 (44) on the FRDM's grants.
  - **A shared root is read, never gated.** LPIT1's root is BUSAON (43), which the
    whole AON domain shares. imx-sm's `rpc_scmi_clock.c` requires the `SET` right to
    change a clock's state, which the M7 does not hold on BUSAON, so claiming it would
    have refused the time driver. It gets no claim key; the System Manager must keep it
    on, as before.
  - **The snapshot.** `CLOCK_RATE_GET` needs no right in imx-sm (it checks only the
    id), so generated `init()` reads every clock the core uses (each owned driver's,
    and BUSAON for the time driver) plus every clock the manifest `expect`s, with a
    polled `ScmiClaims::clock_rate` (`Client::blocking_clock_rate`), right after the
    agent and before the time driver and any driver. A failed read panics naming the
    node. `hal-imx9::clock::Clocks` holds the rates by clock id and is installed for
    the chip HAL.
  - **The check.** `consortium-cfg`'s `analysis::clocks::imx95` selects the reads and
    the checks, as `imx93` does for CCM: a stated rate, or an `expect` with its
    tolerance. `Config::clock_check` now exists on the i.MX 95/952 M7. `Off` skips the
    comparison, not the reads. In a manifest with a controller endpoint, a checked
    `expect` on a node with no System Manager clock id (an oscillator such as `ext1`)
    is `CFG0805` at resolve time; without one, an `expect` only states accuracy, as on
    i.MX 93.
  - Evidence: a `fake_server.rs` case for polled rate reads (64-bit rates, a refused
    id, a short reply, a timeout); `clock::scmi` and `scmi_keys!` unit tests; cfg
    tests for the reads, the checks and their order in `init()` on both dies, and the
    unreadable `expect`. Not run on a board (SUP-C3.6).

- **SUP-C3.4.** `frequency()` and LPIT1. [The plan](../stale/sup-c3-imx95.md#sup-c34-frequency-and-lpit1).

  - `hal-imx9::clock` is no longer inert on i.MX 95/952. `Frequency` and `Clocked` are
    shared by every i.MX 9 chip, and `T::frequency()` answers from the installed SCMI
    snapshot on i.MX 95/952 (never live: an SCMI call per query would block).
  - The LPIT1 time driver takes `LPIT1::frequency()` on every chip, and
    `timer_driver::LPIT1_RATE` is gone. On i.MX 952 the rate is now whatever the System
    Manager reports at boot, not i.MX 95's assumed 400/3 MHz. SCMI reports whole
    hertz, so the FRDM's 400/3 MHz reads as 133 333 333 Hz (about 2.5 ppb slow).
  - **Drivers.** The manifest no longer has to state an i.MX 95/952 driver's
    functional rate: the generated `HwConfig` reads `clock::frequency(<instance>)` from
    the snapshot, as on i.MX 93. A stated rate remains the fallback for an instance
    with no System Manager clock. `HwConfig` keeps its `clock_hz` field on i.MX 9, as
    it did after SUP-C2.6; only STM32MP2's drivers read `T::frequency()` themselves.
  - Evidence: `hal-imx9`'s unit tests for `mimx93`, `mimx95` and `mimx952` (the
    snapshot, the claim keys against the table), its `thumbv7em`/`thumbv8m.main`
    checks with `rt`, and `csti check` of melt-pot's i.MX 95 `mcu` (from
    `Consortium.toml` and `Consortium.dma.toml`, which owns LPUART3 with no stated
    rate) and `mcu-scmi`, whose regenerated modules read BUSAON before the time driver.
    Not run on a board (SUP-C3.6).

- **SUP-C3.5.** The System Manager snippet and report. [The
  plan](../stale/sup-c3-imx95.md#sup-c35-the-system-manager-snippet-sup-c35).

  - `consortium-cfg::emit::platform::imx95` maps the M7's and Linux's grants onto
    `imx-sm` resource names, by logical machine (`name="M7"`, `name="AP"`):
    peripherals and GPIO ports, the time driver's LPIT1, each MU window an IPC
    channel or the SCMI agent uses, eDMA channels (with their controller's `_MP` page
    as `ACCESS`), pads as `PIN_<pad>`, and memory as `DATA`/`EXEC` ranges under the
    System Manager's name for them. M7 firmware in TCM is translated to its
    system-bus address (Linux's `imx_rproc_att_imx95_m7`) and granted `DATA`, since
    the core runs it through its own port; firmware in DDR is `EXEC`. Linux gets
    `DATA` on everything it loads or shares. `csti build` stages
    `imx95-sm.cfg.snippet` (or `imx952-sm.cfg.snippet`) and `README.md` in
    `dist/platform/`; the report lists each line with its manifest key, where it
    goes, the SCMI channel the agent needs, and how to rebuild the System Manager.
  - No `CLK_*`, `PD_*`, daisy or `PERLPI_*` line is printed. Owning a device resource
    carries them (`devices/MIMX95/configtool/*.cfg`), as `HIL S2` measured on the FRDM.
    Narrowing a clock below `api=all` would refuse the user's own `set_rate`, so the
    snippet does not.
  - `CFG0708` is a grant with no System Manager name (a USB controller, an eDMA5_4
    channel, memory outside every named range). It points at the manifest.
  - Data: `scripts/pac/parse_sm_nxp.py` writes `database/platform/<family>-sm.json`,
    read by `consortium_data::sm`. It joins `imx-sm`'s resource names to the CM7 chip
    dumps by address: each memory block checker memory is calibrated from the
    resources named like a dump peripheral (all of them must agree on one base and
    power-of-two slot size), and every other singleton and synthesized eDMA channel is
    the resource whose slot starts at its base. Pins come from `dev_sm_pin.h`, memory
    names from the ranges the shipped configurations grant. `just pac-regen` runs it,
    and `just pac-test` checks the tables are reproducible and cover every peripheral
    resource NXP's FRDM rpmsg configurations give the M7.
  - **Subset test** (`tests/sm.rs`): every line of every i.MX 95 melt-pot manifest's
    snippet is already granted by `mx95frdmrpmsg.cfg`, so no SUP-C3.6 run waits on a
    System Manager rebuild. A manifest that also owns LPI2C1 is reported as
    `LM "M7" lacks LPI2C1 OWNER` and `LM "SM" also owns LPI2C1` (`HIL P5`'s refusal).
    The i.MX 952 fixture's gaps against `mx952frdmrpmsg.cfg` are part of its
    snapshot: that configuration keeps CAN2 and LPI2C3 for Linux and gives Linux no
    DDR below `0x88000000`, where the fixture's default firmware layout loads.
  - Whether assigning a resource ungates its LPCG is still unread. It does not change
    the snippet, because no LPCG has a resource name of its own.
  - Evidence: snapshot, subset and diagnostic tests, `consortium_data::sm` unit tests,
    and `pac-test`. No snippet has been merged into a System Manager build.

### Dec 16, 2026

- **SUP-D3.** _Timer clocks follow RM0457._ The configuration model treated `timg1`
  and `timg2` as a divide-by-1-to-8 divider of `icn_ls_mcu`. RM0457 Rev. 5 §21.8.65/66
  makes them a multiple of their APB clock: with `TIMGxPRE` at reset they run at
  `icn_ls_mcu` while `APBxDIV` divides by 1 or 2, and at twice APB otherwise
  (`consortium_data::clock::stm32_timer_group_mul`). `consortium-cfg` now parents each
  group on `icn_apb1`/`icn_apb2` and checks its rate at boot, since no manifest field
  states `TIMGxPRE`; a `div` on `timg1`/`timg2` is rejected. The HAL's live read
  (`rcc::Clocks::timer_group`) already followed the RM.
  - On the STM32MP257F-DK (OP-TEE leaves `TIMGxPRE` alone and sets `DIV_APB1/2` = 0),
    TIM1, TIM2 and TIM6 run at 200 MHz. A time driver assuming 64 MHz runs
    \\(200 / 64 = 3.125\\times\\) fast, which matches the Dec 5 observation. Generated
    `init()` passes TIM2's installed or live rate to the driver, so a DK re-run with
    current firmware should show real time.
  - Also from RM0457: FBDIV is limited to 16–640 (integer) and 20–320 (fractional);
    `consortium-cfg` accepted 1–4095. The MP25 rich manifest now declares PLL5,
    flexgen 26, 37 and 47, ADC3's kernel source, and APB1/APB2.
  - Evidence: unit tests and IR, resource and clock snapshots. Not yet run on the DK.

### Dec 18, 2026

- **SUP-R1.** CIPC v2 uses the 32 bytes before slot zero for session echoes and
  COM-A2 fingerprints. Publication clears stale slot headers. The secondary checks
  the session before committing its response. Tokio and atomic-waker tests exercise
  stale edges, retained descriptors, zeroed windows and interrupted handshakes.
- **SUP-R2.** Both halves check the session pair. `unsplit` checks the mapping and
  session, and `Transceiver::reconnect` reuses the original buffers. The melt-pot
  controllers detect restarts on send. The AP exits with status 1 on peer restart.
  Verified with heap-backed reconnect tests and melt-pot target checks.
- **SUP-R3.** Opening an IRQ-enabled UIO device re-arms the line before waiting.
  Registration services each doorbell immediately. Socketpair tests cover an
  initially pending count and the initial enable. Generated Rust tests check
  ordering before the application takes the channels.
- **SUP-R4.** CDBG v1 publishes the firmware epoch at 0x0E. Controller init logs
  the epoch first. The console reports changes and resets its decoder. Interface
  mode offers `start_and_read` to wait for a new epoch when starting remoteproc.
  Host tests cover wraparound and recovery with unread data. The SUP-R0 survival
  measurements and SUP-R5 board evidence remain outstanding.

### Dec 19, 2026

- **SUP-D1.1–D1.7.** _Progress._ Async GPIO edges in both chip HALs and the generated
  code; the board runs (`SUP-D1.8`) are open, so `SUP-D1` is not done.
  - `consortium-hal::gpio`: `InterruptMode<P>`, `Edge`, `EdgeSlot`, and
    `Input<'d, Async>` with `embedded_hal_async::digital::Wait`. The manifest edge is
    programmed once; a wait completes on an edge its handler recorded after it armed.
  - STM32MP2: generated `exti`/`exti_core` PAC blocks; each pad's `EXTI1_n` line and
    `EXTICR` value from `gen_peripherals.py`; a private EXTI driver on the CM33's
    `C2IMR1`. i.MX: pins select `ICR.IRQS` (interrupt 1) and set `ICR.LK`; the
    `GPIOn_1` handler reads and clears `ISFR[1]` only. The RGPIO `ICR` accessor was
    missing from the PAC because `parse_nxp.py` sized the byte-stride `PDR` array as
    four bytes per element; fixed, and `just pac-regen` reproduces the outputs.
  - Both public GPIO `on_interrupt` functions are gone.
  - `consortium-cfg`: `ExtiLine { controller, line }`, so CM0+ (EXTI2) and CM33/AP
    (EXTI1) lines no longer collide; `CFG0108` for `interrupt` on a CM0+ or flex
    controller pin; generated `assign_interrupt` and `Irqs` entries.
  - i.MX 93 secure stage: the pad record gains `icns` (48 bytes, stage ABI 2), and the
    pad claim sets `ICNS.NSE1` with `PCNS`. Not run on hardware.
  - Evidence: `EdgeSlot`, EXTI and RGPIO fake-register tests; trybuild in both HALs
    (wrong line, Linux's `GPIOn_0`, wait on a blocking input); the stage's host model
    and ELF tests; cfg snapshots, generated-code trybuild and diag cases.
- **SUP-D2.** Executors and utilities.
  - `[executor.<name>]` (`core`, `interrupt`, `priority`) runs an Embassy
    `InterruptExecutor` from a controller core's interrupt. Generated code owns the
    `static`, the vector in `__consortium_vectors` and the priority (set in `init()`
    under `Config::nvic`). `executors::<name>()` starts the executor and returns its
    `SendSpawner`. `CFG1001` rejects the following: a core with no generated interrupt
    table, an unknown or IRQSTEER-steered line, two executors on one line, and a line
    raised by a peripheral, doorbell, DMA channel, GPIO port, EXTI line or time-driver
    timer that something already claims. The firmware enables `embassy-executor`'s
    `executor-interrupt` feature.
  - `consortium_core::log` gains Embassy's `fmt.rs` shim: `panic!`, `unreachable!`,
    `todo!`, the `assert*`/`debug_assert*` family and `unwrap!`. They forward to
    `core` without `log-defmt` and to `defmt::panic!` with it, so a firmware panic
    message costs an interned string, not `core::fmt`. The chip HALs' runtime
    `.expect`, `panic!` and `unreachable!` calls use it.
  - `defmt::Format` derives on every public non-generic config, error and enum
    type in `consortium-hal`, `consortium-hal-imx9` and `consortium-hal-stm32mp2`,
    behind each crate's `defmt` feature. CAN `Frame` formats by hand, because
    `embedded_can::Id` has no `Format`. Each HAL's `defmt` now also enables
    `consortium-hal/defmt` and `embedded-hal/defmt-03`. Without that, the
    `log-defmt` backend could be selected while the HAL's types still lacked
    `Format`.
  - `consortium_hal_stm32mp2::uid::uid()` reads OTP words 5–7 from the BSEC shadow
    registers (U-Boot's `BSEC_OTP_SERIAL`). It checks each word's `OTPVLDR` flag and
    holds the BSEC clock claim for the read. `Uid::serial` prints the words as U-Boot's
    `serial#` does. `gen_peripherals.py` emits `BSEC_BASE` in the generated chip maps.
    The read depends on the boot firmware leaving the BSEC readable from the CM33, and
    has not been run on hardware. The i.MX 9 ID comes from the EdgeLock Enclave's
    `GET_INFO`, not a register, and is `SUP-D2.1`.
  - Evidence:
    - the shim's host tests;
    - BSEC register-image tests;
    - `cargo check` of both HALs for every chip with `defmt,rt` on thumbv8m;
    - the executor emitter's unit tests, the `cfg1001` diag case and the `stm32mp257`
      snapshot and generated-code trybuild;
    - a thumbv8m check of the emitted executor code against `embassy-executor` 0.10.

### Dec 20, 2026

- **`SUP-D5.1` SysTick on the i.MX 95/952 M7.** `annotate_chips.py` records each
  M7 dump's own System Manager root as a chip-level `core_clock` (`M7`, id 95 =
  `CLOCK_ROOT_M7` 54 + `CLOCK_NUM_SRC` 41 in imx-sm's `fsl_clock.h`, on both dies),
  `consortium_data::chipmap::ChipMap::core_clock` reads it, and `gen_peripherals.py`
  emits `SCMI_CORE_CLOCK`. The HAL's `clock::Clocks` snapshot keeps that rate
  beside the singletons' (`clock::CORE_CLOCK`, `clock::core_frequency`), and
  `systick::core_frequency()` serves it on i.MX 95/952 as it reads `m33_root` on
  i.MX 93. `consortium-cfg` no longer refuses `time_driver = "systick"` there: the
  SCMI snapshot reads the core clock whenever SysTick backs the core, and a map
  without the record is `CFG0901`. Only the two i.MX 95/952 chip dumps and
  singleton maps were regenerated (the annotation and generator steps of
  `pac-regen`, the rest reproduced byte for byte). Not run on hardware.

- **SUP-D5.** SysTick time driver.
  - `consortium_hal::time` (feature `time-driver`) holds `ReloadTimeDriver<C>`, an
    Embassy driver over any down-counting reload timer (`unsafe trait ReloadCounter`).
    Time is the counter extended in software, one lap per count to zero. An alarm past
    the current lap sets the next lap's reload, so time stays exact. An alarm inside it
    restarts the lap, losing the cycles between the read and the restart, as Zephyr's
    tickless `cortex_m_systick` does. Laps are never shorter than 50 µs, and idle laps
    are the full 2^24 cycles.
  - Each chip HAL's `systick` module implements the counter on SYST, `start` sets the
    exception priority and starts the driver, and `systick_time_driver!` installs it.
    `core_frequency()` reads the processor clock live: `ck_icn_hs_mcu` on the STM32MP2
    CM33, `ck_icn_ls_mcu` on the CM0+ (not yet confirmed on hardware), and `m33_root`
    (CCM root 3) on the i.MX 93.
  - `consortium-cfg`: `time_driver = "systick"` backs every controller core with its
    SysTick, which claims nothing (`TimeDriver.timer` is `None`). A core with no
    supported timer, the STM32MP25 CM0+, now falls back to its SysTick rather than
    getting no driver. Generated code installs the driver, calls `systick::start` at
    priority `0x80`, and defines the `SysTick` exception as a plain `extern "C"`
    symbol. On i.MX 95/952 `"systick"` is `CFG0901`: the M7's clock is a System
    Manager root whose id the chip data lacks yet (`SUP-D5.1`).
  - The i.MX 9 LPIT driver no longer registers itself: generated code emits
    `time_driver!(__CONSORTIUM_TIME_DRIVER)`, as on STM32MP2, so a SysTick core links
    one driver. The committed melt-pot firmware modules carry the new line.
  - Evidence:
    - ten host tests of `ReloadTimeDriver` against a cycle-level SysTick model: time
      across laps and cycle by cycle around a wrap, exact next-lap alarms, restarts,
      the shortest lap, the reload guard, idle laps and queued wakers;
    - the emitter's unit tests, the `systick_imx95` diag case, two IR tests, and the
      `stm32mp257` snapshot and generated-code trybuild (the CM0+ module);
    - thumbv8m links of the generated SysTick code against both HALs, with one
      `SysTick` symbol and no duplicate driver.
  - Not run on hardware.

### Dec 21, 2026

- **SUP-C1.8.** The STM32MP257F-DK board run passed every graded stage on the third run
  (A1–A12, M1–M8, P1–P5, R1; [log](../verification/log/dec-21-platform-runs.md)).
  - The first run of SUP-C's claim seam, live clock reads and pin lowering on the DK,
    and of CIPC v2 (session nonce, schema fingerprint) on any board.
  - The time base is right: TIM2 measures 199.97 MHz against the core's cycle counter,
    200 ms of Embassy time takes 200.2 ms of core cycles, and the 1 s period is 1.006 s
    on Linux's clock. The ~3× fast time base of Dec 5 is gone.
  - USART6 on PF13/PF14 (header pins 8 and 10) replaces UART5 on PG9/PG10, which are not
    on the 40-pin header; the runtime run's edge pair moved to the same pads.
  - The `HIL P1 svtor` probe is removed: reading `CA35SYSCFG` from the M33 is an illegal
    access to CA35SS (IAC ID 157), and OP-TEE panics and resets the board.
  - The board's OP-TEE leaves CID filtering off for most peripherals (Linux's RIFSC
    dump agrees with the M33's reads), so P1 refuses LPTIM1, secure and CID1, instead
    of TIM4.
  - Open from the run: the SUP-A4 I2C reborrow probe timed out once, and CIPC v2 can
    leave the primary's confirmation doorbell pending on the secondary.
- **SUP-C3.6.** The FRDM-IMX95 board run passed every graded stage
  ([log](../verification/log/dec-21-platform-runs.md#runs-1-and-2-platform-and-refusal-pass)).
  - `dist-platform`: A1–A13, M1–M9, P1–P4 and R1 (1.000035 s). Generated `init()` hands
    the SCMI agent to user code, and an async, doorbell-completed `CLOCK_RATE_GET`
    matches its snapshot (P1). LPUART3 is at its 24 MHz `expect`, LPIT1's BUSAON root
    at 400/3 MHz, and CAN1 at 24 MHz (P2). LPUART3 on SCMI-routed GPIO_IO14/15 loops
    64/64 bytes back (P3). The async LPUART3 from the generated `Irqs` masks, enables
    and re-masks its line and round-trips at 115200 and 230400 baud (P4).
  - `dist-refusal`: P5, LPI2C1's clock claim is refused as `NotGranted(Denied(-3))`
    (SCMI `DENIED`), since the System Manager keeps LPI2C1 for its PMIC bus.
  - Both are release builds: the debug builds no longer fit the CM7's 256 KiB code TCM.
- **SUP-C2.9.** The FRDM-IMX93 board run passed every graded stage, the
  `remoteproc` restart included ([log](../verification/log/dec-21-platform-runs.md#p7-warm-restart-investigation)).
  - The first board run of the generated secure stage. First boot: A1–A12, M1–M8,
    P1–P6 and R1 (0.999945 s); P1 reads CMSE ABI 2. `RESTART=1` (P7): fresh P1–P6 on
    the second start.
  - Linker: `.s_state` is inserted after `.got`, not `.bss`, which had moved `__ebss`
    below `__sbss`. `csti` now checks that `Reset`'s `.bss` and `.data` ranges run
    forwards and stay out of the stage's blocks.
  - Clocks: the first claim of a gate clears its CCM root's `OFF` bit, which Linux's
    `clk_disable_unused` had set, and the HAL's rate read ignores `OFF`.
  - Restart: the stage grants non-secure code only system TCM blocks 3–14 (`RAM`, with
    the stack) and 20–28 (`RAM2`). Blocks 15–19, 29 and 30 stay secure: granting any of
    them stopped the next start or reset the SoC. Block 30 (Linux's resource table) is
    `Owner::Bsp`, and `Session` refuses a custom region outside the two ranges. CCM's and
    ANATOP's MBC policy is `0x6644` (secure read/write, non-secure read-only), not
    `0x0044`, which reset the SoC on restart.
  - The prototype (`mcu/src/secure.rs`, `secure.s`) is deleted.
  - Not measured: decision 3's early start from U-Boot. It stays a proposal.

- **Package data for `SUP-F1`/`SUP-G2` (no item finished).**
  - `database/packages/` gains coordinates for 13 ST and NXP packages and ball maps
    for 20 parts. They cover every package, not only the two NXP boards in use.
  - The schema is `consortium_data::package`, and `tests/packages.rs` checks each map
    against its package.
  - Coordinates are `f64` micrometres, because FCBGA716-19x19 is a staggered array.
  - The physical fields a footprint needs (body, ball, land and drawing) are in the
    schema as optional, and no file fills them yet. The
    [SUP-F plan](../stale/sup-f-configurator.md#package-data-as-it-landed-2026-12-21)
    lists what remains.

### Dec 22, 2026

- **SUP-D5.2.** _Done._ A SysTick core never sleeps, on every family:
  - `csti` sets `CONSORTIUM_NEVER_SLEEP` (`consortium_data::config::NEVER_SLEEP_ENV`)
    on the `cargo build` and `cargo check` of a firmware whose time driver is SysTick;
  - `#[consortium_runtime_mcu::main]` then spawns a task that wakes itself on every
    poll, so the thread executor's `WFE` never sleeps;
  - `CFG0901`'s new `systick_never_sleeps` lint, a warning by default, says so per
    core and names the family timer.

  Cause: on the FRDM-IMX93 CM33, SysTick stopped, or its exception was taken late,
  while the core slept in `WFE`, even in GPC RUN with `SLEEPDEEP` clear. The DWT cycle
  counter kept time
  ([Runs 9–14](../verification/log/dec-21-platform-runs.md#run-14-the-trace-shows-systick-time-losing-to-the-cycle-counter-in-sleep)).
  SysTick is a fallback for a core whose timers are all taken, so the gate is not
  investigated. The secure stage's GPC RUN write, tried on Dec 21, is removed: the GPC
  never left RUN. Verified on the FRDM-IMX93 from a power-on reset
  ([Run 15](../verification/log/dec-21-platform-runs.md#run-15-the-never-sleep-image-passes)):
  D4's alarms are 31–33 µs late, and the 1 s period is 1,000,188 µs on Linux's clock.
  The DK's never-sleep image is built but not run (its sleeping run passed), and the
  i.MX 95 has no runtime run yet.

- **SUP-D1.8.** _Done._ GPIO edge interrupts pass on both boards: the STM32MP257F-DK
  ([Run 8](../verification/log/dec-21-platform-runs.md#run-8-the-runtime-run-passes))
  and the FRDM-IMX93
  ([Run 15](../verification/log/dec-21-platform-runs.md#run-15-the-never-sleep-image-passes)):
  100 toggles over a GPIO_IO05→GPIO_IO06 jumper, alternating, at most 32 µs from edge to
  wake, with the timeout, cancel and level-wait checks. This closes `SUP-D1`.
- **SUP-F1.1.** _Done._ The 11 ST and 9 NXP ball maps in
  `database/packages/ball-maps/` are inputs. `just pac-test` checks pad assignments
  for both vendors.
- **SUP-F1.2.** _Done._ All 13 packages have a
  [mechanical record](../support/chip-database/package-dimensions.md) with drawing
  references, body dimensions, ball diameter and collapsibility. `tests/packages.rs`
  checks that the balls fit the body and pitch and that all 20 maps agree with the
  coordinates. The check against the drawings stays with `SUP-G2`.
- **SUP-F1.3.** _Done._ NXP part numbers name their package, and `CFG0105` works on i.MX:
  - `parse_signals_nxp.py` reads each variant's part numbers from MCUX's
    `fsl_device_registers.h` and each pad's `packages` from the ball maps. i.MX packages
    use the coordinate file's name (`FCBGA306-11x11`), since i.MX 93 has two `FCBGA306`.
  - In a part, a lowercase `x` stands for any character (`MIMX9529xxVZx`).
  - `just pac-test` checks, for both vendors, that a pad is on exactly one ball of every
    package that lists it and on none of the others. This closes that part of `SUP-F1.1`.
  - The i.MX 95 balls match NXP's FRDM-IMX95 pin configuration.
  - The i.MX 93 melt-pot manifests now say `mimx9352xvv` (the FRDM's 11x11 package), and
    the i.MX 952 example part is corrected from `mimx9529avzxn` to `mimx95294avzxn`.
  - The new check found the i.MX 95 rich manifest using `GPIO_IO36`/`37`, which the
    FRDM's 15x15 package does not have. Its CM7 UART is now LPUART8 on `GPIO_IO12`/`13`,
    and the two probe pins are `GPIO_IO14`/`15`.

  `MIMX95N6CVY` resolves to no package, because there is no ball map for `VY`.

### Dec 23, 2026

- **SUP-F0.1 and SUP-F0.2.** The [clock view](../../content/guide/build-and-deploy.md#explore-the-clock-tree-pinout-and-ownership-grid)
  shares its node and owner data with the text and DOT renderers. The offline
  chart supports search, root paths and grant details. Existing text and DOT
  snapshots stayed identical.
- **SUP-F1.4.** `inspect` and `pipeline::inspect_for_linux` preserve the graph
  for read-only reports. The diagnostic fixtures compare inspection with
  compilation. Conflict tests check both grants, including generated claims.
- **SUP-F1.5 and SUP-F1.6.** The top-view pinout uses package coordinates and
  nominal dimensions. The ownership grid combines chip maps with claims and
  highlights errors. JSON snapshots cover all three rich manifests. Chrome
  rendered all nine offline pages from disk.
- **SUP-G3.1 through SUP-G3.4.** [KiCad 10 netlist checking](../../content/guide/build-and-deploy.md#check-a-kicad-schematic)
  covers the part, ball set, peripheral and GPIO assignments, ties and direct
  bus swaps. EDA uses `CFG1101` through `CFG1107` because executor diagnostics
  already use `CFG1001`. The KiCad 10.0.8 fixture identifies all seven assigned
  functions on the 424-ball STM32MP25. Tests mutate the export to isolate each
  code. A production schematic remains untested.
- **API changes.** `source::Origin::External` replaces `Origin::Bsp` for file and
  line labels. The [EDA lint settings](../../content/guide/manifest.md#lints)
  add two levels and a list of permitted ties. `config::Lints` now implements
  `Clone` without `Copy`. Editing stays in `SUP-F2`. KiCad symbol and footprint
  generation stay in `SUP-G1` and `SUP-G2`.
- **SUP-F.** All three JSON reports carry `schema`, `chip`, `view`, `stage`, `diagnostics` and
  `data`. The clock view contains `nodes`, the pinout contains `balls` and package
  dimensions in micrometres, and the grid contains `columns` and `rows`. Each row's
  cells follow column order. A cell or ball lists zero-based indices into the report's
  diagnostics. Grant paths retain string keys and numeric indices. Label ranges
  are byte offsets into the original manifest with an exclusive end.
- **SUP-F.** Clock rates and bounds are integers in hertz. The accompanying `display` strings
  use the Graphviz frequency formatter, so 32,768 Hz appears as 32.768 kHz and
  1,200,000,000 Hz appears as 1.2 GHz. Both ends of a range use the same unit.
- **SUP-F.** The stage describes the graph available to the view. A failed resolution can
  leave a resolved graph without generated grants. Conflicts found during freeze
  retain the remapped graph and both claims. Only successful compilation produces
  a `Frozen` for build emitters.
- **SUP-F.** The pinout uses `general`, `power`, `ground` and `special` ball kinds. Supply
  classification follows ST and NXP names. Sense, feedback, capacitor and reference
  terminals stay separate from supply rails. These colours are a display aid.

### Dec 24, 2026

- **SUP-E1.6.** Generated the STM32MP2 TIM PAC with basic, general-purpose,
  advanced and capture-input register views. The HAL uses typed fields for TIM
  and adds typed interrupts for input capture and PWM input. Register layouts
  follow RM0457, RM0506 and the pinned STM32CubeMP2 CMSIS headers.
- **SUP-E1.6.** Added i.MX 9 TPM quadrature and one-pulse modes. The register
  sequence follows the pinned MCUX device headers, the MCUXpresso TPM driver
  and the Linux i.MX TPM counter reset sequence. The
  [HWCHK-E1.6 board runs](../verification/index.md#timer-loopback) are pending.
- **SUP-E1.5.** Enabled the 20-entry enhanced RX FIFO on i.MX 93/95/952,
  with a legacy RX FIFO path for classic CAN. Both HALs program standard and
  extended identifier filters at construction, support FIFO-ordered TX, and
  carry up to 64 bytes per CAN FD frame. STM32MP2 CAN_SRAM use scales with the
  frame format, filter table and FIFO depth. Register sequences follow the
  pinned MCUX device headers, the [MCUXpresso FlexCAN driver](https://github.com/nxp-mcuxpresso/legacy-mcux-sdk/blob/main/drivers/flexcan/fsl_flexcan.c),
  [Linux FlexCAN](https://github.com/torvalds/linux/blob/master/drivers/net/can/flexcan/flexcan-core.c),
  [RM0457](https://docs.dirba.io/rm0457-stm32mp23-25/83-controller-area-network-with-flexible-data-rate-fdcan/),
  [RM0506](https://www.st.com/resource/en/reference_manual/rm0506-stm32mp21xx-advanced-armbased-3264bit-mpus-stmicroelectronics.pdf)
  and the pinned STM32CubeMP2 CMSIS headers. The
  [HWCHK-E1.5 board runs](../verification/index.md#can-loopback) are pending.
- **SUP-E1.4.** Added MP25 LPDMA channel bindings, typed request routes and
  OP-TEE RIF grants. Both DMA HALs apply transfer priority and build finite
  scatter-gather lists. Register layouts and linking follow the pinned
  STM32CubeMP2 and NXP MCUX headers, [RM0457 HPDMA](https://docs.dirba.io/rm0457-stm32mp23-25/27-high-performance-direct-memory-access-controller-hpdma/),
  [RM0457 LPDMA](https://docs.dirba.io/rm0457-stm32mp23-25/28-low-power-direct-memory-access-controller-lpdma/),
  [NXP AN14726](https://www.nxp.com/docs/en/application-note/AN14726.pdf),
  [Linux eDMA](https://github.com/torvalds/linux/blob/master/drivers/dma/fsl-edma-common.h)
  and [Embassy's eDMA builder](https://github.com/embassy-rs/embassy/blob/main/embassy-mcxa/src/dma.rs).
  The [HWCHK-E1.4 board runs](../verification/index.md#dma-scatter) are pending.
- **SUP-E1.1.** Added configurable framing and line controls, the `Uart9`
  word API, idle-terminated reads, typed UART DMA and circular DMA receive.
  Register programming follows the pinned MCUX LPUART header and
  [STM32MP2 RM0457 USART](https://docs.dirba.io/rm0457-stm32mp23-25/78-universal-synchronous-asynchronous-receiver-transmitter-usar/).
  The [HWCHK-E1.1 board runs](../verification/index.md#uart-loopback) are pending.

### Dec 25, 2026

- **SUP-C3.8.** The System Manager snippet grants `IRQSTEER_M7 OWNER` once when
  M7 peripherals use steered interrupts. The i.MX 952 LPSPI9 snapshot and tests
  cover shared grants, AP ownership and the existing FRDM configuration.
  This completes SUP-C. [BRD-A2](../roadmap/archive/2026/boards.md#brd-a-hardware-evaluation) remains open.

- **SUP-E1.2.** Added typed SPI words, DMA, single-direction and half-duplex
  operation, hardware chip select and a DMA target. STM32MP2 also gains hardware
  CRC and circular I²S streams. Register sequences follow RM0457, the
  [NXP LPSPI driver documentation](https://mcuxpresso.nxp.com/api_doc/dev/721/group__lpspi__driver.html)
  and [Linux STM32 SPI](https://github.com/torvalds/linux/blob/master/drivers/spi/spi-stm32.c).
- **SUP-E1.3.** Added rise/fall-aware timing through Fast-mode Plus, typed async
  DMA and an asynchronous target with seven- and ten-bit address matching.
  The timing models use RM0457 and the Linux drivers for
  [STM32 I²C](https://github.com/torvalds/linux/blob/master/drivers/i2c/busses/i2c-stm32f7.c)
  and [i.MX LPI2C](https://github.com/torvalds/linux/blob/master/drivers/i2c/busses/i2c-imx-lpi2c.c).
- **SUP-E1.1.** Exposed single-wire transmit direction on i.MX `Uart9`. Flush
  queued words before returning the shared pin to receive mode.
- **SUP-E1.5.** Use dual-ID FDCAN filters with identical identifiers for exact
  standard and extended matches. [STM32 FDCAN AN5348](https://www.st.com/resource/en/application_note/an5348-introduction-to-fdcan-peripherals-for-stm32-mcus-stmicroelectronics.pdf)

### Dec 30, 2026

- **SUP-E1.1 to E1.6.** Each driver check [passed](../verification/log/dec-30-hardware-evaluation.md) on at least one board. UART, CAN loopback and timers passed on STM32MP25 and i.MX 93, SPI and I²C on STM32MP25, DMA scatter on i.MX 93.
  The runs found three driver bugs: STM32MP2 CAN timing, i.MX 93 eDMA4 channel spacing and the i.MX 9 quadrature counter. Follow-ups are in [SUP-F](../roadmap/support.md#sup-f-remaining-driver-checks).
- **SUP-D2.1.** The ELE UID passed on the FRDM-IMX95 by polling and by interrupt. i.MX 93 continues in [EXP-C3](../roadmap/expansion.md#imx-93) and i.MX 952 in SUP-C3.1.
- **Secure stage.** The i.MX 93 secure stage restores the resource table that the
  boot ROM overwrites. It also records secure faults for Linux to read, and a
  [forced fault](../verification/log/dec-30-hardware-evaluation.md#step-219-secure-fault-record)
  confirmed the record on the FRDM-IMX93.

### ELE UID (SUP-D2.1)

The i.MX 9 HAL reads the four UID words through GET_INFO. The PAC pipeline
derives the six missing i.MX 95 ELE windows from System Manager data and checks
the M7 interrupt assignments on both 95 and 952. Host tests exercise framing,
invalid records, timeouts and interrupt delivery. The three firmware targets
compile. The [FRDM-IMX95 suite](../verification/index.md#ele-uid-sup-d21)
builds with the NXP RPMsg tree. It passed on the FRDM-IMX95 on 30 December 2026.
