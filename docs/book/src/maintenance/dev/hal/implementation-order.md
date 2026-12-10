# HAL Implementation Order (Proposal)

**Status:** proposal for discussion, 2026-12-03. Stage A complete on 2026-12-05 (PR #97);
stage B complete on 2026-12-07 (PR #100). Stage C has a plan per family; Track R moved after stage C
on 2026-12-07.
**Scope:** the HAL only: the chip HALs and PACs, their generated glue, and the
platform plumbing a controller core needs to own peripherals (roadmap Phases 2–6). The
order across subsystems (IPC, TEE, HMI, PMI, ORT, FFI and the HAL together) belongs to
a project-wide roadmap that is not settled yet; this page does not try to be it.
**Builds on:** the [HAL gap roadmap](embassy-gap-roadmap.md), the
[pin-assignment design](pin-assignment.md), the
[i.MX 93 secure stage design](../pmi/secure-stage.md) and
[Re-runs Without a Cold Reset](../hil/rerun-state.md).

## Summary

Every design decision behind Phase 2 is now made, and every pending hardware check is
settled, on STM32MP2, i.MX 93 and i.MX 95/952. Stage A (the typed HAL) is complete,
and so is stage B (2026-12-07): step 7's pipeline work (M0–M5, including the clock
schema and IR), step 8's i.MX 95 System Manager binding, which passed its board checks,
and CI running the HAL and PMI host tests. Stage C is next.
The gap roadmap so far ordered its phases one after another. This proposal interleaves
them instead, because half of Phase 2 and most of Phase 6 turn out to be the same work:

- **The typed-HAL half of Phase 2** (DMA, interrupts and pins as types, generated from
  the chip data) needs nothing from Phase 6, so it goes first.
- **The lowering half of Phase 2** (clock enable, clock frequency, and pin assignment
  from the manifest) lands on each family in exactly the place a Phase 6 item builds:
  RIF on STM32MP2, the generated secure stage on i.MX 93, and the System Manager on
  i.MX 95/952. Doing them apart would mean interim code that is thrown away.

So the order is: the typed HAL, then two shared seams, then **one family at a time**,
each slice landing its Phase 2 lowering together with its Phase 6 renderer and closing
with a board run. Phases 3–5 fold into those stages where they touch the same code, and
the rest follows by demand.

Estimated total to the end of stage C: **about 17.5–22 weeks** of focused work. That
covers typed drivers, generated ownership and its enforcement on all three families.

## Where We Are

| Phase                              | State                                                                                                                                                                                                   |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0, 1                               | Done (October 2026)                                                                                                                                                                                     |
| 2 Metadata and code generation     | P2.1 and P2.5–P2.8 done; P2.4's HAL side done (2026-12-05); P2.2, P2.3 and P2.4's lowering remain                                                                                                       |
| 3 Cross-cutting HAL infrastructure | P3.1 and P3.3 done (2026-12-05); P3.2, P3.4–P3.6 not started                                                                                                                                            |
| 4 Per-driver feature parity        | Not started                                                                                                                                                                                             |
| 5 Missing peripherals              | Not started                                                                                                                                                                                             |
| 6 Platform plumbing                | P6.1 done (record, reservation, SMT CRC32; BASE passed on the FRDM-i.MX95, 2026-12-07); P6.3 has a hand-written prototype that runs Embassy non-secure on the FRDM-i.MX93; P6.2, P6.4, P6.5 not started |

Facts this order relies on, all settled:

- **STM32MP2:** cut 2 only; the M33 runs non-secure and reads RCC unfiltered; GPIO and
  the pin mux are per pin under RIF (GPIOx are RIF-aware), and ST's own DK
  configuration mixes owners within a port.
- **i.MX 93:** the CM33 can rewrite its own TRDC record, so a secure stage at reset
  can grant user code exactly its resources and hand over non-secure; a free TRDC
  policy gives user code a block read-only (used for CCM, so clock roots stay readable).
- **i.MX 95/952:** the System Manager owns clocks, pins and power; the M7 asks over
  SCMI, and its rights come from the SM configuration. The M7 is SCMI agent 1 on MU5's
  A window, with CRC32-checked SMT buffers in that MU's SRAM; BASE over that channel
  passed on the FRDM-i.MX95 under the `rpmsg` configuration
  ([Dec 7 log](../../log/dec-7-imx95-scmi.md)).

## The Three Layers

1. **Typed HAL:** drivers take typed DMA requests, interrupt bindings and pins,
   generated from `consortium-data`. Family-independent in shape.
2. **Ownership:** the manifest says which core owns each peripheral, pin, DMA channel
   and memory window. `consortium-cfg` lowers that once into a platform-neutral
   **access-control IR**, and per-family renderers turn it into what actually enforces
   it, plus the matching `init()` code and Linux device tree.
3. **Breadth:** more drivers, more driver features, low power.

Layer 1 is independent. Layer 2 is where Phase 2 and Phase 6 meet. Layer 3 is mostly by
demand once 1 and 2 exist.

## Proposed Order

### Stage A: Typed HAL (complete, 2026-12-05)

_All six steps landed; the last two merged as PR #97. Carried forward to the stage C
board runs: a physical run of step 6's pins and GPIO modes, and the generated i.MX 95
IRQSTEER dispatch check._

No Phase 6 dependency. Each step ends with the melt-pot bring-up passing on all three
boards.

1. **P2.5 Typed DMA.** Generated `TxDma`/`RxDma` traits from `database/signal`
   replace the six hand-written `requests!` tables; STM32MP2 `init()` refuses cut 1.
   First because it is mechanical, the data already matches the tables exactly, and it
   carries the cut 1 check. _3–4 days, including a first DMA test per family._
   _Status (2026-12-03):_ done; DMA verified on all three boards
   ([Dec 3 log](../../log/dec-3-dma-irq.md)).
2. **P2.1 Generator data, the rest.** Clock enable/reset fields and every interrupt
   line; register versions deferred until something needs them. _4–6 days._
   _Status (2026-12-03):_ done. Every chip-dump peripheral carries its interrupt lines
   and clock gate (`scripts/pac/annotate_chips.py`), and the i.MX 93 LPCG table is
   generated; what it found for P2.2 and P2.7 is in the
   [gap roadmap](embassy-gap-roadmap.md#phase-2--metadata-and-code-generation).
3. **P2.7 Every interrupt line**, with the i.MX 95/952 IRQSTEER driver. Its mapping is
   inferred from the chip dumps and is verified on the FRDM-i.MX95 here. _4–6 days._
   _Status (2026-12-03):_ implemented. The generated DMA lines fired on all three boards,
   and IRQSTEER's register model passed on every i.MX 95 output. Steered source _n_ is
   input `n - 234` (measured with MU7_A and MSGINTR1/2), and the generated data uses it
   ([Dec 3 log](../../log/dec-3-dma-irq.md#mu7_a-and-the-rule)).
4. **P2.6 Typed interrupts together with P3.1 `Peri<'d, T>`.** Both change every
   driver constructor in both HALs, so they land as one pass: `bind_interrupts!`
   bindings and reborrowable peripherals with `SetConfig`. _5–7 days._
   _Plan:_ [Typed Interrupts with `Peri<'d, T>`](typed-interrupts.md).
   _Status (2026-12-05):_ done; async I2C from the generated `Irqs` and the reborrow
   round trip passed on MP25 and i.MX 93 ([Dec 5 log](../../log/dec-5-typed-interrupts.md)).
   The i.MX 95 I2C check moves to step 11.
5. **P2.8 Generated vectors** for the remaining async drivers. _1–2 days._
   _Status (2026-12-05):_ implemented in `consortium-cfg`, including one vector per
   shared eDMA line or IRQSTEER output. Hardware verification of the generated
   IRQSTEER dispatch is pending.
6. **P2.4, HAL side, together with P3.3 GPIO modes.** Pad singletons, `PinFor<T, S>`,
   `PinConfig` moved into `consortium-hal`, `PadApplier` with the STM32MP2 and i.MX 93
   register appliers and `assign_pins!`, named GPIO pins built into `Output`/`Flex`/
   `Input`, the polarity API, `Assigned` controller constructors, and shared-bus
   device handles. Manifest lowering starts in Stage C.
   _Status (2026-12-05):_ done (PR #97). HAL, SCMI and configuration tests, trybuild,
   strict Clippy and the six Cortex-M target checks pass in `just linux-full`; the
   i.MX 93, i.MX 95 and STM32MP25 melt-pot DMA configurations build, and PAC validation
   passes all 468 checks. Constructors take `Assigned` singletons, with compile errors
   that name the fix for a bare `Peri`, an unroutable DMA channel and a missing
   interrupt binding. The physical board run moves to stage C.
   _Plan:_ [Pin Assignment](pin-assignment.md#implementation-plan). _8–10 days._

### Stage B: Shared seams (complete, 2026-12-07)

7. **The access-control IR and the manifest schema it needs:** pad-config tables,
   per-kind peripheral properties, the top-level `[gpio]` section, owners on every
   resource, and the `Session` checks
   (per-port GPIO on i.MX, per-pin on STM32MP2, the board-DTS conflict error). Every
   renderer in stage C consumes this. _5–6 days._
   It lands on a restructured `consortium-cfg`: phase types, one IR, diagnostics and
   structured emission, as the [Configuration Pipeline](../cfg/pipeline.md) note
   describes (its steps M0–M3, about 2–2.5 weeks more, before this schema work).
   _Status (2026-12-06):_ M0–M5 implemented. M4 is the schema above; M5 adds the
   clock schema and IR that P2.2 and P2.3 lower in stage C
   ([Clocks](../cfg/pipeline.md#clocks)), and the `[profile] time_driver` timer name
   with its checks ([Time driver](../cfg/pipeline.md#time-driver)).
8. **P6.1 i.MX 95 binding:** the System Manager's MU lines and SMT window as a
   chip-database record, with `Session` reserving that MU. _3–5 days._
   _Plan:_ [i.MX 95 System Manager Binding](../pmi/imx95-binding.md). The NXP
   configurations put the M7's agent on MU5 with CRC32-checked SMT buffers in the MU's
   own SRAM, so the step also adds the CRC to `consortium-pmi-scmi`. Stage B supports
   NXP's official and `rpmsg` System Manager configurations only, and closes with a
   BASE-protocol check on the FRDM-i.MX95 (moved here from step 11).
   _Status (2026-12-07):_ done (PR #100). The `platform.scmi` record for i.MX 95 and
   i.MX 952, its reservation with `CFG0702` (which also compares the SMT buffers
   against firmware memory through the peripheral aliases), and the agent changes:
   SMT CRC32, vendor statuses, 32-bit window access and the reply fence. BASE passed on
   the FRDM-i.MX95 polled and doorbell-completed, and a corrupted CRC came back −129
   ([Dec 7 log](../../log/dec-7-imx95-scmi.md)). Generated `init()` does not build the
   agent yet; that is step 11.

Alongside both steps, **CI runs the HAL and PMI host tests**. Today the HALs are only
linted, so stage A's trybuild suites (`interrupt_`, `dma_` and `pin_trybuild`) never run.
Add a `just test hal host` recipe that tests each chip HAL once per chip feature
(`mimx93`/`mimx95`/`mimx952`, `stm32mp21x`/`stm32mp23x`/`stm32mp25x`), and add it and
`just test pmi host` to `host-tests.yml`. _Half a day._
_Status (2026-12-07):_ done. `just test hal host` runs each HAL's tests and trybuild
suites once per chip feature, and `host-tests.yml` runs it and `just test pmi host`.

### Stage C: One family at a time

Each slice lands that family's P2.2 (clock enable), P2.3 (clock frequency, the
family's half of P3.4's clock model) and P2.4 lowering together with its Phase 6
renderer, and closes with a board run of a real peripheral and pin owned by the
controller core.

9. **STM32MP2 (about 2.5–3 weeks).** First, because it is fully decided, blocked on
   nothing and has no secure stage, so it builds the shared parts on the family with
   the fewest unknowns.
   _Plan:_ [Stage C, STM32MP2](stage-c-stm32mp2.md).
   - **Doorbell constructors (C9.0, done 2026-12-08).** The chip HALs own the
     singleton constructors and forward the chip selection to `consortium-core`,
     which owns the Type-A register models. The Linux application constructs
     those same core types over UIO. This dependency direction allows the chip
     HALs to use PMI providers.
     [Implementation and verification](stage-c-stm32mp2.md#c90-doorbell-constructors-move-to-the-chip-hals).
   - **The claim seam** (2026-12-08): `consortium-hal::claim::ClaimBackend` (clock
     enable/disable plus `PadApplier`). Each chip HAL holds the installed backend and
     counts references per key, and drivers call `claim::enable::<T>()`. The backends
     are STM32MP2's built-in register one here, `consortium-pmi-cmse` in step 10 and
     `consortium-pmi-scmi` in step 11. Drivers claim in their constructors and release
     on `Drop` (decided 2026-12-08), so generated `init()` only installs the backend.
   - P2.2 RCC gating through the seam, after the RIFSC CID check; P2.3 live
     `frequency()` from flexgen.
   - The time driver's TIM2 rate from P2.3 instead of `bringup`'s fixed 64 MHz. On the
     DK, Embassy time ran about 3× fast on Dec 5
     ([log](../../log/dec-5-typed-interrupts.md#stm32mp25-the-time-base-runs-about-3-fast)),
     and the TIM3 checks assume the same 64 MHz, so they could not see it.
   - The time driver installed from generated `init()` instead of the HAL's
     `time-driver-*` features, which go away with `Config::time_driver`; other timers
     than the default accepted in `[profile] time_driver` once their rate comes from
     P2.3 ([Time driver](../cfg/pipeline.md#time-driver)).
   - P2.4 controller-core lowering: `assign_pins!`, named GPIO fields and `Assigned`
     peripheral and bus-device fields in `init()`.
   - **P6.2:** the RIF plan, emitted as a snippet plus a report: the OP-TEE entries
     for RIFSC, per-pin GPIO, RCC resources, HPDMA channels, IPCC channels and
     RISAF/RISAB regions that the board's own `-rif.dtsi` must contain. Each firewall
     keeps its setup in one list property, which an include cannot extend, so the
     complete file waits for step 15. Plus the CID check at driver construction. Brings
     in the RIFSC/RISAF/RISAB/IAC PAC blocks from Phase 5 and the RIF part of P4.4.
   - P2.3 reads the rates the board runs. A rate request on a controller-core
     peripheral is rejected on every family (`CFG0811`, decided 2026-12-08, extended to
     i.MX 95/952 on 2026-12-10), so no flexgen entries are emitted. The manifest
     describes the board's clock chain (`[clock.<node>]` settings that claim nothing),
     which gives the snapshot its rates and lets `expect` be checked at build time.
   - **P6.5 and the A-core side:** disabled nodes, `pinctrl` for `ap`-owned pins,
     `gpio-line-names` and `gpio-keys`/`gpio-leds` nodes,
     `dma-channel-mask`, all in the generated `consortium.dtsi`. This is shared code,
     so it lands with the first family.
10. **i.MX 93 (about 3–3.5 weeks).** _Plan:_ [Stage C, i.MX 93](stage-c-imx93.md).
    - **P6.3, the generated secure stage and its CMSE services:** the
      `consortium-pmi-cmse` crate's secure side, the grant table rendered from the IR,
      the automatic memory-layout shift, the layout and CMSE ELF checks, breadcrumb
      decoding on the AP, and revoke-first for `remoteproc` restarts. Brings in the
      TRDC model from Phase 5.
    - P2.2 and P2.4 land **as claims**: `consortium-pmi-cmse`'s backend, installed in
      step 9's seam, enables clocks and applies pads through the CMSE services, which
      check each request against the table. CCM is read-only, the constructors' `ungate`
      calls become claims, and P2.3 reads CCM live. Clock rates are never changed
      (`CFG0811`).
    - Linux owns CCM and turns off clocks it considers unused late in boot, so the
      CM33's clocks need a guard on the Linux side: the `clk-imx93` `mcore_booted`
      parameter in the generated boot arguments, or the clocks held by a Linux node in
      `consortium.dtsi`. Picked on hardware in this step.
11. **i.MX 95/952 (about 1–1.5 weeks).** _Plan:_ [Stage C, i.MX 95/952](stage-c-imx95.md).
    - P2.2, P2.3 and P2.4 over SCMI: `consortium-pmi-scmi`'s backend, installed in step
      9's seam, turns claims into `CLOCK_CONFIG_SET` and pads into
      `PINCTRL_SETTINGS_CONFIGURE`, so `assign_pins!` is unchanged. `init()` sends
      requested rates and reads the snapshot with `CLOCK_RATE_GET`. The backend and
      user code's provider share one client.
    - **P6.4:** the System Manager plan, from the record step 8 built, emitted as the
      `.cfg` lines to add (grants and clock defaults) plus a report. The complete
      configuration waits for step 15.
    - The first SCMI run with generated clock and pin calls. The rights themselves were
      checked by hand in step 8's firmware (`HIL S2`, 2026-12-07): the FRDM's
      configuration grants the M7 the clocks and pads `mx95frdmrpmsg.cfg` lists, and
      no others.
    - The P2.6 I2C check deferred from step 4: an async LPI2C driver from the generated
      `Irqs` and a reborrow round trip, as on MP25 and i.MX 93. On Dec 5 the FRDM's
      RPMsg configuration faulted the M7's first LPI2C1 access
      ([Dec 5 log](../../log/dec-5-typed-interrupts.md#imx-95-lpi2c1-is-not-the-m7s)), so it
      needs a bus the emitted configuration grants.

### Track R: Re-runs without a cold reset (about 1.5 weeks, after stage C)

_Moved after stage C on 2026-12-07; it had not started. Until it lands, every stage C
board run starts from a power-on reset, with a cold reset between attempts._

Today every hardware result is valid only from a power-on reset. Track R adds:

- a per-run session nonce in the shared-memory handshake, so neither side completes on
  a previous run's descriptor or acknowledgement;
- the UIO interrupt re-armed when the application opens the device;
- debug-ring headers that name their run.

The i.MX 93 secure stage's own part (revoking its previous grants first) is not Track R:
it lands in stage C with the generated stage, and its board check grades the stage's
handover on a restart, not the IPC link.

The plan adds a measured survival matrix by memory placement first: the STM32MP2 and
i.MX 95 controller cores can run from DDR, which outlives every event short of a
power-on reset, while i.MX 93 runs from TCM. It also adds detection of a peer that
restarted after `connect`, recovered by reconnecting through `unsplit`. Warm `reboot`
is not supported. Running after stage C, the matrix also covers the generated i.MX 93
stage and the layouts stage C produces; i.MX 95 stays on its TCM layout while the
board keeps the stock `rpmsg` System Manager configuration. _6.5–7.5 days._
_Plan:_ [Track R](../hil/rerun-plan.md).

**After stage C: reorganize `examples/`.** The melt-pot directories have grown one
manifest per hardware check (`Consortium.{bringup,dma,hmi,tee,scmi}.toml`), each with
its own `dist-*` tree, and the checks reach their code by different means: `mcu/build.rs`
switches modules on markers in the generated module (DMA/IRQSTEER, and the AP's HMI and
TEE builds), while the B8.4 SCMI check is a separate firmware crate (`mcu-scmi`), because
the System Manager's reservation generates nothing to detect. Once stage C has moved
clocks, pins and the SCMI agent into generated `init()`, settle one layout: which checks
stay as examples, which become HIL fixtures, and how a variant selects its firmware.

### Stage D: Cross-cutting runtime and complete generated trees (about 4–5 weeks, then by demand)

12. **P3.2 GPIO edge interrupts,** as `Input<'d, Async>` for pins with `interrupt`. STM32MP2 needs the EXTI PAC block from Phase 5
    first; i.MX uses RGPIO's own interrupt path. Builds on stage A's GPIO modes and on
    P2.7's GPIO interrupt lines. _4–6 days._
13. **P3.6 Executors and utilities:** `InterruptExecutor`, `uid`, `defmt::Format` on
    public types. _2–3 days._
14. **P3.5 Low power**, only once there is a suspend story. It is tied to the
    A-core-suspend failure in the re-run notes (TF-A takes i.MX 93 grants back on
    resume) and to P6.3's planned first CMSE service. _By demand._
15. **Complete generated trees.** Stages B and C emit pieces: `consortium.dtsi` with a
    two-line wrapper on Linux, and snippets for RIF, flexgen and the System Manager
    configuration. This step generates the complete files from the same inputs: one
    resolved Linux `/ { }` with nodes placed under the parent that covers their
    address; a `[board]` section for custom boards and devkit presets in
    `consortium-data`; OP-TEE's `-rif.dtsi`, `-resmem.dtsi` and `-rcc.dtsi` and the
    System Manager configuration as the board's file plus the manifest's edits; errors
    for entries the base locks, keeps secure or gives to another core (the A-core's
    secure world becomes an owner); snapshots against the vendor kernels. Deferred from
    stage B on 2026-12-06. _2–3 weeks._
    _Plan:_ [Configuration Pipeline, stage D](../cfg/pipeline.md#stage-d-complete-generated-trees).
16. **SysTick time driver:** `[profile] time_driver = "systick"`, backed by the core's own
    SysTick, which needs no peripheral, grant or NVIC line. It gives `embassy-time` to
    cores with no supported timer, such as the STM32MP25 CM0+. The driver extends the
    24-bit counter in software, and its rate comes from the clock IR's core clock.
    _2–3 days._
    _Plan:_ [Configuration Pipeline, SysTick](../cfg/pipeline.md#systick-stage-d).

### Stage E: Breadth, by demand

- **Phase 4 per-driver parity:** UART, SPI, I2C, DMA, CAN, timers. Most of it becomes
  mechanical once stage A's typed DMA and interrupts exist; pick by what applications
  need.
- **Phase 5 missing peripherals:** STM32MP2 PWR/SYSCFG/RTC/CRC/RNG/SAI/OCTOSPI and
  friends, i.MX SAI/FlexSPI/FlexIO.
- **P4.7 HSEM mutexes:** low priority; HSEM is frozen in favour of IPCC.

## Estimates

Focused engineer-days for someone who knows the codebase. Code writing compresses with
help; reading reference manuals and board runs do not.

| Stage   | Contents                                                                    | Estimate                |
| ------- | --------------------------------------------------------------------------- | ----------------------- |
| A       | P2.5, P2.1, P2.7, P2.6 + P3.1, P2.8, P2.4 HAL side + P3.3                   | 5–6 weeks               |
| R       | Survival matrix, session nonce, peer restart, UIO re-arm, run-named headers | ~1.5 weeks, after C     |
| B       | `consortium-cfg` restructure; IR and schema; P6.1 binding                   | 3.5–4.5 weeks           |
| C       | Doorbell split, claim seam; STM32MP2 + P6.2 + P6.5; i.MX 93 + P6.3; i.MX 95 | 6.5–8 weeks             |
| D       | P3.2, P3.6, complete generated trees, SysTick (P3.5 by demand)              | ~4–5 weeks              |
| **A–C** |                                                                             | **about 17.5–22 weeks** |

The largest uncertainties are the IRQSTEER mapping (step 3), the clock formulas that
need confirming against the reference manuals (stage C, P2.3), and the breadth of the
schema change in step 7.

## Why This Order

- **No interim code.** Writing i.MX 93 pads and gates as register writes in `init()`
  first would be replaced by the CMSE claims; writing STM32MP2 pin lowering without RIF
  would produce firmware that faults until the RIF configuration exists. Each family's
  lowering lands once, in its final place.
- **Every driver constructor changes once,** not twice: P2.6 with P3.1, P2.4 with P3.3,
  and in stage C the `clock_hz` removal (P2.3) with the claim call (P2.2).
- **The easiest family builds the shared parts.** STM32MP2 has no secure stage and no
  SCMI, so the IR's first renderer, the device-tree side and `init()` pin lowering are
  built where the fewest unknowns are. i.MX 93 then adds only the stage, and i.MX 95
  only SCMI.
- **Track R waits for stage C.** Moved on 2026-12-07: stage C's closing runs take a
  power cycle between attempts, as every run does today, and Track R's survival matrix
  is then measured once, on the layouts and the generated i.MX 93 stage that stage C
  produces, instead of before them.

## Questions for Discussion

1. **Emitting firmware configuration for other projects.** On STM32MP2 the generated
   RIF configuration goes into OP-TEE's device tree, and on i.MX 95/952 into the System
   Manager's build. Both mean users rebuild boot firmware from Consortium's output. Is
   staging those files in `dist/` (and leaving the build to the BSP) the right
   boundary?
2. **Shared and secure pins on STM32MP2.** ST's DK configuration has pins with no CID
   (reachable by every core) and A-core pins in the secure world (OP-TEE). Neither has
   a manifest spelling yet. Reject them for now, or design the spelling in step 7?
3. **Suspend.** On i.MX 93, TF-A takes OCRAM and WAKEUPMIX grants back when Linux
   resumes, so suspend is unsupported for a non-secure CM33. Is "unsupported,
   documented" acceptable until stage D?
4. **Register versions.** Deferred out of P2.1 until a driver needs them. Any driver
   that already does?
5. **Hardware coverage.** i.MX 952 and STM32MP21/23 are not validated on hardware.
   Stage C's closing runs cover STM32MP257, i.MX 93 and i.MX 95 only. Is that enough to
   call each slice done?
6. ~~**Where drivers claim.**~~ Decided 2026-12-08: in constructors, released on
   `Drop` ([STM32MP2 decision 5](stage-c-stm32mp2.md#decisions-to-confirm)).

## Out of Scope

Deployment to a live target, Yocto integration beyond the existing recipe hand-off,
RISC-V and RPMI platforms, and CMSE secure services on i.MX 93 (direction only, in the
secure stage design).
