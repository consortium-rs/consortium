# HAL Decisions

> **Archived.** This document records an earlier design or plan. See the [HAL internals](../../support/hal/index.md) for current behavior.

**Scope:** `consortium-pac-{stm32mp2,imx9}`, `consortium-hal`, `consortium-hal-{stm32mp2,imx9}`

## Database

Re-verified on 2026-11-30. Since `SUP-0`, the HAL drivers themselves have barely
changed. The work landed in data, platform plumbing and new chips:

- **Signal databases** (#58–#60): per-family pin, mux, package and DMA-request data
  (`database/signal/<family>.json`, `consortium_data::signal`), checked against CubeMX,
  plus manifest pin validation in `Session`. This is the data half of SUP-A6/SUP-A1; see
  those items.
- **Platform management** (#66, #69): `consortium-pmi` provider traits and the
  `consortium-pmi-scmi` agent. This is the client half of SUP-B2; see that item.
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
  that gives up silently, not SUP-0.2's `Timeout`.
- **i.MX 95 LPIT1 rate** (#73): measured at 400/3 MHz on the FRDM-i.MX95, not the
  24 MHz assumed before; `LPIT1_RATE` is now one constant for every family. It is still
  a reference-board constant rather than a register read (SUP-C0.2).

## Decisions on generated metadata and lowering

**Status (2026-12-03): not complete; SUP-A2 and SUP-A1 are implemented.** Every decision behind
generated metadata and its lowering (`SUP-A`, `SUP-C0`) is now made, on all three families (the last ones are the
[clock decisions](#clock-decisions-2026-12-03) below the table), so what remains is
implementation. The i.MX 95/952 halves of SUP-C0.1 and SUP-C0.2 wait on SUP-B2's binding:

| Item             | Decided                                                                                                                                        | Data and hardware facts                                                                                          | Implemented           | Remaining                                                                                                                                               |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| SUP-A2           | Yes: generator-side data, no runtime `METADATA`                                                                                                | Pins, DMA requests, every interrupt line and clock gates generated; `just pac-test` checks them                  | Yes (2026-12-03)      | Register versions, when a driver needs them                                                                                                             |
| SUP-C0.1         | STM32MP2: gate in generated `init()`, never write the clock tree; i.MX 95: SCMI enable                                                         | RIF behaviour from RM0457 and ST's reference project; i.MX 93 LPCG offsets in `clock.rs`                         | No                    | Generated `enable()`/`reset()` per peripheral, called from `init()`; i.MX 93 gates are claimed through the [CMSE services](../secure-stage.md) (SUP-C2) |
| SUP-C0.2         | Read live: STM32MP2 RCC; i.MX 93 CCM via a read-only grant; i.MX 95 via SCMI                                                                   | Confirmed on hardware: the M33 reads flexgen unfiltered                                                          | No                    | Generated `frequency()` on STM32MP2; i.MX 93 and i.MX 95 sources                                                                                        |
| SUP-A6, SUP-C0.3 | Option A, GPIO per pin (STM32MP2) or per port (i.MX), access-control IR, `HwConfig`, named `[gpio]`, one `assign_pins!` with per-chip appliers | i.MX 93 pads and GPIO settled on hardware; i.MX 95 pins over SCMI; STM32MP2 per-pin RIF                          | HAL side (2026-12-05) | Schema (SUP-B) and per-family lowering (SUP-C); see the [implementation plan](../pin-assignment.md#implementation-plan)                                 |
| SUP-A1           | Yes; STM32MP2 cut 2 only                                                                                                                       | Generated impls checked by `just pac-test`; DMA verified on all three boards (2026-12-03)                        | Yes                   | None                                                                                                                                                    |
| SUP-A4           | Embassy's `interrupt_mod!` / `bind_interrupts!`                                                                                                | None needed                                                                                                      | Yes (2026-12-05)      | i.MX 95 I2C check (SUP-C, step 11)                                                                                                                      |
| SUP-A3           | Includes the eDMA paired-line fix and the IRQSTEER driver                                                                                      | Direct DMA lines verified on all three boards; IRQSTEER register model and source `n` → input `n - 234` measured | Yes (2026-12-03)      | Measure i.MX 952's steering (assumed alike)                                                                                                             |
| SUP-A5           | Typed bindings for each async driver, grouped by CPU vector                                                                                    | None needed                                                                                                      | Implemented           | Hardware check of generated IRQSTEER dispatch                                                                                                           |

Two things to keep in view while implementing. GPIO ownership is per pin on STM32MP2
and per port on i.MX, with signal pins per pad on every family (decided 2026-12-03 in
[Ownership granularity](../pin-assignment.md#ownership-granularity); ST's own DK
configuration mixes owners within a port, so a uniform per-port rule was dropped). And
on i.MX 93, SUP-C2 moves pads and clock gates out of driver
constructors into the secure stage, so SUP-C0.1 and SUP-C0.3 should target that, not
constructors.

### Clock decisions (2026-12-03)

1. ~~**i.MX 93 clock frequency under SUP-C2.**~~ _Decided and confirmed on hardware
   (2026-12-03):_ the secure stage grants user code the CCM **read-only**, so SUP-C0.2
   reads the clock roots live, as on STM32MP2, and the stage remains the only writer
   from the CM33. The grant is a free `TRDC_A` MBC0 policy (TF-A configures only 0, 6
   and 7, and locks none) set to `NP(R) | NU(R)` = `0x44`, with `NSE` on the CCM block.
   HWCHK7 proved it on IOMUXC, in the same MBC: a non-secure read succeeded and a
   non-secure write was a precise BusFault
   ([engineering log, Step 10](../../verification/log/dec-2-imx93-trustzone.md#step-10-a-read-only-grant-december-3)).
2. ~~**i.MX 95/952 clock enable (SUP-C0.1).**~~ _Decided (2026-12-03):_ generated `init()`
   always requests each owned clock on over SCMI (`CLOCK_CONFIG_SET`). That is correct
   whether or not assigning a resource to an LM already ungates its LPCG, so the SM
   documentation question no longer decides anything; it costs one call per clock at
   boot.
3. ~~**i.MX 95/952 clock frequency (SUP-C0.2).**~~ _Decided (2026-12-03):_ `frequency()`
   always asks the SM (`CLOCK_RATE_GET`), never reads CCM, since the SM owns the roots
   and may change them. Whether the CM7 could read CCM directly no longer matters.

**Check for 2 and 3:** both need the SM to grant the M7's LM SCMI rights on the clocks
of the resources it owns, a property of the board's `.cfg` (`mx95frdmrpmsg.cfg` today,
SUP-C3.5's output later); without them both calls return `DENIED`. The first SUP-B2 hardware
run, enabling and querying LPIT1's clock from the M7, checks that and both decisions.
Neither can be implemented before SUP-B2's i.MX 95 binding. The STM32MP2 RIF
renderer's own open points (shared pins, secure A-core pins) are recorded in
[Ownership granularity](../pin-assignment.md#ownership-granularity); they belong to SUP-C1.6,
not `SUP-C0`.

### Data sources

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
`CLOCK_EnableClock` is an empty stub, because the System Manager owns clocks (SUP-B2).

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

| Item              | Data                                    | From existing data                                                                                     | From RM / DS                                                                                                          |
| ----------------- | --------------------------------------- | ------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| SUP-A2            | Instances, base addresses               | CMSIS headers → `consortium-data` chip dumps (done 2026-12-03, SUP-A2)                                 | —                                                                                                                     |
| SUP-A2            | Register kind/version                   | CubeMX MCU XML `IP Version` (e.g. `sci3_v2_3`, `i2c2_v1_3`)                                            | —                                                                                                                     |
| SUP-A2/SUP-C0.3   | Pins and AF                             | CubeMX `GPIO-STM32MP2{,1,3}_gpio_v1_0_Modes.xml` (AF per pin and signal); balls per package in MCU XML | **RM:** confirm GPIOZ is the CM0+'s only port (the header declares no other)                                          |
| SUP-A2/SUP-A1     | DMA request signals                     | Numbers: `stm32mp2xx_hal_dma.h` (327 defines); names: CubeMX `HPDMA-*_Modes.xml`                       | ~~**DS/errata:** cut 1 vs cut 2~~ (cut 2 only, 2026-12-02); **RM:** check each name                                   |
| SUP-A2            | DMA channels                            | CMSIS / CubeMX: HPDMA1–3 × 16, LPDMA × 4                                                               | **RM:** per-channel FIFO size and 2D/linked-list support; which HPDMA the M33 should use. MP23 has no LPDMA (DS14634) |
| SUP-A2/SUP-A4     | Interrupts                              | CMSIS `_cm33.h` / `_cm0.h`; CubeMX `NVIC2-*_Modes.xml` maps IRQ → instance                             | **RM:** fan-out of CM0+ aggregated lines (`EXTI2_L/H`)                                                                |
| SUP-A2            | NVIC priority bits                      | CMSIS `__NVIC_PRIO_BITS` (M33 = 4, CM0+ = 2)                                                           | —                                                                                                                     |
| SUP-A2            | IPs CubeMX omits (HSEM, EXTI1/2, IPCC2) | CMSIS headers (base, IRQs); HAL RCC macros                                                             | **RM:** which core may reach them; required RIF settings                                                              |
| SUP-C0.1          | Enable/reset bits                       | HAL `__HAL_RCC_*_CLK_ENABLE` / `_FORCE_RESET` (`xxxCFGR.EN/RST`)                                       | —                                                                                                                     |
| SUP-C0.1          | Shared enable bits (refcount)           | CubeMX `ClockEnableMode` (e.g. `ADC12`)                                                                | —                                                                                                                     |
| SUP-C0.1/SUP-C0.2 | RCC ownership and readability           | —                                                                                                      | **RM (RCC/RIF):** what a non-owner CID may read/write under `RCC_RxCIDCFGR`                                           |
| SUP-C0.2          | Peripheral → flexgen (`XBAR`) channel   | CubeMX `plugins/clock/STM32MP2{,1}.xml` (e.g. USART1 = XBAR19); HAL `RCC_PERIPHCLK_*`                  | **DS/errata:** `RCC_PERIPHCLK_*` indices shift between cuts                                                           |
| SUP-C0.2          | Mux sources and dividers                | HAL `stm32mp2xx_hal_rcc_ex.h` (XBAR sources, divider ranges); CubeMX clock XML                         | **RM:** exact `FINDIV`/`PREDIV` and PLL formulas                                                                      |
| SUP-C0.2          | Max kernel frequency                    | CubeMX clock XML (not yet verified)                                                                    | **DS:** frequency limits table                                                                                        |
| SUP-A3            | Every signal (TIM BRK/UP/TRG_COM/CC, …) | Encoded in CMSIS IRQ names, cross-checked with `NVIC2` XML                                             | —                                                                                                                     |
| SUP-A5            | `consortium-cfg` vectors                | Derived from SUP-A4/SUP-A3                                                                             | —                                                                                                                     |
| SUP-D3            | Stop-mode behaviour                     | —                                                                                                      | **RM:** per-peripheral Stop1/Stop2/LP-Stop/LPLV-Stop table                                                            |

**i.MX 93** (CM33) **/ i.MX 95** (CM7)

| Item            | Data                                                        | From existing data                                                                                                                                                                                                | From TRM / DS                                                                                                                                                     |
| --------------- | ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| SUP-A2          | Instances, base addresses                                   | SDK `*_COMMON.h` → chip dumps (done 2026-12-03, SUP-A2)                                                                                                                                                           | —                                                                                                                                                                 |
| SUP-A2          | Register kind/version                                       | —                                                                                                                                                                                                                 | **TRM:** `VERID`/`PARAM` reset values per IP                                                                                                                      |
| SUP-A2/SUP-C0.3 | Pins, mux, daisy                                            | SDK `fsl_iomuxc.h`; CT 95: 758 pads, 907 connections (269 with daisy); CT 93: 306 balls, 601 connections (141 with daisy). CT adds ball, power group and signal direction. Per-package sets: see below            | **TRM (IOMUXC):** which functions require `SION` (CT never forces it)                                                                                             |
| SUP-A2/SUP-A1   | DMA request signals                                         | 95: `fsl_edma_soc.h`; 93: `periph/PERI_DMA.h` (CT 93 `DMA3.js`/`DMA4.js` duplicate it)                                                                                                                            | —                                                                                                                                                                 |
| SUP-A2          | DMA channels                                                | `FSL_FEATURE_EDMA_*`; channel IRQ names (DMA5 lines serve channel pairs)                                                                                                                                          | —                                                                                                                                                                 |
| SUP-A2/SUP-A4   | Interrupts                                                  | SDK IRQ enum; CT 95 `resource_tables/interrupts.xml` maps vector → device/function per core, but only 93 of 819 CM7 vectors                                                                                       | **95 TRM:** CM7 vectors that reach the NVIC directly vs through IRQSTEER (channel/master/slice), and the `Reserved*` entries. **93:** no table; interrupt chapter |
| SUP-A2          | NVIC priority bits                                          | CT 95 (CM7 = 4, CM33 = 3); CMSIS header on 93                                                                                                                                                                     | —                                                                                                                                                                 |
| SUP-C0.1        | Clock gate (93)                                             | `fsl_clock.h` `clock_ip_name_t`: LPCG index per IP (127 entries; shared gates appear as `kCLOCK_Mu_A`/`_B`); SUP-0.4's `clock::lpcg`                                                                              | **TRM (CCM):** confirm the shared-gate list only                                                                                                                  |
| SUP-C0.1        | Clock gate (95)                                             | SM-owned: `imx-sm` `DEV_SM_CLK_*` IDs and per-LM ownership in `configs/*.cfg`; gating goes over SCMI (SUP-B2)                                                                                                     | **SM docs:** whether assigning a resource to an LM ungates its LPCG                                                                                               |
| SUP-C0.1        | Reset                                                       | —                                                                                                                                                                                                                 | **TRM (SRC):** confirm per-domain resets only, so `reset` stays `None`                                                                                            |
| SUP-C0.2        | Root mux sources and divider (93)                           | `fsl_clock.c` `s_clockSourceName[root][0..3]` (every root's four sources); `CLOCK_Get/SetRootClockMux`/`Div` give the `CLOCK_ROOTn_CONTROL` semantics                                                             | —                                                                                                                                                                 |
| SUP-C0.2        | Root mux sources and divider (95)                           | CT 95 `clocks/CCM.xml`, `TOP.xml`: mux table with control values, `DIV+1`, `OFF` bit                                                                                                                              | —                                                                                                                                                                 |
| SUP-C0.2        | PLL / DFS frequency                                         | CT 95 `clocks/*_PLL*.xml`: VCO from `RDIV`, `MFI + MFN/MFD`, `ODIV`; DFS = VCO / (`MFI + MFN/5`), optional ÷2. The 93 SDK only writes these fields; its `CLOCK_GetIpFreq` uses a hard-coded `g_clockSourceFreq[]` | **93 TRM:** confirm the PLL is the same IP as on 95, and the `RDIV`/`ODIV` encoding                                                                               |
| SUP-C0.2        | Peripheral → bus and functional root                        | CT 95 `module_clocks.xml` (e.g. LPUART1 → `BUS_AON` + `LPUART1_CLK_ROOT`); functional root on 93 by name (`kCLOCK_Root_*`)                                                                                        | **93 TRM (CCM):** bus root per IP                                                                                                                                 |
| SUP-C0.2        | Max frequency per root                                      | 95: CT limits per voltage mode (OD/NM); `imx-sm` `ES_MAX_HZ_*`/`ES_MIN_HZ_*`                                                                                                                                      | **93 DS:** clock-root limits table (the SDK states only CM33 = 250 MHz at OD)                                                                                     |
| SUP-C0.2        | Runtime frequency (95)                                      | SCMI clock-rate query (SUP-B2)                                                                                                                                                                                    | **SM docs / TRM:** whether the CM7 may read CCM directly                                                                                                          |
| SUP-A3          | Every signal (CAN `IRQ`/`ERROR`, GPIO `_0`/`_1`, DMA pairs) | Encoded in IRQ names; CT 95 covers CAN                                                                                                                                                                            | **TRM:** what each GPIO `_0`/`_1` line carries; DMA channel-pair → line mapping                                                                                   |
| SUP-A5          | `consortium-cfg` vectors                                    | Derived from SUP-A4/SUP-A3                                                                                                                                                                                        | —                                                                                                                                                                 |
| SUP-D3          | Stop-mode behaviour                                         | 95: `imx-sm` `fsl_cpu.c` LPI table (GPIO1–5, CAN1–5, LPUART1–8, WDOG3–5)                                                                                                                                          | **TRM (GPC):** the rest of 95, all of 93                                                                                                                          |

The SM model shipped with CT 95 (`sm/sm_model`) covers TRDC security (MDAC/MBC/MRC) only,
and CT `POWER_MODES.xml` names RUN/WAIT/STOP without per-peripheral detail; neither feeds
`SUP-A` or `SUP-C0`.

### Package and revision variants

The _line_ (MP257, MP215, 9352, 9596) fixes registers, interrupts, DMA requests and which
GPIO ports exist; the _package_ fixes which pins exist and, on the smallest STM32MP21
package, which peripherals. SUP-C0.3 therefore needs the package as well as the line, as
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
   of SUP-A3. Register model and source numbering (`n - 234`) measured on hardware on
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

What this means beyond SUP-C0.1/SUP-C0.2: the RIF assignment itself (RIFSC, per-pin GPIO, RCC
resources) lives in the TF-A/OP-TEE device trees, which Consortium does not generate yet.
Under [Pin Assignment option A](../pin-assignment.md#decision-the-manifest-owns-pins), an M33-owned
peripheral or pad is only usable if that config gives it to CID2. _Decided
(2026-11-30):_ `consortium-cfg` **emits** it, through a platform-neutral
[access-control IR](../pin-assignment.md#access-control-ir) rendered as TF-A/OP-TEE
fragments on STM32MP2, `init()` code on i.MX 93, and System Manager configuration on
i.MX 95/952. This belongs with SUP-C1.6.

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
  RX/TX/CMD/STAT. SUP-A1 generates them like every other request, with no marker or
  runtime check.
- **USART FIFOs are 16 entries on cut 1 and 64 on cut 2** (`stm32mp2xx_hal_uart_ex.c`).
  SUP-E1.1 may assume 64.

Everything else behind the switch (the DCMIPP IP plug and DDR controller registers)
belongs to the A35 side. The RCC headers carry no cut switch.

So that a cut 1 board fails loudly rather than misbehaving on those request lines, the
STM32MP23/25 HAL's `init()` reads `DBGMCU_IDCODE` (`0x4A01_0000`, readable from the
non-secure M33) and panics if `REV_ID` is `0x1000` (`IS_DEVICE_REV_A()` in ST's
`stm32mp257fxx_cm33.h`). Landed with SUP-A1 (2026-12-03). STM32MP21 is a separate die and not
affected. The check runs on the Cortex-M33 only (by `SCB.CPUID`): the CM0+ also calls
`init()`, and whether it can read DBGMCU is unverified.

### i.MX 95/952 IRQSTEER

_Decided (2026-12-01): the driver is part of SUP-A3._ Steered sources get real lines rather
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
([Dec 3 log](../../verification/log/dec-3-dma-irq.md#mu7_a-and-the-rule)).

**Driver work.**

1. **HAL module** `irqsteer` (i.MX 95/952 only), over the existing PAC blocks. It
   unmasks and masks a source in `CHn_MASK`, clears an output's bit in `CHn_MINTDIS`,
   and enables the output's CM7 line. Mask read-modify-writes run in a critical
   section, since outputs share words.
2. **Dispatch.** An output's handler reads its two `CHn_STATUS` words and services each
   set bit. Sources are level-sensitive and IRQSTEER latches nothing, so nothing is
   acknowledged at IRQSTEER; each peripheral's own `on_interrupt` clears its source, as
   it does today.
3. **A steered line type.** Done (2026-12-03, SUP-A3): `consortium_hal::line::Line` is
   `Nvic(u16)` or `Steered { input, output, line }`, computed by `gen_peripherals.py`
   and carried in each driver's `Instance::LINES`. SUP-A4's binding then knows whether to
   enable a CM7 line or an IRQSTEER input plus its output.
4. **Generated vectors.** `consortium-cfg` emits the `IRQSTEER_<m>` vector only for
   outputs serving a manifest-owned peripheral. Each vector reads the pending inputs
   for its output and dispatches statically to their typed handlers (SUP-A5).
5. **Ownership.** The System Manager must grant the M7 the IRQSTEER block and keep its
   clock on. Through the [access-control IR](../pin-assignment.md#access-control-ir), that is
   one more SM-config resource. The stock `mx95frdm.cfg` makes the M7's LM its owner
   (`IRQSTEER_M7 OWNER`), and the M7 reached it under `mx95frdmrpmsg.cfg` on
   2026-12-03.
6. **Tests.** Fake-MMIO tests for index/word/output mapping, as for the bells, are in
   `irqsteer.rs`. On hardware, forced inputs pass on every output, and three real
   sources (MU7_A, MSGINTR1/2) fixed the numbering. No steered source has yet run a
   driver end to end: the RPMsg SM config grants the M7 no DMA5_3 channel.

**Size.** About one PR for the HAL module and tests, plus the steered-line type in the
generator (shared with SUP-A3) and the vectors in `consortium-cfg` (shared with SUP-A5).

**Why it matters more on i.MX 952.** On i.MX 95 the steered sources are secondary: MU
sides the CM7 does not use (its doorbell is MU7*B, a direct line), MSGINTR, and the
DMA5 channels. On i.MX 952, ordinary peripherals (LPSPI9, GPT2–5, SAI6, XSPI1) are
reachable \_only* through IRQSTEER.

## Hardware checks

Facts that only a board can settle, each with the exact registers to read. None blocks
starting SUP-A1, SUP-A3 or SUP-A4. Read from the **controller core's firmware** (a few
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
pins. So i.MX 95/952 pins go over SCMI, as the [Pin Assignment](../pin-assignment.md#applying-a-pin-assign_pins)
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
SUP-C2 replaces it with a TRDC grant of the whole port. i.MX 95/952 GPIO goes through the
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
its own attribute, which is what SUP-C2 fixes to non-secure for user code. Two
consequences:

- The `[peripheral.*] secure = true` rejection rests on "the singletons carry only the
  non-secure alias". On a secure i.MX 93 CM33 the alias does not decide the attribute,
  so the rule's reason is wrong today, and becomes right again under SUP-C2.
- The `PCNS` route for i.MX 93 GPIO (above) only works while the CM33 is secure. Under
  SUP-C2, user code and Linux are both non-secure, so GPIO isolation moves to TRDC grants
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
