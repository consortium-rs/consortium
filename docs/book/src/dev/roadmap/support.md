# Support (`SUP`)

Scope: the chip HALs and PACs, their generated glue, the configuration pipeline, the
platform plumbing a controller core needs to own peripherals, and HIL.

The work has three layers:

1. **Typed HAL:** drivers take typed DMA requests, interrupt bindings and pins,
   generated from `consortium-data`. Family-independent in shape (`SUP-A`).
2. **Ownership:** the manifest says which core owns each peripheral, pin, DMA channel and
   memory window. `consortium-cfg` lowers that once into a platform-neutral
   **access-control IR**, and per-family renderers turn it into what enforces it, plus the
   matching `init()` code and Linux device tree (`SUP-B`, `SUP-C`, `SUP-D4`).
3. **Breadth:** more drivers, more driver features, low power (`SUP-E`, `SUP-D3`).

Facts the order relies on, all settled:

- **STM32MP2:** cut 2 only; the M33 runs non-secure and reads RCC unfiltered; GPIO and the
  pin mux are per pin under RIF, and ST's own DK configuration mixes owners within a port.
- **i.MX 93:** the CM33 can rewrite its own TRDC record, so a secure stage at reset can
  grant user code exactly its resources and hand over non-secure; a free TRDC policy gives
  user code a block read-only (used for CCM, so clock roots stay readable).
- **i.MX 95/952:** the System Manager owns clocks, pins and power; the M7 asks over SCMI
  as agent 1 on MU5's A window, with CRC32-checked SMT buffers in that MU's SRAM. BASE
  over that channel passed on the FRDM-i.MX95 ([Dec 7 log](../verification/log/dec-7-imx95-scmi.md)).

A check marks a completed item. The [Support changelog](../changelog/support.md)
records delivery and the [December 21 runs](../verification/log/dec-21-platform-runs.md)
cover MP257, i.MX 93 and i.MX 95. MP235, MP215 and i.MX 952 have separate gates.

## SUP-0 Groundwork

Done (2026-10-05). Defects found while comparing against Embassy, and small independent fixes. Details and
residue are in the [gap analysis](../stale/references/embassy-gap.md#sup-0-groundwork).

| ID          | Item                                  |
| ----------- | ------------------------------------- |
| ✓ `SUP-0.1` | MP2 time driver accepts 16-bit timers |
| ✓ `SUP-0.2` | Blocking loops get a timeout          |
| ✓ `SUP-0.3` | MP2 I2C DMA no longer hangs on NACK   |
| ✓ `SUP-0.4` | i.MX 93 LPCG coverage                 |
| ✓ `SUP-0.5` | GPIO pin aliasing                     |
| ✓ `SUP-0.6` | i.MX 9 I2C zero-length read           |
| ✓ `SUP-0.7` | Existing Clippy failure               |
| ✓ `SUP-0.8` | Stale docs                            |

## SUP-A Typed HAL

Done (2026-12-05). Each step ended with the melt-pot bring-up passing on all three boards.

| ID         | Item                                                                | State             | Plan                                                             |
| ---------- | ------------------------------------------------------------------- | ----------------- | ---------------------------------------------------------------- |
| ✓ `SUP-A1` | Typed DMA requests; STM32MP2 `init()` refuses cut 1                 | Done (2026-12-03) |                                                                  |
| ✓ `SUP-A2` | Generator data: clock gates and every interrupt line per peripheral | Done (2026-12-03) |                                                                  |
| ✓ `SUP-A3` | Every interrupt line, with the i.MX 95/952 IRQSTEER driver          | Done (2026-12-03) |                                                                  |
| ✓ `SUP-A4` | Typed interrupts with `Peri<'d, T>` and `SetConfig`                 | Done (2026-12-05) | [Typed Interrupts](../stale/sup-a4-typed-interrupts.md)          |
| ✓ `SUP-A5` | Generated vectors for the async drivers                             | Done (2026-12-05) |                                                                  |
| ✓ `SUP-A6` | Typed pins (HAL side) with GPIO modes                               | Done (2026-12-05) | [Pin Assignment](../stale/pin-assignment.md#implementation-plan) |

## SUP-B Shared seams

Done (2026-12-07).

| ID           | Item                                                                                | State             | Plan                                                |
| ------------ | ----------------------------------------------------------------------------------- | ----------------- | --------------------------------------------------- |
| ✓ `SUP-B1`   | `consortium-cfg` restructure, the access-control IR and its manifest schema         | Done (2026-12-06) | [Configuration Pipeline](../stale/pipeline.md)      |
| ✓ `SUP-B1.0` | Diagnostics: `diag`, `source`, `DiagCtxt`, diagnostic UI tests                      | Done (2026-12-06) |                                                     |
| ✓ `SUP-B1.1` | `Target`, the IR, resolvers and `freeze` for the old schema                         | Done (2026-12-06) |                                                     |
| ✓ `SUP-B1.2` | `analysis` and `emit` replace `bridge` and `components`                             | Done (2026-12-06) |                                                     |
| ✓ `SUP-B1.3` | Structured emission; `consortium.dtsi` and its wrapper; overlay mode removed        | Done (2026-12-06) |                                                     |
| ✓ `SUP-B1.4` | Ownership schema into the IR: pad config, `[gpio]`, devices, properties, `legalize` | Done (2026-12-06) |                                                     |
| ✓ `SUP-B1.5` | Clock schema and IR; `[profile] time_driver`                                        | Done (2026-12-06) | [Clocks](../stale/pipeline.md#clocks)               |
| ✓ `SUP-B2`   | i.MX 95 System Manager binding: `platform.scmi` record, MU reservation, SMT CRC32   | Done (2026-12-07) | [i.MX 95 Binding](../stale/sup-b2-imx95-binding.md) |
| ✓ `SUP-B3`   | CI runs the HAL and PMI host tests once per chip feature                            | Done (2026-12-07) |                                                     |

`SUP-B2`'s items `SUP-B2.1`–`B2.4` are in its plan, all done (2026-12-07).

## SUP-C One family at a time

Each slice lands that family's cross-family items (`SUP-C0`) together with its renderer
of the access-control IR, and closes with a board run of a real peripheral and pin owned
by the controller core. _6.5–8 weeks in total._

**✓ `SUP-C0` cross-family items.** The following family slices implement each shared requirement.

| ID           | Item                                                              | Lands in                                       |
| ------------ | ----------------------------------------------------------------- | ---------------------------------------------- |
| ✓ `SUP-C0.1` | Clock gating per peripheral through the claim seam                | `SUP-C1.3`, `SUP-C2.5`–`C2.6`, `SUP-C3.3`      |
| ✓ `SUP-C0.2` | Kernel-clock rates read live (the family half of the clock model) | `SUP-C1.1`, `SUP-C1.3`, `SUP-C2.6`, `SUP-C3.4` |
| ✓ `SUP-C0.3` | Pin lowering from the manifest into `init()`                      | `SUP-C1.5`, `SUP-C2.5`, `SUP-C3.2`             |
| ✓ `SUP-C0.4` | Linux-side exclusion of controller-owned resources                | `SUP-C1.7` (shared code), `SUP-C2.7`           |

The i.MX pad speed presets still need comparison with the electrical tables in
the reference manuals. The pin lowering checks above cover routing and ownership.

A rate request on a controller-core peripheral is rejected on every family (`CFG0811`,
decided 2026-12-08, extended to i.MX 95/952 on 2026-12-10): the seam gates and ungates,
never sets a rate.

**`SUP-C1` STM32MP2** (about 2.5–3 weeks). First, because it has no secure stage and no
SCMI, so the shared parts are built where there are fewest unknowns.
_Plan:_ [Stage C, STM32MP2](../support/hal/sup-c1-stm32mp2.md).

| ID           | Item                                                            | State                                    |
| ------------ | --------------------------------------------------------------- | ---------------------------------------- |
| ✓ `SUP-C1.0` | Doorbell constructors move to the chip HALs                     | Done (2026-12-08)                        |
| ✓ `SUP-C1.1` | The RCC clock reader                                            | Done (2026-12-07)                        |
| ✓ `SUP-C1.2` | RIF registers and the CID check                                 | Done (2026-12-08)                        |
| ✓ `SUP-C1.3` | Clock resolution and generated claims (`a`: HAL, `b`: manifest) | Done (2026-12-10)                        |
| ✓ `SUP-C1.4` | The time driver from generated code                             | Done (2026-12-10)                        |
| ✓ `SUP-C1.5` | `init()` pin lowering                                           | Done (2026-12-11)                        |
| ✓ `SUP-C1.6` | The RIF snippet and report                                      | Done (2026-12-12)                        |
| ✓ `SUP-C1.7` | Linux exclusion in `consortium.dtsi`                            | Done (2026-12-12)                        |
| ✓ `SUP-C1.8` | The board run                                                   | Done (2026-12-21)                        |
| `SUP-C1.9`   | STM32MP235 board run, on the STM32MP257F-DK with an MP235 image | Open                                     |
| `SUP-C1.10`  | STM32MP215 board run                                            | Blocked (board has no on-board debugger) |

**✓ `SUP-C2` i.MX 93** Done (2026-12-21). The [implementation plan](../stale/sup-c2-imx93.md)
and [secure stage design](../stale/secure-stage.md) record the original CMSE services.
Further CMSE work belongs to [EXP-D](expansion.md#exp-d-crypto-cry).

| ID           | Item                                      | State             |
| ------------ | ----------------------------------------- | ----------------- |
| ✓ `SUP-C2.1` | The reset routine                         | Done (2026-12-09) |
| ✓ `SUP-C2.2` | TRDC geometry                             | Done (2026-12-09) |
| ✓ `SUP-C2.3` | Resolver and `Session` checks             | Done (2026-12-11) |
| ✓ `SUP-C2.4` | The grant table                           | Done (2026-12-11) |
| ✓ `SUP-C2.5` | The services and the CMSE backend         | Done (2026-12-11) |
| ✓ `SUP-C2.6` | Reading CCM, and the backends in `init()` | Done (2026-12-11) |
| ✓ `SUP-C2.7` | Checks and the device tree                | Done (2026-12-12) |
| ✓ `SUP-C2.8` | ELF checks and breadcrumbs                | Done (2026-12-12) |
| ✓ `SUP-C2.9` | The board run                             | Done (2026-12-21) |

**`SUP-C3` i.MX 95/952** (about 1–1.5 weeks): claims and pads over SCMI, the System Manager
snippet. _Plan:_ [Stage C, i.MX 95/952](../support/hal/sup-c3-imx95.md).

| ID           | Item                                     | State                               |
| ------------ | ---------------------------------------- | ----------------------------------- |
| ✓ `SUP-C3.1` | The agent in `init()`                    | Done (2026-12-14)                   |
| ✓ `SUP-C3.2` | Pins over SCMI                           | Done (2026-12-14)                   |
| ✓ `SUP-C3.3` | Clocks over SCMI                         | Done (2026-12-15)                   |
| ✓ `SUP-C3.4` | `frequency()` and LPIT1                  | Done (2026-12-15)                   |
| ✓ `SUP-C3.5` | The System Manager snippet and report    | Done (2026-12-15)                   |
| ✓ `SUP-C3.6` | The board run, with `SUP-A4`'s I2C check | Done (2026-12-21)                   |
| `SUP-C3.7`   | i.MX 952 board run                       | Blocked (no FRDM-i.MX952 published) |
| `SUP-C3.8`   | IRQSTEER grant for steered M7 lines      | Open (before `SUP-C3.7`)            |

## SUP-R Warm resets from either side

After Horizon 1 (moved and widened 2026-12-21; see the [decision](index.md#decisions)).
Until it lands, every hardware result is valid only from a power-on reset. `SUP-R1`–`R4`
made the IPC protocol survive a restarted peer. What remains is everything else a reset
of one core leaves behind while the other runs: grants, clocks, peripheral and core
state. `SUP-R6` starts from the December 21 evidence: the i.MX 93 secure stage's TCM and
CCM grants (P7), the FRDM-i.MX93 state that delays SysTick wakes after a restart, and an
A-core reboot under a running controller core.
_Plan:_ [SUP-R](../verification/sup-r-rerun-plan.md), background in [Re-runs Without a Cold Reset](../verification/rerun-state.md).

| ID         | Item                                                      | State or estimate |
| ---------- | --------------------------------------------------------- | ----------------- |
| `SUP-R0`   | Survival matrix by memory placement                       | 1 day             |
| ✓ `SUP-R1` | CIPC v2: a session nonce in the handshake                 | Done (2026-12-18) |
| ✓ `SUP-R2` | Noticing a restarted peer; `unsplit`                      | Done (2026-12-18) |
| ✓ `SUP-R3` | The UIO interrupt re-armed on open                        | Done (2026-12-18) |
| ✓ `SUP-R4` | Debug-ring headers that name their run                    | Done (2026-12-18) |
| `SUP-R5`   | `run.sh` modes and the evidence runs                      | 1 day + board     |
| `SUP-R6`   | Warm reset from either side: per-family reset and reclaim | Design first      |

## SUP-D Cross-cutting runtime and complete generated trees

About 4–5 weeks.

| ID           | Item                                                                                                       | State or estimate | Plan                                                                  |
| ------------ | ---------------------------------------------------------------------------------------------------------- | ----------------- | --------------------------------------------------------------------- |
| ✓ `SUP-D1`   | GPIO edge interrupts (`Input<'d, Async>`); the STM32MP2 EXTI PAC block first                               | Done (2026-12-22) | [GPIO Edges](../stale/sup-d1-gpio-edges.md)                           |
| ✓ `SUP-D2`   | Executors and utilities: `InterruptExecutor`, `uid`, `defmt::Format` on public types                       | Done (2026-12-19) |                                                                       |
| `SUP-D2.1`   | i.MX 9 `uid`, read from the EdgeLock Enclave's `GET_INFO`                                                  | 2–3 days          |                                                                       |
| `SUP-D3`     | Low power, including stop-mode claims, RTC wakeup and executor sleep                                       | By demand         |                                                                       |
| `SUP-D4`     | Complete generated trees: one resolved Linux tree, `[board]` and devkit presets, complete RIF and SM files | 2–3 weeks         | [Pipeline, SUP-D4](../support/cfg/sup-d4-complete-generated-trees.md) |
| ✓ `SUP-D5`   | SysTick time driver                                                                                        | Done (2026-12-20) | [Pipeline, SysTick](../stale/pipeline.md#systick-sup-d5)              |
| ✓ `SUP-D5.1` | SysTick on the i.MX 95/952 M7, once the chip data carries its System Manager clock id                      | Done (2026-12-20) |                                                                       |
| ✓ `SUP-D5.2` | A SysTick core never sleeps, with the `systick_never_sleeps` lint                                          | Done (2026-12-22) | [Pipeline, SysTick](../stale/pipeline.md#systick-sup-d5)              |

## SUP-E HAL breadth

[Driver parity](../support/hal/sup-e1-driver-parity.md) has six implemented
slices awaiting hardware evidence. HSEM mutexes and the
[missing peripherals](../support/hal/sup-e2-peripherals.md) remain open.

| ID         | Item                                                                                                                                           | State or estimate                                                      |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| `SUP-E1`   | Per-driver parity with Embassy                                                                                                                 | In progress                                                            |
| `SUP-E1.1` | UART: frame formats, 9-bit words, flow control, RS-485, DMA and ring-buffered receive                                                          | In progress. [Board runs pending](../verification/uart-runs.md).       |
| `SUP-E1.2` | SPI: word sizes, DMA, target mode, half-duplex, hardware NSS, I2S on MP2                                                                       | In progress. [Board runs pending](../verification/serial-bus-runs.md). |
| `SUP-E1.3` | I2C: target mode, 10-bit addressing, async DMA, timing                                                                                         | In progress. [Board runs pending](../verification/serial-bus-runs.md). |
| `SUP-E1.4` | DMA: MP2 LPDMA, scatter-gather, priority, RIF CID                                                                                              | In progress. [Board runs pending](../verification/dma-runs.md).        |
| `SUP-E1.5` | CAN: FD frames, acceptance filters, more TX buffers, i.MX 9 RX FIFO                                                                            | In progress. [Board runs pending](../verification/can-runs.md).        |
| `SUP-E1.6` | Timers: async MP2 capture, the MP2 TIM PAC, QEI and one-pulse on i.MX 9                                                                        | In progress. [Board runs pending](../verification/timer-runs.md).      |
| `SUP-E1.7` | HSEM mutexes (low priority; HSEM is frozen in favor of IPCC)                                                                                   | 2 days                                                                 |
| `SUP-E2`   | Missing peripherals: STM32MP2 PWR/SYSCFG/RTC/CRC/RNG/SAI/OCTOSPI and later [CRY](expansion.md#exp-d2-stm32mp2) blocks, i.MX SAI/FlexSPI/FlexIO | By block                                                               |

The [peripheral inventory](../support/hal/sup-e2-peripherals.md#who-may-program-a-block) distinguishes shared, exclusive and secure blocks.

## SUP-F Configurator

Read-only views use the compiler graph, including partial results for invalid manifests.
The manifest stays canonical. SUP-F2 will use `toml_edit` to preserve comments and layout.
_Plan:_ [SUP-F](../support/cfg/sup-f-configurator.md).

| ID         | Item                                                                                                                                                           |
| ---------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| ✓ `SUP-F0` | Clock tree as JSON and an offline chart. Done (2026-12-23).                                                                                                    |
| ✓ `SUP-F1` | Package pinout, diagnostic inspection and ownership grid. Done (2026-12-23).                                                                                   |
| `SUP-F2`   | Editing, as a static Vite+ page running `consortium-cfg` compiled to WASM, with chip databases loaded per chip; `csti ui` serving a local page is the fallback |

## SUP-G EDA (KiCad)

_Plan:_ [SUP-G](../support/cfg/sup-g-kicad.md).

| ID         | Item                                                                                                                                                                                                                                                  |
| ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SUP-G1`   | Symbols from the signal database and manifest: general pads in units by GPIO port, peripheral or core, as the user picks; special pads (supplies, DDR and so on) always in their own units; pin numbers are ball names, labels are assigned functions |
| `SUP-G2`   | IPC-7352 footprints for every supported package from the geometry `SUP-F1` uses. Density A, B or C (default B). Export as KiCad 10 `.kicad_mod` files                                                                                                 |
| ✓ `SUP-G3` | KiCad netlist check against manifest pin assignments. Done (2026-12-23).                                                                                                                                                                              |

## SUP-H Peripheral circuits

_Prospective._
PMIC, DDR and SoM integration from vendor reference designs. Not designed. The PMIC part
touches the DTS regulators and PMI power domains, so it comes after `SUP-D4`.

The [chip database catalog](../support/chip-database/prd.md) is a standalone partner project with its
own delivery phases; it is not scheduled here.

## Estimates

Focused engineer-days for someone who knows the codebase. Code writing compresses with
help; reading reference manuals and board runs do not.

| Stage   | State or estimate       |
| ------- | ----------------------- |
| `SUP-A` | 5–6 weeks (done)        |
| `SUP-B` | 3.5–4.5 weeks (done)    |
| `SUP-C` | 6.5–8 weeks             |
| `SUP-R` | after Horizon 1         |
| `SUP-D` | ~4–5 weeks              |
| **A–C** | **about 17.5–22 weeks** |

The largest remaining uncertainty is the clock formulas that need confirming against the
reference manuals (`SUP-C0.2`).

## Why this order

- **No interim code.** Writing i.MX 93 pads and gates as register writes in `init()`
  first would be replaced by the CMSE claims; writing STM32MP2 pin lowering without RIF
  would produce firmware that faults until the RIF configuration exists. Each family's
  lowering lands once, in its final place.
- **Every driver constructor changes once,** not twice: typed interrupts with `Peri`
  (`SUP-A4`), typed pins with GPIO modes (`SUP-A6`), and in `SUP-C` the `clock_hz`
  removal with the claim call.
- **The easiest family builds the shared parts.** STM32MP2 has no secure stage and no
  SCMI, so the IR's first renderer, the device-tree side and `init()` pin lowering are
  built where the fewest unknowns are. i.MX 93 then adds only the stage, and i.MX 95
  only SCMI.
- **`SUP-R` waits for after Horizon 1** (moved 2026-12-07 after `SUP-C`, then
  2026-12-21 after `SUP-D`). Every closing run power-cycles first. Supporting warm resets
  from either side is larger than a re-run track, and its survival matrix is measured
  once, on the layouts `SUP-C` and `SUP-D` leave.

Out of scope for `SUP`: deployment to a live target, Yocto integration beyond the recipe
hand-off, RISC-V and RPMI platforms.
