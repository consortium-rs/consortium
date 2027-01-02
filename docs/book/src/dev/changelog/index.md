# Project Changelog

One timeline of what Consortium completed and when, from the first commit on
2026-02-16 to today, rebuilt from the full commit history on 2026-12-11.

- **Dates** are the day a change reached `main`. Hardware results use the date of the
  run, from the [engineering logs](../verification/log/index.md).
- **IDs** follow the [roadmap year](../roadmap/index.md#reading-older-ids). See the [2026 archive](../roadmap/archive/2026/index.md) for original IDs. Work from before the roadmap existed
  (before 2026-10-04) has none, except where a roadmap item later took it over.
- **Detail** lives in each layer's changelog: [Toolchain](toolchain.md) for `TCH`, [Support](support.md) for `SUP`,
  [Communication](communication.md) for `COM`, [Expansion](expansion.md) for `EXP`,
  [Board Verification](boards.md) for `BRD` and [Maintenance](maintenance.md) for `CLN`.
  This page has one line per milestone and links there.
- **PR numbers** link to `consortium-rs/consortium`. Early work went straight to `main`
  and has none. The PAC generator was developed in a separate `hampu-pac` repository
  from 2026-04-19 and merged with its history on 2026-07-02.

Areas: **Core** (regions, doorbells, transport traits), **IPC** (transports, channels,
codecs), **cfg** (manifest, pipeline, generated code), **HAL** (PACs, chip HALs, data),
**PMI**, **dbg**, **TEE**, **HMI**, **CLI** (`csti`, builder, release), **HIL**.

## Unreleased

- **2027-01-02** **Data/cfg/builder/CLI.** `TCH-A1` `[board]` replaces `[profile] devkit` and `[dts]`. The build writes one resolved Linux
  device tree and a report that traces its grants, reservations and disabled nodes. ([Toolchain](toolchain.md))
- **2027-01-02** **HIL.** On the FRDM-IMX93 Linux could read the M33's secure RAM and reach its ELE mailbox. The secure side closed both, also
  across a restart of the M33, through a temporary patch that is not in the tree. See the [log](../verification/log/jan-2-secure-link.md#close-run).
- **2027-01-02** **HIL.** `EXP-C4.5` The FRDM-IMX93's secure stage closes its RAM and the M33's ELE mailbox to Linux. So does the C firmware example. ([Expansion](expansion.md))
- **2027-01-02** **HIL.** `EXP-C3.5` The FRDM-IMX93's M33 read its chip ID from ELE through the secure side, by polling and by
  interrupt, through a temporary patch that is not in the tree. See the [log](../verification/log/jan-2-secure-link.md#chip-id-run).
- **2027-01-02** **HIL.** `EXP-C4.1` Sealed Rust code ran on the secure side of the FRDM-IMX93's M33, through a temporary patch that is
  not in the tree.
- **2027-01-02** **Data/cfg.** `TCH-I1.1` i.MX 91 data and manifests without a real-time
  core. An endpoint for a core the chip lacks is now an error on every chip.
- **2027-01-02** **CLI.** `csti new` has a Linux-only i.MX 91 template, for the FRDM-IMX91.
  It has not run on hardware.
- **2027-01-02** **Data/HAL.** `TCH-I2.1`, `SUP-C3.2.1` i.MX 937 data and PAC _started_, best effort:
  no public manual, some values inferred, never run.
- **CLI.** `csti new --chip` takes a family and its suffixes, and asks for the ones you
  leave out. The manifest records the part up to its package letters. Templates now cover
  every line of STM32MP21, STM32MP23, STM32MP25, i.MX 93, i.MX 95 and i.MX 952. The
  STM32MP21, STM32MP23 and i.MX 952 templates have not run on hardware.
- **Book.** One Introduction page replaces six, and the six layer references are now one
  [Reference](../../content/reference/index.md) chapter. Old addresses redirect.
- **Data.** STM32MP21 has a firmware memory layout, from ST's `stm32mp215f-dk` reserved
  memory. Before this, `csti` could not plan its firmware.
- **CLI.** Projects for the i.MX 95 now list `consortium-pmi-scmi`, which their generated
  firmware code needs. Without it the firmware did not compile.

## Releases

| Version | Date       | Highlights                                                                  |
| ------- | ---------- | --------------------------------------------------------------------------- |
| v0.2.0  | 2026-07-30 | First crates.io publication: IPC, cfg pipeline, HAL, TEE, HMI, `csti build` |
| v0.3.0  | 2026-08-08 | Embassy-shaped bring-up, generated interrupt vectors                        |
| v0.4.0  | 2026-10-03 | i.MX 93 runs; shared-memory acknowledgements; `csti check`                  |
| v0.5.0  | 2026-10-31 | One Type-A bell protocol; HIL green on MP25 and i.MX 93; `csti new`         |
| v0.6.0  | 2026-11-07 | Signal databases, `consortium-core`, the SCMI agent, i.MX 95 bring-up       |
| v0.7.0  | 2026-12-05 | Typed HAL (`SUP-A`): typed DMA, interrupts, pins                            |
| v0.8.0  | 2026-12-22 | Generated platform setup, CIPC v2 reconnection, and SysTick support         |
| v0.9.0  | 2026-12-31 | RPMsg and wired channels, wider HAL drivers, December board runs            |

### v0.9.0

This release adds RPMsg and wired links beside shared memory, and adds the main missing features to the UART, SPI, I²C, CAN, DMA and timer drivers.

- **Channels.** The manifest can now declare RPMsg, UART, CAN and CAN FD channels. RPMsg runs over Linux remoteproc, works with C peers and survives a firmware restart. Debug logs can use it too.
- **Drivers.** UART adds flow control, RS-485 and circular DMA receive. SPI and I²C add typed DMA, and SPI adds target mode. CAN adds FD frames and acceptance filters. DMA adds scatter-gather, and timers add capture, quadrature and one-pulse modes.
- **Tooling.** `csti` shows the clock tree, package pinouts and resource ownership, and `csti eda check` compares a KiCad netlist with the manifest. Cargo and rust-analyzer now generate endpoint code automatically under `target/`.
- **Correctness.** TLA+, herd7, loom, Kani and Stateright check the shared-memory protocol and its wait paths. They exposed a reconnect stall and several ordering and acknowledgement races, now fixed.
- **Boards.** RPMsg, shared memory and platform setup [passed](boards.md#december-30-2026) on STM32MP257F-DK, FRDM-IMX93 and FRDM-IMX95.

**Upgrading:**

- Rename the transport crates: `consortium-ipc-transport-memory` to `consortium-ipc-memory`, `consortium-ipc-transport-uart` to `consortium-ipc-uart` and `consortium-ipc-transport-fdcan` to `consortium-ipc-can`. `consortium-dbg` is now `consortium-dbg-memory`, with `consortium-dbg-rpmsg` beside it.
- On i.MX 93, rebuild and deploy the firmware, application and device tree together. The M33 now uses side A of MU1 and MU2.
- Rebuild PocketJS bundles for 0.18.

**Not run on hardware:** wired UART and CAN links between boards, STM32MP25 DMA scatter-gather, the i.MX 93 UART and timer suites with the new MU sides, and modes such as RS-485 and SPI target.

**Known issue:** `consortium-hmi-pocket` uses PocketJS 0.18, whose JavaScript engine (`rquickjs-sys` 0.14) has [memory-safety bugs](https://rustsec.org/advisories/RUSTSEC-2026-0709). Run only app bundles you trust. The fix needs a PocketJS release that accepts `rquickjs` 0.15. v0.8.0 has the same issue.

### v0.8.0

This release moves platform setup into generated code. The manifest now decides which core owns each clock, pin, peripheral and DMA channel, and `init()` applies it.

- **Platform setup.** On STM32MP2, `init()` checks RIF ownership and claims clocks and sets pins. On i.MX 93, a small secure stage grants the M33 its resources through the TRDC. On i.MX 95, clocks and pins go through the System Manager over SCMI. The build also writes the matching RIF or System Manager configuration snippet.
- **Reconnection.** CIPC v2 adds a session handshake, so shared-memory channels recover when either side restarts. Both sides compare schema fingerprints when they connect.
- **HAL.** GPIO inputs can wait for edges asynchronously. The manifest can declare interrupt executors, and SysTick can drive the time base where no other timer is available.
- **Architecture.** The workspace is consolidated from 45 crates into four layers over a [contract kernel](../architecture.md). `csti check` can show resource ownership.
- **Boards.** The platform suites passed on all three boards, including a `remoteproc` restart on FRDM-IMX93.

**Upgrading:** the crate consolidation changes dependency names. Codecs, logging and typed channels are now in `consortium-core`, and all macros are in `consortium-macros`. `TrustedArchive` and `LPIT1_RATE` are gone. See the [crate consolidation notes](maintenance.md#dec-16-2026).

## February–March 2026: Inception

- **2026-02-16** Repository created.
- **2026-03-22** **Core/IPC.** The first traits, the SRAM, DDR and serial regions, a UIO
  crate and a bare-metal shared-memory transport, with tests and a blueprint
  ([#1](https://github.com/consortium-rs/consortium/pull/1), [#2](https://github.com/consortium-rs/consortium/pull/2)).
- **2026-03-29** **cfg.** First chip information and configuration model.

## April 2026: Exploration across every subsystem

Skeletons for each subsystem, most later rewritten.

- **2026-04-01** **CLI/TEE.** Firmware and application bundler; TEE skeleton and its
  first proc macros (extended 04-04, typed `#[tee_command]` parameters 04-05,
  [#7](https://github.com/consortium-rs/consortium/pull/7)).
- **2026-04-04** **IPC.** Design of the async message-passing IPC system
  ([#6](https://github.com/consortium-rs/consortium/pull/6)).
- **2026-04-05** **Core.** HSEM and MU doorbells
  ([#9](https://github.com/consortium-rs/consortium/pull/9),
  [#13](https://github.com/consortium-rs/consortium/pull/13)); A-core chip map;
  OP-TEE build in the bundler ([#12](https://github.com/consortium-rs/consortium/pull/12)).
- **2026-04-06** **cfg.** Peripheral configuration and PAC generation design
  ([#14](https://github.com/consortium-rs/consortium/pull/14), closed 04-08,
  [#15](https://github.com/consortium-rs/consortium/pull/15)).
- **2026-04-09** **Core.** Undefined behaviour removed from A-core register access
  ([#16](https://github.com/consortium-rs/consortium/pull/16)); MU moved to general-purpose
  interrupts ([#17](https://github.com/consortium-rs/consortium/pull/17)); first i.MX 95
  support. The mdBook starts.
- **2026-04-10** **IPC/TEE.** Runtime init for the MCU and the application; prost and rkyv
  codecs; TEE serialization of any codec; the embedded-hal GPIO doorbell. HSEM corrected
  to lock-then-unlock. Licence changed to Apache-2.0.
- **2026-04-12** **cfg.** Resource-partition subsystem (RPI), IOMUX database and the first
  `Session` checks.
- **2026-04-19** **HAL.** PAC generator started (in `hampu-pac`): chiptool YAML from vendor
  headers, CCM and LPUART first.
- **2026-04-25** **IPC/dbg.** One memory-based transport for UIO and bare metal (from
  04-20); the debug descriptor and `defmt` logger; HAMPU overview.

## May 2026

- **2026-05-09** **IPC.** `IpcSafe`: IPC types must be safe across cores.

## June 2026: Consolidation and test infrastructure

- **2026-06-11** **IPC/TEE.** Shared-memory integration test; codecs in one crate; TEE type
  conversion moved from macros into runtime code; macros split into facade and `-impl`
  crates with trybuild and insta; ls-lint, insta and taplo.
- **2026-06-12** **CLI.** Host tests in CI. **IPC.** `consortium-codec` as its own crate.
  **HMI.** `cogcore` bindings (published 06-13, safe wrapper 06-13).
- **2026-06-14** **Core.** STM32MP2 IPCC doorbell. **dbg.** Host client. **cfg.** A DTS
  AST, parser and code generator. **IPC.** `TrustedArchive` derive.
- **2026-06-18** **IPC.** Split transports and the deadlock fix; Embassy and waker tests.
- **2026-06-20** **HMI.** The HMI skeleton (bridge naming 06-22, Linux-only 06-23).
- **2026-06-23** **TEE.** UUID taken from `Consortium.toml`. **IPC.** No `std` tie between
  the A-core and M-core sides.
- **2026-06-24** **cfg.** Shared `syn` helpers crate. **Core.** UIO and `mmap` in the runtime.
- **2026-06-25** **Core.** MU, HSEM and IPCC doorbells rewritten.
- **2026-06-26** **cfg.** Chip lookup database; `Consortium.toml` reworked.
- **2026-06-27–28** **cfg.** Manifest to UIO, MU RF interrupts, M-core NVIC init, codec
  contracts, then full IPC and UIO code generation.
- **2026-06-30** **dbg.** Host-side logging.

## July 2026: Build pipeline, HAL and the first board

- **2026-07-01** **CLI.** The build pipeline in `consortium-cli` and `consortium-builder`
  (today `csti build`), with deploy and systemd staging.
- **2026-07-02** **HAL.** `hampu-pac` merged into the repository; Embassy added as a submodule.
- **2026-07-03–04** **HAL.** First drivers: time driver, DMA, UART, I2C, GPIO.
  **dbg.** Panic handler.
- **2026-07-06–11** **HIL.** STM32MP257F-DK bring-up: UIO compiled into the kernel (07-06)
  and read/written (07-09), the M33 powered through remoteproc (07-10), the M33 woken
  through the NVIC (07-11). Engineering logs start. Debug data from the M33 and an
  A-core-to-M-core interrupt work (07-11).
- **2026-07-13** **IPC.** UART transport, first step (embedded backend 07-17). **CLI.**
  `csti.dev` landing page.
- **2026-07-19** **HAL.** CAN and SPI for STM32MP2 and i.MX 9. **HMI.** PocketJS engine
  (supported 07-21, input abstraction 07-22).
- **2026-07-22** **CLI.** Linux builds on macOS through Apple `container`.
- **2026-07-23** **HIL.** First full HIL pass on the MP25: the A-core waits for and
  handles interrupts (merged 07-24).
- **2026-07-24** **HAL.** Timers and I3C on both families.
- **2026-07-27** **Core.** The `Connect` trait.
- **2026-07-30** **CLI.** Publishing workflow; **v0.2.0**.

## August 2026: Embassy shape and wired transports

- **2026-08-06** **HMI.** Pointer and touch input to PocketJS
  ([#31](https://github.com/consortium-rs/consortium/pull/31)). **Core.** Cached and
  uncached regions ([#32](https://github.com/consortium-rs/consortium/pull/32)).
- **2026-08-07** **cfg.** Embassy-shaped bring-up: `init(Config)`, `Peripherals`,
  `Channels` ([#33](https://github.com/consortium-rs/consortium/pull/33)).
- **2026-08-08** **cfg.** Generated vectors through `#[interrupt]`
  ([#34](https://github.com/consortium-rs/consortium/pull/34)); **v0.3.0**. **CLI.**
  `csti fetch` and `--offline` ([#35](https://github.com/consortium-rs/consortium/pull/35)).
  **IPC.** Segmenting FDCAN transport ([#36](https://github.com/consortium-rs/consortium/pull/36)).
- **2026-08-09** **Core.** `Doorbell::wait` as RPITIT, per-line waker tests
  ([#37](https://github.com/consortium-rs/consortium/pull/37),
  [#38](https://github.com/consortium-rs/consortium/pull/38)).
- **2026-08-12** **cfg.** `memory.x` generated ([#39](https://github.com/consortium-rs/consortium/pull/39)).

## September–October 2026: The second family

- **2026-09-08** **HAL/cfg.** Initial i.MX 93 support; Rust 1.98.1.
- **2026-09-10** **IPC.** Acknowledged shared-memory sends (`config.ack`).
- **2026-09-27** **CLI.** `csti check`; a better address map.
- **2026-10-01** **HIL.** i.MX 93 CM33 bring-up; MUA assigned to Linux and MUB to the CM33.
- **2026-10-03** **HIL.** Consortium runs on the FRDM-IMX93; **v0.4.0**.
- **2026-10-04** **HAL.** The HAL gap analysis against Embassy is written, and the HAL
  changelog starts.
- **2026-10-05** **HAL.** STM32MP23 support. `SUP-0` done: the comparison's defects and the
  small fixes (timeouts, 16-bit time driver, I2C DMA NACK, LPCG coverage)
  ([detail](support.md#sup-0)).
- **2026-10-30** **Core.** IPCC, MU and HSEM ported onto one Type-A bell protocol, with one
  wake mechanism for `std` and `no_std`
  ([#40](https://github.com/consortium-rs/consortium/pull/40)–[#52](https://github.com/consortium-rs/consortium/pull/52)).
  **TEE.** `#[tee_command]` on `optee_utee` 0.10's typed parameters
  ([#44](https://github.com/consortium-rs/consortium/pull/44)). **cfg.** One source of
  build-time memory layout ([#50](https://github.com/consortium-rs/consortium/pull/50)).
- **2026-10-31** **HIL.** IPC, debug and bring-up pass on both the i.MX 93 and the MP25.
  **CLI.** `csti new` ([#53](https://github.com/consortium-rs/consortium/pull/53));
  **v0.5.0**.

## November 2026: Data, core and the third family

- **2026-11-02** **IPC.** UART IPC in one crate with one transport impl
  ([#55](https://github.com/consortium-rs/consortium/pull/55)). **HMI.** PocketJS from
  crates.io (0.16, [#56](https://github.com/consortium-rs/consortium/pull/56); npm build
  11-05, [#57](https://github.com/consortium-rs/consortium/pull/57)).
- **2026-11-05** **HAL.** Per-family pin-mux and DMA-request signal databases, validated
  against CubeMX ([#58](https://github.com/consortium-rs/consortium/pull/58),
  [#59](https://github.com/consortium-rs/consortium/pull/59)).
- **2026-11-06** **cfg.** Manifest pin assignments validated
  ([#60](https://github.com/consortium-rs/consortium/pull/60)). **HAL.** i.MX 952 at
  compile level ([#64](https://github.com/consortium-rs/consortium/pull/64)). **Core.**
  `consortium-core`, with the doorbells moved in
  ([#65](https://github.com/consortium-rs/consortium/pull/65)). **PMI.** The
  platform-management subsystem and its SCMI agent
  ([#66](https://github.com/consortium-rs/consortium/pull/66)).
- **2026-11-07** **Core.** Transport traits in core, with the non-waiting pair; SCMI and the
  debug ring built on it ([#68](https://github.com/consortium-rs/consortium/pull/68)–[#70](https://github.com/consortium-rs/consortium/pull/70)).
  **HIL.** FRDM-IMX95 bring-up, LPIT1 at 400/3 MHz
  ([#73](https://github.com/consortium-rs/consortium/pull/73)); **v0.6.0**.
- **2026-11-11** **CLI.** i.MX 95 in the CLI and landing page
  ([#76](https://github.com/consortium-rs/consortium/pull/76)).
- **2026-11-12** **HAL.** Initial i.MX 952 support
  ([#77](https://github.com/consortium-rs/consortium/pull/77); full support 11-27,
  [#82](https://github.com/consortium-rs/consortium/pull/82)).
- **2026-11-27** **CLI.** Rust 1.100.0 ([#83](https://github.com/consortium-rs/consortium/pull/83)).

## December 2026: The roadmap

- **2026-12-01** **HAL.** Gap-analysis follow-ups: MP21 `LPTIM2_IC1`, the LPTIM ISR, and the
  metadata decisions ([#86](https://github.com/consortium-rs/consortium/pull/86)).
- **2026-12-02** **HIL.** MP25 and i.MX 93 hardware checks; STM32MP2 cut 2 only
  ([#87](https://github.com/consortium-rs/consortium/pull/87)). The i.MX 93 secure-stage
  prototype runs Embassy non-secure; the PMI design
  ([#88](https://github.com/consortium-rs/consortium/pull/88),
  [#89](https://github.com/consortium-rs/consortium/pull/89)).
- **2026-12-03** **HAL.** `SUP-A1` typed DMA, verified on all three boards
  ([#91](https://github.com/consortium-rs/consortium/pull/91)); `SUP-A2` per-peripheral
  interrupts and clock gates ([#92](https://github.com/consortium-rs/consortium/pull/92));
  `SUP-A3` every interrupt line and the IRQSTEER driver
  ([#93](https://github.com/consortium-rs/consortium/pull/93)). The HAL implementation
  order is written.
- **2026-12-04** **HIL.** i.MX 95 HMI and TEE hardware checks
  ([#95](https://github.com/consortium-rs/consortium/pull/95),
  [log](../verification/log/dec-4-imx95-hmi-tee.md)).
- **2026-12-05** **HAL.** `SUP-A4` typed interrupts with `Peri`
  ([#94](https://github.com/consortium-rs/consortium/pull/94)); `SUP-A5` generated vectors
  ([#96](https://github.com/consortium-rs/consortium/pull/96)); `SUP-A6` typed pins and
  GPIO modes ([#97](https://github.com/consortium-rs/consortium/pull/97)). `SUP-A` done;
  **v0.7.0**.
- **2026-12-06** **cfg.** `SUP-B1`: the pipeline restructure, the access-control IR, and
  the ownership and clock schemas ([#98](https://github.com/consortium-rs/consortium/pull/98)).
- **2026-12-07** **PMI.** `SUP-B2`: the i.MX 95 System Manager binding, BASE passed on the
  board ([#100](https://github.com/consortium-rs/consortium/pull/100)); `SUP-B3`: HAL and
  PMI host tests in CI. `SUP-B` done. **HAL.** `SUP-C1.1` the RCC clock reader
  ([#101](https://github.com/consortium-rs/consortium/pull/101)).
- **2026-12-08** **HAL.** `SUP-C1.0` doorbell constructors in the chip HALs; `SUP-C1.2`
  RIF registers and the CID check ([#102](https://github.com/consortium-rs/consortium/pull/102)).
- **2026-12-09** **PMI.** `SUP-C2.1` the secure stage's reset routine; `SUP-C2.2` TRDC
  geometry ([#103](https://github.com/consortium-rs/consortium/pull/103)).
- **2026-12-10** **HAL.** `SUP-C1.3` the claim seam and generated clock claims; `SUP-C1.4`
  the time driver from generated code; `consortium-pmi` merged into `consortium-hal`
  ([#104](https://github.com/consortium-rs/consortium/pull/104)).
- **2026-12-11** **HAL/cfg.** `SUP-C1.5` `init()` pin lowering. The project roadmap
  replaces the separate HAL plans ([#105](https://github.com/consortium-rs/consortium/pull/105)).
  ([detail](support.md#dec-11-2026))
- **2026-12-11** **PMI/cfg.** `SUP-C2.3` the secure stage's resolver and `Session`
  checks; `SUP-C2.4` the generated grant table; `SUP-C2.5` the CMSE services and the
  `Cmse` claim backend; `SUP-C2.6` the i.MX 93 CCM reader and the claim backends in
  generated `init()` ([detail](support.md#dec-11-2026),
  [#106](https://github.com/consortium-rs/consortium/pull/106)).
- **2026-12-12** **cfg.** `SUP-C1.6` the STM32MP2 RIF snippet and report in
  `dist/platform/` ([detail](support.md#dec-12-2026),
  [#108](https://github.com/consortium-rs/consortium/pull/108)).
- **2026-12-12** **cfg.** `SUP-C1.7` Linux peripheral and DMA exclusion, pinctrl
  groups and GPIO consumers ([detail](support.md#dec-12-2026),
  [#108](https://github.com/consortium-rs/consortium/pull/108)).
- **2026-12-12** **cfg/HAL.** `SUP-C2.7` the i.MX 93 clock check over CCM and
  `fsl,pins` rows for Linux ([detail](support.md#dec-12-2026),
  [#108](https://github.com/consortium-rs/consortium/pull/108)).
- **2026-12-12** **CLI/dbg.** `SUP-C2.8` secure-stage checks on the firmware ELF, and
  decoding of the stage's breadcrumbs ([detail](support.md#dec-12-2026),
  [#108](https://github.com/consortium-rs/consortium/pull/108)).
- **2026-12-14** **PMI/cfg.** `SUP-C3.1` the i.MX 95/952 SCMI agent in generated
  `init()`, shared between the claim seam and `Peripherals::PLATFORM`
  ([detail](support.md#dec-14-2026), [#111](https://github.com/consortium-rs/consortium/pull/111)).
- **2026-12-14** **PMI/cfg.** `SUP-C3.2` i.MX 95/952 M7 pins routed through the System
  Manager with NXP's OEM pinctrl types ([detail](support.md#dec-14-2026),
  [#111](https://github.com/consortium-rs/consortium/pull/111)).
- **2026-12-15** **PMI/HAL/cfg.** `SUP-C3.3` i.MX 95/952 clock claims over SCMI, and the
  `CLOCK_RATE_GET` snapshot and check in generated `init()`
  ([detail](support.md#dec-15-2026), [#112](https://github.com/consortium-rs/consortium/pull/112)).
- **2026-12-15** **HAL/cfg.** `SUP-C3.4` i.MX 95/952 `frequency()` and the LPIT1 time
  driver from the snapshot; `LPIT1_RATE` removed
  ([detail](support.md#dec-15-2026), [#112](https://github.com/consortium-rs/consortium/pull/112)).
- **2026-12-15** **cfg/HAL.** `SUP-C3.5` the i.MX 95/952 System Manager configuration
  snippet and report in `dist/platform/`, with the board's subset check
  ([detail](support.md#dec-15-2026), [#113](https://github.com/consortium-rs/consortium/pull/113)).
- **2026-12-16** **Core/cfg/HMI.** `CLN-B` crate consolidation: 45 crates to 26, with
  codecs, logging and typed IPC in `consortium-core` and one `consortium-macros`
  ([detail](maintenance.md#dec-16-2026), [#114](https://github.com/consortium-rs/consortium/pull/114)).
- **2026-12-16** **CLI/cfg.** `csti check --emit resources` shows [ownership, shared resources and memory maps](../verification/index.md#inspect-resource-ownership)
  ([#115](https://github.com/consortium-rs/consortium/pull/115)).
- **2026-12-16** **cfg.** `SUP-D3` [STM32MP2 timer groups](support.md#dec-16-2026) follow the APB clock and check the rate at boot
  ([#115](https://github.com/consortium-rs/consortium/pull/115)).
- **2026-12-18** **IPC.** `SUP-R1` [CIPC v2 session handshake](support.md#dec-18-2026)
  ([#117](https://github.com/consortium-rs/consortium/pull/117)).
- **2026-12-18** **IPC.** `SUP-R2` [restart detection and reconnection](support.md#dec-18-2026)
  ([#117](https://github.com/consortium-rs/consortium/pull/117)).
- **2026-12-18** **Core.** `SUP-R3` [UIO re-arm at open](support.md#dec-18-2026)
  ([#117](https://github.com/consortium-rs/consortium/pull/117)).
- **2026-12-18** **dbg.** `SUP-R4` [firmware epochs in CDBG](support.md#dec-18-2026)
  ([#117](https://github.com/consortium-rs/consortium/pull/117)).
- **2026-12-18** **IPC.** `COM-A2` [schema fingerprints at connect](communication.md#dec-18-2026)
  ([#117](https://github.com/consortium-rs/consortium/pull/117)).
- **2026-12-18** **IPC.** `COM-A1` rkyv decode validates without `alloc`;
  `TrustedArchive` removed ([detail](communication.md#dec-18-2026),
  [#116](https://github.com/consortium-rs/consortium/pull/116)).
- **2026-12-18** **Core/IPC/HAL.** `CLN-C` `Sender`/`Receiver`, `Transceiver<P, Tr>` over
  `Protocol` and `Split`, and unused features removed
  ([detail](maintenance.md#dec-18-2026), [#116](https://github.com/consortium-rs/consortium/pull/116)).
- **2026-12-19** **HAL/cfg.** `SUP-D1.1–D1.7` [async GPIO edge waits](support.md#dec-19-2026) and interrupt bindings for both chip HALs
  ([#118](https://github.com/consortium-rs/consortium/pull/118)).
- **2026-12-19** **Core/IPC/HAL.** `CLN-F1` [four layers over a contract kernel](../architecture.md):
  NVIC access into the chip HALs, the CAN frame seam into `consortium-hal`, and no chip
  code in the wired transports ([detail](maintenance.md#dec-19-2026),
  [#120](https://github.com/consortium-rs/consortium/pull/120)).
- **2026-12-19** **cfg/CLI.** `CLN-F2` the toolchain reads layer crates only through their
  `facts` modules, and owns `TEE_UUID_ENV` ([detail](maintenance.md#dec-19-2026),
  [#121](https://github.com/consortium-rs/consortium/pull/121)).
- **2026-12-19** **HAL/cfg.** `SUP-D2` `[executor.<name>]` interrupt executors, the STM32MP2
  `uid`, the `consortium_core::log` panic/assert/`unwrap!` shim, and `defmt::Format` on
  the HALs' public types ([detail](support.md#dec-19-2026),
  [#121](https://github.com/consortium-rs/consortium/pull/121)).
- **2026-12-20** **HAL/cfg.** `SUP-D5.1` SysTick on the i.MX 95/952 M7, its rate read over SCMI
  ([Support](support.md#dec-20-2026), [#121](https://github.com/consortium-rs/consortium/pull/121)).
- **2026-12-20** **HAL/cfg.** `SUP-D5` the SysTick time driver: `time_driver = "systick"`,
  and the STM32MP25 CM0+ falls back to it ([detail](support.md#dec-20-2026),
  [#121](https://github.com/consortium-rs/consortium/pull/121)).
- **2026-12-21** **HAL/HIL.** `SUP-C1.8` the STM32MP257F-DK platform run passes every graded
  stage; the time base is right ([detail](support.md#dec-21-2026),
  [#123](https://github.com/consortium-rs/consortium/pull/123)).
- **2026-12-21** **HAL/HIL.** `SUP-C3.6` the FRDM-IMX95 platform and refusal runs pass
  every graded stage ([detail](support.md#dec-21-2026),
  [#123](https://github.com/consortium-rs/consortium/pull/123)).
- **2026-12-21** **PMI/HIL.** `SUP-C2.9` the FRDM-IMX93 platform run passes every graded
  stage, `remoteproc` restart included ([detail](support.md#dec-21-2026),
  [#123](https://github.com/consortium-rs/consortium/pull/123)).
- **2026-12-21** **Tooling.** Updated compatible Rust dependencies and removed the exact `trybuild` pin
  ([#122](https://github.com/consortium-rs/consortium/pull/122)).
- **2026-12-22** **HAL/cfg.** `SUP-D5.2` a SysTick core never sleeps, with the
  `systick_never_sleeps` lint ([detail](support.md#dec-22-2026),
  [#123](https://github.com/consortium-rs/consortium/pull/123)).
- **2026-12-22** **HAL/HIL.** `SUP-D1.8` GPIO edge interrupts pass on the DK and the
  FRDM-IMX93, closing `SUP-D1` ([detail](support.md#dec-22-2026),
  [#123](https://github.com/consortium-rs/consortium/pull/123)).
- **2026-12-22** **HAL/cfg.** `SUP-F1.1` ball maps for all 20 ST and NXP parts
  ([detail](support.md#dec-22-2026), [#125](https://github.com/consortium-rs/consortium/pull/125)).
- **2026-12-22** **HAL/cfg.** `SUP-F1.2` all 13 packages have body and ball dimensions
  ([detail](support.md#dec-22-2026), [#125](https://github.com/consortium-rs/consortium/pull/125)).
- **2026-12-22** **HAL/cfg.** `SUP-F1.3` NXP part numbers name their package, and `CFG0105`
  checks i.MX pads against it ([detail](support.md#dec-22-2026),
  [#124](https://github.com/consortium-rs/consortium/pull/124)).
- **2026-12-23** **CLI/cfg.** `SUP-F0.1` clock tree JSON with rates, grants and origins
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **CLI/cfg.** `SUP-F0.2` searchable offline clock chart
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **CLI/cfg.** `SUP-F1.4` inspection retains conflicting claims and diagnostics
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **CLI/cfg.** `SUP-F1.5` package pinouts with assignments and possible functions
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **CLI/cfg.** `SUP-F1.6` resource ownership grid with reachability and errors
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **CLI/cfg.** `SUP-G3.1` KiCad S-expression reader and writer
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **CLI/cfg.** `SUP-G3.2` SoC identification by package or reference
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **CLI/cfg.** `SUP-G3.3` ball, function and connectivity checks
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **CLI/cfg.** `SUP-G3.4` `csti eda check` with text and JSON diagnostics
  ([detail](support.md#dec-23-2026), [#126](https://github.com/consortium-rs/consortium/pull/126)).
- **2026-12-23** **HAL/cfg.** `SUP-F1` [package pinouts](support.md#dec-23-2026) include dedicated pads and ball centres in micrometres
  ([#127](https://github.com/consortium-rs/consortium/pull/127)).
- **2026-12-23** **HAL/HIL.** `SUP-E1.6` [timer support](support.md#dec-24-2026) adds STM32MP2 capture interrupts, i.MX 9 quadrature and one-pulse modes, and [loopback suites](../verification/index.md#timer-loopback)
  ([#127](https://github.com/consortium-rs/consortium/pull/127)).
- **2026-12-24** **HAL.** `SUP-E1.1` configurable UART framing, flow control, RS-485,
  nine-bit words, and circular DMA receive ([detail](support.md#dec-24-2026),
  [#128](https://github.com/consortium-rs/consortium/pull/128)).
- **2026-12-24** **HAL.** `SUP-E1.4` DMA scatter-gather and transfer priorities on both
  HALs, plus STM32MP25 LPDMA request routing and RIF grants
  ([detail](support.md#dec-24-2026), [#128](https://github.com/consortium-rs/consortium/pull/128)).
- **2026-12-24** **HAL.** `SUP-E1.5` CAN FD, hardware acceptance filters, FIFO-ordered
  transmit, and the i.MX 9 enhanced receive FIFO ([detail](support.md#dec-24-2026),
  [#128](https://github.com/consortium-rs/consortium/pull/128)).
- **2026-12-25** **HAL.** `SUP-E1.2` wider SPI words, typed DMA, target mode,
  half-duplex and hardware chip select, plus STM32MP2 CRC and circular I²S DMA
  ([detail](support.md#dec-25-2026), [#129](https://github.com/consortium-rs/consortium/pull/129)).
- **2026-12-25** **HAL.** `SUP-E1.3` rise/fall-aware I²C timing through Fast-mode Plus,
  typed async DMA, and seven- and ten-bit target addressing
  ([detail](support.md#dec-25-2026), [#129](https://github.com/consortium-rs/consortium/pull/129)).
- **2026-12-25** **Documentation.** `CLN-E` [reorganized the guide, developer notes and contributor assistance](maintenance.md#dec-25-2026) and refreshed crate documentation.
- **2026-12-25** **Support.** `SUP-C3.8` [M7 IRQSTEER grants](support.md#dec-25-2026) complete SUP-C. [BRD-A](../roadmap/archive/2026/boards.md#brd-a-hardware-evaluation) tracks further evaluations.
- **2026-12-26** **IPC.** `COM-B1.1` [RPMsg wire format and split rings](communication.md#dec-25-2026) passed host and OpenAMP tests in both roles
  ([#131](https://github.com/consortium-rs/consortium/pull/131)).
- **2026-12-26** **IPC.** `COM-B1.2` [RPMsg controller remote](communication.md#dec-25-2026) adds mailbox delivery and per-firmware resource tables
  ([#131](https://github.com/consortium-rs/consortium/pull/131)).
- **2026-12-26** **IPC.** `COM-B1.3` [RPMsg connections](communication.md#dec-25-2026) check schemas, handle restarts and support foreign peers
  ([#131](https://github.com/consortium-rs/consortium/pull/131)).
- **2026-12-26** **IPC.** `COM-B1.4` [Linux RPMsg adapter](communication.md#dec-25-2026) discovers and opens remoteproc endpoints through Tokio
  ([#131](https://github.com/consortium-rs/consortium/pull/131)).
- **2026-12-26** **IPC.** [Transport crate names](communication.md#dec-25-2026) now follow `consortium-ipc-*` for memory, UART, FDCAN and RPMsg
  ([#131](https://github.com/consortium-rs/consortium/pull/131)).
- **2026-12-26** **IPC/cfg/CLI.** [COM-B1.6](communication.md#dec-26-2026) generates typed RPMsg channels, firmware setup and Linux BSP settings
  ([#131](https://github.com/consortium-rs/consortium/pull/131)).
- **2026-12-26** **IPC/runtime.** [COM-B1.7 and COM-B1.8](communication.md#dec-26-2026) add graded suites, C peers and selectable debug logging. Board verification remains open
  ([#131](https://github.com/consortium-rs/consortium/pull/131)).
- **2026-12-26** **IPC.** [COM-C2.1](communication.md#dec-26-2026) checks the handshake and slots with TLC and fixes a reconnect stall
  ([#132](https://github.com/consortium-rs/consortium/pull/132)).
- **2026-12-26** **IPC/Core.** [COM-C2.2](communication.md#dec-26-2026) checks waits and acknowledgements with TLC and fixes UIO masking and IPCC acknowledgement races
  ([#132](https://github.com/consortium-rs/consortium/pull/132)).
- **2026-12-26** **IPC.** [COM-C2.3](communication.md#dec-26-2026) checks AArch64 ordering with herd7 and fixes the raw descriptor acquire
  ([#132](https://github.com/consortium-rs/consortium/pull/132)).
- **2026-12-26** **Core.** [COM-C2.4](communication.md#dec-26-2026) checks Rust wait paths and seven seeded faults with loom
  ([#132](https://github.com/consortium-rs/consortium/pull/132)).
- **2026-12-26** **IPC.** [COM-C2.5](communication.md#dec-26-2026) checks framing with Kani and bounds shared slot reads by channel capacity
  ([#132](https://github.com/consortium-rs/consortium/pull/132)).
- **2026-12-26** **IPC.** [COM-C2.6 and COM-C2.7](communication.md#dec-26-2026) link formal models to Rust and check production handshake decisions with Stateright
  ([#132](https://github.com/consortium-rs/consortium/pull/132)).
- **2026-12-26** **IPC/cfg.** [COM-B3](communication.md#dec-26-2026) generates UART and CAN firmware endpoints and renames the CAN transport
  ([#133](https://github.com/consortium-rs/consortium/pull/133)).
- **2026-12-26** **CLI/cfg.** [CLN-D2](maintenance.md#dec-26-2026) generates Rust and linker files under `target/` and configures Cargo and rust-analyzer automatically
  ([#133](https://github.com/consortium-rs/consortium/pull/133)).
- **2026-12-26** **Examples.** [CLN-D1](maintenance.md#dec-26-2026) separates family demos and named board suites
  ([#133](https://github.com/consortium-rs/consortium/pull/133)).
- **2026-12-26** **IPC/HIL.** [COM-A3](communication.md#dec-26-2026) adds UART, classic CAN and CAN FD peer tests and fixes CAN FD hello padding
  ([#133](https://github.com/consortium-rs/consortium/pull/133)).
- **2026-12-26** **HMI.** [CLN-G1](maintenance.md#cln-g1-cog-bindings) moves raw Cog bindings and native packaging to an independent repository. The WebKit adapter uses `cogcore-sys` 0.8.0 from crates.io
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-26** **Examples, CLI.** [CLN-D](maintenance.md#dec-26-2026) is complete with the family project layout and automatic endpoint generation
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-26** **IPC.** [C/Rust counter tests](communication.md#rpmsg-counter-interoperability) now exercise the RPMsg remote endpoint and virtqueues in both directions as part of the transport host suite
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-26** **Examples.** [Family RPMsg projects](maintenance.md#hardware-runbook) replace the top-level `examples/rpmsg-*` projects. All three families share the counter protocol and C peers
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-26** **cfg.** [Linux pin ownership](../toolchain/pipeline.md#ownership-and-visibility) now releases only the pinctrl claims of controllers disabled for firmware. Other active consumers still trigger `CFG0111`
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-26** **HIL.** The [hardware runbook](../verification/index.md) consolidates eight suite guides, preserves their old URLs and maps connectors, jumpers and onboard I²C devices for all three boards
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-26** **HIL.** [Wired IPC and loopback tests](../verification/index.md#header-wiring) use accessible UART, CAN and timer routes on the DK and FRDM-IMX93. All six COM-A3 suites linked and staged
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-26** **HIL.** The [i.MX 93 DMA and platform probes](../verification/index.md#onboard-i²c-ownership) use LPI2C4 so Linux retains the PMIC bus. The platform debug build now fits in code TCM
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-26** **HIL.** [STM32MP257F-DK checks](maintenance.md#hardware-runbook) use active-high LD9, TIM8, I²C2, I²C8 and SPI6. SPI6 covers 8- and 16-bit frames
  ([#134](https://github.com/consortium-rs/consortium/pull/134)).
- **2026-12-27** **HAL, HIL.** [SUP-D2.1](support.md#ele-uid-sup-d21) adds the i.MX 9 ELE UID reader and a FRDM-IMX95 polling and interrupt suite. It passed on 30 December
  ([#135](https://github.com/consortium-rs/consortium/pull/135)).
- **2026-12-27** **Documentation.** The 2026 roadmap is [archived](../roadmap/archive/2026/index.md), and six tracks cover 2027
  ([#135](https://github.com/consortium-rs/consortium/pull/135)).
- **2026-12-30** **HIL.** [30 December board runs](boards.md#december-30-2026) cover RPMsg, memory and drivers on all three boards. The runs found the bugs fixed in the entries below
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **HAL.** STM32MP2 CAN reaches exact bit rates from a 100 MHz clock. i.MX 93 eDMA4 uses the channel spacing that the hardware has. The i.MX 9 quadrature counter now counts
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **IPC.** Memory and RPMsg transports copy whole aligned words, which fixes bus errors on Linux and cuts the STM32MP25 RPMsg round trip by 34% at 495 bytes
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **IPC.** RPMsg survives a firmware restart. The vector masks mailbox lines that the previous firmware left armed
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **cfg.** Breaking: On i.MX 93 the M33 uses side A of MU1 and MU2 for memory channels too, and Linux side B. Rebuild the firmware, application and device tree together
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **PMI.** The i.MX 93 secure stage restores the resource table that the boot ROM overwrites, and records secure faults instead of resetting the SoC
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **Boards.** The [board pin reference](boards.md#expansion-headers) maps every position on the three expansion headers and both FRDM custom headers
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **PMI.** The secure-fault record keeps EXC_RETURN, checked by a [forced fault on the FRDM-IMX93](../verification/index.md#secure-fault-record)
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **HMI.** Breaking: PocketJS 0.18. Rebuild every bundle
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **Tooling.** [Dependency and formal-check updates](maintenance.md#dec-30-2026), with TLA+ pinned to 1.7.4
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **HIL.** New checks measure the i.MX 93 M33 stop time and M7 TCM access from Linux
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
- **2026-12-30** **Documentation.** The [2027 roadmap](../roadmap/index.md) is planned in 42-day cycles, one minor release each
  ([#138](https://github.com/consortium-rs/consortium/pull/138)).
