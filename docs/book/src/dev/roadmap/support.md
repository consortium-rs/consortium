# Support (SUP)

## SUP-A New drivers

The [plan](../support/hal/sup-a-new-drivers.md) covers ownership, rules and evidence. For each driver verify chip data, PAC, HAL,
generated claims and error handling, then record a hardware result per target.

| ID     | Target                  | Cycle | First hardware result                                                               |
| ------ | ----------------------- | ----- | ----------------------------------------------------------------------------------- |
| SUP-A1 | STM32MP2 CRC            | v0.10 | Compare known vectors across widths and reset between messages. Needed by COM-E2.2. |
| SUP-A2 | STM32MP2 and i.MX 9 SAI | v0.13 | Verify clock rates, slot alignment and sustained DMA audio with overrun recovery.   |
| SUP-A3 | STM32MP2 OCTOSPI        | v0.15 | Read a known flash pattern and verify safe transitions between supported modes.     |
| SUP-A4 | i.MX 9 FlexSPI          | v0.16 | Check flash reads, cache visibility and ownership against the boot device.          |
| SUP-A5 | i.MX 9 FlexIO           | v0.17 | Demonstrate one timed peripheral function and measure signal timing under load.     |

Full ELE services belong to [EXP-C3](expansion.md#exp-c3-full-ele-support).
Cross-core locking is [deferred](communication.md#com-h-cross-core-mutual-exclusion).

## SUP-B Low power

- [ ] **B1 Claims** _(v0.14)_ Track active clock and power claims. Reject stop modes that would break active transfers or the time source.
- [ ] **B2 Idle and wake** _(v0.15)_ Integrate executor idle, wake interrupts and RTC wake where needed. Verify monotonic time and retained state after wake.
- [ ] **B3 Measurements** _(v0.16)_ Measure current, wake latency and missed events against an awake baseline. Publish supported modes by board for INT-C.

## SUP-C In-family additions

Order physical work by board access. An unscheduled row starts when its board arrives. A scheduled one moves if the board is late. Each controller needs verified package
data, ownership, boot, timing, interrupts, one peripheral and IPC on its own image.

| ID       | Family and target                  | Cycle       | Bring-up or qualification                                                                                               |
| -------- | ---------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------------------------- |
| SUP-C1.1 | STM32MP2 · STM32MP235              | v0.13       | Use a second SD card on STM32MP257F-DK with matching MP235 image and firmware feature. Label the exact hardware tested. |
| SUP-C1.2 | STM32MP2 · STM32MP257 Cortex-M0+   | v0.14       | Establish its memory, startup, interrupt and ownership model before pairing with M33 in INT-B.                          |
| SUP-C1.3 | STM32MP2 · STM32MP215              | unscheduled | Arrange an external debugger and serial header access. Verify package-specific routes.                                  |
| SUP-C2.1 | MIMX9 without SM · i.MX 91         | unscheduled | Chip database, platform generation, UI, EDA and applicable Linux Expansion only. No M-core drivers.                     |
| SUP-C2.2 | MIMX9 without SM · i.MX 93W        | unscheduled | Verify differences from 93, including radio interface ownership for COM-G.                                              |
| SUP-C3.1 | MIMX9 with SM · i.MX 952           | v0.14       | Qualify the existing PAC and HAL on a 952 board. Check live M7 grants, IRQSTEER delivery and the UID stages.            |
| SUP-C3.2 | MIMX9 with SM · i.MX 937           | unscheduled | Audit chip and pin data against the manual and deployed System Manager before boot.                                     |
| SUP-C3.3 | MIMX9 with SM · i.MX 94 Cortex-M7  | unscheduled | Verify the core map, grants, clock sources, interrupt routing and boot.                                                 |
| SUP-C3.4 | MIMX9 with SM · i.MX 94 Cortex-M33 | unscheduled | Confirm an application core is available independently of SM. Verify its resources separately before INT-B.             |

## SUP-D Cortex-R and TI AM64x

- [ ] **D1 Cortex-R5F endpoint** _(v0.17)_ Prototype one AM64x Cortex-R5F endpoint. Review architecture-neutral interrupt lines with MNT-A. Establish startup, cache and memory attributes, timer, interrupt controller and platform management.
- [ ] **D2 RPMsg on AM64x** _(v0.18)_ Generate one board configuration and demonstrate a Linux RPMsg round trip and restart. Document differences from Cortex-M before extending the HAL.

## SUP-E Further vendors

- [ ] **E1 Vendor evaluation** _(unscheduled)_ Evaluate further TI parts such as AM62x and Renesas RZ/G or RZ/V against board access, BSP support and RPMsg interoperability. Budget a parser, signal database, PAC, HAL and a reproducible boot per selected family.

## SUP-F Remaining driver checks

The `2026/SUP-E1` drivers each passed on at least one board. These runs cover the other boards and modes.
Pins come from the [board pin reference](../verification/board-pins.md).

F1 and F3 need a rebuilt boot image, so they run with [TCH-A4](toolchain.md#tch-a-yocto-integration). F2, F4 and F5 do not.

- [ ] **F1 STM32MP25 DMA scatter** _(v0.12)_ Build OP-TEE with the LPDMA and LPSRAM3 grants, then run the E14 suite on HPDMA3 and LPDMA. No jumpers.
- [ ] **F2 i.MX 93 SPI and I²C** _(v0.10)_ Write the suite for P11: LPSPI3 with 19–21, then LPI2C4 to LPI2C5 with 3–27 and 5–28. The bench tree disables LPSPI3 in Linux and holds `SPI3_SW_EN` (`pcal6408` line 0) low, or the radio module drives pin 21. The board has no pull-ups on the I²C pins, so add one per line to 3.3 V.
- [ ] **F3 i.MX 95 SPI, I²C and timer** _(v0.12)_ Grant LPSPI3, LPI2C4, LPI2C5, TPM4 and their pads to the M7, then port the suites to J19. Check the header selectors and the on-board I2C4 devices first.
- [ ] **F4 Untested modes** _(unscheduled)_ RS-485, SPI target mode, hardware chip select, 32-bit SPI frames and I²S. Add one when a user or a fixture needs it.
- [ ] **F5 i.MX 95 UART, CAN and DMA** _(v0.13)_ Port the UART suite and the internal CAN loopback. `mx95frdmrpmsg` already gives the M7 LPUART3 and CAN1. Check whether its eDMA channels are enough for DMA scatter. If not, scatter joins F3.

## SUP-G Board qualification

The [December runs](../verification/log/dec-21-platform-runs.md) establish
individual features. For official support on STM32MP25, i.MX 93 and i.MX 95,
record each of the following separately for each board.

- [ ] **G1 Boot** _(v0.12)_ Boot the complete TCH-A outputs and pass the applicable runtime checks.
- [ ] **G2 Memory and restart** _(v0.12)_ Measure the INT-A memory and restart matrix.
- [ ] **G3 Transports** _(v0.14)_ Pass graded shared-memory, UART and FDCAN runs with the required peers.
- [ ] **G4 Trusted execution and display** _(v0.14)_ Run EXP-A2 with OP-TEE and EXP-B2 on a physical display.

Keep the [board log](../verification/log/index.md) and [platform gaps](../verification/index.md#platform-gaps)
current. A result applies only to the tested part, image and fixture.
