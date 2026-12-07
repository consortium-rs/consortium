# Stage C, STM32MP2: Implementation Plan

_Written 2026-12-07, before implementation, against `9d5bdd9`. Stage C, step 9 of the
[implementation order](implementation-order.md#stage-c-one-family-at-a-time). Estimate:
about 2–2.5 weeks._

STM32MP2 goes first because it has no secure stage and no SCMI, so the parts every family
shares are built where there are fewest unknowns. They are the clock snapshot and
`frequency()`, the time-driver install in generated code, `init()` pin lowering, and the
Linux device-tree side of ownership (P6.5). The [i.MX 93](stage-c-imx93.md) and
[i.MX 95/952](stage-c-imx95.md) plans build on them.

When this step is done:

- generated `init()` enables the RCC gate of every peripheral the manifest gives the M33,
  then checks its clocks against the build-time snapshot (P2.2, and P2.3's check);
- drivers read their kernel clock with `T::frequency()` instead of taking `clock_hz`
  (P2.3, STM32MP2's half of P3.4);
- the time driver takes TIM2's live rate. On the DK, a 1 s `Timer` lasts 1 s, not
  0.33 s. Generated code installs the driver, so the HAL's `time-driver-gp-tim` feature
  and `Config::time_driver` are gone;
- generated `init()` applies the manifest's pads with `assign_pins!`, and hands out named
  GPIO pins and `Assigned` peripherals and bus devices (P2.4 lowering);
- a driver constructor refuses an instance or DMA channel whose RIF CID is not the M33's,
  instead of failing silently (P6.2's check);
- `csti build` stages a RIF snippet and a flexgen snippet with a report in
  `dist/platform/`, and `consortium.dtsi` keeps Linux off M33-owned peripherals, pins and
  DMA channels (P6.2's renderer, P6.5).

## Where things stand

Checked against `9d5bdd9`:

- **Time driver.** `timer_driver::bringup` writes `TIM2CFGR` through a hard-coded RCC
  base (`0x4420_0000`) and assumes `TIM2_CLOCK_HZ = 64_000_000`
  (`hal-stm32mp2/src/timer_driver.rs:373`). `init_timer(peri, clock_hz)` already takes
  any rate, so only the source of the rate is wrong. `emit/rust/time.rs` emits
  `bringup(__p.TIM2)`, the vector and the timestamp. `CFG0901` accepts only TIM2.
- **Clocks.** The stage B clock resolver gives every gate and explicit PLL a node. Rates
  are `Stated`, or `Derived` under an explicit PLL. A request is not resolved through
  muxes and dividers yet, and nothing imports the board's flexgen. `<NAME>_CLOCK_HZ` and
  `<NAME>_FREQUENCY` are emitted as constants (`emit/rust/peripheral.rs:112`). Drivers in
  `uart`, `spi`, `i2c`, `i3c`, `can`, `lptim`, `timer/*` and `timer_driver` take
  `clock_hz`.
- **PAC.** It has `rcc` (and `rcc_stm32mp21`), but no RIFSC, RISAF, RISAB or IAC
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
  P2.5 DMA check ran TIM3 from the M33 on Dec 3. The plan reads the running
  configuration from the M33 itself (C9.2) and does not trust either file.

## Constraints

- **Track R comes after stage C** (decided 2026-12-07). Every board run below starts
  from a power-on reset, with a cold reset between attempts, as the
  [HIL procedure](../hil/index.md#known-limits) already requires.
- **The board image does not change.** HIL runs boot the board's own Yocto image and
  `references/dts/stm32mp257f-dk.dts`. Neither the generated `consortium.dtsi` nor the
  RIF and flexgen snippets are installed on the board in this step. They are checked on
  the host (snapshots, `dtc`, and a comparison with the reference files), and the board
  run uses only resources the running OP-TEE already gives the M33.
- **No interim code.** The `bringup` constant, the HAL features and the
  `*_CLOCK_HZ`/`*_FREQUENCY` constants are removed, not kept beside the new path.

## Decisions to confirm

1. **Where the board's flexgen rates come from.** The `bsp` resolver imports the Linux
   base tree, but flexgen and PLL settings live in TF-A's and OP-TEE's `-rcc.dtsi`, which
   Linux reaches only through SCMI clocks. Proposal: add an optional
   `[dts] firmware = "<path to the board's OP-TEE -rcc.dtsi>"` input that the `bsp`
   resolver parses for `st,pll` and `st,flexgen` as `Board` rates. Without it, a rate stays
   `Unknown` and the M33 reads it live, which is always possible on this family. The
   alternative is to leave every rate `Unknown` and rely on live reads plus `expect`. That
   is simpler, but it gives up the build-time checks.
2. **`frequency()` from a snapshot or from live reads.** Proposal: both, as the pipeline
   note's table says. A baked constant when the rate is `Fixed`/`Derived`/`Board`/`Stated`,
   and a live read of RCC otherwise. The HAL's `rcc::Clocks` reader serves both the
   runtime check and the `Unknown` case, so there is one formula per node.
3. **The CID check's failure mode.** Proposal: the safe constructors return
   `Err(ConfigError::NotOwned { cid })`, and generated `init()` checks every owned
   resource once and panics with the resource's name. The constructor check stays for
   hand-written code.

## Steps

| Step      | Contents                                                                   | Evidence                                                      | Estimate     |
| --------- | -------------------------------------------------------------------------- | ------------------------------------------------------------- | ------------ |
| C9.1      | RCC clock reader and gate table in the HAL; `frequency()` on drivers       | fake-MMIO tests against RM0457 formulas; `just test hal host` | 3–4 days     |
| C9.2      | RIFSC/RISAF/RISAB/IAC PAC blocks; the CID check                            | `just pac-verify`; trybuild/fake-MMIO tests                   | 2 days       |
| C9.3      | Clock resolution, flexgen import, limits; generated gates, snapshot, check | IR and `--emit clocks` snapshots; `tests/diag/` cases         | 2–3 days     |
| C9.4      | Time driver from generated code; features and knob removed; other TIMs     | generated-module snapshots; host tests of the 16-bit path     | 1 day        |
| C9.5      | `init()` pin lowering: `assign_pins!`, named GPIO, `Assigned` fields       | generated-module snapshots; melt-pot builds                   | 2 days       |
| C9.6      | `emit::platform::stm32mp2`: RIF plan, RIF and flexgen snippets, report     | snapshot tests; diff against the DK reference `-rif.dtsi`     | 2–3 days     |
| C9.7      | P6.5: disabled nodes, `pinctrl`, GPIO names and consumers, DMA masks       | snapshot tests; `dtc` compile of the wrapper in the container | 1.5–2 days   |
| C9.8      | Board run on the STM32MP257F-DK (`HIL P<n>`)                               | dated log entry                                               | 1–1.5 days   |
| **Total** |                                                                            |                                                               | **~2.5 wks** |

C9.1 and C9.2 are independent HAL work and can land in either order. C9.3 needs C9.1's
gate table, C9.4 needs C9.3's snapshot, and C9.6 needs C9.2's register model for the
names it prints. C9.5 and C9.7 depend only on stage B's IR.

### C9.1: the RCC clock reader

- `hal-stm32mp2::rcc` (new module): `Clocks`, a read-only view of the tree computed from
  the live registers. It covers the PLL outputs (`PLLxCFGR*`), the flexgen crossbar
  (`XBARxCFGR`, `PREDIVxCFGR`, `FINDIVxCFGR`), and the oscillators (`HSERDY`, MSI's
  `FREQSEL`). Each formula cites RM0457 (MP25/23) or RM0506 (MP21) by section. Following
  `embassy-mcxa/src/clocks`, a node's rate is a function of its parent's.
- **Gates.** `gen_peripherals.py` emits a per-instance `const RCC: Gate` (the
  `<PERx>CFGR` offset and the `EN`/`LPEN`/`RST` bits) from the chip dump's `clock.rcc`
  record, which P2.1 already annotates. `rcc::enable(Gate)`/`reset(Gate)` keep a reference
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

### C9.2: RIF registers and the CID check

- `scripts/pac` brings in RIFSC, RISAF, RISAB and IAC from ST's CM33 header, as Phase 5
  lists, with IR patches where the header's types are wrong. Also the per-channel
  `CCIDCFGR` of HPDMA, if the DMA IR lacks it.
- `rif::cid_of(Rifsc index)`, and the HPDMA channel's own CID field, read through the
  non-secure alias the M33 already uses. `embassy-stm32/src/rif.rs` is the register model
  to follow.
- Every safe constructor checks its instance before the first register write, and DMA
  constructors check their channel. A resource whose `CFEN` is set with another CID is
  `NotOwned`. A resource with CID filtering off is accepted with a `defmt` warning, since
  every CID can reach it. The check costs one read per constructor.
- This doubles as the probe that reads the board's _running_ RIF configuration, which
  C9.8 uses.

### C9.3: clock resolution and generated gates

In `consortium-cfg`, per the [pipeline note's stage C list](../cfg/pipeline.md#stages):

- chain data for kernel clocks behind a mux (FDCAN, the ADCs and others that carry a gate
  but no `clock_root`), in `consortium-data`, checked by `pac-test`;
- request resolution through muxes and integer dividers to the nearest node the board
  runs, so requested rates become `Derived`. A rate no chain reaches is an error giving
  the closest reachable rate (`CFG0807`);
- the flexgen and PLL import (decision 1) as `Board` rates, recomputation of board PLLs
  under a declared oscillator, and the reference/VCO and per-node limits from
  `consortium-data` (new `CFG08xx` codes as needed);
- the HSE override in `consortium.dtsi` (`&clk_hse { clock-frequency; st,digbypass; }`);
- **generated `init()`**: one `rcc::enable` per owned `[peripheral.*]`, emitted before the
  driver fields are built. Then the snapshot is installed, then the runtime check reads
  every requested node, every `expect` and every `Stated` rate through `rcc::Clocks`. The
  `Config` gains `clock_check: ClockCheck` (`Panic` under `debug_assertions`, else `Log`;
  `Off` skips the reads). A mismatch logs the node, the expected range and the measured
  rate.

### C9.4: the time driver from generated code

- `emit/rust/time.rs` emits a TIM2 gate enable, then
  `init_timer(__p.TIM2, TIM2::frequency())`, then the NVIC priority and enable that
  `bringup` used to do. `bringup` and its constants are deleted.
- `time-driver-gp-tim` goes away. The HAL always contains the driver's code and installs
  the global `embassy-time-driver` only through a `time_driver!` macro that the generated
  module invokes once, so a binary without generated code installs nothing.
  `Config::time_driver` is removed (the manifest is the only switch).
- `CFG0901` accepts TIM3/4/5/12/15 once each has run on hardware. C9.8 runs TIM2 and one
  16-bit timer the running RIF gives the M33 (TIM6 has no capture/compare, so it is not a
  candidate; see C9.8). The rest stay rejected with a note until they have run.

### C9.5: `init()` pin lowering

As [Pin Assignment, stage C](pin-assignment.md#stage-c-lowering-one-family-at-a-time)
lists. This is shared codegen and lands here once:

- one `assign_pins!(&__p.<INST>, { KEY: __p.<PAD> => [config…], … })?` per owned driver,
  before the instance moves into `Peripherals`. The register applier cannot fail, so the
  `?` reduces to an `expect` naming the manifest entry;
- named GPIO fields built from `gpio::Assigned` with mode, polarity, `initial` and pad
  config;
- `Assigned` peripheral fields carrying each instance's `HwConfig`, and one `Assigned`
  device field per bus device. These replace `*_CLOCK_HZ`/`*_FREQUENCY`;
- the GPIO bank gates the pins imply, through C9.1's reference counts;
- the melt-pot MCU crates updated to the new fields (`dma_check.rs`, `i2c_check.rs`).

### C9.6: the RIF and flexgen snippets

`emit::platform::stm32mp2`, the first platform backend, in two steps:

- **Plan:** map each M33 grant to its RIF unit: the RIFSC index for peripherals,
  `RIF_IOPORT_PIN` per pad, the RCC RIF resources for gates and claimed flexgen channels,
  the HPDMA channel CIDs, IPCC channels, and RISAF/RISAB regions for the IPC and debug
  windows (merging adjacent grants). A grant no unit can express is a plan diagnostic
  carrying its origin.
- **Artifact:** `dist/platform/stm32mp2-rif.dtsi.snippet` with each entry in the
  reference project's `RIFPROT(...)` shape, commented with the manifest key that asked
  for it, plus `dist/platform/README` (the report): which list property each entry
  belongs in, and which entries the board file must _not_ give elsewhere. A flexgen
  snippet holds `FLEXGEN_CFG` entries for claimed channels, and a rate the board's PLLs
  cannot reach was already an error in C9.3.
- **Check against the reference:** a test that renders the melt-pot manifest and asserts
  every entry is present, with the same CID, in the DK reference `-rif.dtsi`. That is what
  makes "the board already grants this" a host-side fact.

### C9.7: Linux exclusion (P6.5)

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

### C9.8: the board run

A new `examples/melt-pot/stm32mp25/Consortium.platform.toml` (the bring-up manifest
plus owned resources), built to `dist-platform`. The firmware prints graded `HIL P<n>`
stages after `init()` and before the IPC stages, and `run.sh` learns to grade them. Owned
resources are chosen from what the running RIF gives CID2, read by `HIL P1`.

- **`HIL P1` ownership.** For each owned resource, log its RIFSC CID, and check that the
  generated `init()` CID check passed. Then build one driver on an instance the reference
  configuration gives to CID1 (TIM4) through `*_raw`, and expect `NotOwned`, not a fault.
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
- **Carried from stage A:** the I2C check re-runs on the new fields, with no
  hand-written RCC write in `i2c_check.rs`.

Done when P1–P5 pass from a cold boot, and the run is logged in
`docs/book/src/maintenance/log/`.

## Granting resources on the board

The board image is fixed for stage C, but this is how a resource the M33 does not own
today is given to it. On this family the grant is RIF, configured by OP-TEE (and, for
early clocks, TF-A) from their own device trees. C9.6's snippets hold the entries; these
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

A kernel clock the M33 must configure, rather than only gate, is an `RIF_RCC_RESOURCE(n)`
entry under `&rcc`. Gating does not need one: the `PERxCFGR` write is filtered by the
peripheral's RIFSC entry above. Shared memory is a `RISAFPROT(...)` on the
reserved-memory node, with both CIDs in the read and write lists, as `&ipc_shmem`
already has. C9.6's snippet prints each entry with the list it belongs in and the
manifest key that asked for it.

**3. Set the kernel clock, if a rate was requested.** Edit the channel's
`FLEXGEN_CFG(<channel>, <XBAR source>, <prediv>, <findiv>)` in OP-TEE's `-mx-rcc.dtsi`.
TF-A's copy lists only the channels needed before OP-TEE runs (15 of OP-TEE's 39 on
the DK), and an M33 peripheral is never one of them. Two peripherals on one channel
share it, which C9.3 already rejects when their requests differ.

**4. Keep Linux off it.** In the Linux tree the board boots (for HIL,
`references/dts/stm32mp257f-dk.dts`), disable the peripheral's node and remove its
`pinctrl-*` properties. Linux's GPIO driver must not claim the pads either: a pad with
another CID ignores Linux's writes, so a hog there fails silently. C9.7's generated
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
`HIL P1` from C9.8, which logs each owned resource's CID as the M33 reads it. A
resource still showing CID1 means the new OP-TEE did not boot or the entry was
overridden by a later list.

## Out of scope

- Installing the snippets or generated tree on the board, and complete `-rif.dtsi`/
  `-rcc.dtsi` files: stage D, step 15.
- Shared (no CID) or A-core-secure pins: rejected, per the implementation order's
  question 2.
- EXTI and `Input<'d, Async>`: stage D, step 12.
- STM32MP21/23 and the CM0+: host-tested per die. No board run.
