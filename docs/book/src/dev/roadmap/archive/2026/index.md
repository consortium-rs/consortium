# 2026 roadmap archive

> **2026 archive · 26 December.** Status and IDs below belong to the original plan.
> See the [2027 roadmap](../../index.md) for current priorities and the
> [board checklist](../../board-runs.md) for outstanding evidence.

## Implementation record

| Original track                    | Delivered work and remaining evidence                                                                                                                                        |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Support](support.md)             | Typed HALs, platform management, runtime utilities, clock and pin views, netlist checks and six driver slices. The i.MX UID path and driver suites still need board results. |
| [Communication](communication.md) | Validated decoding, schema negotiation, RPMsg endpoints, debug backends, wired generation and formal models. Physical peer and congestion runs remain open.                  |
| [Expansion](expansion.md)         | TEE and HMI host paths. Target execution and production display qualification carry forward.                                                                                 |
| [Boards](boards.md)               | Individual platform runs on three boards. Official qualification remains open.                                                                                               |
| [Simplify](simplify.md)           | Workspace and API cleanup, generated outputs, HIL separation, reference documentation and external Cog bindings.                                                             |

The [dated changelog](../../../changelog/index.md) records verification. The original
priorities and estimates below are retained for historical context.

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
date it was done: [Support](../../../changelog/support.md) for `SUP`,
[Communication](../../../changelog/communication.md) for `COM`,
[Expansion](../../../changelog/expansion.md) for `EXP`,
[Board Verification](../../../changelog/boards.md) for `BRD` and
[Maintenance](../../../changelog/maintenance.md) for `CLN`.
Every finished item also gets one line in the [project changelog](../../../changelog/index.md), the
single timeline of what was completed when.
Plans follow the same rule: a finished step keeps its design text and gains a
`Done (YYYY-MM-DD)` marker linking to the changelog entry.

Keep finished IDs stable and strike through dropped items. The [ID map](#old-id-map) records the December 25 BRD-A renumbering. Code comments, diagnostics and docs use these IDs. Commit messages and the
dated [engineering logs](../../../verification/log/index.md) keep the IDs they were written with; the
[old ID map](#old-id-map) translates them.

## Summary

| Track                     | Contents                                                                              | State                                                                                                                                                                           |
| ------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Support** (`SUP`)       | `-hal`, chip HALs and PACs, chip database, `-cfg`, `-pmi`, HIL                        | ✓ SUP-C complete. SUP-E1.1–6 await hardware checks.                                                                                                                             |
| **Communication** (`COM`) | `-memory`, `-uart`, `-can`, `-rpmsg`; later `-spi` and others; FFI                    | `-memory` validated on hardware; wired transports host-tested only                                                                                                              |
| **Expansion** (`EXP`)     | TEE shim, HMI (`pocket` first, `webkit` kept), NPU inference, Cortex-M crypto (CRY)   | TEE and HMI work on the host; NPU and CRY planned                                                                                                                               |
| **Boards** (`BRD`)        | [BRD-A hardware evaluation](boards.md#brd-a-hardware-evaluation), then TI and Renesas | Six parts awaiting evaluation. New vendors remain gated.                                                                                                                        |
| **Simplify** (`CLN`)      | Fewer crates, smaller APIs, smaller generated code, shorter docs                      | ✓ `CLN-B`, `CLN-C`, `CLN-D`, `CLN-E`, `CLN-F1`, `CLN-F2` and `CLN-G1`. Open items include `CLN-A`, `CLN-F3` and [CLN-G2](simplify.md#cln-g2-move-csti-into-consortium-builder). |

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
4. **New vendors after ST and NXP are complete,** as defined under [Boards](boards.md#boards-brd).

## Horizons

The horizons are ordered; items within one are not, unless a dependency says so.

**Horizon 1: until `SUP-D` is done.** Support has completed `SUP-C` and continues `SUP-D`. The
other tracks take only work that is small, adds no crate, and would survive the
clean-out:

| Item                                             | Why now                                                                                      |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------- |
| ✓ `SUP-C` family implementations                 | [Done (2026-12-25)](support.md#sup-c-one-family-at-a-time)                                   |
| `SUP-D`                                          | Critical path                                                                                |
| ✓ `COM-A1` Validated rkyv decode without `alloc` | Both codec paths validate archives before access                                             |
| ✓ `COM-A2` Schema fingerprint at `Connect`       | CIPC v2 and wired handshakes detect schema mismatches                                        |
| `COM-A3` Wired transports on hardware            | [W1–W9 suites](../../../verification/index.md#wired-ipc-com-a3) ready. Physical runs pending |
| `EXP-A1` OP-TEE under QEMU in CI                 | Independent of the HAL; catches TEE shim errors before a board run                           |
| ✓ `SUP-F0` Clock tree. Done (2026-12-23).        | The read-only chart uses the resolved tree                                                   |
| ✓ `SUP-F1` and `SUP-G3`. Done (2026-12-23).      | Pin inspection and KiCad netlist checks use the same package data                            |
| `CLN-A` Measurements for the clean-out           | No code changes; gives the clean-out numbers to work from                                    |

**Horizon 2: the clean-out.** `CLN-B`, `CLN-C` and the first two architecture steps landed early.

- [x] **[CLN-D](simplify.md#cln-d-generated-code-and-examples).** Automatic endpoint generation and the family example and hardware suites are complete. Physical verification stays with each suite.
- [x] **[CLN-G1](simplify.md#cln-g1-extract-cogcore-sys).** The WebKit adapter consumes the published Cog bindings.
- [ ] **[CLN-G2](simplify.md#cln-g2-move-csti-into-consortium-builder).** Move the CLI into the builder package.
- [x] **`CLN-E` Documentation.** [Done (2026-12-25)](../../../changelog/maintenance.md#dec-25-2026).
      The user reference, developer notes and contributor assistance now
      have separate entry points. [Simplify](simplify.md) tracks the remaining work.

**After Horizon 1: `SUP-R`, warm resets from either side** (moved 2026-12-21). It is no
longer a re-run convenience for HIL: it is supporting a controller core or an A-core
that resets while the other keeps running. It starts once `SUP-D` is done, beside the
clean-out, and lands before Horizon 3 needs it. Until then every hardware result is
valid only from a power-on reset, and every runbook power-cycles first.

**Horizon 3: breadth,** picked by demand. The Communication track starts with
`COM-B1` RPMsg between a Linux host and a controller-core remote, including
[COM-B1.8 debug logging](../../../communication/com-b1-rpmsg.md#com-b18-debug-logging),
and `COM-B2` C interop. [COM-B3 wired endpoints and COM-C2 formal checks](../../../changelog/communication.md#dec-26-2026)
are implemented.
Other work includes `EXP-A2` TEE on
hardware, `EXP-B` the Pocket production shell; `SUP-E`
HAL breadth; `SUP-F2` manifest editing and `SUP-G1`–`G2` KiCad symbols and footprints; `COM-C` zero-copy
and new protocols; `BRD`; [`EXP-C` NPU inference](expansion.md#exp-c-npu-inference).
[`EXP-D` Crypto (CRY)](expansion.md#exp-d-crypto-cry) follows initial `SUP-E` work.
Use TF-M through PSA Crypto by default. Direct NXP ELE access is an explicit
option on verified i.MX targets.

## Questions for Discussion

None open. New questions go here until they are decided.

## Decisions

- **Workspace size.** Prefer [30 or fewer workspace members](simplify.md#workspace-size).
  After CLN-G1 there are 28 members. CLN-G2 would reduce that to 27.
  SUP-F2 adds a binary target within `consortium-cfg`. The [proposed NPU
  and CRY packages](expansion.md#planned-packages) bring the projection to 31.
  Further additions need a reason to use a separate crate.

- **A SysTick core never sleeps** (2026-12-22, `SUP-D5.2`). SysTick lost time across
  `WFE` on the i.MX 93 CM33. Rather than rule per family, every core whose time
  driver is SysTick is kept awake, and the `systick_never_sleeps` lint warns. SysTick is
  the fallback, and a core that should sleep uses the family timer. The i.MX 93 secure
  stage's GPC RUN write, tried on 2026-12-21, is dropped: the GPC never left RUN.

- **Warm resets wait for after Horizon 1, and from either side** (2026-12-21, `SUP-R`).
  The December 21 runs showed that what survives a restart is larger than the
  protocol state `SUP-R1`–`R4` handles:
  - the i.MX 93 secure stage's TCM and CCM grants (P7);
  - a FRDM-i.MX93 state, not yet identified, that delays SysTick wakes after earlier
    runs, even with the CM33's GPC sleep target kept at RUN. A power-on reset clears
    it.

  Supporting a reset of either core while the other runs (a `remoteproc` restart, a
  controller core resetting itself, an A-core reboot with the firmware still running) is
  a design of its own. It needs per-family reset and reclaim of grants, peripherals and
  clocks, not only handshakes. The 2026-12-05 decision that warm `reboot` is
  unsupported is revisited there. `SUP-C` and `SUP-D` close on power-on runs.

- **Four layers over a contract kernel** (2026-12-19, `CLN-F`). Toolchain, Support,
  Communication and Expansion never depend on one another; they share only the kernel
  (`consortium-core`, `consortium-hal`, `consortium-macros`) and meet in composition roots
  (generated code, the runtimes). Mechanisms are kernel and protocols belong to a layer;
  a seam a chip HAL implements lives in the kernel. Hardware verification is a practice,
  not a layer. The rules are in [Architecture](../../../architecture.md); the toolchain
  reads a layer crate only through its `facts` module (`CLN-F2`). This reverses `CLN-B`'s move of the FDCAN chip glue
  into its transport: neither wired transport carries chip code now.
- **GPIO edges follow the manifest, and i.MX routes and locks them** (2026-12-19, `SUP-D1`;
  to revisit after the first implementation). Checked against `linux-imx` `lf-6.18.y`, the
  supported kernel, RM0457 and STM32CubeMP2; the evidence is in the
  [plan](../../../stale/sup-d1-gpio-edges.md#checked-facts).
  - The manifest's `interrupt` edge is the hardware edge on both families, programmed once
    by `Input::new`. `"both"` serves every `Wait` method; a single edge serves its own edge
    and the matching level wait, and the others return `gpio::Error::EdgeNotEnabled`.
  - A wait completes on an edge its handler recorded, never on a mask bit going clear.
  - i.MX: controller pins select the port's second interrupt output (`ICR.IRQS = 1`),
    since `gpio-vf610` uses only the first, and set `ICR.LK` so the driver's probe, which
    zeroes every `ICR` on the port, cannot disarm them. If the board shows `LK` does not
    freeze `IRQC`, ports with controller interrupt pins are kept from Linux instead.
  - STM32MP2: the CM33 takes every port's edges through EXTI1, as Linux does, and the
    CM0+ through EXTI2. Read-modify-writes of the shared EXTI registers rely on the
    line's RIF CID filtering (RM0457 §34.6.3), so its RIF entry must be applied.
- **Boot-firmware inputs are staged, not built** (2026-12-11). Generated configuration for
  other projects (OP-TEE's RIF trees, the System Manager configuration) goes into `dist/`;
  rebuilding the boot firmware stays with the BSP. `EXP-D` covers only the inputs needed for CRY.
- **Shared and secure STM32MP2 pins are rejected** (2026-12-11). Pins with no CID and A-core
  pins in the secure world have no manifest spelling until `SUP-D4`.
- **Suspend is unsupported and documented** (2026-12-11). On i.MX 93, TF-A takes OCRAM and
  WAKEUPMIX grants back when Linux resumes, so a non-secure CM33 does not survive A-core
  suspend until `SUP-D3`.
- **Hardware evaluation is tracked per part** (2026-12-25). [BRD-A](boards.md#brd-a-hardware-evaluation)
  owns the six evaluations across ST and NXP. Completed family implementations stay under SUP-C.
- **New crates wait for the clean-out** (2026-12-11). `COM-B1` (RPMsg) starts after `CLN`,
  in the post-clean-out crate shape. [COM-B1.1 through COM-B1.4](../../../changelog/communication.md#dec-25-2026)
  landed early in the planned RPMsg crate. The remaining steps keep their original order.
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

The December 25 hardware evaluation order replaces the original BRD-A numbering.
Earlier references to SUP-C1.9, SUP-C3.7 and SUP-C1.10 correspond to BRD-A1,
BRD-A2 and BRD-A3 respectively. Earlier BRD-A3, BRD-A2 and BRD-A1 correspond
to BRD-A4, BRD-A5 and BRD-A6 respectively.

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
| Stage E, Phase 4, P4.1–P4.6                | `SUP-E`, `SUP-E1`, `SUP-E1.1`–`SUP-E1.6`    |
| P4.7                                       | `SUP-E1.7` (deferred)                       |
| Phase 5                                    | `SUP-E2`                                    |
| "After stage C: reorganize `examples/`"    | `CLN-D1`                                    |
| COM-1, COM-2, COM-3a (draft of 2026-12-11) | `COM-A1`, `COM-A2`, `COM-A3`                |
| COM-4, COM-8, COM-3b                       | `COM-B1`, `COM-B2`, `COM-B3`                |
| COM-5, COM-6, COM-7                        | `COM-C1`, `COM-C2`, `COM-C3`                |
