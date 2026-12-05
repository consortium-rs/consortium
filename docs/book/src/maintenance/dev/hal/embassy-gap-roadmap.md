# HAL Gap Roadmap (Against Embassy)

**Date:** 2026-10-04 (re-verified against `main` on 2026-11-30; hardware checks and Phase 2 status 2026-12-02; P6.4/P6.5, GPIO and clock decisions, HWCHK7 2026-12-03)
**Scope:** `consortium-pac-{stm32mp2,imx9}`, `consortium-hal`, `consortium-hal-{stm32mp2,imx9}`
**Baselines:** Embassy `f357dad2` (`submodules/embassy`), STM32CubeMP2 v1.3.2, mcux-devices-imx `d0112c67`, imx-sm `rel_imx_sm_2026q3`

This note lists what the Consortium PACs and chip HALs lack compared with Embassy, ordered
so the gaps can be closed one step at a time. Each item names where the gap is, what
Embassy does instead, and when the item counts as done. Treat it as a working checklist:
tick items as they land, and re-verify anything older than a few weeks against the
source, because both trees move quickly.

## Reference map

Embassy supports neither STM32MP nor i.MX 9, so every comparison is against the nearest
family that shares the IP block:

| Our target            | Embassy reference                                   | Shared IP                                                     |
| --------------------- | --------------------------------------------------- | ------------------------------------------------------------- |
| STM32MP2 (CM33)       | `embassy-stm32` + `stm32-metapac`                   | USART v4, SPI v4, I2C v2, FDCAN, LPTIM v2, TIM, GPDMA (HPDMA) |
| STM32MP2 RIF          | `embassy-stm32/src/rif.rs` (STM32N6)                | RIFSC                                                         |
| i.MX 9 (CM33/CM7)     | `embassy-mcxa` + `nxp-pac`                          | LPUART, LPI2C, LPSPI, NXP I3C, eDMA                           |
| i.MX 9 GPIO / IOMUXC  | `embassy-nxp` RT1xxx (`gpio/rt1xxx.rs`, `build.rs`) | RGPIO-style ports, IOMUXC pad/mux                             |
| Shared infrastructure | `embassy-hal-internal`, `embassy-embedded-hal`      | `Peri`, typelevel interrupts, `OnDrop`, `SetConfig`           |

## Phase 0 — Fixed on 2026-10-04

These were defects found during the comparison; they are fixed, with the residue noted.

- [x] **MP2 HPDMA `LPTIM*` request IDs swapped between chips** (`hal-stm32mp2/src/dma.rs`).
      The MP25 and MP21 rows now match `stm32mp2xx_hal_dma.h` (`#if defined(LPDMA)` is
      MP23/25, `#else` is MP21). A test checks that MP25 request numbers are unique.
      _Residue:_ ST's MP21 table gives `LPTIM2_IC1` and `LPTIM2_IC2` both 115 and leaves
      114 unused. Since 2026-11-30 the HAL table and the generated signal database agree
      on `LPTIM2_IC1 = 114` (patch `STM32CubeMP2/0002-mp21-hpdma-lptim2-ic1-request.diff`),
      so MP21 request numbers are unique like MP23/25's. The value is inferred from the
      numbering; confirm it against the RM0506 HPDMA request table before relying on MP21
      LPTIM2 capture DMA.
- [x] **MP2 `LPUART1` programmed with the USART baud formula** (`hal-stm32mp2/src/uart.rs`).
      `Instance::LPUART` selects `BRR = 256·f/baud` (20-bit, ≥ `0x300`), and both kinds
      now search `PRESC` like Embassy's `find_and_set_brr`. _Residue:_ 8× oversampling is
      not used, so the top USART baud rate is `f/16`.
- [x] **I2C repeated START between same-direction operations** (both `i2c.rs`). Runs of
      same-direction operations are one segment, as `embedded-hal` requires. On MP2 a
      repeated START now waits for `TC`, and the first START waits for `!BUSY`.
- [x] **Async drivers left hardware mid-transfer when dropped or failed.** Drop guards on
      both chips: I2C (STOP, then a `PE` toggle on MP2; FIFO reset and STOP on LPI2C), SPI
      (`CSUSP`/`SPE` on MP2; module soft-reset that keeps the configuration on LPSPI,
      which releases `PCS`), CAN transmit (`TXBCR` on FDCAN; mailbox inactivation on
      FlexCAN), and I3C (FIFO flush plus STOP on i.MX 9; flush on MP2). UART was already
      cancel-safe; its module docs now say so.
      _Residue:_ MP2 I3C cannot yet end a repeated-start sequence abandoned between
      messages (no bare-STOP path). The recovery spins are counted loops (`RECOVERY_SPINS`,
      `ABORT_SPINS`), not timed.

## Phase 1 — Fixed on 2026-10-05

Small, independent fixes made before building on the drivers.

- [x] **P1.1 MP2 time driver accepts 16-bit timers.** `GpTimerTimeDriver` now follows
      Embassy's `time_driver/tim.rs`: `timer_driver::Instance::BITS` (16 or 32, from the
      same width table as `impl_tim!`) sets `ARR`, the half-period compare and the
      `period · 2^(BITS-1)` time base, so TIM3/4/12/15 keep time across wraps (replayed
      through several 16-bit wraps, with late interrupts, in unit tests). `gen_peripherals.py`
      binds the time driver only to TIM2/3/4/5/12/15, so `init_timer(p.TIM6, …)` and the
      single-channel timers fail to compile.
      _Residue:_ TIM1/8/20 are also excluded, because their capture/compare flags raise a
      separate `_CC` vector the driver is not bound to (P2.7).
- [x] **P1.2 Blocking loops have no timeout.** `consortium_hal::timeout::Timeout` bounds
      every blocking status poll in I2C, SPI, LPI2C, LPSPI and I3C (both chips), surfaced
      as `Error::Timeout`, configurable per driver with `set_timeout`. DMA `halt` (MP2) and
      the eDMA channel-inactive waits (i.MX 9) are bounded too. The MP2 I2C recovery's
      `PE` read-back loop is bounded.
      _Residue:_ the budget counts polls, not time, because the waits also run in `Drop`
      and before any time driver exists; its wall-clock bound scales with the core clock.
      A `Duration`-based deadline can follow P3.4. `Transfer::wait_blocking` itself stays
      unbounded, since a peripheral-paced transfer has no natural deadline.
- [x] **P1.3 MP2 I2C DMA hangs on NACK.** `write_dma`/`read_dma` now poll the I2C error
      flags alongside the channel's new `Transfer::status()` (also on i.MX 9), under the
      driver's `Timeout`; a NACK returns `Error::Nack`, halts the channel and recovers the
      bus. DMA failures are reported as `Error::Dma` instead of `Error::Bus`.
- [x] **P1.4 i.MX 93 LPCG coverage.** `clock::lpcg` carries every driver-bearing gate from
      Linux's `clk-imx93.c` (LPUART, LPI2C, LPSPI, FlexCAN, TPM, LPTMR, GPIO, ADC, eDMA
      channels by controller, I3C, WDOG, LPIT, MU), every chip HAL `SealedInstance` carries
      `LPCG`, and every constructor calls `clock::ungate(T::LPCG)` first. A test parses the
      generated `imx93.rs` and fails if any bound singleton lacks a gate.
      _Residue:_ the gate is opened but the `CLOCK_ROOT` behind it is not (P2.2/P2.3).
- [x] **P1.5 GPIO pin aliasing.** `Pin` is no longer `Copy`/`Clone`, and `Gpio` tracks
      handed-out pins: `pin(&mut self, n)` panics and `try_pin` returns `None` for a pin
      already taken. Per-pin singletons remain P2.4.
- [x] **P1.6 i.MX 9 I2C zero-length read.** A `Read(&mut [])` anywhere in a transaction is
      rejected with `Error::ZeroLengthTransfer` before anything goes on the bus, as
      `embassy-mcxa` does. Zero-length writes still make an address probe.
- [x] **P1.7 Existing clippy failure.** `hal-imx9/src/clock.rs` tripped
      `multiple_unsafe_ops_per_block` on the i.MX 93 firmware target. The block is
      now split into one access per `unsafe`.
- [x] **P1.8 Stale docs.** `hal/index.md`, the MP2 CAN/DMA/ring-buffer headers and the
      i.MX 9 I3C header now describe the singleton API and `on_interrupt::<T>()`
      forwarding instead of "an MMIO base and `&'static` state".

## Changes since 2026-10-05

Re-verified on 2026-11-30. Since Phase 1, the HAL drivers themselves have barely
changed. The work landed in data, platform plumbing and new chips:

- **Signal databases** (#58–#60): per-family pin, mux, package and DMA-request data
  (`database/signal/<family>.json`, `consortium_data::signal`), checked against CubeMX,
  plus manifest pin validation in `Session`. This is the data half of P2.4/P2.5; see
  those items.
- **Platform management** (#66, #69): `consortium-pmi` provider traits and the
  `consortium-pmi-scmi` agent. This is the client half of P6.1; see that item.
- **Type-A doorbells** (#40–#42, #65): IPCC, MU and HSEM share one wait/ISR protocol in
  `consortium_core::bell`, with each block supplying only its register model.
- **i.MX 952** (#63, #64, #77, #82): its own singleton map, interrupt table, eight
  layout-specific PAC blocks, signal database, and MU7/MU8 addresses. eDMA request
  numbers and LPIT1's rate follow i.MX 95. Not run on hardware.
- **STM32MP2 LPTIM write ordering** (#62): `CFGR`/`CFGR2`/`CCMR1` are written with
  `ENABLE` clear, and `ARR`/`RCR`/`CCRx`/`DIER` with it set, each waiting for its
  `*OK` flag (RM0457). On 2026-11-30 the interrupt handler stopped writing `DIER`
  itself: it latches and clears the flags, then masks its own NVIC line, which
  `wait_event` unmasks again. That removes a read-modify-write race with task-side
  `dier_modify` and the `DIEROK` spin inside the vector, while keeping one interrupt per
  wait, so a fast-recurring event cannot tail-chain the handler and starve the task. _Residue:_ the `DIEROK` wait is a fixed poll count (`SYNC_POLLS`)
  that gives up silently, not P1.2's `Timeout`.
- **i.MX 95 LPIT1 rate** (#73): measured at 400/3 MHz on the FRDM-i.MX95, not the
  24 MHz assumed before; `LPIT1_RATE` is now one constant for every family. It is still
  a reference-board constant rather than a register read (P2.3).

## Phase 2 — Metadata and code generation

This is the foundation that most later phases depend on. Embassy's PACs ship a populated
`METADATA` table, and the HAL's `build.rs` generates the chip glue from it.
`scripts/pac/gen_peripherals.py` emits only a base address and one optional IRQ per
instance.

**Status (2026-12-03): not complete; P2.1 and P2.5 are implemented.** Every decision behind
Phase 2 is now made, on all three families (the last ones are the
[clock decisions](#clock-decisions-2026-12-03) below the table), so what remains is
implementation. The i.MX 95/952 halves of P2.2 and P2.3 wait on P6.1's binding:

| Item | Decided                                                                                | Data and hardware facts                                                                                          | Implemented      | Remaining                                                                                                                                      |
| ---- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| P2.1 | Yes: generator-side data, no runtime `METADATA`                                        | Pins, DMA requests, every interrupt line and clock gates generated; `just pac-test` checks them                  | Yes (2026-12-03) | Register versions, when a driver needs them                                                                                                    |
| P2.2 | STM32MP2: gate in generated `init()`, never write the clock tree; i.MX 95: SCMI enable | RIF behaviour from RM0457 and ST's reference project; i.MX 93 LPCG offsets in `clock.rs`                         | No               | Generated `enable()`/`reset()` per peripheral, called from `init()`; i.MX 93 gates move into the [secure stage](../pmi/secure-stage.md) (P6.3) |
| P2.3 | Read live: STM32MP2 RCC; i.MX 93 CCM via a read-only grant; i.MX 95 via SCMI           | Confirmed on hardware: the M33 reads flexgen unfiltered                                                          | No               | Generated `frequency()` on STM32MP2; i.MX 93 and i.MX 95 sources                                                                               |
| P2.4 | Option A, GPIO per pin (STM32MP2) or per port (i.MX), access-control IR                | i.MX 93 pads and GPIO settled on hardware; i.MX 95 pins over SCMI; STM32MP2 per-pin RIF                          | Validation only  | Pad singletons, `PinFor` traits, `assign_pins!`, per-owner lowering                                                                            |
| P2.5 | Yes; STM32MP2 cut 2 only                                                               | Generated impls checked by `just pac-test`; DMA verified on all three boards (2026-12-03)                        | Yes              | None                                                                                                                                           |
| P2.6 | Embassy's `interrupt_mod!` / `bind_interrupts!`                                        | None needed                                                                                                      | No               | All of it                                                                                                                                      |
| P2.7 | Includes the eDMA paired-line fix and the IRQSTEER driver                              | Direct DMA lines verified on all three boards; IRQSTEER register model and source `n` → input `n - 234` measured | Yes (2026-12-03) | Measure i.MX 952's steering (assumed alike)                                                                                                    |
| P2.8 | Typed bindings for each async driver, grouped by CPU vector                            | None needed                                                                                                      | Implemented      | Hardware check of generated IRQSTEER dispatch                                                                                                  |

Two things to keep in view while implementing. GPIO ownership is per pin on STM32MP2
and per port on i.MX, with signal pins per pad on every family (decided 2026-12-03 in
[Ownership granularity](pin-assignment.md#ownership-granularity); ST's own DK
configuration mixes owners within a port, so a uniform per-port rule was dropped). And
on i.MX 93, P6.3 moves pads and clock gates out of driver
constructors into the secure stage, so P2.2 and P2.4 should target that, not
constructors.

#### Clock decisions (2026-12-03)

1. ~~**i.MX 93 clock frequency under P6.3.**~~ _Decided and confirmed on hardware
   (2026-12-03):_ the secure stage grants user code the CCM **read-only**, so P2.3
   reads the clock roots live, as on STM32MP2, and the stage remains the only writer
   from the CM33. The grant is a free `TRDC_A` MBC0 policy (TF-A configures only 0, 6
   and 7, and locks none) set to `NP(R) | NU(R)` = `0x44`, with `NSE` on the CCM block.
   HWCHK7 proved it on IOMUXC, in the same MBC: a non-secure read succeeded and a
   non-secure write was a precise BusFault
   ([engineering log, Step 10](../../log/dec-2-imx93-trustzone.md#step-10-a-read-only-grant-december-3)).
2. ~~**i.MX 95/952 clock enable (P2.2).**~~ _Decided (2026-12-03):_ generated `init()`
   always requests each owned clock on over SCMI (`CLOCK_CONFIG_SET`). That is correct
   whether or not assigning a resource to an LM already ungates its LPCG, so the SM
   documentation question no longer decides anything; it costs one call per clock at
   boot.
3. ~~**i.MX 95/952 clock frequency (P2.3).**~~ _Decided (2026-12-03):_ `frequency()`
   always asks the SM (`CLOCK_RATE_GET`), never reads CCM, since the SM owns the roots
   and may change them. Whether the CM7 could read CCM directly no longer matters.

**Check for 2 and 3:** both need the SM to grant the M7's LM SCMI rights on the clocks
of the resources it owns, a property of the board's `.cfg` (`mx95frdmrpmsg.cfg` today,
P6.4's output later); without them both calls return `DENIED`. The first P6.1 hardware
run, enabling and querying LPIT1's clock from the M7, checks that and both decisions.
Neither can be implemented before P6.1's i.MX 95 binding. The STM32MP2 RIF
renderer's own open points (shared pins, secure A-core pins) are recorded in
[Ownership granularity](pin-assignment.md#ownership-granularity); they belong to P6.2,
not Phase 2.

- [x] **P2.1 Generator data.** Give the generator every field the HAL glue needs:
      register kind/version, clock enable/reset fields, pins with AF or IOMUXC mux, DMA
      request signals, and every interrupt signal. Sources are surveyed field by field in
      [Phase 2 data sources](#phase-2-data-sources). Reference: `embassy-stm32/build.rs`
      and `embassy-mcxa/build.rs` show what each field is used for.
      _Redefined (2026-11-30):_ no runtime `METADATA` table. `stm32-metapac`'s table
      exists so one HAL can cover hundreds of STM32 MCU lines from data read in
      `build.rs`. Consortium targets a handful of AMP lines (STM32MP2xx, i.MX 9), and
      `gen_peripherals.py` already turns the chip dumps straight into the glue, so the
      data lives on the generator side (`consortium-data` chip dumps and
      `database/signal`). The unused `metadata.rs` ported from stm32-data has been
      removed from both PACs. Pins and DMA requests are already in; clock fields (P2.2),
      every interrupt line (P2.7) and register versions remain.
      _Done (2026-12-03), register versions deferred:_ `scripts/pac/annotate_chips.py`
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
        I3C1/2 have only their `*SLOW` roots), so P2.2's "one SCMI call per owned
        clock" has nothing to request for them; whether `init()` should request the
        bus root is P2.2's call.
      - Lines the vendor comment ties to a subsystem rather than an instance
        (i.MX 93 "AONMIX TRDC", 952 "CAMERAMIX CSI1/CSI2") are left unowned rather
        than guessed. IRQSTEER-steered i.MX 95/952 sources are not NVIC lines and
        stay with P2.7.

- [ ] **P2.2 Clock enable/reset per peripheral.** Generate the equivalent of Embassy's
      `RccPeripheral` (`RCC_INFO` with refcounts for shared enable bits) for MP2 `RCC_xxxCFGR`
      and i.MX 9 LPCG/`CLOCK_ROOT`, and call it from every constructor. Respect ownership:
      on MP2 the A35 may own RCC, so make it an opt-in `Config` knob, not a silent write.
      _Decision for STM32MP2 (2026-11-30)_, from RM0457 §21.7 (RCC RIF function) and ST's
      CubeMX reference project for the STM32MP257F-DK (`references/stm32mp257f-dk`, A35 trusted
      domain, M33 non-secure as CID2). See [STM32MP2 RCC and RIF](#stm32mp2-rcc-and-rif).

      - The M33 **never writes the clock tree.** PLLs, flexgen channels (`XBARxCFGR`,
      `FINDIVxCFGR`, `PREDIVxCFGR`) and kernel muxes are RCC _local_ resources. The
      reference RIF config gives every one behind the M33's own peripherals to CID1,
      secure and privileged (`CK_KER_USART3,5`, `CK_KER_USART6`, `CK_KER_I2C1,2`,
      `CK_KER_ADC3`). TF-A/OP-TEE program them from the board's `st,flexgen` /
      `st,kerclk` device-tree properties, so they are the board's choice and not the M33's.

      - The M33 **may gate its own peripherals.** Writes to `RCC_PERxCFGR` (`EN`, `LPEN`,
      `RST`) are filtered by the peripheral's RIFSC assignment (the "external RIF
      configuration"), so the CID that owns a peripheral may enable it. ST's firmware
      does exactly this for UCPD1 (`LL_RCC_UCPD1_EnableClock`, UCPD1 assigned to CID2),
      and the TIM2 time driver's `TIM2CFGR` write already worked on hardware. A write to
      a peripheral the M33 does not own is RAZ/WI with an IAC event, not a fault, so it
      fails silently.

      - So: generate a per-peripheral `enable()`/`reset()` from the RCC PAC's
      `<PERx>CFGR` fields, and call it from **generated `init()`** for each
      `[peripheral.*]` the manifest gives this core, not from driver constructors.
      Option A already makes the manifest the owner of record, and `init()` already does
      the time driver's write. `timer_driver::bringup`'s hard-coded `TIM2CFGR` write
      becomes one case of it. P6.2 (checking the RIFSC CID at construction) is what turns
      the silent WI into an error.

- [ ] **P2.3 Kernel-clock frequency.** Replace the `clock_hz` constructor argument with a
      generated `frequency()` read from the live mux/divider registers (Embassy's
      `ClockGen::gen_mux`). Keep an override for clocks the core cannot read.
      _Decision for STM32MP2 (2026-11-30):_ read the live registers, as ST's own M33 HAL
      does. Its UART driver works out the baud divisor through `HAL_RCCEx_GetPeriphCLKFreq`, which
      reads `RCC->XBARxCFGR[ch]` and the PLL registers, and `SystemCoreClockUpdate` does
      the same for the MCU clock, in production boot, from the non-secure M33, in a RIF
      configuration where those resources are CID1 and secure. The RM says a denied access
      is RAZ, so that firmware working implies reads of these registers are not filtered.
      _Confirmed on hardware (2026-12-02):_ the M33 on an STM32MP257F-DK read
      `XBAR0CFGR` = `0x40` (PLL4, enabled) and `FINDIV0CFGR` = `0x42` (÷3), so
      `CK_ICN_HS_MCU` = 1200 / 3 = 400 MHz, matching the TF-A `st,flexgen` entry; and
      channel 9 as `HSI_KER` ÷1 = 64 MHz (see
      [settled on hardware](#settled-on-hardware-2026-12-02)). Keep
      the manifest's `[peripheral] clock` as the override, and as a cross-check where the
      board is known.
      The kernel rate is the **board's**, not the chip's: the reference CubeMX config
      clocks TIM1/TIM2 at 200 MHz, while `timer_driver::bringup` hard-codes
      `TIM2_CLOCK_HZ = 64 MHz` for the boards validated so far. A live read removes that
      assumption.
- [ ] **P2.4 Typed pins.** Generate `TxPin<T>`, `SckPin<T>`, etc. with AF (MP2) or IOMUXC
      mux + input-select (i.MX 9), used by generated `init()` to apply the manifest's pins
      (constructors do not take pins; see the decision below). Reference: Embassy's
      `pin_trait_impl!` and `embassy-nxp`'s `generate_iomuxc`.
      _Progress (2026-11-05):_ the pin and mux data is generated
      (`database/signal/<family>.json`, `consortium_data::signal`), and manifest pin
      assignments are validated for every owner.
      _Decision (2026-11-30):_ [Pin Assignment option A](pin-assignment.md#decision-option-a).
      The manifest owns pins, and constructors do **not** take them, unlike Embassy: in an
      AMP system the controller core owns only part of the SoC, so pins are applied by
      each owner's mechanism (DTS `pinctrl` for `ap`, generated `init()` on STM32MP2 and
      i.MX 93 controller cores, SM config or SCMI on i.MX 95). This item is therefore
      redefined: generate pad singletons and pin traits as the apply path used by
      generated `init()`, plus per-owner lowering in `consortium-cfg`, rather than
      Embassy's `pin_trait_impl!` on public constructors.
      _Generator note (2026-12-01):_ the i.MX `database/signal` rows store IOMUXC
      registers at the **secure** alias (i.MX 93: `0x543C_xxxx`), while the chip maps give
      `IOMUXC1` at the non-secure `0x443C_0000`. Generated pin data should carry offsets
      from the block base, not these absolute addresses.
      _Status (2026-11-30):_ validation only. `consortium-data` needs `std`, so no HAL
      reads the data, and `consortium-cfg` lowers no pin into generated code or DTS
      `pinctrl`. i.MX sources carry no package data, so pads missing from smaller
      packages (i.MX 95 VT's GPIO_IO35–37) pass validation.
- [x] **P2.5 Typed DMA requests.** Generate `TxDma<T>`/`RxDma<T>` per peripheral signal, and
      replace the hand tables in both `dma.rs` (MP2 has no USART/SPI/I2C/I3C/SAI entries;
      i.MX 9 has only LPTMR/TPM/ADC). Removes the raw `tx_request: u8` from MP2 I2C DMA.
      _Status (2026-12-03):_ done, and verified on all three boards
      ([Dec 3 log](../../log/dec-3-dma-irq.md)), which also found and fixed wrong STM32MP2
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
      _Progress (2026-11-05):_ request numbers are generated into
      `database/signal/<family>.json`, and match all 42 hand-written i.MX 9 entries. The
      traits are not generated yet; see [Pin Assignment](pin-assignment.md#dma-requests-are-independent-of-this-choice).
      _Status (2026-11-30):_ every hand-written entry matches the generated data: i.MX 9
      63 of 63 (counting i.MX 952) and STM32MP2 73 + 65, once MP21 `LPTIM2_IC1` was
      settled (Phase 0). No test enforces the match, so the hand tables can drift until
      the traits replace them. This is the recommended next step, since it does not
      depend on the pin decision.
- [ ] **P2.6 Typed interrupts.** Adopt `embassy_hal_internal::interrupt_mod!` and
      `bind_interrupts!` so async constructors require a `Binding` proof and unpend/enable
      their own NVIC line. Today a missing forwarder makes `.await` hang silently.
      _Status (2026-12-05):_ implemented ([plan](typed-interrupts.md)), and passed on MP25
      and i.MX 93 ([Dec 5 log](../../log/dec-5-typed-interrupts.md)); the i.MX 95 I2C check
      waits for stage C, because the board's System Manager does not grant the M7 LPI2C1. Embassy's model is forked into `consortium-hal`, the
      generated maps declare one type per line, and every driver with an async path
      (ADC, CAN, DMA, I2C, I3C, LPTIM/LPTMR, SPI, UART) takes a binding and enables its
      own line, steered ones included. GPIO edges wait for P3.2.
- [ ] **P2.7 Every interrupt signal.** `impl_*!(…, Some(irq))` carries one line. MP2
      TIM1/8/20 bind only `_UP` (BRK/TRG*COM/CC are lost) and FDCAN only IT0.
      \_Scope (2026-12-01):* also fix the generator's lookup of paired eDMA lines (all
      i.MX 95 DMA4/DMA5 and i.MX 93 DMA4 channels currently get `None`, as does i.MX 93
      ADC1), and include the [IRQSTEER driver](#imx-95952-irqsteer) so steered i.MX 95/952
      sources get lines too.
      _Status (2026-12-03):_ implemented, one hardware question open
      ([Dec 3 log](../../log/dec-3-dma-irq.md#imx-95-interrupt-lines-and-irqsteer-p27)).
      Each driver's `Instance::IRQ` is now `const LINES: Lines`, a struct with one
      `Option<consortium_hal::line::Line>` per signal the block raises (FlexCAN `irq`/
      `error`, RGPIO `int0`/`int1`, eDMA `ch`/`error`, STM32MP2 TIM `irq`/`up`/`cc`/`brk`/
      `trg_com`, FDCAN `it0`/`it1`, …). A `Line` is `Nvic(n)` or
      `Steered { input, output, line }`. `gen_peripherals.py` fills every field from the
      chip dump's `irqs` records through per-binding signal tables and fails on a signal
      no table maps, and `just pac-test` checks each generated line against the dump.
      The paired eDMA lines resolve (i.MX 95 EDMA5*2 channels are direct, lines 128–159),
      and LPSPI9 on i.MX 952 is steered rather than the bogus NVIC 954. P2.8 generates
      IRQSTEER vectors for driver bindings. The time driver takes TIM2/LPIT1's direct
      line and generated Type-A doorbells require a direct line. On the FRDM-i.MX95 the
      generated direct line of `EDMA5_2_CH2` fired, and forcing two inputs on each of the
      10 IRQSTEER outputs reached exactly that output's vector. The i.MX 93 eDMA3 and
      STM32MP25 HPDMA3 lines fired too. Steered source \_n* is input `n - 234`, not
      `n - 240`: MU7_A (244), MSGINTR1 (246) and MSGINTR2 (247) asserted inputs 10, 12
      and 13. The generator and `consortium-data` use the measured rule; i.MX 952 is
      assumed to number alike.
- [x] **P2.8 `consortium-cfg` vectors for async drivers.** The generated `Irqs` binds
      I2C, UART (plain and buffered), SPI, CAN, I3C, DMA channels, LPTIM/LPTMR, and ADC
      for peripherals owned by the endpoint. For i.MX eDMA, declare the channel
      singleton (for example, `[peripheral.edma5_2_ch0]`) in the manifest. Shared vectors
      are emitted once, including each eDMA controller's error handler where the core
      has an error source. An IRQSTEER output reads pending inputs once and dispatches
      the handlers associated with each asserted input. Generated `init()` sets CPU
      priorities and the async constructors enable their sources. Hardware verification
      of the generated IRQSTEER dispatch is pending.

### Phase 2 data sources

Surveyed on 2026-10-05. Each row says where a field can be generated from today, and what
still has to be read out of the reference manual (RM/TRM) or datasheet (DS). The sources
outside the repository are STM32CubeMX 6.18 (`STM32CubeMX.app/Contents/Resources/db`:
`mcu/*.xml`, `mcu/IP/*_Modes.xml`, `plugins/clock/STM32MP2{,1}.xml`) and the MCUXpresso
Config Tools 26.09 processor data for `MIMX9352xxxxM`, `MIMX9596xxxxN` and
`MIMX9596xxxxQ` (abbreviated CT 93 / CT 95 below; CT 95 figures are the VZ package unless
noted). Both are vendor-licensed, so a generator may read them but the repository should
not vendor them.

Corrections to earlier assumptions: CubeMX lists only the IPs it can configure, so it
omits HSEM, EXTI1/2, IPCC2 and the whole CM0+ context; the CMSIS headers and HAL RCC
macros (`__HAL_RCC_HSEM_CLK_ENABLE`, `__HAL_RCC_IPCC2_CLK_ENABLE`) still cover them.
The i.MX 93 SDK `fsl_clock.{h,c}` already carries the LPCG gate per IP and every root's
four mux sources; only PLL arithmetic and limits are missing. On i.MX 95 the SDK
`CLOCK_EnableClock` is an empty stub, because the System Manager owns clocks (P6.1).

Chip-dump fixes made during the survey:

- [x] **`stm32mp25_cm0p.json` had no peripherals.** `parse_stm32.py` matched only the
      TrustZone `NAME_BASE_NS` / `NAME_NS` spellings, and the CM0+ header (no TrustZone)
      uses `NAME_BASE` / `NAME`. The dump now lists the 25 instances the header declares
      (GPIOZ, LPDMA, EXTI2, HSEM, IPCC2, LPUART1, SPI8, I2C8, I3C4, LPTIM3–5, ADF1, RTC, TAMP,
      IWDG5, WWDG2, PWR, RISC, …), each at the same base as the CM33's non-secure view.
      Because the CM0+ now has a chip map, `consortium-cfg` builds its IPCC doorbell from
      the `IPCC2` singleton instead of `new_mapped(0x4625_0000)` (snapshots updated).
      The IPCC/HSEM/GPIO doorbells' `atomic-waker` needed compare-and-swap, which ARMv6-M
      lacks; on targets without pointer-width CAS they now enable its `portable-atomic`
      feature, and `consortium-runtime-mcu` already selects portable-atomic's
      `critical-section` fallback. The melt-pot firmware dependency set now type-checks for
      `thumbv6m-none-eabi`.
      The sealed time driver is now emitted only for a core whose chip map lists its timer
      (`components/time.rs`), so the CM0+ no longer brings up TIM2, which it cannot reach.
      _Residue:_ nothing links or runs that path, and no example has a CM0+ endpoint. The
      CM0+ has no time driver: an LPTIM3–5 driver (Embassy's `time_driver` has an LPTIM
      variant) would give it `embassy-time`.
- [x] **STM32MP23 is a supported subset target.** MP23 is the MP25 die (DIE505) and
      shares its reference manual (RM0457, memory map included), so
      `stm32mp235fxx_cm33.h` declares the MP25 superset; the MP23 datasheet (DS14634 Rev 3)
      defines what is actually there. - Chip dump: IR patch `scripts/pac/patches/ir/0002-stm32mp23-cm33-absent-instances.diff`
      drops GPIOJ/K (no MP23 package bonds them), LPDMA ("3 DMA controllers, 48 channels"
      = 3 HPDMA), IWDG5/WWDG2 ("4 independent + 1 window" watchdogs) and IPCC2 (no
      CM0+), with their IRQs. EXTI2 stays: the SmartRun domain remains. - HAL: `stm32mp23x` keeps the PAC's `stm32mp257` interrupt table (identical numbering)
      but mounts its own generated singleton map, `peripherals/stm32mp23.rs` (228 vs 253),
      so I2C3–6, SPI6/7, FDCAN3, TIM20, UART8/9, I3C3, ADF1, LPDMA, IPCC2, … are compile
      errors instead of bus faults. The IPCC doorbell binds IPCC2 on `stm32mp25x` only. - Memory database: SRAM1 base fixed (`0x000400000` → `0x00040000`), LPSRAM1–3
      removed (they are the 32 KB between 776 KB and 808 KB), IPCC2 removed, and the MP25
      `remoteproc` section added (its windows are all in DDR). - Tests: `Consortium.example.stm32mp235.toml`, a `tests/configs/stm32mp235` snapshot,
      and session tests rejecting IPCC2, a `cm0p` endpoint, I2C3 and an LPSRAM window.
      _Residue:_ no MP23 hardware is exercised; CM33 firmware that stays within the MP23
      set runs unchanged on an STM32MP257F-DK, since addresses and vectors match.

**STM32MP2** (MP21 / MP23 / MP25; CM33 and CM0+)

| Item      | Data                                    | From existing data                                                                                     | From RM / DS                                                                                                          |
| --------- | --------------------------------------- | ------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| P2.1      | Instances, base addresses               | CMSIS headers → `consortium-data` chip dumps (done)                                                    | —                                                                                                                     |
| P2.1      | Register kind/version                   | CubeMX MCU XML `IP Version` (e.g. `sci3_v2_3`, `i2c2_v1_3`)                                            | —                                                                                                                     |
| P2.1/P2.4 | Pins and AF                             | CubeMX `GPIO-STM32MP2{,1,3}_gpio_v1_0_Modes.xml` (AF per pin and signal); balls per package in MCU XML | **RM:** confirm GPIOZ is the CM0+'s only port (the header declares no other)                                          |
| P2.1/P2.5 | DMA request signals                     | Numbers: `stm32mp2xx_hal_dma.h` (327 defines); names: CubeMX `HPDMA-*_Modes.xml`                       | ~~**DS/errata:** cut 1 vs cut 2~~ (cut 2 only, 2026-12-02); **RM:** check each name                                   |
| P2.1      | DMA channels                            | CMSIS / CubeMX: HPDMA1–3 × 16, LPDMA × 4                                                               | **RM:** per-channel FIFO size and 2D/linked-list support; which HPDMA the M33 should use. MP23 has no LPDMA (DS14634) |
| P2.1/P2.6 | Interrupts                              | CMSIS `_cm33.h` / `_cm0.h`; CubeMX `NVIC2-*_Modes.xml` maps IRQ → instance                             | **RM:** fan-out of CM0+ aggregated lines (`EXTI2_L/H`)                                                                |
| P2.1      | NVIC priority bits                      | CMSIS `__NVIC_PRIO_BITS` (M33 = 4, CM0+ = 2)                                                           | —                                                                                                                     |
| P2.1      | IPs CubeMX omits (HSEM, EXTI1/2, IPCC2) | CMSIS headers (base, IRQs); HAL RCC macros                                                             | **RM:** which core may reach them; required RIF settings                                                              |
| P2.2      | Enable/reset bits                       | HAL `__HAL_RCC_*_CLK_ENABLE` / `_FORCE_RESET` (`xxxCFGR.EN/RST`)                                       | —                                                                                                                     |
| P2.2      | Shared enable bits (refcount)           | CubeMX `ClockEnableMode` (e.g. `ADC12`)                                                                | —                                                                                                                     |
| P2.2/P2.3 | RCC ownership and readability           | —                                                                                                      | **RM (RCC/RIF):** what a non-owner CID may read/write under `RCC_RxCIDCFGR`                                           |
| P2.3      | Peripheral → flexgen (`XBAR`) channel   | CubeMX `plugins/clock/STM32MP2{,1}.xml` (e.g. USART1 = XBAR19); HAL `RCC_PERIPHCLK_*`                  | **DS/errata:** `RCC_PERIPHCLK_*` indices shift between cuts                                                           |
| P2.3      | Mux sources and dividers                | HAL `stm32mp2xx_hal_rcc_ex.h` (XBAR sources, divider ranges); CubeMX clock XML                         | **RM:** exact `FINDIV`/`PREDIV` and PLL formulas                                                                      |
| P2.3      | Max kernel frequency                    | CubeMX clock XML (not yet verified)                                                                    | **DS:** frequency limits table                                                                                        |
| P2.7      | Every signal (TIM BRK/UP/TRG_COM/CC, …) | Encoded in CMSIS IRQ names, cross-checked with `NVIC2` XML                                             | —                                                                                                                     |
| P2.8      | `consortium-cfg` vectors                | Derived from P2.6/P2.7                                                                                 | —                                                                                                                     |
| P3.5      | Stop-mode behaviour                     | —                                                                                                      | **RM:** per-peripheral Stop1/Stop2/LP-Stop/LPLV-Stop table                                                            |

**i.MX 93** (CM33) **/ i.MX 95** (CM7)

| Item      | Data                                                        | From existing data                                                                                                                                                                                                | From TRM / DS                                                                                                                                                     |
| --------- | ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P2.1      | Instances, base addresses                                   | SDK `*_COMMON.h` → chip dumps (done)                                                                                                                                                                              | —                                                                                                                                                                 |
| P2.1      | Register kind/version                                       | —                                                                                                                                                                                                                 | **TRM:** `VERID`/`PARAM` reset values per IP                                                                                                                      |
| P2.1/P2.4 | Pins, mux, daisy                                            | SDK `fsl_iomuxc.h`; CT 95: 758 pads, 907 connections (269 with daisy); CT 93: 306 balls, 601 connections (141 with daisy). CT adds ball, power group and signal direction. Per-package sets: see below            | **TRM (IOMUXC):** which functions require `SION` (CT never forces it)                                                                                             |
| P2.1/P2.5 | DMA request signals                                         | 95: `fsl_edma_soc.h`; 93: `periph/PERI_DMA.h` (CT 93 `DMA3.js`/`DMA4.js` duplicate it)                                                                                                                            | —                                                                                                                                                                 |
| P2.1      | DMA channels                                                | `FSL_FEATURE_EDMA_*`; channel IRQ names (DMA5 lines serve channel pairs)                                                                                                                                          | —                                                                                                                                                                 |
| P2.1/P2.6 | Interrupts                                                  | SDK IRQ enum; CT 95 `resource_tables/interrupts.xml` maps vector → device/function per core, but only 93 of 819 CM7 vectors                                                                                       | **95 TRM:** CM7 vectors that reach the NVIC directly vs through IRQSTEER (channel/master/slice), and the `Reserved*` entries. **93:** no table; interrupt chapter |
| P2.1      | NVIC priority bits                                          | CT 95 (CM7 = 4, CM33 = 3); CMSIS header on 93                                                                                                                                                                     | —                                                                                                                                                                 |
| P2.2      | Clock gate (93)                                             | `fsl_clock.h` `clock_ip_name_t`: LPCG index per IP (127 entries; shared gates appear as `kCLOCK_Mu_A`/`_B`); P1.4's `clock::lpcg`                                                                                 | **TRM (CCM):** confirm the shared-gate list only                                                                                                                  |
| P2.2      | Clock gate (95)                                             | SM-owned: `imx-sm` `DEV_SM_CLK_*` IDs and per-LM ownership in `configs/*.cfg`; gating goes over SCMI (P6.1)                                                                                                       | **SM docs:** whether assigning a resource to an LM ungates its LPCG                                                                                               |
| P2.2      | Reset                                                       | —                                                                                                                                                                                                                 | **TRM (SRC):** confirm per-domain resets only, so `reset` stays `None`                                                                                            |
| P2.3      | Root mux sources and divider (93)                           | `fsl_clock.c` `s_clockSourceName[root][0..3]` (every root's four sources); `CLOCK_Get/SetRootClockMux`/`Div` give the `CLOCK_ROOTn_CONTROL` semantics                                                             | —                                                                                                                                                                 |
| P2.3      | Root mux sources and divider (95)                           | CT 95 `clocks/CCM.xml`, `TOP.xml`: mux table with control values, `DIV+1`, `OFF` bit                                                                                                                              | —                                                                                                                                                                 |
| P2.3      | PLL / DFS frequency                                         | CT 95 `clocks/*_PLL*.xml`: VCO from `RDIV`, `MFI + MFN/MFD`, `ODIV`; DFS = VCO / (`MFI + MFN/5`), optional ÷2. The 93 SDK only writes these fields; its `CLOCK_GetIpFreq` uses a hard-coded `g_clockSourceFreq[]` | **93 TRM:** confirm the PLL is the same IP as on 95, and the `RDIV`/`ODIV` encoding                                                                               |
| P2.3      | Peripheral → bus and functional root                        | CT 95 `module_clocks.xml` (e.g. LPUART1 → `BUS_AON` + `LPUART1_CLK_ROOT`); functional root on 93 by name (`kCLOCK_Root_*`)                                                                                        | **93 TRM (CCM):** bus root per IP                                                                                                                                 |
| P2.3      | Max frequency per root                                      | 95: CT limits per voltage mode (OD/NM); `imx-sm` `ES_MAX_HZ_*`/`ES_MIN_HZ_*`                                                                                                                                      | **93 DS:** clock-root limits table (the SDK states only CM33 = 250 MHz at OD)                                                                                     |
| P2.3      | Runtime frequency (95)                                      | SCMI clock-rate query (P6.1)                                                                                                                                                                                      | **SM docs / TRM:** whether the CM7 may read CCM directly                                                                                                          |
| P2.7      | Every signal (CAN `IRQ`/`ERROR`, GPIO `_0`/`_1`, DMA pairs) | Encoded in IRQ names; CT 95 covers CAN                                                                                                                                                                            | **TRM:** what each GPIO `_0`/`_1` line carries; DMA channel-pair → line mapping                                                                                   |
| P2.8      | `consortium-cfg` vectors                                    | Derived from P2.6/P2.7                                                                                                                                                                                            | —                                                                                                                                                                 |
| P3.5      | Stop-mode behaviour                                         | 95: `imx-sm` `fsl_cpu.c` LPI table (GPIO1–5, CAN1–5, LPUART1–8, WDOG3–5)                                                                                                                                          | **TRM (GPC):** the rest of 95, all of 93                                                                                                                          |

The SM model shipped with CT 95 (`sm/sm_model`) covers TRDC security (MDAC/MBC/MRC) only,
and CT `POWER_MODES.xml` names RUN/WAIT/STOP without per-peripheral detail; neither feeds
Phase 2.

#### Package and revision variants

The _line_ (MP257, MP215, 9352, 9596) fixes registers, interrupts, DMA requests and which
GPIO ports exist; the _package_ fixes which pins exist and, on the smallest STM32MP21
package, which peripherals. P2.4 therefore needs the package as well as the line, as
Embassy's metapac chip names do (`stm32h743zi`). Today the cargo features (`stm32mp25x`,
`mimx95`) and `[profile] chip` name only the line.

| Line              | Package                                                       | GPIO pins             | Difference                                                                                                                                                                                                                                             |
| ----------------- | ------------------------------------------------------------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| STM32MP25x        | `AJ` TFBGA361 16×16, `AK` VFBGA424 14×14, `AL` VFBGA361 10×10 | 144 (A–I, Z)          | Identical pins, signals per pin and IP list                                                                                                                                                                                                            |
| STM32MP25x        | `AI` TFBGA436 18×18                                           | 172                   | Adds PI12–15, PJ0–15, PK0–7 (the only package with ports J/K); same IP list                                                                                                                                                                            |
| STM32MP23x        | `AJ`, `AK`, `AL`                                              | 144 (A–I, Z)          | Identical; no package bonds J/K                                                                                                                                                                                                                        |
| STM32MP21x        | `AL` VFBGA361 10×10, `AM` TFBGA289 14×14, `AN` VFBGA273 11×11 | 123 (A–I, Z)          | Identical                                                                                                                                                                                                                                              |
| STM32MP21x        | `AO` VFBGA225 8×8                                             | 98                    | Loses PA12, PB1–3/5–7/9/10, PE10/14, PG8–10/13–15, PH7/8, PI5/6/8, PZ0/1/3, and the IPs LPUART1, LPTIM5, TIM16, TIM17 (plus CSI, LPTIM3, LPTIM4 on MP215); five surviving pins (e.g. PG4, PH4, PA9) lose those IPs' signals                            |
| i.MX 93 (9352)    | VT FCBGA306 14×14, VV FCBGA306 11×11                          | —                     | One CT pin model for every 9352 part (AVTXM, CVVXM, DVVXM, XVVXM)                                                                                                                                                                                      |
| i.MX 93 (93x1/x2) | VX FCBGA208 9×9                                               | —                     | Sold only as MIMX9311/9312/9321/9322 (no 9352). The SDK reuses the 9352 drivers, IOMUXC table and IRQ list for them, so nothing in hand says which pads are unbonded                                                                                   |
| i.MX 95 (9596)    | VZ FCBGA716 19×19                                             | 128 GPIO-capable pads | 313 muxable pads                                                                                                                                                                                                                                       |
| i.MX 95 (9596)    | VT **FCBGA548** 15×15                                         | 125                   | Loses GPIO_IO35–37 (GPIO5 bits 15–17: LPSPI4 SIN/SOUT/SCK, LPUART7 TX/RX, LPUART6_RTS_B, PCIE2_CLKREQ_B routes), the ETH SerDes lane and PCIE2. Shared pads keep identical functions; the ball map differs. Registers, clocks and interrupts identical |

Also: the per-pin AF tables are per line (`GPIO-STM32MP2{,1,3}_gpio_v1_0_Modes.xml`), so a
package only removes pins and never moves an AF. Same-package line changes matter more
than package changes: MP257 → MP235 in `AK` keeps all 144 pins but drops 18 IPs (FDCAN3,
I2C3–6, SPI6/7, UART8/9, TIM20, I3C3, LPDMA1, ETHSW, PCIE, …). i.MX 95 VY (19×19, lidded)
is sold only as MIMX95N6CVYXN.

Silicon revision: the i.MX 95 rev N and rev Q packs are identical in pins (pads, functions,
ball coordinates), interrupts, module clocks, clock tree, SM model and resource tables.
Rev N adds the register blocks `AON_CMUA2`, `NOC_CMUN1` and `ENETC0_GLOBAL`, which the SDK
header already declares, so the generator needs no revision parameter on i.MX 95. The
STM32MP2 silicon cut does change DMA request numbers, but only cut 2 is supported (reading list, item 2).

**Reading list, by impact.**

1. i.MX 95 CM7 IRQSTEER routing. Driver requirements surveyed in
   [i.MX 95/952 IRQSTEER](#imx-95952-irqsteer). Decided on 2026-12-01: the driver is part
   of P2.7. Register model and source numbering (`n - 234`) measured on hardware on
   2026-12-03.
2. ~~STM32MP2 silicon cut identification.~~ Decided on 2026-12-02: cut 2 only, and
   `init()` refuses cut 1 (see [STM32MP2 silicon cuts](#stm32mp2-silicon-cuts)).
3. ~~STM32MP2 RCC/RIF read access from the M33.~~ Decided on 2026-11-30 (see
   [STM32MP2 RCC and RIF](#stm32mp2-rcc-and-rif)): the M33 gates its own peripherals,
   never writes the clock tree, and reads it live. Confirmed on hardware on 2026-12-02.
4. STM32MP2 CM0+ reach (GPIOZ only?) and `EXTI2` fan-out.
5. HPDMA per-channel capabilities.
6. i.MX 93 PLL confirmation and clock-root limits (DS).
7. i.MX 93 9×9 (VX) ball map — only if the 93x1/93x2 parts are to be supported.
8. `SION` requirements, `VERID` versions, SRC resets, stop-mode tables.

### STM32MP2 RCC and RIF

Sources: RM0457 §21.7 (RCC RIF function), and ST's CubeMX project for the STM32MP257F-DK
in `references/stm32mp257f-dk` (contexts `A35TD_TZDIS`: A35 trusted domain, M33 non-secure as
CID2). The RIF settings below come from its OP-TEE `*-mx-rif.dtsi`.

| What                                     | RIF resource                                               | Reference config                                                                                           | Consequence for the M33                                                                             |
| ---------------------------------------- | ---------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Peripheral (RIFSC)                       | `STM32MP25_RIFSC_<P>_ID`                                   | CID2: UART5, USART6, I2C1, TIM2, TIM6, ADC3, UCPD1, IWDG3/4, WWDG1, CRC, CRYP2; HPDMA3 ch 0–13; IPCC1 CPU2 | Registers accessible; the CID that owns the peripheral                                              |
| `RCC_PERxCFGR` (`EN`/`LPEN`/`RST`)       | External: inherited from the peripheral's RIFSC assignment | Follows the row above                                                                                      | Writable by the owner, so the M33 may gate its own peripherals; otherwise RAZ/WI and an IAC event   |
| Flexgen channel, kernel mux, PLL, SYSCLK | Local: `RIF_RCC_RESOURCE(n)`                               | CID1, secure, privileged (USART3/5, USART6, I2C1/2, ADC3, PLL4–8); semaphore for LPTIM1/2, FDCAN, SPI1/4–8 | Configured by TF-A/OP-TEE from `st,flexgen`/`st,kerclk`; the M33 does not write them                |
| `CPU2_RES`                               | Local: `RIF_RCC_RESOURCE(71)`                              | CID2, non-secure, privileged                                                                               | The M33's own reset/control                                                                         |
| GPIO pins                                | Per pin: `RIF_IOPORT_PIN(n)`                               | CID2 for the M33's pads (PG9/PG10 UART5, PG13/PI1 I2C1, …)                                                 | The M33 writes `MODER`/`AFR` for its pads itself (CubeMX MSP code); Linux's DTS never mentions them |

Flexgen rates in the reference config, `src / (prediv + 1) / (findiv + 1)`: channel 9
(USART3/5) and 20 (USART6) are HSI_KER at 64 MHz, 12 (I2C1/2) is PLL4 / 12 = 100 MHz, and
47 (ADC3) is PLL5 / 4 = 133 MHz, matching the `.ioc` roots.

What this means beyond P2.2/P2.3: the RIF assignment itself (RIFSC, per-pin GPIO, RCC
resources) lives in the TF-A/OP-TEE device trees, which Consortium does not generate yet.
Under [Pin Assignment option A](pin-assignment.md#decision-option-a), an M33-owned
peripheral or pad is only usable if that config gives it to CID2. _Decided
(2026-11-30):_ `consortium-cfg` **emits** it, through a platform-neutral
[access-control IR](pin-assignment.md#access-control-ir) rendered as TF-A/OP-TEE
fragments on STM32MP2, `init()` code on i.MX 93, and System Manager configuration on
i.MX 95/952. This belongs with P6.2.

### STM32MP2 silicon cuts

Decided on 2026-12-02: **cut 2 only.** This replaces the 2026-11-30 decision to support
every cut. Cut 1 (`REV_ID` `0x1000`, rev A) is early silicon: an STM32MP257F-DK bought
in February 2026 already reads `REV_ID` `0x2000`
([settled on hardware](#settled-on-hardware-2026-12-02)). Carrying a revision check
for silicon nobody runs costs code and tests for no user.

ST's sources have a single compile-time switch, `STM32MP25XX_SI_CUT1_X`, checked here
against the CubeMX reference project's HAL and CMSIS headers. For an M33 HAL it changes two
things, both now taken at their cut 2 values:

- **HPDMA requests 166–183 do not exist on cut 1** (`stm32mp2xx_hal_dma.h`): LPUART1
  RX/TX, I2C8 RX/TX/EVC, SPI8 RX/TX, ADF1_FLT0, LPTIM3/LPTIM4 IC1/IC2/UE, and I3C4
  RX/TX/CMD/STAT. P2.5 generates them like every other request, with no marker or
  runtime check.
- **USART FIFOs are 16 entries on cut 1 and 64 on cut 2** (`stm32mp2xx_hal_uart_ex.c`).
  P4.1 may assume 64.

Everything else behind the switch (the DCMIPP IP plug and DDR controller registers)
belongs to the A35 side. The RCC headers carry no cut switch.

So that a cut 1 board fails loudly rather than misbehaving on those request lines, the
STM32MP23/25 HAL's `init()` reads `DBGMCU_IDCODE` (`0x4A01_0000`, readable from the
non-secure M33) and panics if `REV_ID` is `0x1000` (`IS_DEVICE_REV_A()` in ST's
`stm32mp257fxx_cm33.h`). Landed with P2.5 (2026-12-03). STM32MP21 is a separate die and not
affected. The check runs on the Cortex-M33 only (by `SCB.CPUID`): the CM0+ also calls
`init()`, and whether it can read DBGMCU is unverified.

### i.MX 95/952 IRQSTEER

_Decided (2026-12-01): the driver is part of P2.7._ Steered sources get real lines rather
than being marked unsupported, because on i.MX 952 ordinary peripherals (LPSPI9, GPT2–5,
SAI6, XSPI1) have no other interrupt path. What the driver takes, surveyed on 2026-11-30 from the chip dumps
and the generated PAC.

**What is steered.** On the CM7, interrupt lines 224 and up are IRQSTEER _outputs_
(`IRQSTEER_0..9` on i.MX 95, `IRQSTEER_0..11` on i.MX 952). The chip dumps number the
steered _sources_ from 240.

| Chip     | IRQSTEER block (PAC)                                                        | Outputs → CM7 lines | Steered sources | Sources                                                                                                                    |
| -------- | --------------------------------------------------------------------------- | ------------------- | --------------- | -------------------------------------------------------------------------------------------------------------------------- |
| i.MX 95  | `irqsteer` at `0x44680000`: 20 `CHn_MASK`/`SET`/`STATUS` words (640 inputs) | 10 → 224–233        | 57 (240–761)    | MU4_A/B, MU5_B, MU6_B, MU7_A, MU8_A, MSGINTR1/2, 48 DMA5 channel pairs (DMA5_3/DMA5_4, plus DMA5_4_ERROR)                  |
| i.MX 952 | `irqsteer_mimx952`: 24 words (768 inputs), `CHn_SET` at `0x64`              | 12 → 224–235        | 113 (240–954)   | The above plus LPSPI9, GPT2–5, SAI6, XSPI1, ISI, CSI1/2, ASRC1/2, CCM, TRDC*MGR*\_, ERM\_\_, NOC\_\*, MU_C2–9/MU_D1–2, V2X |

Both chips have 64 inputs per output. Source _n_ (240 and up) is input `n - 234` on
output `(n - 234) / 64`, measured below; inputs 0–5 have no MCUX number. Linux's
`irq-imx-irqsteer` indexes the mask words from the top (`reg_num - irq / 32 - 1`).

_Hardware (2026-12-03, FRDM-i.MX95 under `mx95frdmrpmsg.cfg`):_ the register model is
confirmed. Forcing inputs through `CHn_SET` showed the mask, `SET` and status words
indexed from the top, output _m_ serving inputs `64m..64m+63`, and `MINTDIS` bit _m_
gating output _m_, on all 10 outputs. The block needs no channel enable (offset 0,
Linux's `CHANCTRL`, reads 0). With every input unmasked, MU7*A (source 244) asserts
input 10, MSGINTR1 (246) input 12 and MSGINTR2 (247) input 13, so source \_n* is input
`n - 234`, not the `n - 240` first inferred
([Dec 3 log](../../log/dec-3-dma-irq.md#mu7_a-and-the-rule)).

**Driver work.**

1. **HAL module** `irqsteer` (i.MX 95/952 only), over the existing PAC blocks. It
   unmasks and masks a source in `CHn_MASK`, clears an output's bit in `CHn_MINTDIS`,
   and enables the output's CM7 line. Mask read-modify-writes run in a critical
   section, since outputs share words.
2. **Dispatch.** An output's handler reads its two `CHn_STATUS` words and services each
   set bit. Sources are level-sensitive and IRQSTEER latches nothing, so nothing is
   acknowledged at IRQSTEER; each peripheral's own `on_interrupt` clears its source, as
   it does today.
3. **A steered line type.** Done (P2.7): `consortium_hal::line::Line` is
   `Nvic(u16)` or `Steered { input, output, line }`, computed by `gen_peripherals.py`
   and carried in each driver's `Instance::LINES`. P2.6's binding then knows whether to
   enable a CM7 line or an IRQSTEER input plus its output.
4. **Generated vectors.** `consortium-cfg` emits the `IRQSTEER_<m>` vector only for
   outputs serving a manifest-owned peripheral. Each vector reads the pending inputs
   for its output and dispatches statically to their typed handlers (P2.8).
5. **Ownership.** The System Manager must grant the M7 the IRQSTEER block and keep its
   clock on. Through the [access-control IR](pin-assignment.md#access-control-ir), that is
   one more SM-config resource. The stock `mx95frdm.cfg` makes the M7's LM its owner
   (`IRQSTEER_M7 OWNER`), and the M7 reached it under `mx95frdmrpmsg.cfg` on
   2026-12-03.
6. **Tests.** Fake-MMIO tests for index/word/output mapping, as for the bells, are in
   `irqsteer.rs`. On hardware, forced inputs pass on every output, and three real
   sources (MU7_A, MSGINTR1/2) fixed the numbering. No steered source has yet run a
   driver end to end: the RPMsg SM config grants the M7 no DMA5_3 channel.

**Size.** About one PR for the HAL module and tests, plus the steered-line type in the
generator (shared with P2.7) and the vectors in `consortium-cfg` (shared with P2.8).

**Why it matters more on i.MX 952.** On i.MX 95 the steered sources are secondary: MU
sides the CM7 does not use (its doorbell is MU7*B, a direct line), MSGINTR, and the
DMA5 channels. On i.MX 952, ordinary peripherals (LPSPI9, GPT2–5, SAI6, XSPI1) are
reachable \_only* through IRQSTEER.

## Phase 3 — Cross-cutting HAL infrastructure

- [ ] **P3.1 `Peri<'d, T>` lifetimes and reconfiguration.** Constructors take
      `Peri<'static, T>`, so a driver cannot be rebuilt with a different configuration.
      Take `Peri<'d, T>` (allowing `reborrow()`), and implement
      `embassy_embedded_hal::SetConfig` for UART, SPI and I2C so shared-bus helpers work.
      _Status (2026-12-05):_ implemented with P2.6; the reborrow round trip passed on MP25
      and i.MX 93 ([Dec 5 log](../../log/dec-5-typed-interrupts.md)). Every driver
      takes `Peri<'d, T>`, `Drop` disables the block and its line (split halves
      refcounted), and CAN and I3C also implement `SetConfig`.
- [ ] **P3.2 EXTI / GPIO edge interrupts.** Both `gpio.rs` have an unwired `State`. MP2
      needs an EXTI driver (no PAC block yet) and `ExtiInput`; i.MX 9 needs the RGPIO
      `ICR`/`ISFR` path on `GPIOn_0/1`. Implement `embedded_hal_async::digital::Wait`.
      Reference: `embassy-stm32/src/exti`, `embassy-nxp/src/gpio/rt1xxx.rs`.
- [ ] **P3.3 GPIO modes.** MP2 lacks pull, speed, open-drain, alternate-function and analog;
      i.MX 9 lacks IOMUXC pad control (mux, pull, drive, `SION`, input select). Model them
      as Embassy's `Flex`/`Input`/`Output`/`OutputOpenDrain`, plus `AfType`.
- [ ] **P3.4 Clock model.** A read-only view of the clock tree (MP2 flexgen
      `XBAR`/`FINDIV`/`PREDIV`; i.MX 9 `CLOCK_ROOT`) with a `clocks()` accessor, following
      `embassy-mcxa/src/clocks`.
      _Found (2026-12-05):_ the MP2 time driver assumes TIM2 at 64 MHz, and on the DK
      Embassy time ran about 3× fast
      ([log](../../log/dec-5-typed-interrupts.md#stm32mp25-the-time-base-runs-about-3-fast)).
      The time driver should take its rate from this model.
- [ ] **P3.5 Low power.** No stop-mode refcounts, RTC wakeup, or `low-power` executor
      (`embassy-stm32/src/low_power.rs`, `embassy-mcxa/src/clocks/sleep.rs`).
- [ ] **P3.6 Executors and utilities.** `InterruptExecutor` support, `uid`, a `fmt.rs`
      shim, and `defmt::Format` on public config/error types.

## Phase 4 — Per-driver feature parity

| ID   | Driver | Missing versus Embassy                                                                                                                                                                                                                                                                 |
| ---- | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P4.1 | UART   | Data bits, parity, stop bits; RTS/CTS; RS-485 DE timing; half-duplex; swap/invert; 8× oversampling; `read_until_idle`; break; DMA and `RingBufferedUartRx`                                                                                                                             |
| P4.2 | SPI    | 16/32-bit words; DMA; slave mode; TX-only/RX-only/half-duplex; hardware NSS; CRC; I2S (MP2)                                                                                                                                                                                            |
| P4.3 | I2C    | Target (slave) mode; 10-bit addressing; async DMA; rise/fall-aware timing and Fast-mode Plus (MP2 `TIMINGR`, LPI2C `MCCR0`)                                                                                                                                                            |
| P4.4 | DMA    | MP2 LPDMA channels (IRQs exist, no bindings); general linked-list/scatter-gather (`embassy-mcxa` `ScatterGatherBuilder`); priority; RIF/CID config (MP2)                                                                                                                               |
| P4.5 | CAN    | FD frames; hardware acceptance filters; more TX buffers; i.MX 9 RX FIFO instead of one RX mailbox                                                                                                                                                                                      |
| P4.6 | Timers | MP2 modes are polling-only (make input capture / PWM input async); MP2 TIM PAC is hand-written with most registers as bare `u32`; i.MX 9 TPM has PWM and eDMA-backed input capture (`InputCapture`, `RingBufferedCapture`) but no QEI or one-pulse; no TPM/LPTMR time driver on i.MX 9 |
| P4.7 | HSEM   | Embassy's `hsem` offers mutex lock/unlock; ours is doorbell-only                                                                                                                                                                                                                       |

## Phase 5 — Missing peripherals

**STM32MP2.** ST's CM33 header defines 86 register-block types; our PAC covers 14 (`adc`,
`dma`, `dma_channel`, `fdcan`, `gpio`, `hsem`, `i2c`, `i3c`, `iwdg`, `lptim`, `rcc`, `spi`,
`timer`, `usart`). Missing, in rough priority for a coprocessor:

- [ ] EXTI, PWR, SYSCFG, IPCC (IPCC currently hand-rolled in `consortium_core::bell::ipcc`)
- [ ] RTC, TAMP, WWDG
- [ ] RIF: RIFSC, RISAF, RISAB, IAC (see P6.2)
- [ ] CRC, RNG, HASH, PKA
- [ ] SAI, SDMMC, OCTOSPI, MDF/ADF, SPDIFRX
- [ ] VREFBUF, DTS

**i.MX 9.**

- [ ] SAI, FlexSPI and FlexIO drivers (the PAC blocks exist for the latter two)
- [ ] TRDC model (the i.MX counterpart of RIF)

## Phase 6 — Platform plumbing Embassy never needs

- [ ] **P6.1 i.MX 95 SCMI client.** Clocks, power domains, pinctrl and resets belong to the
      System Manager and are requested over an MU with SCMI. Nothing in the HAL speaks
      SCMI yet (`submodules/imx-sm` is unused). Until it does, `clock.rs` is inert on
      i.MX 95 and depends on the SM board config pre-opening everything.
      _Progress (2026-11-07):_ `consortium-pmi-scmi` is an SCMI agent (BASE, CLOCK,
      PINCTRL, POWER, RESET) over any `Region` and `Doorbell`, with `blocking_call` for
      synchronous bring-up, tested against a scripted platform. Still missing: the i.MX 95
      binding (the SM's MU lines and SMT window as a chip-database record), any caller in
      `hal-imx9` or `consortium-cfg`, and hardware validation. `clock.rs` stays inert on
      i.MX 95 and i.MX 952.
- [ ] **P6.2 STM32MP2 RIF ownership checks.** Verify at construction that the peripheral's
      (and DMA channel's) RIFSC CID belongs to this core, and return an error instead of a
      fault or a silent no-op. `embassy-stm32/src/rif.rs` is the register model to follow.
- [ ] **P6.3 i.MX 93 secure stage, then non-secure user code.** _Decided (2026-12-02):_
      the CM33 runs only a short generated secure stage at reset, then branches to user
      code in non-secure state (`BXNS`), so user code matches the other families' controller
      cores (see [CPU security state](#cpu-security-state)). The secure stage sets up the
      SAU (non-secure code and data, plus a non-secure-callable region if any secure
      service exists), routes the user's interrupts with `NVIC_ITNS`, sets `VTOR_NS`, and
      does any setup that must be secure. Secure services, if ever needed, are entered
      only through CMSE entry points; none are planned, and the first version needs no
      CMSE support in the compiler.
      _Prerequisite:_ stock TF-A grants the M33 (DID2) its TCM and every peripheral block
      for **secure access only** (`secure = true`, TRDC `NSE` clear, in NXP `imx-atf`
      `plat/imx/imx93/trdc_config.h`), so non-secure code could neither execute from TCM
      nor reach a peripheral.
      _Route (confirmed on hardware, 2026-12-02):_ the secure stage sets DID2's `NSE` bits
      itself. TF-A gives TRDC's own registers to every domain as secure-privileged
      read-write (global policy 7) and locks neither the other policies nor the per-block
      words; the CM33's master assignment passes its TrustZone state through (`SA` = 2).
      The CM33 set and restored `NSE` for one block of its own record (see
      [TRDC from the CM33](#trdc-from-the-cm33)). So the access rules come from
      Consortium's secure stage, not a TF-A change, with one gap: TF-A rewrites `TRDC_W`
      (WAKEUPMIX: AIPS2/3, GPIO2–4) and `TRDC_N` (NICMIX: OCRAM) from its table when those
      domains power back up (`trdc_w_reinit`, `trdc_n_reinit`), so after a Linux suspend
      those grants revert to secure-only. `TRDC_A` (AONMIX: TCM, AIPS1 peripherals such as
      MU1, LPIT1, LPUART1/2, IOMUXC, CCM, and GPIO1) is never rewritten. Closing the gap
      needs either TF-A's table (emitted through the
      [access-control IR](pin-assignment.md#access-control-ir)) or user code's resources
      kept in AONMIX.
      _Order inside the secure stage:_ mux pads and open clock gates (IOMUXC and CCM stay
      secure-only), set `NSE` for user code's TCM blocks, peripherals, GPIO ports and
      shared-memory blocks (a block with `NSE` set refuses secure accesses, so the stage
      finishes with each block first), program the SAU and `NVIC_ITNS`, load `MSP_NS` and
      `VTOR_NS`, then `BXNS`. The two images ship as one ELF, user code embedded in the
      secure stage's image, so remoteproc loads it as today.
      _Prototype on hardware (2026-12-02):_ the melt-pot bring-up firmware ran its
      Embassy code non-secure behind a hand-written stage
      (`examples/melt-pot/imx93/mcu/src/secure.s`, see the
      [engineering log](../../log/dec-2-imx93-trustzone.md)). Three facts the table
      above did not predict: NXP's kernel boots the CM33 from the ELF's `.interrupts`
      section, the CM33's OCRAM accesses are checked in `TRDC_N` MBC3 `mem1` (Linux's
      in `mem0`), and a denied OCRAM access is dropped silently while a denied
      peripheral access is a precise BusFault.
      Design for the generated stage, its build integration and the CMSE direction:
      [Secure Stage (i.MX 93)](../pmi/secure-stage.md).
      Until the generated stage lands the i.MX 93 firmware runs entirely secure.
- [ ] **P6.4 i.MX 95/952 System Manager configuration.** The i.MX 95/952 renderer of the
      [access-control IR](pin-assignment.md#access-control-ir), the counterpart of P6.2's
      RIF fragments and P6.3's op table. It emits an `imx-sm` `configs/*.cfg` with one
      logical machine per core: each owned peripheral, pad (`PIN_<pad>`), GPIO port, eDMA
      channel and memory window as `OWNER` or `ACCESS` under its owner's LM, and nothing
      for it under the others. The SM's MU and SMT window for each LM come from the same
      record P6.1 needs. Out of scope: building the SM and packing `imx-boot`, which stay
      with the BSP (`IMXBOOT_VARIANT`); `csti` stages the `.cfg` beside the DTS. To check
      before building: whether a device resource also carries its clock, reset and power
      rights, and whether assigning it ungates its LPCG (see
      [Phase 2 data sources](#phase-2-data-sources)).
- [ ] **P6.5 Linux-side exclusion of controller-owned resources.** Today `dts_render.rs`
      disables a base-tree node only when a UIO doorbell window conflicts with it. A
      `[peripheral.*]` or GPIO pin owned by a controller core must also keep Linux away: - disable the peripheral's node (`status = "disabled"`) in merge and overlay mode,
      and drop any `pinctrl` hog on its pads (the conflict rule already rejects pads an
      enabled node uses); - reserve its DMA channels from Linux's driver (`dma-channel-mask` on the i.MX eDMA
      nodes, as the i.MX 95 bring-up did by hand); - keep its clock on. On i.MX 93, Linux's `clk_disable_unused` gated LPIT1 and MU1_B
      ([bring-up log](../../log/oct-1-imx93.md)); P6.3 removes that by making CCM
      secure-only, and until then generated code must reopen gates or the DTS must name
      the clocks. On STM32MP2 RCC RIF and on i.MX 95/952 the SM already refuse Linux.

      On STM32MP2 and i.MX 95/952 a firewall backs this up; on i.MX 93 before P6.3 a
      disabled node is the only thing keeping Linux out.

## Pending hardware checks

Facts that only a board can settle, each with the exact registers to read. None blocks
starting P2.5, P2.7 or P2.6. Read from the **controller core's firmware** (a few
`defmt` lines in the melt-pot MCU, decoded on the AP): a debugger reads as the debug
domain (DDCID), which RIF lets through, so it would not prove what the core itself can
reach.

None are open. The results are under [settled on hardware](#settled-on-hardware-2026-12-02).

**Settled without hardware (2026-12-01).** NXP's MCUX SDK sets i.MX System Manager pins
only over SCMI (`components/sm/pinctrl/sm_pinctrl.c`, BSD-3-Clause). Every write is
`SCMI_PinctrlSettingsConfigure` with the pin selector. The pin id is the mux register's
offset / 4, and the configs are MUX (mux mode with SION), DAISY_ID (input register
offset / 4), DAISY_CFG and CONFIG. No path writes IOMUXC directly. That matches Linux:
the i.MX 95 SM's SCMI pinctrl has no functions or groups and takes only NXP's OEM config
types (`nxp,imx95-scmi-pinctrl` binding, 192–195). Whether MCUX's `hal_pinctrl` on the
CM7 routes to this component was not read directly, but nothing else in the SDK writes SM
pins. So i.MX 95/952 pins go over SCMI, as the [Pin Assignment](pin-assignment.md#applying-a-pin-assign_pins)
design assumed.

### Settled on hardware (2026-12-02)

Read from the M33's non-secure firmware on an STM32MP257F-DK (OpenSTLinux default
TF-A/OP-TEE, M33 as CID2), logged over the `consortium-dbg` ring:

| #   | Read                                | Value                   | Meaning                                                                                                                                                                  |
| --- | ----------------------------------- | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | `DBGMCU_IDCODE` (`0x4A01_0000`)     | `0x2000_6505`           | `DEV_ID` `0x505` (MP25), `REV_ID` `0x2000`: cut 2, not `0x1000` (cut 1). DBGMCU is readable, so `init()` can refuse cut 1.                                               |
| 2   | `XBAR0CFGR` / `PREDIV0` / `FINDIV0` | `0x40` / `0x0` / `0x42` | PLL4, enabled, ÷1 ÷3: 400 MHz for `CK_ICN_HS_MCU`, as TF-A's `FLEXGEN_CFG(0, XBAR_SRC_PLL4, 0, 2)`. RCC local resources owned by CID1 are not read-filtered for the M33. |
| 2b  | `XBAR9CFGR` / `PREDIV9` / `FINDIV9` | `0x48` / `0x0` / `0x40` | `HSI_KER` (8), enabled, ÷1: USART3/5 at 64 MHz.                                                                                                                          |

`FINDIVxCFGR` bit 6 is `FINDIVEN`; the divider is bits 5:0 plus one. A generated
`frequency()` has to decode the same way.

On a FRDM-i.MX93, the CM33 wrote `SW_MUX_CTL_PAD_GPIO_IO04` (`IOMUXC1 + 0x020`) and
`SW_PAD_CTL_PAD_GPIO_IO04` (`+ 0x1D0`) through the non-secure alias `0x443C_0000`:

| Read                                             | Before          | After writing `0x0` / `0x11E`                                      | Meaning                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------------ | --------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| NS mux / ctl                                     | `0x1` / `0x2`   | `0x0` / `0x11E`                                                    | The write landed: TRDC lets the CM33 mux pads, so option A lowers i.MX 93 pads to `init()` register writes, not SCMI or TF-A.                                                                                                                                                                                                              |
| S alias mux / ctl                                | `0x1` / `0x2`   | `0x0` / `0x11E`                                                    | The same register seen through `0x543C_0000`.                                                                                                                                                                                                                                                                                              |
| `GPIO1`–`GPIO4` `PDDR`                           | —               | `0x0` on every port, through both aliases, before and after writes | Linux drives GPIO2 pin 8 and GPIO3 pin 7 as outputs (`/sys/kernel/debug/gpio`), so those bits are really set. The CM33's accesses to the per-pin registers of non-secure pins are RAZ/WI with no fault; port-wide registers (`PCNS`, `PCNP`, `ICNS`, `LOCK`) read normally. Every port reset with all pins non-secure (`PCNS` = all ones). |
| `GPIO2` `PCNS` bit 4 cleared, then `PDDR`/`PSOR` | `0x3FFF_FFFF`   | `PCNS` `0x3FFF_FFEF`, `PDDR` `0x10`, `PDOR` `0x10`                 | The CM33 can make a pin secure itself, and then drives it. `PDIR` read 0 right after `PSOR`; not chased, since nothing reads it back on this pad.                                                                                                                                                                                          |
| IOMUXC, later run                                | `0x0` / `0x11E` | —                                                                  | Nine minutes later, with Linux fully booted, the earlier write was still there: Linux does not reset unclaimed pads.                                                                                                                                                                                                                       |

Consequence for the HAL today: `consortium-hal-imx9`'s `gpio` driver never touches
`PCNS`, so on i.MX 93 a CM33 `Pin` is silently inert (reads 0, writes ignored) unless
something else made it secure. Until generated `init()` does it, the driver should
clear the pin's `PCNS` bit when the pin is taken. That fix is for today's secure CM33;
P6.3 replaces it with a TRDC grant of the whole port. i.MX 95/952 GPIO goes through the
System Manager's configuration instead and is not affected by this result.

### CPU security state

Read from each controller core's firmware right after `init()`: `SCB.CPUID`
(`0xE000_ED00`), then the same register through the non-secure SCB alias
(`0xE002_ED00`), which returns the CPU ID only from secure state.

| Core                     | `SCB.CPUID`   | `SCB_NS.CPUID` | Meaning                                                                                                                                                             |
| ------------------------ | ------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| FRDM-i.MX93 CM33         | `0x411F_D210` | `0x411F_D210`  | Cortex-M33 r1p0, running in **secure** state. Nothing sets up the SAU, so every access is secure, including through the `0x4xxx` "non-secure" peripheral addresses. |
| STM32MP257F-DK M33       | `0x411F_D210` | `0x0`          | Running **non-secure**, as ST's reference layout says (`Mcu.ContextProject=A35TD_TZDIS`, context `CortexM33NS`: TrustZone disabled on the M33).                     |
| i.MX 95/952 M7 (not run) | —             | —              | Armv7E-M has no security states. Its accesses carry the tag the System Manager programs for it (`DFMT0: sa=nonsecure`, DID 4), whatever code runs.                  |

So "secure" describes the security attribute on a core's bus accesses, not the core.
Isolation from Linux comes from the core's identity: CID 2 under RIF on STM32MP2, its
TRDC domain (DID 2 on i.MX 93, DID 4 on i.MX 95) on i.MX. Only the i.MX 93 CM33 chooses
its own attribute, which is what P6.3 fixes to non-secure for user code. Two
consequences:

- The `[peripheral.*] secure = true` rejection rests on "the singletons carry only the
  non-secure alias". On a secure i.MX 93 CM33 the alias does not decide the attribute,
  so the rule's reason is wrong today, and becomes right again under P6.3.
- The `PCNS` route for i.MX 93 GPIO (above) only works while the CM33 is secure. Under
  P6.3, user code and Linux are both non-secure, so GPIO isolation moves to TRDC grants
  per port, per domain, as on i.MX 95.

### TRDC from the CM33

Read and written from the CM33's firmware (secure, DID2) on `TRDC_A` at `0x4427_0000`.
An MBC's per-domain record is `0x200` bytes; block words start at `+0x40` (`mem0`) and
`+0x180` (`mem1`), four bits per block (policy in bits 2:0, `NSE` in bit 3).

| Register                                        | Value                  | Meaning                                                                                       |
| ----------------------------------------------- | ---------------------- | --------------------------------------------------------------------------------------------- |
| `HWCFG0` (`+0xF0`)                              | `0x2102_0510`          | Two MBCs, one MRC                                                                             |
| MBC0 `MEM_GLBCFG0` (`0x4428_0000`)              | `0x0010_0080`          | AIPS1: 128 blocks of 64 KB, so block = `(address − 0x4400_0000) / 0x1_0000`                   |
| MBC1 `MEM_GLBCFG0`/`1` (`0x4428_2000`/`2004`)   | `0x000C_0020`          | Code TCM and system TCM: 32 blocks of 4 KB each                                               |
| MBC0 global policy 0 (`0x4428_0020`)            | `0x6666`               | Read-write for secure and non-secure, privileged and user; lock bit clear                     |
| DID2, MBC0 `mem0`, blocks 48–55 (`0x4428_0458`) | `0x0` → `0x80` → `0x0` | Setting TPM1's (block 49) `NSE` took effect and restored: the CM33 can rewrite its own record |

## Suggested order

_Superseded by the [HAL implementation order](implementation-order.md) (proposal,
2026-12-03), which interleaves Phase 2's lowering with Phase 6 one family at a time.
Kept below for history._

1. ~~Phase 1, which is small and independent.~~ Done.
2. Phase 2, which is now implementation only: P2.5 first (independent of the pin
   decision, and it carries the cut 1 check), then P2.1's remaining fields, P2.7 and
   P2.6/P2.8, then P2.2–P2.4. Most of Phase 4 becomes mechanical afterwards.
3. P3.2 + P3.3 (EXTI and pin modes), then P3.1.
4. P6.1 before any new i.MX 9 driver work, since without it drivers fault on real
   hardware (P1.4 covered i.MX 93). P6.5 with P2.4, since both lower the manifest's
   owners; P6.4 with P6.1, since both need the SM's per-LM record.
5. Phase 4 and Phase 5 by demand.
