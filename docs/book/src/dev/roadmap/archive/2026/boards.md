# Boards (`BRD`)

> **2026 archive · 26 December.** Status and IDs below belong to the original plan.
> See the [2027 roadmap](../../index.md) for current priorities and the
> [board checklist](../../board-runs.md) for outstanding evidence.

**Gate still open.** The [platform runs](../../../verification/log/dec-21-platform-runs.md)
verified individual features on three boards. Official support requires
all of the following on STM32MP25, i.MX 93 and i.MX 95.

- [ ] Boot the complete generated trees and finish [SUP-D](support.md#sup-d-cross-cutting-runtime-and-complete-generated-trees).
- [ ] Measure the [SUP-R survival matrix](../../../verification/sup-r-rerun-plan.md).
- [ ] Pass graded shared-memory, UART and FDCAN transport runs.
- [ ] Run [EXP-A2 and EXP-B2](expansion.md) with OP-TEE and a physical display.

## BRD-A Hardware evaluation

Evaluate each part in order. Record the board, boot image, manifest and
observed results in the [engineering logs](../../../verification/log/index.md).
A passing run on a related part does not close another part's evaluation.

- [ ] **BRD-A1 · STM32MP235** — Boot an MP235 image from a second SD card on the STM32MP257F-DK. The [firmware feature selection](../../../verification/index.md#platform-gaps) must match the image.
- [ ] **BRD-A2 · i.MX 952** — Await an evaluation board. Verify the M7 grants on the running System Manager, including an IRQSTEER-routed interrupt.
- [ ] **BRD-A3 · STM32MP215** — Arrange an external debugger and a serial connection to the board headers.
- [ ] **BRD-A4 · i.MX 937** — Check the chip map and pin data against the reference manual before bring-up.
- [ ] **BRD-A5 · i.MX 93W** — Include the radio interfaces relevant to [COM-C3](communication.md#com-c-prospective).
- [ ] **BRD-A6 · i.MX 94** — Verify the chip map, signal data and controller-core bring-up.

## BRD-B New vendors

- [ ] **`BRD-B` new vendors:** `BRD-B1` TI (for example AM62x), `BRD-B2` Renesas (RZ/G, RZ/V).
      A new vendor needs a parser in `scripts/pac`, a signal database, a PAC and a chip HAL.
      Their ecosystems are RPMsg-based, so `COM-B1` comes first.
