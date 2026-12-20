# SUP-E2: Missing Peripherals

**Status:** planned (2026-12-20). Not started. Roadmap item:
[`SUP-E2`](../../roadmap/support.md#sup-e-hal-breadth). The inventory is the
[gap analysis](embassy-gap.md#missing-peripherals-sup-e2).

`SUP-E2` adds register blocks and drivers that neither chip HAL has. Like `SUP-E1`, it
is by demand. This page sets the pipeline every new block goes through, sorts the
missing blocks by who may program them, and plans the drivers worth writing. The rules
of [`SUP-E1`](sup-e1-driver-parity.md#rules-for-every-item) (both HALs where the
hardware allows, additive config, typed DMA, checked sources, a `HWCHK` run before
`Done`) apply here too.

## Who may program a block

Most of what Embassy drives on an STM32 MCU is, on a heterogeneous SoC, owned by Linux
or the secure world. A coprocessor that programs those blocks fights the A-core. So the
first question for each block is ownership, and the answer decides what kind of
support it gets:

| Kind          | Meaning                                                                                                                  | Blocks                                                                                               |
| ------------- | ------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| **Exclusive** | Grantable to one core through RIF or the System Manager / TRDC; the coprocessor owns it outright, as it owns a UART      | STM32MP2: CRC, RNG, HASH, SAI, SDMMC, OCTOSPI, MDF/ADF, SPDIFRX, WWDG. i.MX: SAI, FlexSPI, FlexIO    |
| **Shared**    | One register block serving every core, with per-core or per-field ownership; the coprocessor touches only its own fields | STM32MP2: PWR (per-core low-power and wakeup bits), SYSCFG, IPCC, EXTI                               |
| **Secure**    | Owned by OP-TEE or the boot firmware; the coprocessor reads status at most                                               | STM32MP2: RTC and TAMP (secure in the reference OP-TEE configuration), PKA, VREFBUF, DTS. i.MX: TRDC |

`consortium-cfg` already rejects a `[peripheral.*]` owner it cannot grant (`CFG0706`,
`CFG0708`). An **exclusive** block needs nothing new there. A **shared** block is never
a `[peripheral.*]` entry: its fields are claimed by the feature that needs them, as
`ExtiLine` claims an EXTI line (`SUP-D1`). A **secure** block gets no driver, only
read-only helpers where a coprocessor has a use for the value.

IPCC and EXTI are already covered: IPCC is the core doorbell
(`consortium_core::bell::ipcc`), and the EXTI PAC block and driver landed in `SUP-D1`.

## The pipeline for one block

Every new block takes the same five steps, in this order. Each is a separate commit,
so a block's PAC can land long before its driver.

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
5. **Manifest and generated code.** For an exclusive block: the RIF entry or System
   Manager resource name (`consortium_data::sm`) so the platform snippets grant it, the
   handler in the generated `Irqs`, and a melt-pot or `tests/configs` manifest that
   declares it. For a shared block: the claim key and its check.

## STM32MP2

In rough priority for a coprocessor.

- **E2.1 CRC (exclusive).** This is the smallest useful driver: the polynomial, size,
  init value and reflection, fed by bytes, words or DMA. It is first because it
  exercises the whole pipeline on a block with no interrupt. MP21 has its own layout
  (`crc_stm32mp21.yaml`).
- **E2.2 RNG (exclusive).** Implements `rand_core::{RngCore, CryptoRng}` and an async
  `fill_bytes` over the data-ready interrupt, with seed and clock error recovery as
  RM0457 describes. OP-TEE normally owns RNG1, so this targets a second instance or a
  board whose RIF gives it to the M33. Without the grant, constructing it is
  `ConfigError::NotGranted`.
- **E2.3 PWR (shared).** Only the coprocessor's own fields: its low-power mode
  (`CPU2CR`), and wakeup pin enables where the manifest gives the pin to this core. It
  waits for `SUP-D3` (low power), since nothing calls it until then.
- **E2.4 SYSCFG (shared).** No driver yet: no planned item needs one of its fields
  from the coprocessor. (STM32MP2 keeps I2C Fast-mode Plus in the I2C block's own
  `CR1.FMP`, unlike earlier STM32 families.) The PAC module lands with the first field
  that does, claimed per field.
- **E2.5 WWDG (exclusive).** The window watchdog beside the existing IWDG driver, with
  the early-wakeup interrupt as an async `wait_early_warning`.
- **E2.6 HASH (exclusive).** SHA-2 and HMAC with DMA input, as Embassy's `hash`. It is
  mostly useful for firmware that authenticates its own messages without OP-TEE.
- **E2.7 SAI (exclusive).** Audio serial blocks A and B, in I2S, TDM and PCM modes, with
  circular DMA writers and readers. Share the shape with the i.MX SAI driver (E2.11), so
  audio code moves between families.
- **E2.8 OCTOSPI (exclusive).** Indirect and memory-mapped modes for an external flash
  that the coprocessor owns; memory-mapped execute-in-place is out of scope. OCTOSPIM
  (the I/O manager) is shared with Linux's flash driver, so this needs a board that
  leaves an instance to the M33.
- **E2.9 SDMMC, MDF/ADF, SPDIFRX (exclusive).** These are by demand only. SDMMC needs a
  block-device trait the workspace does not have.
- **E2.10 RTC, TAMP, VREFBUF, DTS, PKA (secure).** No drivers. Add a read-only
  `rtc::now()` only if a firmware needs wall time and the boot configuration leaves
  RTC readable from the M33. Otherwise wall time comes from Linux over IPC.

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
- **E2.14 TRDC (secure).** No driver: the i.MX 93 grant table and the System Manager
  configuration already describe TRDC (`SUP-C2`, `SUP-C3.5`), and the coprocessor
  cannot program it.

## Evidence

- Each block's PAC change: `just pac-verify` and `just pac-test`.
- Each driver: register-image tests in the chip HAL, trybuild for a wrong DMA channel
  or binding, a `consortium-cfg` snapshot or diag case for its grant, and a
  `HWCHK-E2.n` firmware check: CRC against a host-computed CRC, RNG through a
  monobit/runs test of 20 000 bits, SAI loopback of a sine table, FlexIO UART at
  115 200 baud to a real LPUART.

## Estimates

| Item             | Estimate  |
| ---------------- | --------- |
| E2.1 CRC         | 2–3 days  |
| E2.2 RNG         | 2–3 days  |
| E2.3 PWR fields  | 2 days    |
| E2.5 WWDG        | 1–2 days  |
| E2.6 HASH        | 3–4 days  |
| E2.7 / E2.11 SAI | 8–10 days |
| E2.8 OCTOSPI     | 5–7 days  |
| E2.12 FlexSPI    | 5–7 days  |
| E2.13 FlexIO     | 6–8 days  |

Each estimate excludes its board run. Items not listed get no driver.
