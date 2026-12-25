# Boards (`BRD`)

**Gate still open.** The [platform runs](../verification/log/dec-21-platform-runs.md)
verified individual features on three boards. Official support requires
all of the following on STM32MP25, i.MX 93 and i.MX 95.

- [ ] Boot the complete generated trees and finish [SUP-D](support.md#sup-d-cross-cutting-runtime-and-complete-generated-trees).
- [ ] Measure the [SUP-R survival matrix](../verification/sup-r-rerun-plan.md).
- [ ] Pass graded shared-memory, UART and FDCAN transport runs.
- [ ] Run [EXP-A2 and EXP-B2](expansion.md) with OP-TEE and a physical display.

## Candidate boards

Check each candidate against its reference manual before planning; these notes are from
memory.

- [ ] **`BRD-A` NXP:** `BRD-A1` i.MX 94, `BRD-A2` i.MX 93W (integrated radios; ties to
      `COM-C3`), `BRD-A3` i.MX 937. These reuse the i.MX 9 parsers, so the cost is chip dumps,
      signal data and a board run.
- [ ] **`BRD-B` new vendors:** `BRD-B1` TI (for example AM62x), `BRD-B2` Renesas (RZ/G, RZ/V).
      A new vendor needs a parser in `scripts/pac`, a signal database, a PAC and a chip HAL.
      Their ecosystems are RPMsg-based, so `COM-B1` comes first.
