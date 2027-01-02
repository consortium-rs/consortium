# SUP-A New drivers

_Tracked in the [roadmap](../../roadmap/support.md#sup-a-new-drivers). Continues `2026/SUP-E2`. The item numbers there map as follows._

| ID  | Family           | Driver  | 2026 ID     |
| --- | ---------------- | ------- | ----------- |
| A1  | STM32MP2         | CRC     | E2.1        |
| A2  | STM32MP2, i.MX 9 | SAI     | E2.7, E2.11 |
| A3  | STM32MP2         | OCTOSPI | E2.8        |
| A4  | i.MX 9           | FlexSPI | E2.12       |
| A5  | i.MX 9           | FlexIO  | E2.13       |

Blocks not listed get no driver.

## Rules for every item

These hold for every new driver.

1. **Both HALs, one shape.** A feature lands in `consortium-hal-stm32mp2` and
   `consortium-hal-imx9` together when both blocks have it. The two may differ in
   names the hardware forces, never in the shape of the API. A feature one block lacks
   (STM32 I2S, FlexCAN's RX FIFO) is a type or method in that HAL only.
2. **Additive configuration.** New `Config` fields default to today's behavior, so
   every existing constructor call keeps compiling and means what it meant. Each new
   public enum or config type derives `defmt::Format` behind `defmt`, as `2026/SUP-D2`
   requires.
3. **The driver modes stay.** Async paths exist only on `Async`; a feature that
   needs an interrupt or DMA binding takes it in the constructor, as `2026/SUP-A4` does. No
   driver regains a public `on_interrupt`.
4. **DMA by trait, not by number.** A DMA path takes `&mut DmaChannel<'_, D, Async>`
   with `D: TxDma<T>` (or `RxDma<T>`), from the generated `dma_trait_impl!` rows.
   Signals that the generator's `DmaTable` skips today are mapped as part of the item
   that needs them, with `just pac-test` checking the new impls.
5. **The manifest changes only for what it owns.** Users build drivers themselves, so
   word sizes, parity or filter tables are code, not manifest. The manifest changes
   only for pins (new `pin.<signal>` keys go through the existing resolver unchanged),
   DMA channel ownership, and the RIF/System Manager grants those imply.
6. **Register writes are checked against a source,** named in the commit and in the
   item's changelog entry: RM0457 (STM32MP25/23), RM0506 (MP21), the i.MX 93/95/952
   reference manuals, Embassy's driver for the same IP where one exists, and Linux's
   driver for the same block.
7. **Evidence before hardware.** Each item adds fake-register or register-image host
   tests for the new register sequences and trybuild cases for new type-level rules.
   Each item also adds a firmware check to the board runs, named `HWCHK-SUP-A<n>`. An item
   is `Done` only after the check passes on at least one family's board. If it passes
   on one family only, the other family's run becomes a follow-up row.

## Who may program a block

Require an exclusive grant for the instance and check its pins, interrupts
and DMA resources against Linux, boot firmware and Secure services.
Use the existing manifest ownership checks (`CFG0706`, `CFG0708`).
[EXP-C](../../roadmap/expansion.md#exp-c-key-services-hsm) calls platform crypto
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

- **A1 CRC (exclusive).** Support configurable polynomial, width, initial
  value and reflection with byte, word and DMA input. Account for the MP21
  register layout (`crc_stm32mp21.yaml`). CRC has no peripheral interrupt.
- **A2 SAI (exclusive).** Audio serial blocks A and B, in I2S, TDM and PCM modes, with
  circular DMA writers and readers. Share the shape with the i.MX SAI driver, so
  audio code moves between families.
- **A3 OCTOSPI (exclusive).** Indirect and memory-mapped modes for an external flash
  that the coprocessor owns; memory-mapped execute-in-place is out of scope. OCTOSPIM
  (the I/O manager) is shared with Linux's flash driver, so this needs a board that
  leaves an instance to the M33.

## i.MX 9

- **A2 SAI (exclusive).** The same API as on STM32MP2, over the i.MX SAI with eDMA. Granted
  by TRDC on i.MX 93 and by the System Manager on i.MX 95/952, and both renderers
  already emit grants for `[peripheral.*]` owners.
- **A4 FlexSPI (exclusive).** The PAC block exists. It needs IP-command (indirect)
  transfers to an external NOR, the LUT programmed from a small sequence builder, and
  AHB-read mapping. The ROM and Linux normally own FlexSPI1, so this needs a board
  configuration that leaves an instance to the M-core.
- **A5 FlexIO (exclusive).** The PAC block exists. It needs a timer-and-shifter
  allocator, then the UART, SPI and PWM emulations Embassy and MCUX ship. It is the one
  item here that adds peripherals rather than reaching existing ones, so it is useful
  when a board runs out of LPUARTs.

## Evidence

- Each block's PAC change: `just pac-verify` and `just pac-test`.
- Each driver: register-image tests in the chip HAL, trybuild for a wrong DMA channel
  or binding, a `consortium-cfg` snapshot or diag case for its grant, and a
  `HWCHK-SUP-A<n>` board run.
- Compare CRC results against a host reference for each input mode and test denied grants.
- Exercise SAI loopback on both families
  and FlexIO UART at 115 200 baud against a real LPUART. Compare indirect and
  mapped reads of a known flash image for OCTOSPI and FlexSPI.

## Estimates

| Item                  | Estimate  |
| --------------------- | --------- |
| A1 CRC                | 2–3 days  |
| A2 SAI, both families | 8–10 days |
| A3 OCTOSPI            | 5–7 days  |
| A4 FlexSPI            | 5–7 days  |
| A5 FlexIO             | 6–8 days  |

Each estimate excludes its board run.
