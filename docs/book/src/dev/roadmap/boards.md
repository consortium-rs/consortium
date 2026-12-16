# Boards (`BRD`)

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
