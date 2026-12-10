# HAL Gap Roadmap (Against Embassy)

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

## Phase 0

These were defects found during the comparison; they are fixed, with the residue noted.

- [x] **MP2 HPDMA `LPTIM*` request IDs swapped between chips** (`hal-stm32mp2/src/dma.rs`).
      The MP25 and MP21 rows now match `stm32mp2xx_hal_dma.h` (`#if defined(LPDMA)` is
      MP23/25, `#else` is MP21). A test checks that MP25 request numbers are unique.
      _Residue:_ ST's MP21 table gives `LPTIM2_IC1` and `LPTIM2_IC2` both 115 and leaves
      114 unused.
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

## Phase 1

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

## Phase 2 — Metadata and code generation

This is the foundation that most later phases depend on. Embassy's PACs ship a populated
`METADATA` table, and the HAL's `build.rs` generates the chip glue from it.
`scripts/pac/gen_peripherals.py` emits only a base address and one optional IRQ per
instance.

- [x] **P2.1 Generator data.** Give the generator every field the HAL glue needs:
      register kind/version, clock enable/reset fields, pins with AF or IOMUXC mux, DMA
      request signals, and every interrupt signal. Sources are surveyed field by field in
      [Phase 2 data sources](#phase-2-data-sources). Reference: `embassy-stm32/build.rs`
      and `embassy-mcxa/build.rs` show what each field is used for.
      No runtime `METADATA` table. `stm32-metapac`'s table
      exists so one HAL can cover hundreds of STM32 MCU lines from data read in
      `build.rs`. Consortium targets a handful of AMP lines (STM32MP2xx, i.MX 9), and
      `gen_peripherals.py` already turns the chip dumps straight into the glue, so the
      data lives on the generator side (`consortium-data` chip dumps and
      `database/signal`). The unused `metadata.rs` ported from stm32-data has been
      removed from both PACs. Pins and DMA requests are already in; clock fields (P2.2),
      every interrupt line (P2.7) and register versions remain.

- [ ] **P2.2 Clock enable/reset per peripheral.** Generate the equivalent of Embassy's
      `RccPeripheral` (`RCC_INFO` with refcounts for shared enable bits) for MP2 `RCC_xxxCFGR`
      and i.MX 9 LPCG/`CLOCK_ROOT`, and call it from every constructor. Respect ownership:
      on MP2 the A35 may own RCC, so make it an opt-in `Config` knob, not a silent write.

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

  - _Revised 2026-12-08_ ([implementation order](implementation-order.md), step 9):
    - **One seam for every family.** Gating goes through `consortium-hal::claim`: a
      `ClaimBackend` trait (clock enable/disable plus `PadApplier`) that each chip HAL
      holds installed, counting references per `ClockKey`. A `ClockKey` is the RCC gate
      on STM32MP2, the LPCG offset on i.MX 93, and the System Manager clock id on
      i.MX 95/952. The backends are:
      - STM32MP2: built-in registers, after the RIFSC CID check;
      - i.MX 93: `consortium-pmi-cmse`'s CMSE services;
      - i.MX 95/952: `consortium-pmi-scmi`.
    - **Constructors claim after all** (decided 2026-12-08). The seam reverses the "not
      from driver constructors" choice above: a claim is checked by RIF, the secure
      stage or the System Manager, so it is never a silent write. Constructors claim,
      `Drop` releases, and generated `init()` only installs the backend.
    - **No clock rate is changed** by a controller core on any family (`CFG0811`,
      extended to i.MX 95/952 on 2026-12-10). The seam gates and ungates only; a rate
      the controller core needs is its firmware's to change, through the A-core or
      a direct SCMI call, and is standardized only on demand.

- [ ] **P2.3 Kernel-clock frequency.** Replace the `clock_hz` constructor argument with a
      generated `frequency()` read from the live mux/divider registers (Embassy's
      `ClockGen::gen_mux`). Keep an override for clocks the core cannot read.

- [ ] **P2.4 Typed pins.** Generate pad singletons and `PinFor<T, S>` impls with AF (MP2)
      or IOMUXC mux + input-select (i.MX 9), applied by `assign_pins!` from generated
      `init()` (constructors do not take signal pins; see the
      [pin-assignment design](pin-assignment.md)). Reference: Embassy's
      `pin_trait_impl!` and `embassy-nxp`'s `generate_iomuxc`.
      _Status (2026-12-05):_ HAL side done with Stage A (PR #97): pad singletons,
      `PinFor`, `PadApplier` and `assign_pins!`, `Assigned` singletons carrying each
      instance's `HwConfig`, and per-device bus settings. Manifest schema (Stage B) and
      per-family lowering (Stage C) remain.

- [x] **P2.5 Typed DMA requests.** Generate `TxDma<T>`/`RxDma<T>` per peripheral signal, and
      replace the hand tables in both `dma.rs` (MP2 has no USART/SPI/I2C/I3C/SAI entries;
      i.MX 9 has only LPTMR/TPM/ADC). Removes the raw `tx_request: u8` from MP2 I2C DMA.

- [x] **P2.6 Typed interrupts (except for GPIO).** Adopt `embassy_hal_internal::interrupt_mod!` and
      `bind_interrupts!` so async constructors require a `Binding` proof and unpend/enable
      their own NVIC line. Today a missing forwarder makes `.await` hang silently.

- [x] **P2.7 Every interrupt signal.** `impl_*!(…, Some(irq))` carries one line. MP2
      TIM1/8/20 bind only `_UP` (BRK/TRG\*COM/CC are lost) and FDCAN only IT0.

- [x] **P2.8 `consortium-cfg` vectors for async drivers.** The generated `Irqs` binds
      I2C, UART (plain and buffered), SPI, CAN, I3C, DMA channels, LPTIM/LPTMR, and ADC
      for peripherals owned by the endpoint. For i.MX eDMA, declare the channel
      singleton (for example, `[peripheral.edma5_2_ch0]`) in the manifest. Shared vectors
      are emitted once, including each eDMA controller's error handler where the core
      has an error source. An IRQSTEER output reads pending inputs once and dispatches
      the handlers associated with each asserted input. Generated `init()` sets CPU
      priorities and the async constructors enable their sources. Hardware verification
      of the generated IRQSTEER dispatch is pending.

## Phase 3 — Cross-cutting HAL infrastructure

- [x] **P3.1 `Peri<'d, T>` lifetimes and reconfiguration.** Constructors took
      `Peri<'static, T>`, so a driver could not be rebuilt with a different configuration.
      Take `Peri<'d, T>` (allowing `reborrow()`), and implement
      `embassy_embedded_hal::SetConfig` for UART, SPI and I2C so shared-bus helpers work.
      _Status:_ done with P2.6 (2026-12-05); the reborrow round trip passed on MP25 and
      i.MX 93. Since P2.4's HAL side, safe constructors take `Assigned<'d, T>` (which
      reborrows with its `HwConfig`), and a bare `Peri<'d, T>` goes through the `unsafe`
      `*_raw` constructors.
- [ ] **P3.2 EXTI / GPIO edge interrupts.** Both `gpio.rs` have an unwired `State`. MP2
      needs an EXTI driver (no PAC block yet) and `ExtiInput`; i.MX 9 needs the RGPIO
      `ICR`/`ISFR` path on `GPIOn_0/1`. Implement `embedded_hal_async::digital::Wait`.
      Reference: `embassy-stm32/src/exti`, `embassy-nxp/src/gpio/rt1xxx.rs`.
- [x] **P3.3 GPIO modes.** MP2 lacked pull, speed, open-drain, alternate-function and
      analog; i.MX 9 lacked IOMUXC pad control (mux, pull, drive, `SION`, input select).
      _Status:_ done with P2.4's HAL side (2026-12-05, PR #97). `Output`, `Flex`,
      `Input<'d, Blocking>` and STM32MP2 analog are built from `gpio::Assigned<'d, M>`,
      which carries mode, polarity, `initial` and pad config (`PinConfig`: bias, drive,
      speed). Open-drain is pad config (`drive = "open-drain"`), so there is no separate
      `OutputOpenDrain`, and alternate functions are applied by `assign_pins!` rather
      than an `AfType`. `Input<'d, Async>` waits for P3.2.
- [ ] **P3.4 Clock model.** A read-only view of the clock tree (MP2 flexgen
      `XBAR`/`FINDIV`/`PREDIV`; i.MX 9 `CLOCK_ROOT`) with a `clocks()` accessor, following
      `embassy-mcxa/src/clocks`.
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

- [ ] EXTI, PWR, SYSCFG, IPCC (the doorbell model lives in
      `consortium_core::bell::ipcc` and its firmware constructor is
      `consortium_hal_stm32mp2::bell::ipcc`, as implemented in
      [C9.0](stage-c-stm32mp2.md#c90-doorbell-constructors-move-to-the-chip-hals))
- [ ] RTC, TAMP, WWDG
- [x] RIF: RIFSC, RISAF, RISAB, IAC
      ([C9.2](stage-c-stm32mp2.md#c92-rif-registers-and-the-cid-check))
- [ ] CRC, RNG, HASH, PKA
- [ ] SAI, SDMMC, OCTOSPI, MDF/ADF, SPDIFRX
- [ ] VREFBUF, DTS

**i.MX 9.**

- [ ] SAI, FlexSPI and FlexIO drivers (the PAC blocks exist for the latter two)
- [ ] TRDC model (the i.MX counterpart of RIF)

## Phase 6 — Platform plumbing Embassy never needs

- [x] **P6.1 i.MX 95 SCMI client.** Clocks, power domains, pinctrl and resets belong to the
      System Manager and are requested over an MU with SCMI.
      _Status (2026-12-07):_ done (PR #100). `consortium-pmi-scmi` is the agent (BASE,
      CLOCK, PINCTRL, POWER, RESET over SMT with the System Manager's CRC32), the chip
      database's `platform.scmi` record names the M7's channel (MU5 window A, lines 0–2,
      SMT buffers in that MU's SRAM), and `consortium-cfg` reserves it (`CFG0702`). BASE
      passed on the FRDM-i.MX95 ([Dec 7 log](../../log/dec-7-imx95-scmi.md)); see the
      [binding plan](../pmi/imx95-binding.md). Nothing calls it from generated code
      yet, so `clock.rs` stays inert on i.MX 95 and depends on the SM configuration
      pre-opening everything until stage C lowers P2.2–P2.4 into SCMI calls.

- [ ] **P6.2 STM32MP2 RIF ownership.** The HAL checks the RIFSC entry or DMA channel
      CID before initialization ([C9.2](stage-c-stm32mp2.md#c92-rif-registers-and-the-cid-check)).
      The board RIF plan and hardware checks remain in Stage C.
- [ ] **P6.3 i.MX 93 secure stage, then non-secure user code.**
      The CM33 runs only a short generated secure stage at reset, then branches to user
      code in non-secure state (`BXNS`), so user code matches the other families' controller
      cores (see [CPU security state](#cpu-security-state)). The secure stage sets up the
      SAU (non-secure code and data, plus a non-secure-callable region if any secure
      service exists), routes the user's interrupts with `NVIC_ITNS`, sets `VTOR_NS`, and
      does any setup that must be secure. _Revised 2026-12-08:_ the stage also keeps a
      small set of CMSE services (`consortium-pmi-cmse`). Through them, the HAL's claim
      seam enables clocks and claims pads after the handover. They enable and disable
      only, take scalar arguments, and are written by hand in assembly because the CMSE
      ABIs are not stable Rust. STM32MP2's M33 gets the same API over its register
      backend, with a secure backend reserved. See
      [Secure Stage and CMSE](../pmi/secure-stage.md).
      _Prerequisite:_ stock TF-A grants the M33 (DID2) its TCM and every peripheral block
      for **secure access only** (`secure = true`, TRDC `NSE` clear, in NXP `imx-atf`
      `plat/imx/imx93/trdc_config.h`), so non-secure code could neither execute from TCM
      nor reach a peripheral.
- [ ] **P6.4 i.MX 95/952 System Manager configuration.** The i.MX 95/952 renderer of the
      [access-control IR](pin-assignment.md#access-control-ir), the counterpart of P6.2's
      RIF snippet and P6.3's grant table. It emits the `imx-sm` `configs/*.cfg` lines for one
      logical machine per core (a snippet with a report until stage D generates the whole
      file): each owned peripheral, pad (`PIN_<pad>`), GPIO port, eDMA
      channel and memory window as `OWNER` or `ACCESS` under its owner's LM, and nothing
      for it under the others. The SM's MU and SMT window for each LM come from the same
      record P6.1 needs. Out of scope: building the SM and packing `imx-boot`, which stay
      with the BSP (`IMXBOOT_VARIANT`); `csti` stages the snippet beside the DTS. To check
      before building: whether a device resource also carries its clock, reset and power
      rights, and whether assigning it ungates its LPCG (see
      [Phase 2 data sources](#phase-2-data-sources)).
- [ ] **P6.5 Linux-side exclusion of controller-owned resources.** Today `dts_render.rs`
      disables a base-tree node only when a UIO doorbell window conflicts with it. A
      `[peripheral.*]` or GPIO pin owned by a controller core must also keep Linux away: - disable the peripheral's node (`status = "disabled"`) in the generated `consortium.dtsi`,
      and drop any `pinctrl` hog on its pads (the conflict rule already rejects pads an
      enabled node uses); - reserve its DMA channels from Linux's driver (`dma-channel-mask` on the i.MX eDMA
      nodes, as the i.MX 95 bring-up did by hand); - keep its clock on. On i.MX 93, Linux's `clk_disable_unused` gated LPIT1 and MU1_B
      ([bring-up log](../../log/oct-1-imx93.md)). P6.3 makes CCM read-only for user code
      and opens gates through claims, but a claim made before Linux's late cleanup can
      still be undone by it, so the DTS may still need to name the clocks
      ([stage C, i.MX 93, decision 3](stage-c-imx93.md#decisions)). On STM32MP2 RCC RIF and on i.MX 95/952 the SM already refuse Linux.

      On STM32MP2 and i.MX 95/952 a firewall backs this up; on i.MX 93 before P6.3 a
      disabled node is the only thing keeping Linux out.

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
