# SUP-C1 STM32MP2: Implementation Plan

_Written 2026-12-07, before implementation, against `9d5bdd9`. Item SUP-C1 of the
[roadmap](../roadmap.md#sup-c-one-family-at-a-time). Estimate:
about 2.5–3 weeks. SUP-C1.0 was implemented on 2026-12-08. Clock and pad claims through
`consortium-hal` are tracked in SUP-C1.3._

STM32MP2 goes first because it has no secure stage and no SCMI, so the parts every family
shares are built where there are fewest unknowns. They are:

- the doorbell split;
- the claim seam;
- the clock snapshot and `frequency()`;
- the time-driver install in generated code;
- `init()` pin lowering;
- the Linux device-tree side of ownership (SUP-C0.4).
  The [i.MX 93](sup-c2-imx93.md) and
  [i.MX 95/952](sup-c3-imx95.md) plans build on them.

When this step is done:

- SUP-C1.0 moved the Type-A singleton constructors to the chip HALs. The register
  models stay in `consortium-core`, and the Linux application uses them over UIO;
- clocks and pads are claimed through `consortium-hal::claim`, a seam whose backend the
  chip HAL holds. On STM32MP2 it is the HAL's built-in register backend: `rcc::enable`
  after the RIFSC CID check, and the register pad applier (SUP-C0.1, SUP-C1.6's check). The M33
  never changes a clock rate. Generated `init()` then checks the clocks against the
  build-time snapshot (SUP-C0.2's check);
- drivers read their kernel clock with `T::frequency()` instead of taking `clock_hz`
  (SUP-C0.2, STM32MP2's half);
- the time driver takes TIM2's live rate. On the DK, a 1 s `Timer` lasts 1 s, not
  0.33 s. Generated code installs the driver, so the HAL's `time-driver-gp-tim` feature
  and `Config::time_driver` are gone;
- generated `init()` applies the manifest's pads with `assign_pins!`, and hands out named
  GPIO pins and `Assigned` peripherals and bus devices (SUP-C0.3 lowering);
- a driver constructor refuses an instance or DMA channel whose RIF CID is not the M33's,
  instead of failing silently (SUP-C1.6's check);
- a `clock = <Hz>` request on an M33 peripheral is rejected at build time, as on every
  family; the manifest describes the board's clock chain, and `expect` checks it;
- `csti build` stages a RIF snippet with a report in `dist/platform/`, and `consortium.dtsi` keeps Linux off M33-owned peripherals, pins and
  DMA channels (SUP-C1.6's renderer, SUP-C0.4).

## Where things stand

Checked against `9d5bdd9`:

- **Time driver.** `timer_driver::bringup` writes `TIM2CFGR` through a hard-coded RCC
  base (`0x4420_0000`) and assumes `TIM2_CLOCK_HZ = 64_000_000`
  (`hal-stm32mp2/src/timer_driver.rs:373`). `init_timer(peri, clock_hz)` already takes
  any rate, so only the source of the rate is wrong. `emit/rust/time.rs` emits
  `bringup(__p.TIM2)`, the vector and the timestamp. `CFG0901` accepts only TIM2.
- **Clocks.** The SUP-B clock resolver gives every gate and explicit PLL a node. Rates
  are `Stated`, or `Derived` under an explicit PLL. A request is not resolved through
  muxes and dividers yet, and nothing imports the board's flexgen. `<NAME>_CLOCK_HZ` and
  `<NAME>_FREQUENCY` are emitted as constants (`emit/rust/peripheral.rs:112`). Drivers in
  `uart`, `spi`, `i2c`, `i3c`, `can`, `lptim`, `timer/*` and `timer_driver` take
  `clock_hz`.
- **PAC before SUP-C1.2.** It had `rcc` (and `rcc_stm32mp21`), but no RIFSC, RISAF, RISAB or IAC
  blocks.
- **Pins.** The HAL side is done: pad singletons, `PinFor`, the register `PadApplier`,
  `assign_pins!`, `Assigned` and bus devices. The IR has `Driver` pins and devices and a
  `Gpio` function. No emitter calls `assign_pins!` yet.
- **Linux DTS.** `emit/linux` disables a base node only when a UIO doorbell window
  conflicts with it (`render_fragment`). There is no `pinctrl`, `gpio-line-names`,
  `gpio-keys`/`gpio-leds` or `dma-channel-mask` output.
- **The DK's boot firmware.** ST's reference project
  (`references/stm32mp257f-dk/CA35/DeviceTree/stm32mp257f-dk/optee-os/*-mx-rif.dtsi`)
  gives CID2 I2C1, TIM2, TIM6, UART5 (PG9/PG10), USART6, ADC3 and the PH6 LED. That file
  is _not_ exactly the board's running configuration: it gives TIM3 to CID1, but the
  SUP-A1 DMA check ran TIM3 from the M33 on Dec 3. The plan reads the running
  configuration from the M33 itself (SUP-C1.2) and does not trust either file.

## Constraints

- **SUP-R comes after SUP-C** (decided 2026-12-07). Every board run below starts
  from a power-on reset, with a cold reset between attempts, as the
  [HIL procedure](../hil/index.md#known-limits) already requires.
- **The board image does not change.** HIL runs boot the board's own Yocto image and
  `references/dts/stm32mp257f-dk.dts`. Neither the generated `consortium.dtsi` nor the
  RIF snippet is installed on the board in this step. They are checked on
  the host (snapshots, `dtc`, and a comparison with the reference files), and the board
  run uses only resources the running OP-TEE already gives the M33.
- **No interim code.** The `bringup` constant, the HAL features and the
  `*_CLOCK_HZ`/`*_FREQUENCY` constants are removed, not kept beside the new path.

## Decisions to confirm

1. **Where the board's flexgen rates come from** _(decided 2026-12-10: the manifest
   describes them)_. TF-A/OP-TEE program the tree, so a `[clock.<node>]` entry with
   settings on this family describes what the board firmware programs. It claims
   nothing, as an oscillator's `rate` describes the fitted crystal. No firmware file is
   read: the only board-tree import stays the base tree's `clk_hse` fixed clock. See
   [Board clock declarations](../cfg/pipeline.md#board-clock-declarations).
   - Node kinds: `Oscillator`, `Pll`, `Root` (a flexgen channel: XBAR source,
     pre-divider, final divider), `Divider` (LSMCU, APBx, `TIMGxPRE`, which may double),
     `Mux` (ADC `KERSEL` and the few other kernel muxes) and `Gate` (`PERxCFGR`).
   - `source` is the selection on every kind that has one. A root takes `div`, its
     total division, or `prediv` ∈ {1, 2, 4, 1024} and `findiv` ∈ 1..=64 as written
     in `FLEXGEN_CFG`. Divisors are values, not register codes.
   - A declared chain gives `Derived` rates down from the oscillator, so `expect`, the
     node limits and PLL recomputation under another crystal work at build time.
     `rate = <Hz>` on a board node is the shorthand when the chain is unknown: a
     `Stated` rate, baked and checked only at runtime.
   - Only the path from each owned gate up to the first known node is needed. The first
     node with an unknown rate is named in a note ("declare `[clock.ck_flexgen_09]`, or
     add `expect`"). The rate is then read live and the runtime check still runs.
   - `owner` on a declared node is `CFG0811`: no core claims a board clock.
   - Drift between the manifest and the board's `-rcc.dtsi` is caught by the runtime
     check. SUP-D devkit presets can ship each board's declarations.
2. **`frequency()` from a snapshot or from live reads** _(done in SUP-C1.1)_. Both, as the
   pipeline note's table says. A baked constant when the rate is `Fixed`/`Derived`/`Board`/`Stated`,
   and a live read of RCC otherwise. The HAL's `rcc::Clocks` reader serves both the
   runtime check and the `Unknown` case, so there is one formula per node.
3. **The CID check's failure mode** _(done in SUP-C1.2)_. The safe constructors return
   `NotOwned` (each driver's `ConfigError::NotOwned`). In the claim seam the check is
   the register backend's first step, so a refusal is `ClaimError::NotGranted`.
4. **Rate requests** _(decided 2026-12-08: rejected; extended to every family on
   2026-12-10)_. A `clock = <Hz>` request or a pinned `source` on a controller-core
   peripheral is `CFG0811` on STM32MP2, i.MX 93 and i.MX 95/952 alike, with a hint to
   use `expect`. `expect` and `tolerance` are accepted. The controller core only gates
   and ungates: no claim backend changes a rate or a parent, and no RCC snippet is
   emitted. The board declarations (decision 1) still matter: they give the snapshot
   its rates and let `expect` be checked at build time. Changing a kernel clock is a
   board change, made by hand ([step 3 below](#granting-resources-on-the-board)). A
   rate the controller core needs is its firmware's to change, through the A-core over
   its own IPC channel or, on i.MX 95/952, a direct `consortium-pmi-scmi` call;
   Consortium standardizes neither until a use case asks
   ([pipeline note](../cfg/pipeline.md#clocks)).
5. **Where claims happen** _(decided 2026-12-08: constructors)_. Driver constructors call
   `claim::enable::<T>()` before their first register access, and `Drop` calls
   `claim::disable::<T>()`, as Embassy drivers do with RCC. A refusal is
   `ConfigError::NotGranted`. Generated `init()` then installs the backend and no longer
   lists per-peripheral enables. The `*_raw` paths claim too, and dropping a driver
   releases its gate. Drivers are built by user code, though, so a refusal surfaces at
   the user's constructor rather than as an `init()` panic naming the manifest entry.
   The resource is named in the error (`ConfigError::NotGranted` carries the
   `ClaimError`), and the build-time checks have already matched the manifest against
   the platform's grants. The alternative not taken was one `claim::enable::<T>()` per
   owned peripheral in generated `init()`: closer to the original plan, but `Drop`
   would never release a clock and hand-written code would bypass it. Decision 3's CID
   check becomes the register backend's first step.

## Steps

| Step      | Contents                                                                 | Evidence                                                             | Estimate   |
| --------- | ------------------------------------------------------------------------ | -------------------------------------------------------------------- | ---------- |
| SUP-C1.0  | **Done.** Chip HALs own the bell singleton constructors                  | HAL and core tests, cfg snapshots, firmware and app graph checks     | 1 day      |
| SUP-C1.1  | RCC clock reader and gate table in the HAL; `frequency()` on drivers     | fake-MMIO tests against RM0457 formulas; `just test hal host`        | 3–4 days   |
| SUP-C1.2  | **Done.** RIF register blocks and live CID checks                        | `just pac-verify`, HAL trybuild and fake-MMIO tests, Cortex-M checks | 2 days     |
| SUP-C1.3  | Claim seam (a); clock chains, board declarations, `CFG0811`; check (b)   | IR and `--emit clocks` snapshots; `tests/diag/`; fake backend        | 3–4 days   |
| SUP-C1.4  | Time driver from generated code; features and knob removed; other TIMs   | generated-module snapshots; host tests of the 16-bit path            | 1 day      |
| SUP-C1.5  | Bank claims, pad refusals (a); pin lowering, GPIO, `Assigned` (b)        | HAL host tests; generated-module snapshots; melt-pot builds          | 2.5 days   |
| SUP-C1.6  | `emit::platform::stm32mp2`: RIF plan, RIF snippet, report                | snapshot tests; diff against the DK reference `-rif.dtsi`            | 2–3 days   |
| SUP-C1.7  | SUP-C0.4: disabled nodes, `pinctrl`, GPIO names and consumers, DMA masks | snapshot tests; `dtc` compile of the wrapper in the container        | 1.5–2 days |
| SUP-C1.8  | Board run on the STM32MP257F-DK (`HIL P<n>`)                             | dated log entry                                                      | 1–1.5 days |
| **Total** |                                                                          |                                                                      | **~3 wks** |

SUP-C1.0 established the dependency graph for the remaining steps.
SUP-C1.1 and SUP-C1.2 are independent HAL changes. SUP-C1.3 needs SUP-C1.1's gate table
and SUP-C1.2's CID check, SUP-C1.4 needs SUP-C1.3's snapshot, and SUP-C1.6 needs SUP-C1.2's register model for the
names it prints. SUP-C1.5a needs SUP-C1.3a's seam, SUP-C1.5b needs SUP-C1.5a, and SUP-C1.7 depends only on
SUP-B's IR.

### SUP-C1.0: doorbell constructors move to the chip HALs

**Implemented 2026-12-08.** Each chip HAL depends on `consortium-core` and forwards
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

### SUP-C1.1: the RCC clock reader

- `hal-stm32mp2::rcc` (new module): `Clocks`, a read-only view of the tree computed from
  the live registers. It covers the PLL outputs (`PLLxCFGR*`), the flexgen crossbar
  (`XBARxCFGR`, `PREDIVxCFGR`, `FINDIVxCFGR`), and the oscillators (`HSERDY`, MSI's
  `FREQSEL`). Each formula cites RM0457 (MP25/23) or RM0506 (MP21) by section. Following
  `embassy-mcxa/src/clocks`, a node's rate is a function of its parent's.
- **Gates.** `gen_peripherals.py` emits a per-instance `const RCC: Gate` (the
  `<PERx>CFGR` offset and the `EN`/`LPEN`/`RST` bits) from the chip dump's `clock.rcc`
  record, which SUP-A2 already annotates. `rcc::enable(Gate)`/`reset(Gate)` keep a reference
  count for gates several instances share on one core, such as a GPIO bank serving pins of
  several functions.
- **`frequency()`.** Each `Instance` gains `fn frequency() -> Hertz`. It returns the
  baked snapshot value when generated `init()` has installed one, and the reader's live
  value otherwise. Every `clock_hz` argument goes away in both async and blocking
  constructors and in `SetConfig`. The `*_raw` constructors keep an explicit rate
  override for code with no generated module.
- **Tests:** fake-MMIO register images taken from the DK's `-rcc.dtsi` settings, checked
  against rates computed by hand from the manual's formulas. One test per formula and
  one per die.

### SUP-C1.2: RIF registers and the CID check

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

### SUP-C1.3: clock resolution and generated claims

SUP-C1.3 lands in two parts: the HAL seam and driver claims first (SUP-C1.3a), then the
`consortium-cfg` half (SUP-C1.3b).

**SUP-C1.3a was implemented on 2026-12-10.** What landed, and where it differs from the
bullets below:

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

**SUP-C1.3b was implemented on 2026-12-10.** The chip database resolves STM32MP2
kernel and bus clocks through flexgen outputs, dividers and muxes. Board declarations
feed the generated RCC snapshot and grant no ownership. `CFG0811` rejects a
controller-core rate request or source on every family, and `CFG0812` catches derived
rates outside the documented STM32MP2 limits. Generated STM32MP2 `init()` checks live
rates and declared PLL settings after installing the snapshot. The Linux fragment
emits the HSE frequency and mode when the manifest declares it.

Implementation scope follows the [pipeline note's SUP-C list](../cfg/pipeline.md#stages):

- chain data for kernel clocks behind a mux (FDCAN, the ADCs and others that carry a gate
  but no `clock_root`), in `consortium-data`, checked by `pac-test`, so every owned
  peripheral's kernel clock resolves to a node the snapshot and `expect` can read;
- `CFG0811` for a `clock = <Hz>` or pinned `source` on a controller-core peripheral, and
  for `owner` on a board clock declaration (decision 4);
- board clock declarations (decision 1): `Root`, `Divider` and `Mux` settings beside
  the existing PLL parameters, as descriptions rather than claims, giving `Derived`
  rates; `rate = <Hz>` on a board node as a `Stated` rate; recomputation of declared
  PLLs under a declared oscillator, and the reference/VCO and per-node limits from
  `consortium-data` (new `CFG08xx` codes as needed); the note naming the first
  undeclared node on an owned peripheral's path;
- the HSE override in `consortium.dtsi` (`&clk_hse { clock-frequency; st,digbypass; }`);
- **The claim seam** (SUP-C1.3a), in the HAL, shared by every family. It gates and ungates
  only: no backend changes a rate or a parent. Backends implement it, so
  the edges keep pointing one way: backends depend on `consortium-hal`, and no chip HAL
  depends on a backend.

  ```rust
  // consortium-hal::claim
  pub struct ClockKey(pub u32);   // per chip: RCC gate index, LPCG offset, SCMI clock id
  pub enum ClaimError { NotGranted, NoBackend, Busy, TimedOut, Denied(i32) }
  pub trait ClaimBackend: PadApplier {
      fn clock_enable(&mut self, key: ClockKey) -> Result<(), ClaimError>;
      fn clock_disable(&mut self, key: ClockKey) -> Result<(), ClaimError>;
  }
  ```

  - **Each chip HAL** holds the installed backend in a critical-section slot
    (`claim::install`/`take`, replacing `hal-imx9::pinctrl::install_applier`/
    `take_applier`). It counts references per key, calling the backend only on the
    first enable and the last disable, and exposes `claim::enable::<T>()`/
    `disable::<T>()` over a generated `Claimable` impl per instance (`const CLOCK:
ClockKey`).
  - **`assign_pins!`** uses the installed backend as its applier.
  - **On STM32MP2** the default, used when nothing is installed, is the built-in
    register backend: the RIFSC CID check (SUP-C1.2), then `rcc::enable`/`disable`, and
    `pinctrl::Registers` for pads.
  - **The other backends** come later: `consortium-pmi-cmse` on i.MX 93
    ([SUP-C2.5](sup-c2-imx93.md#sup-c25-the-services-and-the-cmse-backend)), and
    `consortium-pmi-scmi` on i.MX 95/952
    ([SUP-C3.2/SUP-C3.3](sup-c3-imx95.md#sup-c32-pins-over-scmi)).
  - The seam is blocking only, because constructors are synchronous. The PMI
    `ClockProvider` impls stay in the PMI crates for runtime use.
  - Host tests use a fake backend: reference counts, a refusal, `NoBackend`, and
    `take` while busy.

- **Claims in drivers** (decision 5): each constructor that consumes a
  gated instance calls `claim::enable::<T>()` before its first register access and
  maps a refusal to `ConfigError::NotGranted`. `Drop` releases it. The doorbell
  constructors from SUP-C1.0 and the time driver claim the same way.
- **generated `init()`**: the backend is the built-in one, so nothing is installed on
  this family, and `init()` emits no per-peripheral enables. The snapshot is installed, then the runtime check reads
  every `expect` and every baked `Board` or `Stated` rate through `rcc::Clocks`. The
  `Config` gains `clock_check: ClockCheck` (`Panic` under `debug_assertions`, else `Log`;
  `Off` skips the reads). A mismatch logs the node, the expected range and the measured
  rate.

### SUP-C1.4: the time driver from generated code

**SUP-C1.4 was implemented on 2026-12-10.** The generated firmware module invokes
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

`CFG0901` keeps TIM3/4/5/12/15 gated on hardware validation. SUP-C1.8 runs TIM2 and one
16-bit timer the running RIF gives the M33. TIM6 lacks capture/compare channels and
cannot back the driver.

### SUP-C1.5: `init()` pin lowering

As [Pin Assignment, SUP-C](pin-assignment.md#sup-c03-lowering-one-family-at-a-time)
lists. It lands in two parts, split as SUP-C1.3 was (planned 2026-12-10): a HAL half every
family needs (SUP-C1.5a), then the shared codegen (SUP-C1.5b).

#### SUP-C1.5a: bank claims and pad refusals, in every chip HAL

- **GPIO bank clocks go through the claim seam.** An assigned pin holds a `Claim` on
  its bank and releases it on drop; the seam's counts cover a bank shared by several
  pins and functions. Today they bypass it: `hal-imx9`'s `gpio::assign_inner` calls
  `clock::ungate(P::Bank::LPCG)` directly, which cannot be refused or released, and
  STM32MP2 pins claim no RCC gate at all.
- **Bank keys, by family**, from the chip dumps' `clock` records:
  - STM32MP2: the bank's RCC gate (`GPIOxCFGR`), as SUP-C1.3a's drivers use;
  - i.MX 93: the bank's LPCG offset (`GPIO1` is `0x8880`). This brings i.MX 93's
    `Claimable` key generation forward from SUP-C2.5, for GPIO banks and every other
    instance alike, since `gen_peripherals.py` emits them together. The CMSE backend
    still lands in SUP-C2.5; until then the claim falls back to today's register write;
  - i.MX 95/952 and the STM32MP25 CM0+'s GPIOZ: the dumps list no clock for the
    banks, so they have no key and the pin claims nothing. Only the pad goes through
    the backend.
- **A refused pad panics with its manifest entry, on every family.** Only STM32MP2's
  register applier cannot fail. The i.MX 93 CMSE call and the i.MX 95 SCMI call can
  refuse, so `assign_pins!`'s error carries the signal and pad, and generated code
  panics with one shared form (`peripheral.lpuart5.pin.tx: not granted`).
- Host tests: a bank claimed once for two pins and released after the last; a fake
  backend refusing a pad; the i.MX 93 key table against the `LPCG` table.

#### SUP-C1.5b: generated pin lowering

Shared codegen, landing here once:

- one `assign_pins!(&__p.<INST>, { KEY: __p.<PAD> => [config…], … })` per owned driver,
  before the instance moves into `Peripherals`, with a refusal panicking as SUP-C1.5a
  describes;
- named GPIO fields built from `gpio::Assigned` with mode, polarity, `initial` and pad
  config;
- `Assigned` peripheral fields carrying each instance's `HwConfig`, and one `Assigned`
  device field per bus device. These replace `*_CLOCK_HZ`/`*_FREQUENCY`;
- the melt-pot MCU crates updated to the new fields (`dma_check.rs`, `i2c_check.rs`).

`assign_pins!` goes through the installed backend, so the output is the same on every
family; what differs is when it can run. STM32MP2 runs it on the register fallback,
and i.MX 93 on the secure IOMUXC fallback until SUP-C2.5's CMSE backend, with no codegen
change. i.MX 95/952 has no fallback (the System Manager owns IOMUXC), so a pin there
would panic with `NoApplier` at boot until SUP-C3.2's SCMI backend: its pin lowering is
refused at build time until then. Snapshots cover every family; board runs follow each
family's backend.

### SUP-C1.6: the RIF snippet

`emit::platform::stm32mp2`, the first platform backend, in two steps:

- **Plan:** map each M33 grant to its RIF unit: the RIFSC index for peripherals,
  `RIF_IOPORT_PIN` per pad, the HPDMA channel CIDs, IPCC channels, and RISAF/RISAB regions for the IPC and debug
  windows (merging adjacent grants). A grant no unit can express is a plan diagnostic
  carrying its origin.
- **Artifact:** `dist/platform/stm32mp2-rif.dtsi.snippet` with each entry in the
  reference project's `RIFPROT(...)` shape, commented with the manifest key that asked
  for it, plus `dist/platform/README` (the report): which list property each entry
  belongs in, and which entries the board file must _not_ give elsewhere. No RCC RIF
  resource is emitted: gating is filtered by the peripheral's RIFSC entry, and the M33
  configures no kernel clock (decision 4).
- **Check against the reference:** a test that renders the melt-pot manifest and asserts
  every entry is present, with the same CID, in the DK reference `-rif.dtsi`. That is what
  makes "the board already grants this" a host-side fact.

### SUP-C1.7: Linux exclusion (SUP-C0.4)

In `consortium.dtsi`, from the IR:

- `status = "disabled"` on the node of every peripheral a controller core owns, found by
  address in the resolved base tree. A `pinctrl` hog on its pads is a board-DTS conflict
  already (`CFG0111`);
- `pinctrl` groups with generic pinconf for `ap`-owned pins with a consumer;
  `gpio-line-names` per bank; `gpio-keys`/`gpio-leds` nodes for `use`;
- `dma-channel-mask` on the HPDMA nodes for channels owned elsewhere.

The board does not boot this tree in this step, so the evidence is snapshots and a `dtc`
compile of the wrapper against the OpenSTLinux checkout in `just linux-full`. The
melt-pot output is also compared with what `references/dts/stm32mp257f-dk.dts` does by
hand. This code is shared: the i.MX plans add only their pad encodings.

### SUP-C1.8: the board run

A new `examples/melt-pot/stm32mp25/Consortium.platform.toml` (the bring-up manifest
plus owned resources), built to `dist-platform`. The firmware prints graded `HIL P<n>`
stages after `init()` and before the IPC stages, and `run.sh` learns to grade them. Owned
resources are chosen from what the running RIF gives CID2, read by `HIL P1`.

- **`HIL P1` ownership.** For each owned resource, log its RIFSC CID, and check that the
  generated `init()` CID check passed. Also try to read SYSCFG's M33 secure vector register and log the result,
  or that it is not readable from non-secure state. This confirms (or not) that a boot
  firmware image owns the M33's secure side, which the reserved secure backend assumes. Then build one driver on an instance the reference
  configuration gives to CID1 (TIM4) through `*_raw`, and expect `NotOwned` (or
  `NotGranted` from its claim), not a fault.
- **`HIL P2` clocks.** The runtime check passes, and each owned node's snapshot and live
  rate are logged. TIM2's measured rate is logged too, which settles the 3× question with
  a number.
- **`HIL P3` time base.** The application timestamps ten sensor frames on Linux's clock.
  `run.sh` grades the mean interval at 1.00 s ± 2%. Today it would read 0.33 s and fail.
  Repeat with `time_driver = "<16-bit timer>"` if P1 shows one owned, as a second build.
- **`HIL P4` pins.** UART5 on PG9/PG10 from `[peripheral.uart5] pin.tx/pin.rx`: the
  firmware reads back `MODER`/`AFRH` for both pads and checks they match the `PinFor`
  mux. It then sends 64 bytes and waits for `TC`. With a jumper from PG9 to PG10 on the
  expansion header, it also compares the received bytes; without one, that sub-check is
  skipped and says so.
- **`HIL P5` GPIO.** The orange LED (PH6) as a named active-low `Output`: logical `high`
  must read `ODR` bit 6 low, and the LED is visible. A named `Input` with a pull-up reads
  `high` with nothing attached.
- **Carried from SUP-A:** the I2C check re-runs on the new fields, with no
  hand-written RCC write in `i2c_check.rs`.

Done when P1–P5 pass from a cold boot, and the run is logged in
`docs/book/src/maintenance/log/`.

## Granting resources on the board

The board image is fixed for SUP-C, but this is how a resource the M33 does not own
today is given to it. On this family the grant is RIF, configured by OP-TEE (and, for
early clocks, TF-A) from their own device trees. SUP-C1.6's snippets hold the entries; these
steps put them on the board.

**1. Find the boot-firmware tree.** The DK's trees come from an STM32CubeMX project:
`references/stm32mp257f-dk/CA35/DeviceTree/stm32mp257f-dk/` has one directory per
component (`tf-a/`, `optee-os/`, `u-boot/`, `kernel/`). OP-TEE's board file,
`optee-os/stm32mp257f-stm32mp257f-dk-mx.dts`, includes three files Consortium's entries
go into:

| File               | Holds                                                                                          |
| ------------------ | ---------------------------------------------------------------------------------------------- |
| `…-mx-rif.dtsi`    | every RIF list: `&rifsc`, `&gpioa`…`&gpioz`, `&hpdma1`–`3`, `&ipcc1`, `&rcc`, RISAF/RISAB      |
| `…-mx-rcc.dtsi`    | `st,pll*` and `st,flexgen` (OP-TEE's copy is the complete one)                                 |
| `…-mx-resmem.dtsi` | reserved-memory nodes (`ipc_shmem`, `cm33_cube_fw`, …) whose RISAF entries are in the RIF file |

That reference project is not exactly what the DK runs (it gives TIM3 to CID1, but the
M33 drove TIM3 on Dec 3), so start from the tree your image was built from, and use
`HIL P1`'s CID dump to see what is running.

**2. Edit the RIF lists.** Each list is one property, so an entry is _replaced_ in
place, never appended: a second entry for the same ID is a duplicate, and an include
that re-defines the property replaces the whole list. Each entry is
`RIFPROT(<id>, <semaphore list>, <lock>, <sec>, <priv>, <cid>, <semaphore>, <cfen>)`.
For a resource the M33 owns, copy the shape ST uses for its CM33 resources: CID2,
non-secure, filtering on.

```dts
/* &rifsc: the peripheral */
RIFPROT(STM32MP25_RIFSC_UART5_ID, RIF_UNUSED, RIF_UNLOCK, RIF_NSEC, RIF_NPRIV, RIF_CID2, RIF_SEM_DIS, RIF_CFEN)
/* &gpiog: each pad, by pin number in its bank */
RIFPROT(RIF_IOPORT_PIN(9), RIF_UNUSED, RIF_UNLOCK, RIF_NSEC, RIF_NPRIV, RIF_CID2, RIF_SEM_DIS, RIF_CFEN) /* PG9 */
/* &hpdma3: a DMA channel */
RIFPROT(RIF_HPDMA_CHANNEL(0), RIF_UNUSED, RIF_UNLOCK, RIF_NSEC, RIF_PRIV, RIF_CID2, RIF_SEM_DIS, RIF_CFEN)
```

The M33 only gates its clocks (decision 4), so it needs no `RIF_RCC_RESOURCE(n)` entry
under `&rcc`: the `PERxCFGR` write is filtered by the peripheral's RIFSC entry above. Shared memory is a `RISAFPROT(...)` on the
reserved-memory node, with both CIDs in the read and write lists, as `&ipc_shmem`
already has. SUP-C1.6's snippet prints each entry with the list it belongs in and the
manifest key that asked for it.

**3. Change the kernel clock by hand, if the board's rate does not suit.** Consortium
emits nothing for this (decision 4). Edit the channel's
`FLEXGEN_CFG(<channel>, <XBAR source>, <prediv>, <findiv>)` in OP-TEE's `-mx-rcc.dtsi`.
TF-A's copy lists only the channels needed before OP-TEE runs (15 of OP-TEE's 39 on
the DK), and an M33 peripheral is never one of them. Every peripheral on that channel
changes with it (USART3 and UART5 share one on MP25), including Linux's. Then write the
new rate as `expect` on the peripheral's clock, so the build and the runtime check
catch a board that did not take the change.

**4. Keep Linux off it.** In the Linux tree the board boots (for HIL,
`references/dts/stm32mp257f-dk.dts`), disable the peripheral's node and remove its
`pinctrl-*` properties. Linux's GPIO driver must not claim the pads either: a pad with
another CID ignores Linux's writes, so a hog there fails silently. SUP-C1.7's generated
`consortium.dtsi` does this for boards that boot it.

**5. Rebuild the boot firmware.** With OpenSTLinux, a CubeMX project is built through
`meta-st-stm32mp-addons`: the project's trees go under that layer's `mx/` directory, and
the machine configuration names them with `CUBEMX_PROJECT` (the path, relative to the
layer), `CUBEMX_DTB` (the file stem, `stm32mp257f-stm32mp257f-dk-mx` here) and
`CUBEMX_PROJECT_NAME`, as ST's
[device tree guide](https://wiki.st.com/stm32mpu/wiki/How_to_compile_the_device_tree_with_the_Distribution_Package)
describes. Then rebuild TF-A, OP-TEE and the FIP that packs them (the OP-TEE and TF-A
recipes, `optee-os-stm32mp` and `tf-a-stm32mp`, in OpenSTLinux), or the whole image. ST's
community threads report edits under `mx/` that were not picked up, so run
`bitbake -c cleansstate` on both recipes after an edit, and check the timestamp of the
FIP in `deploy/images/`.

**6. Flash and check.** Flash the FIP partitions (or the full image) with
STM32CubeProgrammer's flash layout, or write a new SD card from the layout. Then run
`HIL P1` from SUP-C1.8, which logs each owned resource's CID as the M33 reads it. A
resource still showing CID1 means the new OP-TEE did not boot or the entry was
overridden by a later list.

## Out of scope

- Installing the snippets or generated tree on the board, and complete `-rif.dtsi`/
  `-rcc.dtsi` files: SUP-D4.
- Shared (no CID) or A-core-secure pins: rejected, per the roadmap's
  question 2.
- EXTI and `Input<'d, Async>`: SUP-D1.
- STM32MP21/23 and the CM0+: host-tested per die. No board run.
- The `consortium-pmi-cmse` secure backend for the M33: reserved, see
  [STM32MP2: Reserved](../pmi/secure-stage.md#stm32mp2-reserved).
- Changing a flexgen channel or PLL, from the M33 or through a generated snippet. A
  requested rate is rejected (decision 4).
