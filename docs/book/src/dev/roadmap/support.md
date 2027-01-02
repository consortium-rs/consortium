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

New chips and boards are best effort. Only the preparation has a cycle. Board runs happen when a board is available and never hold a release.

### Support levels

| Level     | What it takes                                                                                                                                                | Scheduled            |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------- |
| Prepared  | Verified package data, PAC, HAL, ownership and boot configuration. Examples and the board suites build, and host tests pass. Labelled "not run on hardware". | By cycle             |
| Started   | Boot, timing, interrupts, one peripheral and IPC pass on a real board with its own image.                                                                    | When a board is here |
| Qualified | Every applicable [SUP-G](#sup-g-board-qualification) item passes on that board.                                                                              | When a board is here |

- State the level for the exact part and board. Results from a related chip do not raise it.
- Keep the label until a run is in the [board log](../verification/log/index.md). The December runs found faults that the chip data did not show, such as CAN timing, eDMA channel spacing and a boot ROM that overwrites the resource table.
- Anyone with the board can run the suites. A complete log with the image, wiring and commit counts as evidence after review.
- A chip that regresses goes back to the level it still meets.

STM32MP257F-DK, FRDM-IMX93 and FRDM-IMX95 are Started. SUP-G takes them to Qualified and keeps its cycles, because the boards are on hand.

### Targets

Only chips with [full support](index.md#chip-support), or started towards it, belong here. i.MX 91 has no real-time core, so it gets partial support through [TCH-I](toolchain.md#tch-i-chip-support). Each row with a cycle has its toolchain half there too.
A row is done when its chip is Prepared. Record later board results in the [board changelog](../changelog/boards.md).

| ID       | Family and target                  | Prepared by | To prepare                                                                                                   | First board run                                                                     |
| -------- | ---------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------- |
| SUP-C1.1 | STM32MP2 · STM32MP235              | v0.13       | Build the STM32MP25 suites for MP235 with a matching image and firmware feature.                             | Use a second SD card on STM32MP257F-DK. Label the exact hardware tested.            |
| SUP-C1.2 | STM32MP2 · STM32MP257 Cortex-M0+   | v0.14       | Establish its memory, startup, interrupt and ownership model.                                                | Needed by INT-B1, so it runs in the same cycle on STM32MP257F-DK.                   |
| SUP-C1.3 | STM32MP2 · STM32MP215              | v0.13       | Verify package-specific routes and build the suites against its own PAC.                                     | Arrange an external debugger and serial header access.                              |
| SUP-C2.2 | MIMX9 without SM · i.MX 93W        | unscheduled | Verify differences from 93, including radio interface ownership for COM-G.                                   | Repeat the i.MX 93 suites.                                                          |
| SUP-C3.1 | MIMX9 with SM · i.MX 952           | v0.12       | Build the i.MX 95 suites for the existing 952 PAC and HAL. Use the System Manager configuration from TCH-A2. | Check live M7 grants, IRQSTEER delivery and the UID stages.                         |
| SUP-C3.2 | MIMX9 with SM · i.MX 937           | v0.12       | In the steps below.                                                                                          | Compare the deployed System Manager configuration before boot. No board is planned. |
| SUP-C3.3 | MIMX9 with SM · i.MX 94 Cortex-M7  | unscheduled | Add chip data, a PAC and a HAL. Verify the core map, clock sources and interrupt routing.                    | Check grants and boot.                                                              |
| SUP-C3.4 | MIMX9 with SM · i.MX 94 Cortex-M33 | unscheduled | Confirm an application core is available independently of SM.                                                | Verify its resources separately before INT-B.                                       |

i.MX 937 starts in the first cycle and takes three:

- [ ] **C3.2.1 PAC** _(v0.10)_ Started (2027-01-02), best effort. To finish: check the interrupt map against the reference manual once NXP publishes it.
- [ ] **C3.2.2 HAL** _(v0.11)_ Add the chip to the i.MX 9 HAL with its clocks and DMA requests.
- [ ] **C3.2.3 Suites** _(v0.12)_ Build the i.MX 95 suites for it with SUP-C3.1, then label it Prepared.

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
individual features. A board is [Qualified](#support-levels) when each applicable item
below passes on it. The cycles are for STM32MP25, i.MX 93 and i.MX 95. Record each
board separately.

- [ ] **G1 Boot** _(v0.12)_ Boot the complete TCH-A outputs and pass the applicable runtime checks.
- [ ] **G2 Memory and restart** _(v0.12)_ Measure the INT-A memory and restart matrix.
- [ ] **G3 Transports** _(v0.14)_ Pass graded shared-memory, UART and FDCAN runs with the required peers.
- [ ] **G4 Trusted execution and display** _(v0.14)_ Run EXP-A2 with OP-TEE and EXP-B2 on a physical display.

Keep the [board log](../verification/log/index.md) and [platform gaps](../verification/index.md#platform-gaps)
current. A result applies only to the tested part, image and fixture.
