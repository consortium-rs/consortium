# SUP-E2: Missing Peripherals

Planned under [SUP-A](../../roadmap/support.md#sup-a-new-drivers). The scope is
limited to the following drivers. Retained items keep their original IDs.

| Family   | Drivers              |
| -------- | -------------------- |
| STM32MP2 | CRC, SAI, OCTOSPI    |
| i.MX 9   | SAI, FlexSPI, FlexIO |

Follow the [SUP-E1 rules](sup-e1-driver-parity.md#rules-for-every-item) for
typed DMA, API parity, checked sources and board verification.

## Who may program a block

Require an exclusive grant for the instance and check its pins, interrupts
and DMA resources against Linux, boot firmware and Secure services.
Use the existing manifest ownership checks (`CFG0706`, `CFG0708`).
[EXP-C](../../roadmap/expansion.md#exp-c-crypto-cry) calls platform crypto
services independently of these drivers.

## The pipeline for one block

Apply the missing steps for each instance. Reuse existing PAC modules.

1. **PAC module.** The register IR already exists for every block below
   (`consortium-data/database/peri/{stm32mp,imx9}/`). Add the row to `gen_blocks.py`'s
   `BLOCKS` (STM32MP2) or the i.MX block list, with patches under
   `scripts/pac/patches/ir/` headed with their reason. A per-die layout (MP21, i.MX 952)
   gets its own module under the shared name, as `rcc_stm32mp21` does. `just pac-verify`
   must stay clean, and `pac-test` must pick up any new per-die file.
2. **Singletons and lines.** `gen_peripherals.py` gets a `Binding("crate::<mod>::impl_<mod>", (...))`
   and a signal table entry for each interrupt the block raises. An unattributed line
   fails the run, which is the check that the `Lines` struct is complete.
3. **DMA rows.** Add the block's requests to each family's `DmaTable`, as traits the
   driver module declares with `dma_trait!`.
4. **Driver.** A module in the chip HAL with `Instance`, `Lines` (`lines!`), `State`,
   blocking and `Async` constructors, a typed `InterruptHandler<T>`, `Drop` that
   disables the block and its line, and the claim (`claim::enable::<T>()`, kept as a
   field).
5. **Manifest and generated code.** Include the RIF entry or System
   Manager resource name (`consortium_data::sm`) so the platform snippets grant it, the
   handler in the generated `Irqs`, and a melt-pot or `tests/configs` manifest that
   declares it.

## STM32MP2

- **E2.1 CRC (exclusive).** Support configurable polynomial, width, initial
  value and reflection with byte, word and DMA input. Account for the MP21
  register layout (`crc_stm32mp21.yaml`). CRC has no peripheral interrupt.
- **E2.7 SAI (exclusive).** Audio serial blocks A and B, in I2S, TDM and PCM modes, with
  circular DMA writers and readers. Share the shape with the i.MX SAI driver (E2.11), so
  audio code moves between families.
- **E2.8 OCTOSPI (exclusive).** Indirect and memory-mapped modes for an external flash
  that the coprocessor owns; memory-mapped execute-in-place is out of scope. OCTOSPIM
  (the I/O manager) is shared with Linux's flash driver, so this needs a board that
  leaves an instance to the M33.

## i.MX 9

- **E2.11 SAI (exclusive).** The same API as E2.7, over the i.MX SAI with eDMA. Granted
  by TRDC on i.MX 93 and by the System Manager on i.MX 95/952, and both renderers
  already emit grants for `[peripheral.*]` owners.
- **E2.12 FlexSPI (exclusive).** The PAC block exists. It needs IP-command (indirect)
  transfers to an external NOR, the LUT programmed from a small sequence builder, and
  AHB-read mapping. The ROM and Linux normally own FlexSPI1, so this needs a board
  configuration that leaves an instance to the M-core.
- **E2.13 FlexIO (exclusive).** The PAC block exists. It needs a timer-and-shifter
  allocator, then the UART, SPI and PWM emulations Embassy and MCUX ship. It is the one
  item here that adds peripherals rather than reaching existing ones, so it is useful
  when a board runs out of LPUARTs.

## Evidence

- Each block's PAC change: `just pac-verify` and `just pac-test`.
- Each driver: register-image tests in the chip HAL, trybuild for a wrong DMA channel
  or binding, a `consortium-cfg` snapshot or diag case for its grant, and a
  `HWCHK-E2.n` board run.
- Compare CRC results against a host reference for each input mode and test denied grants.
- Exercise SAI loopback on both families
  and FlexIO UART at 115 200 baud against a real LPUART. Compare indirect and
  mapped reads of a known flash image for OCTOSPI and FlexSPI.

## Estimates

| Item             | Estimate  |
| ---------------- | --------- |
| E2.1 CRC         | 2–3 days  |
| E2.7 / E2.11 SAI | 8–10 days |
| E2.8 OCTOSPI     | 5–7 days  |
| E2.12 FlexSPI    | 5–7 days  |
| E2.13 FlexIO     | 6–8 days  |

Each estimate excludes its board run. Items not listed get no driver.
