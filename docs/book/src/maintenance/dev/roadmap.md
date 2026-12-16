# Project Roadmap

**Status:** draft for discussion, 2026-12-11. It replaces the HAL implementation order,
the "suggested order" of the HAL gap analysis, and the stage sections of the
configuration pipeline note, which all ordered work separately. Several items are early
ideas, marked _prospective_; they are listed so their dependencies are visible, not
because they are scheduled.

This page is the **only** place that orders work and records its state. Detailed plans
stay in each subsystem's folder and are linked from the item they implement; they
describe how, not when.

## IDs

Every item has an ID of the form `TRACK-<stage><step>.<item>`:

- **Track:** `SUP` (support), `COM` (communication), `EXP` (expansion), `BRD` (boards),
  `CLN` (simplify).
- **Stage:** a letter. Within `SUP` the letters run in order (`SUP-A` before `SUP-B`);
  `SUP-0` is the groundwork before stage A, and `SUP-R` is the re-run track. In the
  other tracks a letter is one milestone or subsystem, and the horizons below give the
  timing.
- **Step:** a number after the letter (`SUP-C1` is stage C's first family slice).
  `SUP-C0` holds stage C's cross-family items, which land inside the slices.
- **Item:** `.n` after the step (`SUP-C1.3`), with an optional letter for a split item
  (`SUP-C1.3a`).

**State and changelogs.** An item's state is `Open`, `In progress`, `Blocked (reason)` or
`Done (YYYY-MM-DD)`, and nothing else: no description of what was done. What a finished item delivered, how
it was verified and what it carried forward go into its track's changelog, under the
date it was done: the [HAL changelog](hal/hal-changelog.md) for `SUP`, and for the other
tracks a `changelog.md` in the track's folder, started with its first finished item.
Every finished item also gets one line in the [project changelog](../changelog.md), the
single timeline of what was completed when.
Plans follow the same rule: a finished step keeps its design text and gains a
`Done (YYYY-MM-DD)` marker linking to the changelog entry.

IDs are permanent: a finished item keeps its ID, and a dropped one is struck through,
not reused. Code comments, diagnostics and docs use these IDs. Commit messages and the
dated [engineering logs](../log/index.md) keep the IDs they were written with; the
[old ID map](#old-id-map) translates them.

## Summary

| Track                     | Contents                                                                                   | State                                                                   |
| ------------------------- | ------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------- |
| **Support** (`SUP`)       | `-hal`, chip HALs and PACs, chip database, `-cfg`, `-pmi`, HIL                             | `SUP-A` and `SUP-B` done; `SUP-C` under way (C1.0–C1.5, C2.1–C2.6 done) |
| **Communication** (`COM`) | `-memory`, `-uart`, `-fdcan`, `-rpmsg`; later `-spi` and others; FFI                       | `-memory` validated on hardware; wired transports host-tested only      |
| **Expansion** (`EXP`)     | TEE shim, HMI (`pocket` first, `webkit` kept), ORT, CMSE secure firmware, boot integration | TEE and HMI work on the host; ORT and FFI not started                   |
| **Boards** (`BRD`)        | i.MX 94, i.MX 93W, i.MX 937, then TI and Renesas parts                                     | Not started; gated on ST and NXP being complete                         |
| **Simplify** (`CLN`)      | Fewer crates, smaller APIs, smaller generated code, shorter docs                           | `CLN-B` done; the rest gated on `SUP-D`                                 |

Four rules set the order:

1. **Support is the critical path.** Everything else either runs on top of generated
   `init()` and the manifest or has to be rewritten when they change. Nothing in the other
   tracks may block a `SUP` stage.
2. **Simplify comes before breadth.** The clean-out runs once `SUP-D` is done and before
   new boards, new protocols or new crates. Every crate or chip added first is one more
   thing to merge, rename or delete.
3. **A simulator before hardware wherever one exists.** QEMU for OP-TEE, the host
   fake-region and fake-doorbell tests for IPC, a headless renderer for HMI. A hardware
   run then checks the hardware, not our logic.
4. **New vendors after ST and NXP are complete,** as defined under [Boards](#boards-brd).

## Horizons

The horizons are ordered; items within one are not, unless a dependency says so.

**Horizon 1: until `SUP-D` is done.** Support finishes `SUP-C`, `SUP-R` and `SUP-D`. The
other tracks take only work that is small, adds no crate, and would survive the
clean-out:

| Item                                             | Why now                                                                      |
| ------------------------------------------------ | ---------------------------------------------------------------------------- |
| `SUP-C`, `SUP-R`, `SUP-D`                        | Critical path                                                                |
| `COM-A1` Validated rkyv decode without `alloc`   | Removes UB from the default no-`alloc` path; one file                        |
| `COM-A2` Schema fingerprint at `Connect`         | Changes the descriptor format, which is cheapest before anyone depends on it |
| `COM-A3` Wired transports on hardware            | UART and FDCAN have never run on a board                                     |
| `EXP-A1` OP-TEE under QEMU in CI                 | Independent of the HAL; catches TEE shim errors before a board run           |
| `SUP-F0` Clock tree as JSON and a read-only view | The resolved tree already exists (`csti check --emit clocks`)                |
| `CLN-A` Measurements for the clean-out           | No code changes; gives the clean-out numbers to work from                    |

**Horizon 2: the clean-out.** `CLN-C` to `CLN-E` (`CLN-B` ran early). It starts when `SUP-D` is done. Nothing
new is added to the workspace while it runs, except fixes.

**Horizon 3: breadth,** picked by demand. Roughly in order of readiness: `COM-B1` RPMsg and
`COM-B2` FFI as C interop; `COM-B3` wired transports in the manifest; `EXP-A2` TEE on
hardware, `EXP-B` the Pocket production shell, `EXP-D` CMSE secure firmware; `SUP-E`
HAL breadth; `SUP-F1`–`F2` and `SUP-G` configurator and KiCad; `COM-C` zero-copy, formal
models and new protocols; `BRD`; `EXP-C` ORT once it has a design.

## Support (`SUP`)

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
  over that channel passed on the FRDM-i.MX95 ([Dec 7 log](../log/dec-7-imx95-scmi.md)).

What Embassy has that we lack, per driver and per peripheral, is the
[HAL gap analysis](hal/embassy-gap.md). Each of its gaps names the item below that
closes it.

### SUP-0 Groundwork

Done (2026-10-05). Defects found while comparing against Embassy, and small independent fixes. Details and
residue are in the [gap analysis](hal/embassy-gap.md#sup-0-groundwork).

| ID        | Item                                  |
| --------- | ------------------------------------- |
| `SUP-0.1` | MP2 time driver accepts 16-bit timers |
| `SUP-0.2` | Blocking loops get a timeout          |
| `SUP-0.3` | MP2 I2C DMA no longer hangs on NACK   |
| `SUP-0.4` | i.MX 93 LPCG coverage                 |
| `SUP-0.5` | GPIO pin aliasing                     |
| `SUP-0.6` | i.MX 9 I2C zero-length read           |
| `SUP-0.7` | Existing Clippy failure               |
| `SUP-0.8` | Stale docs                            |

### SUP-A Typed HAL

Done (2026-12-05). Each step ended with the melt-pot bring-up passing on all three boards.

| ID       | Item                                                                | State             | Plan                                                        |
| -------- | ------------------------------------------------------------------- | ----------------- | ----------------------------------------------------------- |
| `SUP-A1` | Typed DMA requests; STM32MP2 `init()` refuses cut 1                 | Done (2026-12-03) |                                                             |
| `SUP-A2` | Generator data: clock gates and every interrupt line per peripheral | Done (2026-12-03) |                                                             |
| `SUP-A3` | Every interrupt line, with the i.MX 95/952 IRQSTEER driver          | Done (2026-12-03) |                                                             |
| `SUP-A4` | Typed interrupts with `Peri<'d, T>` and `SetConfig`                 | Done (2026-12-05) | [Typed Interrupts](hal/sup-a4-typed-interrupts.md)          |
| `SUP-A5` | Generated vectors for the async drivers                             | Done (2026-12-05) |                                                             |
| `SUP-A6` | Typed pins (HAL side) with GPIO modes                               | Done (2026-12-05) | [Pin Assignment](hal/pin-assignment.md#implementation-plan) |

### SUP-B Shared seams

Done (2026-12-07).

| ID         | Item                                                                                | State             | Plan                                           |
| ---------- | ----------------------------------------------------------------------------------- | ----------------- | ---------------------------------------------- |
| `SUP-B1`   | `consortium-cfg` restructure, the access-control IR and its manifest schema         | Done (2026-12-06) | [Configuration Pipeline](cfg/pipeline.md)      |
| `SUP-B1.0` | Diagnostics: `diag`, `source`, `DiagCtxt`, diagnostic UI tests                      | Done (2026-12-06) |                                                |
| `SUP-B1.1` | `Target`, the IR, resolvers and `freeze` for the old schema                         | Done (2026-12-06) |                                                |
| `SUP-B1.2` | `analysis` and `emit` replace `bridge` and `components`                             | Done (2026-12-06) |                                                |
| `SUP-B1.3` | Structured emission; `consortium.dtsi` and its wrapper; overlay mode removed        | Done (2026-12-06) |                                                |
| `SUP-B1.4` | Ownership schema into the IR: pad config, `[gpio]`, devices, properties, `legalize` | Done (2026-12-06) |                                                |
| `SUP-B1.5` | Clock schema and IR; `[profile] time_driver`                                        | Done (2026-12-06) | [Clocks](cfg/pipeline.md#clocks)               |
| `SUP-B2`   | i.MX 95 System Manager binding: `platform.scmi` record, MU reservation, SMT CRC32   | Done (2026-12-07) | [i.MX 95 Binding](pmi/sup-b2-imx95-binding.md) |
| `SUP-B3`   | CI runs the HAL and PMI host tests once per chip feature                            | Done (2026-12-07) |                                                |

`SUP-B2`'s items `SUP-B2.1`–`B2.4` are in its plan, all done (2026-12-07).

### SUP-C One family at a time

Each slice lands that family's cross-family items (`SUP-C0`) together with its renderer
of the access-control IR, and closes with a board run of a real peripheral and pin owned
by the controller core. _6.5–8 weeks in total._

**`SUP-C0` cross-family items.** Each lands inside the slices listed:

| ID         | Item                                                              | Lands in                                       |
| ---------- | ----------------------------------------------------------------- | ---------------------------------------------- |
| `SUP-C0.1` | Clock gating per peripheral through the claim seam                | `SUP-C1.3`, `SUP-C2.5`–`C2.6`, `SUP-C3.3`      |
| `SUP-C0.2` | Kernel-clock rates read live (the family half of the clock model) | `SUP-C1.1`, `SUP-C1.3`, `SUP-C2.6`, `SUP-C3.4` |
| `SUP-C0.3` | Pin lowering from the manifest into `init()`                      | `SUP-C1.5`, `SUP-C2.5`, `SUP-C3.2`             |
| `SUP-C0.4` | Linux-side exclusion of controller-owned resources                | `SUP-C1.7` (shared code), `SUP-C2.7`           |

A rate request on a controller-core peripheral is rejected on every family (`CFG0811`,
decided 2026-12-08, extended to i.MX 95/952 on 2026-12-10): the seam gates and ungates,
never sets a rate.

**`SUP-C1` STM32MP2** (about 2.5–3 weeks). First, because it has no secure stage and no
SCMI, so the shared parts are built where there are fewest unknowns.
_Plan:_ [Stage C, STM32MP2](hal/sup-c1-stm32mp2.md).

| ID          | Item                                                            | State                                    |
| ----------- | --------------------------------------------------------------- | ---------------------------------------- |
| `SUP-C1.0`  | Doorbell constructors move to the chip HALs                     | Done (2026-12-08)                        |
| `SUP-C1.1`  | The RCC clock reader                                            | Done (2026-12-07)                        |
| `SUP-C1.2`  | RIF registers and the CID check                                 | Done (2026-12-08)                        |
| `SUP-C1.3`  | Clock resolution and generated claims (`a`: HAL, `b`: manifest) | Done (2026-12-10)                        |
| `SUP-C1.4`  | The time driver from generated code                             | Done (2026-12-10)                        |
| `SUP-C1.5`  | `init()` pin lowering                                           | Done (2026-12-11)                        |
| `SUP-C1.6`  | The RIF snippet and report                                      | Done (2026-12-12)                        |
| `SUP-C1.7`  | Linux exclusion in `consortium.dtsi`                            | Done (2026-12-12)                        |
| `SUP-C1.8`  | The board run                                                   | Open                                     |
| `SUP-C1.9`  | STM32MP235 board run, on the STM32MP257F-DK with an MP235 image | Open                                     |
| `SUP-C1.10` | STM32MP215 board run                                            | Blocked (board has no on-board debugger) |

**`SUP-C2` i.MX 93** (about 3–3.5 weeks): the generated secure stage and its CMSE services;
clocks and pads as claims through them. _Plan:_ [Stage C, i.MX 93](hal/sup-c2-imx93.md),
[Secure Stage and CMSE](pmi/secure-stage.md).

| ID         | Item                                      | State             |
| ---------- | ----------------------------------------- | ----------------- |
| `SUP-C2.1` | The reset routine                         | Done (2026-12-09) |
| `SUP-C2.2` | TRDC geometry                             | Done (2026-12-09) |
| `SUP-C2.3` | Resolver and `Session` checks             | Done (2026-12-11) |
| `SUP-C2.4` | The grant table                           | Done (2026-12-11) |
| `SUP-C2.5` | The services and the CMSE backend         | Done (2026-12-11) |
| `SUP-C2.6` | Reading CCM, and the backends in `init()` | Done (2026-12-11) |
| `SUP-C2.7` | Checks and the device tree                | Done (2026-12-12) |
| `SUP-C2.8` | ELF checks and breadcrumbs                | Done (2026-12-12) |
| `SUP-C2.9` | The board run                             | Open              |

**`SUP-C3` i.MX 95/952** (about 1–1.5 weeks): claims and pads over SCMI, the System Manager
snippet. _Plan:_ [Stage C, i.MX 95/952](hal/sup-c3-imx95.md).

| ID         | Item                                     | State                               |
| ---------- | ---------------------------------------- | ----------------------------------- |
| `SUP-C3.1` | The agent in `init()`                    | Done (2026-12-14)                   |
| `SUP-C3.2` | Pins over SCMI                           | Done (2026-12-14)                   |
| `SUP-C3.3` | Clocks over SCMI                         | Done (2026-12-15)                   |
| `SUP-C3.4` | `frequency()` and LPIT1                  | Done (2026-12-15)                   |
| `SUP-C3.5` | The System Manager snippet and report    | Done (2026-12-15)                   |
| `SUP-C3.6` | The board run, with `SUP-A4`'s I2C check | Open                                |
| `SUP-C3.7` | i.MX 952 board run                       | Blocked (no FRDM-i.MX952 published) |
| `SUP-C3.8` | IRQSTEER grant for steered M7 lines      | Open (before `SUP-C3.7`)            |

### SUP-R Re-runs without a cold reset

About 1.5 weeks, after `SUP-C`. Until it lands, every hardware result is valid only from a power-on reset.
_Plan:_ [SUP-R](hil/sup-r-rerun-plan.md), background in [Re-runs Without a Cold Reset](hil/rerun-state.md).

| ID       | Item                                      | Estimate      |
| -------- | ----------------------------------------- | ------------- |
| `SUP-R0` | Survival matrix by memory placement       | 1 day         |
| `SUP-R1` | CIPC v2: a session nonce in the handshake | 2–3 days      |
| `SUP-R2` | Noticing a restarted peer; `unsplit`      | 1 day         |
| `SUP-R3` | The UIO interrupt re-armed on open        | 0.5 day       |
| `SUP-R4` | Debug-ring headers that name their run    | 1 day         |
| `SUP-R5` | `run.sh` modes and the evidence runs      | 1 day + board |

### SUP-D Cross-cutting runtime and complete generated trees

About 4–5 weeks.

| ID       | Item                                                                                                       | Estimate  | Plan                                                                |
| -------- | ---------------------------------------------------------------------------------------------------------- | --------- | ------------------------------------------------------------------- |
| `SUP-D1` | GPIO edge interrupts (`Input<'d, Async>`); the STM32MP2 EXTI PAC block first                               | 4–6 days  |                                                                     |
| `SUP-D2` | Executors and utilities: `InterruptExecutor`, `uid`, `defmt::Format` on public types                       | 2–3 days  |                                                                     |
| `SUP-D3` | Low power, once there is a suspend story                                                                   | By demand |                                                                     |
| `SUP-D4` | Complete generated trees: one resolved Linux tree, `[board]` and devkit presets, complete RIF and SM files | 2–3 weeks | [Pipeline, SUP-D4](cfg/pipeline.md#sup-d4-complete-generated-trees) |
| `SUP-D5` | SysTick time driver                                                                                        | 2–3 days  | [Pipeline, SysTick](cfg/pipeline.md#systick-sup-d5)                 |

### SUP-E HAL breadth

By demand.

| ID         | Item                                                                                                 |
| ---------- | ---------------------------------------------------------------------------------------------------- |
| `SUP-E1`   | Per-driver parity with Embassy                                                                       |
| `SUP-E1.1` | UART: frame formats, flow control, RS-485, DMA and ring-buffered receive                             |
| `SUP-E1.2` | SPI: word sizes, DMA, target mode, half-duplex, hardware NSS, I2S on MP2                             |
| `SUP-E1.3` | I2C: target mode, 10-bit addressing, async DMA, timing                                               |
| `SUP-E1.4` | DMA: MP2 LPDMA, scatter-gather, priority, RIF CID                                                    |
| `SUP-E1.5` | CAN: FD frames, acceptance filters, more TX buffers, i.MX 9 RX FIFO                                  |
| `SUP-E1.6` | Timers: async MP2 capture, the MP2 TIM PAC, QEI and one-pulse on i.MX 9                              |
| `SUP-E1.7` | HSEM mutexes (low priority; HSEM is frozen in favour of IPCC)                                        |
| `SUP-E2`   | Missing peripherals: STM32MP2 PWR/SYSCFG/RTC/CRC/RNG/SAI/OCTOSPI and others, i.MX SAI/FlexSPI/FlexIO |

The per-item detail is in the [gap analysis](hal/embassy-gap.md#sup-e-breadth).

### SUP-F Configurator

A view over `Frozen`, never a second source of truth: the manifest stays canonical, and
an edit made in the UI is written back with `toml_edit` so comments and layout survive.

| ID       | Item                                                                                                                                                                                                                                      |
| -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SUP-F0` | The resolved clock tree as JSON and a read-only chart (horizon 1)                                                                                                                                                                         |
| `SUP-F1` | The pinout, needing ball coordinates per package (ST's `open_pin_data` has them; NXP needs a table per datasheet), and an ownership grid of resources against cores whose cells are `owner =` values and whose errors are CFG diagnostics |
| `SUP-F2` | Editing, as a static Vite+ page running `consortium-cfg` compiled to WASM, with chip databases loaded per chip; `csti ui` serving a local page is the fallback                                                                            |

### SUP-G EDA (KiCad)

| ID       | Item                                                                                                                                                                         |
| -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SUP-G1` | Symbols from the signal database and manifest: one unit per core or peripheral, pin numbers are ball names, labels are assigned functions, so a pin-mux change only relabels |
| `SUP-G2` | Footprints from a per-package geometry file (pitch, ball map, depopulation), which also gives `SUP-F1` its coordinates; links to SamacSys and UltraLibrarian otherwise       |
| `SUP-G3` | The netlist check: fail when nets on the SoC's balls disagree with the manifest's `pin.<signal>` entries. The most valuable of the three                                     |

### SUP-H Peripheral circuits

_Prospective._
PMIC, DDR and SoM integration from vendor reference designs. Not designed. The PMIC part
touches the DTS regulators and PMI power domains, so it comes after `SUP-D4`.

The [chip database catalog](chip-database/prd.md) is a standalone partner project with its
own delivery phases; it is not scheduled here.

### Estimates

Focused engineer-days for someone who knows the codebase. Code writing compresses with
help; reading reference manuals and board runs do not.

| Stage   | Estimate                |
| ------- | ----------------------- |
| `SUP-A` | 5–6 weeks (done)        |
| `SUP-B` | 3.5–4.5 weeks (done)    |
| `SUP-C` | 6.5–8 weeks             |
| `SUP-R` | ~1.5 weeks, after C     |
| `SUP-D` | ~4–5 weeks              |
| **A–C** | **about 17.5–22 weeks** |

The largest remaining uncertainty is the clock formulas that need confirming against the
reference manuals (`SUP-C0.2`).

### Why this order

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
- **`SUP-R` waits for `SUP-C`** (moved 2026-12-07): `SUP-C`'s closing runs take a power
  cycle between attempts, and `SUP-R`'s survival matrix is then measured once, on the
  layouts and the generated i.MX 93 stage that `SUP-C` produces.

Out of scope for `SUP`: deployment to a live target, Yocto integration beyond the recipe
hand-off (see `EXP-E`), RISC-V and RPMI platforms.

## Communication (`COM`)

### COM-A Horizon 1

- **`COM-A1` Validated rkyv decode without `alloc`.** The no-`alloc` path calls
  `access_unchecked` because `bytecheck` was believed to need `alloc`. The locked rkyv
  0.8.18 has `rkyv::api::low::access` with a validator that has no shared-pointer map, so
  it validates without `alloc`; `IpcSafe` already rules out pointers. `TrustedArchive`
  then becomes an opt-in fast path or goes away. _Days._
- **`COM-A2` Schema fingerprint at `Connect`.** Detects the two sides being built from
  different message crates, which remoteproc makes possible (reloading the controller
  core under a running application, or rolling back the rootfs alone).
  - The `IpcSafe` derive emits `const SCHEMA: u64`, a structural hash (field names, types,
    order, enum variants, recursively) computed in a `const fn`.
  - A channel's fingerprint combines the Tx and Rx types, the codec and its format
    features (rkyv endianness, pointer width, alignment) and the MTU.
  - Generated code passes it through `Connect::Params`. The shared-memory primary
    publishes it in the descriptor and the secondary refuses a mismatch, as for
    `AckMismatch`. This is a descriptor format change.
  - UART and FDCAN need a hello frame, so their `Connect` stops being a no-op.
  - Consortium only detects a mismatch. Compatibility between versions (an enum of
    versions, migration steps) stays user code.
  - Depends on `SUP-R2`: a fingerprint checked once at `Connect` misses a peer reloaded
    later.
- **`COM-A3` Wired transports on hardware:** UART and FDCAN on MP25 and i.MX 93, as graded
  HIL stages.

### COM-B After the clean-out

- **`COM-B1` RPMsg transport.** Three purposes: interop when either side is C; a standard
  environment the vendor BSPs already ship, which needs less device-tree editing and so
  makes it easier to start; and a drop-in path to `-memory` later.
  - The Linux side is file I/O on `rpmsg_char`. The large piece is a `no_std` virtio vring
    and RPMsg stack for the controller core; the resource table's vdev entry already
    exists in `consortium-runtime-mcu`.
  - The name-service announcement is a rendezvous, so it implements `Connect`.
  - The kernel mailbox drivers (`stm32_ipcc`, `imx_mu`) take the whole block, so one IPCC
    or MU instance is either all RPMsg or all UIO. The manifest should reject a mix.
  - Interop needs a codec C can read (`repr(C)`, or nanopb through `ProstCodec`).
  - The drop-in claim covers the traits only: RPMsg's default payload is 496 bytes, the
    kernel copies every message, and there is no `AckSendTransport`.
- **`COM-B2` FFI: C interop and a Zenoh bridge.** `consortium-ffi` was a stub (removed in `CLN-B`) whose
  [design note](../arch/ffi.md) describes Python and C++ worker pools, which is not AMP.
  It becomes two things: C headers for `IpcSafe` types and a C API over the transports,
  which is what `COM-B1`'s C peers need; and a Zenoh bridge that publishes channels off the
  board.
- **`COM-B3` Wired transports in the manifest.** `[[ipc.channel]]` describes shared memory
  only, so wired links are set up by hand. Add them to the manifest and generated
  `init()`, then the transport-side features (CAN acceptance filters and i.MX 9 receive
  FIFO come from `SUP-E1.5`; UART receive DMA and flow control from `SUP-E1.1`).

### COM-C Prospective

- **`COM-C1` Zero-copy `-memory`.** A send that loans the slot (write in place, then
  commit) and a receive that borrows it until the guard drops, which `ReceivedMessage` was
  shaped for. Depends on `COM-A1`: reading a peer's memory in place is only sound with
  validation, and the slot must stay the receiver's for the whole borrow.
- **`COM-C2` Formal models of the IPC protocols.** TLA+ (or P) for the slot handshake,
  acknowledgement, `park_until`'s lost-wakeup ordering and peer restart, starting with the
  properties a functional-safety case would cite; Kani for the
  framing code (COBS, CRC, FDCAN segmentation never panic and round-trip); `loom` for the
  waker paths.
- **`COM-C3` New protocols.** SPI is the natural next wired transport (target mode needs
  DMA). SDIO is rare between these cores. BLE and 802.15.4 are links to other devices and
  stay in IPC, which covers chip-to-chip links as well as core-to-core ones (an STM32MP257
  driving an STSPIN32G4 over UART or FDCAN); they become concrete with the i.MX 93W
  (`BRD-A2`).

## Expansion (`EXP`)

- **`EXP-A` TEE.** A shim over Apache Teaclave's `optee_utee` and `optee_teec`; OP-TEE's
  logic is not ours. _Plans:_ [TEE Subsystem](tee/index.md).
  - `EXP-A1` OP-TEE's QEMU v8 platform in CI, running a CA and a `tee_service!` TA end to
    end (horizon 1).
  - `EXP-A2` STM32MP25 (OpenSTLinux ships OP-TEE), then i.MX 93 and i.MX 95.
- **`EXP-B` HMI.** `pocket` is the primary engine, `webkit` the supported backup.
  _Plans:_ [HMI Subsystem](hmi/index.md).
  - `EXP-B1` Pocket's production shell: DRM/KMS with seat and `libinput`.
  - `EXP-B2` A run on a board's display. The headless renderer is the simulator.
- **`EXP-C` ORT** _(prospective)._ A stub. Design first: CPU inference on the A-core or the
  NPUs on MP25, i.MX 93 and i.MX 95, and inference as a service another core calls.
  _Notes:_ [ORT](../arch/ort.md).
- **`EXP-D` CMSE secure firmware.** Extend the generated secure stage of `SUP-C2` into an
  SDK for Rust secure services first; TF-M interop later, by demand. The veneers stay
  hand-written assembly while the CMSE ABIs are unstable in Rust.
- **`EXP-E` Boot integration.** `SUP-D4` generates complete boot-firmware inputs; this
  builds them with `meta-consortium` layers that rebuild TF-A, OP-TEE and the System
  Manager from `dist/`.

QEMU covers the A-core, OP-TEE and Linux side. No simulator models these SoCs' controller
cores with their doorbells and shared memory (Renode is worth evaluating per core), so
simulator coverage is per subsystem, not the whole SoC.

## Boards (`BRD`)

**Gate: ST and NXP are complete** when, on STM32MP25, i.MX 93 and i.MX 95: `SUP-D` is done
and its generated trees boot; `SUP-R`'s survival matrix is measured; `-memory`, UART and
FDCAN pass graded HIL stages; TEE (`EXP-A2`) runs on a board; and HMI runs on a display.
This gate is also the threshold for calling a chip "officially supported".

Check each candidate against its reference manual before planning; these notes are from
memory.

- **`BRD-A` NXP:** `BRD-A1` i.MX 94, `BRD-A2` i.MX 93W (integrated radios; ties to
  `COM-C3`), `BRD-A3` i.MX 937. These reuse the i.MX 9 parsers, so the cost is chip dumps,
  signal data and a board run.
- **`BRD-B` new vendors:** `BRD-B1` TI (for example AM62x), `BRD-B2` Renesas (RZ/G, RZ/V).
  A new vendor needs a parser in `scripts/pac`, a signal database, a PAC and a chip HAL.
  Their ecosystems are RPMsg-based, so `COM-B1` comes first.

## Simplify (`CLN`)

The workspace had 45 crates before `CLN-B` and has 26 after. A crate boundary is justified only by: a proc-macro; publishing
or licensing (`*-sys` crates, `consortium-data`'s BSD-3-Clause data); a target split a
feature cannot express; or heavy optional dependencies most users should not compile.
Anything else merges.

| ID      | Item                                                                                                                                                                                                                                                                                                                                                             |
| ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `CLN-A` | Measurements (horizon 1): crate graph, feature matrix, public API size (`cargo public-api`), compile times, generated `consortium.gen.rs` size                                                                                                                                                                                                                   |
| `CLN-B` | Done (2026-12-16). Crates: one `consortium-macros` for the four `*-macros`/`*-macros-impl` pairs, the helpers and log macros; FDCAN chip glue into its transport crate, as UART does; remove the ORT, FFI and runtime-spl stubs until designed; fewer `-cfg` crates; `consortium-hmi-input` into `consortium-hmi`; review `consortium-log` with `consortium-dbg` |
| `CLN-C` | APIs: fewer type parameters on `Channel` and `Transceiver`; remove unused features and the deprecated paths `SUP-C` leaves                                                                                                                                                                                                                                       |
| `CLN-D` | Generated code and examples: smaller `consortium.gen.rs`; `CLN-D1` reorganize `examples/` (one manifest per hardware check today; settle which stay examples and which become HIL fixtures, once `SUP-C` moves clocks, pins and the SCMI agent into `init()`)                                                                                                    |
| `CLN-E` | Documentation: rewrite the guide and `AGENTS.md` around the new crate set; move superseded design notes to history                                                                                                                                                                                                                                               |

## Questions for Discussion

None open. New questions go here until they are decided.

## Decisions

- **Boot-firmware inputs are staged, not built** (2026-12-11). Generated configuration for
  other projects (OP-TEE's RIF trees, the System Manager configuration) goes into `dist/`;
  rebuilding the boot firmware stays with the BSP until `EXP-E`.
- **Shared and secure STM32MP2 pins are rejected** (2026-12-11). Pins with no CID and A-core
  pins in the secure world have no manifest spelling until `SUP-D4`.
- **Suspend is unsupported and documented** (2026-12-11). On i.MX 93, TF-A takes OCRAM and
  WAKEUPMIX grants back when Linux resumes, so a non-secure CM33 does not survive A-core
  suspend until `SUP-D3`.
- **Hardware coverage is planned per part** (2026-12-11). STM32MP235 runs on the
  STM32MP257F-DK from a second SD card flashed with an STM32MP235 board image (`SUP-C1.9`).
  STM32MP215 is postponed: its board has no on-board debugger and only Dupont pins for the
  virtual COM port (`SUP-C1.10`). i.MX 952 waits for NXP to publish its FRDM board
  (`SUP-C3.7`). A slice is done with its own board run; these runs close separately.
- **New crates wait for the clean-out** (2026-12-11). `COM-B1` (RPMsg) starts after `CLN`,
  in the post-clean-out crate shape.
- **The board gate is the "officially supported" threshold** (2026-12-11). TEE on a board,
  wired transports on hardware and HMI on a display are all required before a chip is
  called officially supported.
- **FFI covers both a Zenoh bridge and C interop** (2026-12-11). `COM-B2` brings back
  `consortium-ffi` for C headers and a C API over the transports, and adds a Zenoh bridge
  that carries channels off the board.
- **Radios belong in IPC** (2026-12-11). IPC covers every communication pattern Consortium
  supports, between cores or between chips: an STM32MP257 talking to an STSPIN32G4 over
  UART or FDCAN is configured as IPC, and BLE and 802.15.4 join the same model (`COM-C3`).
- **Formal methods start with functional-safety properties** (2026-12-11). `COM-C2`
  proves the properties a safety case would cite first; which protocol property that is
  gets chosen when the item starts.
- **Register versions** stay deferred until a driver needs them.
- **Drivers claim in their constructors** and release on `Drop` (2026-12-08).

## Old ID map

For commit messages and dated logs written before 2026-12-11.

| Old                                        | New                                         |
| ------------------------------------------ | ------------------------------------------- |
| Phase 0, Phase 1, P1.1–P1.8                | `SUP-0`, `SUP-0.1`–`SUP-0.8`                |
| Stage A, steps 1–6                         | `SUP-A`, `SUP-A1`–`SUP-A6`                  |
| P2.5                                       | `SUP-A1`                                    |
| P2.1                                       | `SUP-A2`                                    |
| P2.7                                       | `SUP-A3`                                    |
| P2.6, P3.1                                 | `SUP-A4`                                    |
| P2.8                                       | `SUP-A5`                                    |
| P2.4 (HAL side), P3.3                      | `SUP-A6`                                    |
| Stage B, step 7, M0–M5                     | `SUP-B`, `SUP-B1`, `SUP-B1.0`–`SUP-B1.5`    |
| Step 8, P6.1, B8.1–B8.4                    | `SUP-B2`, `SUP-B2.1`–`SUP-B2.4`             |
| CI host tests (stage B)                    | `SUP-B3`                                    |
| Stage C                                    | `SUP-C`                                     |
| P2.2                                       | `SUP-C0.1`                                  |
| P2.3, P3.4                                 | `SUP-C0.2`                                  |
| P2.4 (lowering)                            | `SUP-C0.3`                                  |
| P6.5                                       | `SUP-C0.4`                                  |
| Step 9, C9.0–C9.8                          | `SUP-C1`, `SUP-C1.0`–`SUP-C1.8`             |
| P6.2                                       | `SUP-C1.6` (with the CID check, `SUP-C1.2`) |
| Step 10, C10.1–C10.9, P6.3                 | `SUP-C2`, `SUP-C2.1`–`SUP-C2.9`             |
| Step 11, C11.1–C11.6                       | `SUP-C3`, `SUP-C3.1`–`SUP-C3.6`             |
| P6.4                                       | `SUP-C3.5`                                  |
| Track R, R0–R5                             | `SUP-R`, `SUP-R0`–`SUP-R5`                  |
| Stage D, steps 12–16                       | `SUP-D`, `SUP-D1`–`SUP-D5`                  |
| P3.2, P3.6, P3.5                           | `SUP-D1`, `SUP-D2`, `SUP-D3`                |
| Stage E, Phase 4, P4.1–P4.7                | `SUP-E`, `SUP-E1`, `SUP-E1.1`–`SUP-E1.7`    |
| Phase 5                                    | `SUP-E2`                                    |
| "After stage C: reorganize `examples/`"    | `CLN-D1`                                    |
| COM-1, COM-2, COM-3a (draft of 2026-12-11) | `COM-A1`, `COM-A2`, `COM-A3`                |
| COM-4, COM-8, COM-3b                       | `COM-B1`, `COM-B2`, `COM-B3`                |
| COM-5, COM-6, COM-7                        | `COM-C1`, `COM-C2`, `COM-C3`                |
