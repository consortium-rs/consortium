# Support (SUP)

## SUP-A New drivers

Use the [peripheral inventory](../support/hal/sup-e2-peripherals.md) to check
ownership before exposing a block. For each driver verify chip data, PAC, HAL,
generated claims and error handling, then record a hardware result per target.
The [2026 driver checks](board-runs.md#driver-checks--sup-e1) are done. [SUP-F](#sup-f-remaining-driver-checks) lists what they left out.

| ID     | Target                  | First hardware result                                                               |
| ------ | ----------------------- | ----------------------------------------------------------------------------------- |
| SUP-A1 | STM32MP2 CRC            | Compare known vectors across widths and reset between messages. Needed by COM-E2.2. |
| SUP-A2 | STM32MP2 and i.MX 9 SAI | Verify clock rates, slot alignment and sustained DMA audio with overrun recovery.   |
| SUP-A3 | STM32MP2 OCTOSPI        | Read a known flash pattern and verify safe transitions between supported modes.     |
| SUP-A4 | i.MX 9 FlexSPI          | Check flash reads, cache visibility and ownership against the boot device.          |
| SUP-A5 | i.MX 9 FlexIO           | Demonstrate one timed peripheral function and measure signal timing under load.     |

Full ELE services belong to [EXP-C3](expansion.md#exp-c3-full-ele-support).
Cross-core locking is [deferred](communication.md#com-h-cross-core-mutual-exclusion).

## SUP-B Low power

- [ ] **B1** Track active clock and power claims. Reject stop modes that would break active transfers or the time source.
- [ ] **B2** Integrate executor idle, wake interrupts and RTC wake where needed. Verify monotonic time and retained state after wake.
- [ ] **B3** Measure current, wake latency and missed events against an awake baseline. Publish supported modes by board for INT-C.

## SUP-C In-family additions

Order physical work by board access. Start with MP235 and the existing 952
implementation when hardware is available. Each controller needs verified package
data, ownership, boot, timing, interrupts, one peripheral and IPC on its own image.

| ID       | Family and target                  | Bring-up or qualification                                                                                               |
| -------- | ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| SUP-C1.1 | STM32MP2 · STM32MP235              | Use a second SD card on STM32MP257F-DK with matching MP235 image and firmware feature. Label the exact hardware tested. |
| SUP-C1.2 | STM32MP2 · STM32MP257 Cortex-M0+   | Establish its memory, startup, interrupt and ownership model before pairing with M33 in INT-B.                          |
| SUP-C1.3 | STM32MP2 · STM32MP215              | Arrange an external debugger and serial header access. Verify package-specific routes.                                  |
| SUP-C2.1 | MIMX9 without SM · i.MX 91         | Chip database, platform generation, UI, EDA and applicable Linux Expansion only. No M-core drivers.                     |
| SUP-C2.2 | MIMX9 without SM · i.MX 93W        | Verify differences from 93, including radio interface ownership for COM-G.                                              |
| SUP-C3.1 | MIMX9 with SM · i.MX 952           | Qualify the existing PAC and HAL on a 952 board. Check live M7 grants, IRQSTEER delivery and the UID stages.            |
| SUP-C3.2 | MIMX9 with SM · i.MX 937           | Audit chip and pin data against the manual and deployed System Manager before boot.                                     |
| SUP-C3.3 | MIMX9 with SM · i.MX 94 Cortex-M7  | Verify the core map, grants, clock sources, interrupt routing and boot.                                                 |
| SUP-C3.4 | MIMX9 with SM · i.MX 94 Cortex-M33 | Confirm an application core is available independently of SM. Verify its resources separately before INT-B.             |

## SUP-D Cortex-R and TI AM64x

- [ ] Prototype one AM64x Cortex-R5F endpoint. Review architecture-neutral interrupt lines with MNT-A. Establish startup, cache and memory attributes, timer, interrupt controller and platform management.
- [ ] Generate one board configuration and demonstrate a Linux RPMsg round trip and restart. Document differences from Cortex-M before extending the HAL.

## SUP-E Further vendors

- [ ] Evaluate further TI parts such as AM62x and Renesas RZ/G or RZ/V against board access, BSP support and RPMsg interoperability. Budget a parser, signal database, PAC, HAL and a reproducible boot per selected family.

## SUP-F Remaining driver checks

The `2026/SUP-E1` drivers each passed on at least one board. These runs cover the other boards and modes.
Pins come from the [board pin reference](../verification/board-pins.md).

- [ ] **F1 STM32MP25 DMA scatter** Rebuild OP-TEE with the LPDMA and LPSRAM3 grants, then run the staged E14 suite on HPDMA3 and LPDMA. No jumpers.
- [ ] **F2 i.MX 93 SPI and I²C** Write the suite for P11: LPSPI3 with 19–21, then LPI2C4 to LPI2C5 with 3–27 and 5–28. Check pull-ups and Linux ownership first.
- [ ] **F3 i.MX 95 drivers** Check the M7's System Manager grants and the header selectors, then port the UART, SPI, I²C and timer suites to J19. Internal CAN loopback and DMA scatter need no pins.
- [ ] **F4 Untested modes** RS-485, SPI target mode, hardware chip select, 32-bit SPI frames and I²S. Add one when a user or a fixture needs it.

## Board qualification

The [December runs](../verification/log/dec-21-platform-runs.md) establish
individual features. For official support on STM32MP25, i.MX 93 and i.MX 95,
record each of the following separately for each board.

- [ ] Boot the complete TCH-A outputs and pass the applicable runtime checks.
- [ ] Measure the INT-A memory and restart matrix.
- [ ] Pass graded shared-memory, UART and FDCAN runs with the required peers.
- [ ] Run EXP-A2 with OP-TEE and EXP-B2 on a physical display.

Keep the [board log](../verification/log/index.md) and [platform gaps](../verification/index.md#platform-gaps)
current. A result applies only to the tested part, image and fixture.
