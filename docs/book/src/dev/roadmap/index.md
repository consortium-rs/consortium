# 2027 roadmap

## Start here · Board runs

The [December 2026 board runs](board-runs.md) are closed (2026-12-30), so 2027 starts
with none of them open. They give a cold-boot baseline on all three boards. Use it to
tell a driver failure from a transport failure, then repeat the same workloads after
warm resets in [INT-A](integration.md#int-a-warm-resets).

What did not run has a 2027 item, and none of it blocks other work: wired links in
[COM-C1](communication.md#com-c-wired-links), driver gaps in
[SUP-F](support.md#sup-f-remaining-driver-checks), and the i.MX 93 UID in
[EXP-C3](expansion.md#imx-93).

## Six tracks

| Track                                   | First outcome to demonstrate                                                                     |
| --------------------------------------- | ------------------------------------------------------------------------------------------------ |
| [TCH · Toolchain](toolchain.md)         | Boot a complete generated configuration and edit the same manifest from the CLI and UI.          |
| [SUP · Support](support.md)             | Qualify drivers and boards with reproducible ownership, interrupt and power checks.              |
| [COM · Communication](communication.md) | Exchange typed messages with C, then reuse transports on standalone MCUs.                        |
| [EXP · Expansion](expansion.md)         | Exercise trusted services and displays on hardware, then qualify crypto providers and inference. |
| [INT · Integration](integration.md)     | Restart either side independently and recover a working system.                                  |
| [MNT · Maintenance](maintenance.md)     | Make board results reproducible and detect regressions before release.                           |

Integration covers behavior across composition roots. Board support belongs to
Support. The track that needs a kernel change owns its verification.

## Working order

These are review points. A missing prerequisite defers the dependent run
until the next available slot. Prioritize reproducible builds, board evidence, reset
recovery and usable configuration tools over adding more targets.

| Review | Priorities                                                   | Evidence to review                                                                                                  |
| ------ | ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| Q1     | MNT-B, TCH-A, INT-A, COM-A, EXP-A and the first SUP-A driver | Repeatable cold starts, generated boot inputs, a reset matrix, a C peer and an OP-TEE CI run.                       |
| Q2     | TCH-B/C/E, SUP-A/C, EXP-B                                    | Guided edits that survive a rebuild, driver traces, MP235 and available MP215 or 952 runs, physical display output. |
| Q3     | TCH-D, COM-B/C/D, SUP-B/C, INT-B, EXP-D                      | A checked KiCad design, MCU peers, measured wakeups, second-core bring-up and an inference profile.                 |
| Q4     | TCH-F, INT-C/D/E, EXP-C, SUP-D, MNT-D/F                      | Reproducible release inputs, a recovery demo, provider qualification by target and an AM64x feasibility result.     |

Keep MNT-A/C/E running throughout the year. Schedule migrations, reference
circuits, zero-copy, new links and further vendors only when a concrete project
can exercise them. Full provider coverage and new silicon depend on SDK and
board availability. Deferred synchronization has no 2027 delivery date.

## Reading older IDs

The [2026 archive](archive/2026/index.md) preserves implementations, decisions,
estimates and the [earlier ID map](archive/2026/index.md#old-id-map). The
[changelog](../changelog/index.md) records deliveries. Existing code, runbooks
and dated plans use their original IDs. Qualify ambiguous references with the
year, for example `2026/COM-A3`. New work on these six pages uses 2027 IDs.

| 2026 work                                 | Where to continue                           |
| ----------------------------------------- | ------------------------------------------- |
| SUP-D2.1, SUP-E1.1–6, COM-B1.7–8          | Done, see [board runs](board-runs.md)       |
| Gaps in SUP-E1, SUP-D2.1 on i.MX 93       | [SUP-F](support.md), [EXP-C3](expansion.md) |
| COM-A3                                    | [COM-C1](communication.md)                  |
| SUP-D4, SUP-F2, SUP-G1–2, SUP-H           | [TCH-A, B/C, D, H](toolchain.md)            |
| SUP-E2, SUP-D3, BRD-A/B                   | [SUP-A, B, C–E](support.md)                 |
| COM-B2, COM-C1, COM-C3, deferred SUP-E1.7 | [COM-A/D, E, F/G, H](communication.md)      |
| EXP-A/B, EXP-D crypto, EXP-C inference    | [EXP-A/B, C, D](expansion.md)               |
| SUP-R0, R5 and R6                         | [INT-A](integration.md)                     |
| CLN-A, F3 and G2                          | [MNT-A](maintenance.md)                     |
