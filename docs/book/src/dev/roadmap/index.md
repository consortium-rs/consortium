# 2027 roadmap

Six tracks, released in cycles of 42 days. Each cycle ends with a minor version.

## Tracks

| Track                                   | First outcome to demonstrate                                                                     |
| --------------------------------------- | ------------------------------------------------------------------------------------------------ |
| [TCH · Toolchain](toolchain.md)         | Boot a generated configuration built with Yocto and edit the same manifest from the CLI and UI.  |
| [SUP · Support](support.md)             | Qualify drivers and boards with reproducible ownership, interrupt and power checks.              |
| [COM · Communication](communication.md) | Exchange typed messages with C, then reuse transports on standalone MCUs.                        |
| [EXP · Expansion](expansion.md)         | Exercise trusted services and displays on hardware, then qualify crypto providers and inference. |
| [INT · Integration](integration.md)     | Restart either side independently and recover a working system.                                  |
| [MNT · Maintenance](maintenance.md)     | Make board results reproducible and detect regressions before release.                           |

Integration covers behavior across composition roots. Board support belongs to
Support. The track that needs a kernel change owns its verification.

## Chip support

What we cover for a chip depends on whether it has a real-time core:

| Scope           | Tracks                | Covers                                                                                                     | Chips                                                   |
| --------------- | --------------------- | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| Full support    | Toolchain and Support | Chip data, generated Linux and boot configuration, EDA checks, and the PAC, HAL and firmware for its cores | STM32MP2, i.MX 93, 95 and 952. Planned: i.MX 93W and 94 |
| Partial support | Toolchain only        | Chip data, generated Linux configuration and EDA checks                                                    | Planned: i.MX 91                                        |
| Started         | Toolchain and Support | Best-effort data and a PAC, from vendor source code only. Some values are inferred and none has run        | i.MX 937, until NXP publishes its data sheet and manual |

Microcontrollers without Linux, such as i.MX RT1180 and STM32H7x5, have no scope here. [TCH-J](toolchain.md#tch-j-multi-chip-projects) builds
their firmware, and the community can describe them in chip packs.

The Started scope is below partial support and is not the Started [level](support.md#support-levels), which needs a board run.

The scope says what we cover, not how well it is tested. For that, a chip with full support also has a [level](support.md#support-levels): Prepared, Started or Qualified.

A chip gets a [TCH-I](toolchain.md#tch-i-chip-support) item when its work is given a cycle. Until then it stays in the Support roadmap only, as i.MX 93W and 94 do.

## Marking

One item looks the same on every track page:

- `- [ ] **A1 Name** _(v0.10)_` is open and planned for the cycle that ends with v0.10.0.
- `- [x] **A1 Name** … Done (YYYY-MM-DD).` is finished. What it delivered goes into the [changelog](../changelog/index.md).
- _(unscheduled)_ waits for hardware, a user or a result from another item. The item says which.
- Tables with a Cycle column follow the same rule.

IDs belong to a track: `A1` on the Support page is `SUP-A1`. Write a 2026 ID with its year, for example `2026/COM-A3`.

## Cycles

A cycle starts the day after the previous one ends, and the first starts on 1 January. The release goes out on the last day.
v0.9.0 ships the December 2026 work before the first cycle. The first cycle ends with v0.10.0. The first column is the quarter in which the cycle ends.

| Season  | Release   | Dates               | Items                                                                                                                                                                                                                                                                                                                                           | What the release shows                                                                                                                                           |
| ------- | --------- | ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Q1      | **v0.10** | 1 Jan – 11 Feb      | [TCH](toolchain.md) [A1][TCH-A], [I1.1][TCH-I], [I2.1][TCH-I]<br>[SUP](support.md) [A1][SUP-A], [C3.2.1][SUP-C], [F2][SUP-F]<br>[COM](communication.md) [A1][COM-A], [I3][COM-I]<br>[EXP](expansion.md) [A1][EXP-A]<br>[INT](integration.md) [A1][INT-A]<br>[MNT](maintenance.md) [A1][MNT-A], [B1][MNT-B]                                      | A resolved Linux tree, an OP-TEE run in CI, C headers and the first survival matrix. Chip data for i.MX 91 and 937.                                              |
| Q1      | **v0.11** | 12 Feb – 25 Mar     | [TCH](toolchain.md) [A2][TCH-A], [A3][TCH-A], [I1.2][TCH-I], [I2.2][TCH-I], [I3][TCH-I]<br>[SUP](support.md) [C3.2.2][SUP-C]<br>[COM](communication.md) [A2][COM-A], [E1][COM-E]<br>[INT](integration.md) [A2][INT-A], [F1][INT-F]<br>[MNT](maintenance.md) [A2][MNT-A], [B2][MNT-B], [C1][MNT-C]                                               | Generated boot files that build with Yocto, a C transport API and an IPC baseline.                                                                               |
| Q2      | **v0.12** | 26 Mar – 6 May      | [TCH](toolchain.md) [A4][TCH-A], [B1][TCH-B], [C1][TCH-C], [I4][TCH-I]<br>[SUP](support.md) [C3.1][SUP-C], [C3.2.3][SUP-C], [F1][SUP-F], [F3][SUP-F], [G1][SUP-G], [G2][SUP-G]<br>[COM](communication.md) [A3][COM-A]<br>[EXP](expansion.md) [A2][EXP-A]<br>[INT](integration.md) [A3][INT-A]<br>[MNT](maintenance.md) [B3][MNT-B], [G1][MNT-G] | Reference boards boot from a clean `bitbake`. Five restarts in a row pass without a power cycle. i.MX 952 and 937 are Prepared. i.MX 93 firmware runs in Renode. |
| Q2      | **v0.13** | 7 May – 17 Jun      | [TCH](toolchain.md) [B2][TCH-B], [B4][TCH-B], [C2][TCH-C], [C3][TCH-C], [I5][TCH-I]<br>[SUP](support.md) [A2][SUP-A], [C1.1][SUP-C], [C1.3][SUP-C], [F5][SUP-F]<br>[COM](communication.md) [E2][COM-E], [E4.1][COM-E]<br>[EXP](expansion.md) [B1][EXP-B]<br>[INT](integration.md) [F2][INT-F]<br>[MNT](maintenance.md) [C2][MNT-C]              | `csti add` writes a valid manifest. Hardware CRC and SAI have results. MP235 and MP215 are Prepared. RTIC firmware exchanges messages.                           |
| Q3      | **v0.14** | 18 Jun – 29 Jul     | [TCH](toolchain.md) [B3][TCH-B], [E1][TCH-E], [I6][TCH-I]<br>[SUP](support.md) [B1][SUP-B], [C1.2][SUP-C], [G3][SUP-G], [G4][SUP-G]<br>[COM](communication.md) [C1][COM-C], [E3.1][COM-E]<br>[EXP](expansion.md) [B2][EXP-B], [D1][EXP-D1]<br>[INT](integration.md) [F3.1][INT-F]<br>[MNT](maintenance.md) [G2][MNT-G]                          | The web page edits a manifest. Wired links pass against a physical peer, and a display runs.                                                                     |
| Q3      | **v0.15** | 30 Jul – 9 Sep      | [TCH](toolchain.md) [D1][TCH-D], [D2][TCH-D]<br>[SUP](support.md) [A3][SUP-A], [B2][SUP-B]<br>[COM](communication.md) [B1][COM-B], [E4.2][COM-E]<br>[EXP](expansion.md) [D2][EXP-D2], [E1][EXP-E]<br>[INT](integration.md) [B1][INT-B]                                                                                                          | Generated KiCad parts, a second controller, MCU peers and an NPU profile.                                                                                        |
| Q4      | **v0.16** | 10 Sep – 21 Oct     | [TCH](toolchain.md) [D3][TCH-D], [D4][TCH-D]<br>[SUP](support.md) [A4][SUP-A], [B3][SUP-B]<br>[COM](communication.md) [C2][COM-C], [E5][COM-E]<br>[EXP](expansion.md) [C1][EXP-C1], [C3.1][EXP-C3], [C3.5][EXP-C3], [D3][EXP-D3]<br>[INT](integration.md) [F3.2][INT-F]<br>[MNT](maintenance.md) [F1][MNT-F], [G3][MNT-G]                       | A checked schematic round trip, measured power modes and a zero-copy result.                                                                                     |
| Q4      | **v0.17** | 22 Oct – 2 Dec      | [TCH](toolchain.md) [F1][TCH-F]<br>[SUP](support.md) [A5][SUP-A], [D1][SUP-D]<br>[COM](communication.md) [D1][COM-D], [E6][COM-E]<br>[EXP](expansion.md) [C2][EXP-C2]<br>[INT](integration.md) [C1][INT-C], [D1][INT-D]<br>[MNT](maintenance.md) [A3][MNT-A], [D1][MNT-D]                                                                       | Reproducible build records, coordinated suspend and an urgent channel that survives congestion.                                                                  |
| 2028 Q1 | **v0.18** | 3 Dec – 13 Jan 2028 | [SUP](support.md) [D2][SUP-D]<br>[EXP](expansion.md) [C3.2][EXP-C3], [C3.3][EXP-C3], [C3.4][EXP-C3]<br>[INT](integration.md) [E1][INT-E]                                                                                                                                                                                                        | Reference systems with recovery tests, and the 2028 roadmap.                                                                                                     |

MNT-E1 runs in every cycle.

**Unscheduled:** SUP-C2.2, C3.3 and C3.4 wait for chip data or a user. SUP-E1 waits for boards. SUP-F4, COM-F1, COM-G1, TCH-G1 and TCH-H1 wait for a
project that uses them. INT-F3.3 waits for a board that QNX supports. COM-E3.2 waits for the COM-E1 baseline. MNT-B4 waits for a prototype. MNT-C3 waits until tests take longer than the linters. TCH-J waits for the
test fixture that will use it first, and COM-C3 for a system with several peers on one bus. The rest of EXP-C4 waits for a cycle with room for it. COM-H is deferred beyond 2027.

### When a cycle runs late

Board runs for [new chips](support.md#support-levels) have no cycle, so a late board never moves a release.

The date is fixed and the contents are not. An unfinished item moves to the next cycle: change its tag and its row above together.
Release what is merged and passes its checks. Prefer reproducible builds, board evidence, reset recovery and usable configuration
tools over more targets.

### What depends on what

- TCH-A3 comes before TCH-A4, which SUP-F1, SUP-F3 and SUP-G1 need.
- MNT-B1 comes before INT-A1, and MNT-B2 before INT-A3.
- TCH-A1 comes before the Linux trees in TCH-I, and TCH-A2 before their boot configuration.
- Each TCH-I step comes before or with its Support row.
- SUP-A1 comes before COM-E2.2, and SUP-A2 before EXP-E1.
- COM-E4.2 fixes the layout for COM-E5 and COM-E6. COM-D1 uses the policies of COM-E6.
- SUP-C1.2 comes before INT-B1. SUP-B3 and INT-A3 come before INT-C1.
- INT-E1 needs EXP-B2 and EXP-D3.
- INT-F1 comes before INT-F2. INT-F3.1 needs a QNX license and comes before INT-F3.2.
- MNT-G1 comes before MNT-G2 and MNT-G3. INT-F2 can use it for a first RTIC run.
- TCH-J1 comes before the rest of TCH-J, and TCH-J4 before J6 and J8. TCH-J8 waits for a board run of J7. Memory links in TCH-J4 need COM-B1. CAN links in TCH-J4 need COM-C2.
- EXP-C4.2 comes before C4.3. Signing on i.MX 93 in EXP-C3.3 needs C4.3.
- COM-C1 needs a 3.3 V USB-UART adapter, a CAN transceiver and a CAN cable.

## Starting point

The [December 2026 board runs](archive/2026/board-runs.md) are closed. They give a cold-boot baseline on all three boards.
Use it to tell a driver failure from a transport failure.

## Reading older IDs

The [2026 archive](archive/2026/index.md) preserves implementations, decisions,
estimates and the [earlier ID map](archive/2026/index.md#old-id-map). Finished 2026 plans are in [Stale](../stale/index.md).
Existing code, runbooks and dated logs keep their original IDs.

| 2026 work                                 | Where to continue                                  |
| ----------------------------------------- | -------------------------------------------------- |
| SUP-D2.1, SUP-E1.1–6, COM-B1.7–8          | Done, see [board runs](archive/2026/board-runs.md) |
| Gaps in SUP-E1, SUP-D2.1 on i.MX 93       | [SUP-F](support.md), [EXP-C3](expansion.md)        |
| COM-A3                                    | [COM-C1](communication.md)                         |
| SUP-D4, SUP-F2, SUP-G1–2, SUP-H           | [TCH-A, B/C, D, H](toolchain.md)                   |
| SUP-E2, SUP-D3, BRD-A/B                   | [SUP-A, B, C–E](support.md)                        |
| COM-B2, COM-C1, COM-C3, deferred SUP-E1.7 | [COM-A/D, E, F/G, H](communication.md)             |
| EXP-A/B, EXP-D crypto, EXP-C inference    | [EXP-A/B, C, D](expansion.md)                      |
| SUP-R0, R5 and R6                         | [INT-A](integration.md)                            |
| CLN-A, F3 and G2                          | [MNT-A](maintenance.md)                            |

[COM-A]: communication.md#com-a-c-interoperability
[COM-B]: communication.md#com-b-mcu-shared-memory
[COM-C]: communication.md#com-c-wired-links
[COM-D]: communication.md#com-d-zenoh-bridge
[COM-E]: communication.md#com-e-advanced-ipc
[COM-I]: communication.md#com-i-one-mu1-orientation-on-imx-93
[EXP-A]: expansion.md#exp-a-trusted-execution
[EXP-B]: expansion.md#exp-b-hmi
[EXP-C1]: expansion.md#exp-c1-service-boundary
[EXP-C2]: expansion.md#exp-c2-tf-m-through-psa-crypto
[EXP-C3]: expansion.md#exp-c3-full-ele-support
[EXP-D1]: expansion.md#exp-d1-model-and-reference-result
[EXP-D2]: expansion.md#exp-d2-board-backends
[EXP-D3]: expansion.md#exp-d3-inference-over-ipc
[EXP-E]: expansion.md#exp-e-audio-example
[INT-A]: integration.md#int-a-warm-resets
[INT-B]: integration.md#int-b-multiple-controllers
[INT-C]: integration.md#int-c-coordinated-suspend-and-resume
[INT-D]: integration.md#int-d-observability
[INT-E]: integration.md#int-e-reference-systems
[INT-F]: integration.md#int-f-other-runtimes
[MNT-A]: maintenance.md#mnt-a-workspace-health
[MNT-B]: maintenance.md#mnt-b-hardware-automation
[MNT-C]: maintenance.md#mnt-c-continuous-integration
[MNT-D]: maintenance.md#mnt-d-releases
[MNT-F]: maintenance.md#mnt-f-benchmarks
[MNT-G]: maintenance.md#mnt-g-simulation
[SUP-A]: support.md#sup-a-new-drivers
[SUP-B]: support.md#sup-b-low-power
[SUP-C]: support.md#sup-c-in-family-additions
[SUP-D]: support.md#sup-d-cortex-r-and-ti-am64x
[SUP-F]: support.md#sup-f-remaining-driver-checks
[SUP-G]: support.md#sup-g-board-qualification
[TCH-A]: toolchain.md#tch-a-yocto-integration
[TCH-B]: toolchain.md#tch-b-interactive-configuration
[TCH-C]: toolchain.md#tch-c-resource-assignment
[TCH-D]: toolchain.md#tch-d-eda
[TCH-E]: toolchain.md#tch-e-developer-workflow
[TCH-F]: toolchain.md#tch-f-reproducible-builds
[TCH-I]: toolchain.md#tch-i-chip-support
