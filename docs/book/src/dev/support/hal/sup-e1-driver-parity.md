# SUP-E1: Per-Driver Parity with Embassy

**Status:** planned (2026-12-20). E1.4a–d, E1.5a–d and E1.6a–c are implemented and await hardware verification. Roadmap items:
[`SUP-E1.1`–`E1.7`](../../roadmap/support.md#sup-e-hal-breadth). The gap list it works
from is the [gap analysis](embassy-gap.md#sup-e-breadth).

`SUP-E` is by demand. This page fixes how each driver gains what Embassy's equivalent
has, so the work can start whenever a user needs it without reopening design questions.
It records no order: the roadmap does that, and the items are independent except where a
dependency is named below.

## Rules for every item

These hold across the seven items, so the per-item sections do not repeat them.

1. **Both HALs, one shape.** A feature lands in `consortium-hal-stm32mp2` and
   `consortium-hal-imx9` together when both blocks have it. The two may differ in
   names the hardware forces, never in the shape of the API. A feature one block lacks
   (STM32 I2S, FlexCAN's RX FIFO) is a type or method in that HAL only.
2. **Additive configuration.** New `Config` fields default to today's behavior, so
   every existing constructor call keeps compiling and means what it meant. Each new
   public enum or config type derives `defmt::Format` behind `defmt`, as `SUP-D2`
   requires.
3. **The driver modes stay.** Async paths exist only on `Async`; a feature that
   needs an interrupt or DMA binding takes it in the constructor, as `SUP-A4` does. No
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
   Each item also adds a firmware check to the board runs, named `HWCHK-E1.n`. An item
   is `Done` only after the check passes on at least one family's board. If it passes
   on one family only, the other family's run becomes a follow-up row.

## SUP-E1.1 UART

**Implemented.** Both HALs default to 115200 baud, 8N1. `Uart` and
`BufferedUart` use bytes through `embedded-io`. `Uart9` uses `u16` through
`embedded-hal-nb` and provides asynchronous `read_word`, `write_word` and
`flush`. Select `DataBits::Nine` for 9N1. i.MX LPUART also accepts
`DataBits::Ten`. Parity uses one hardware character bit, so the maximum
payload width applies with parity disabled.

- Use the generated UART's `_RTS_CTS` or `_DE` assignment with
  `new_with_rtscts` or `new_with_de`. STM32 uses `pin.rts`/`pin.cts` or
  `pin.de`. i.MX uses `pin.rts_b`/`pin.cts_b`, with `rts_b` serving
  as DE when configured for RS-485.
- The USART supports polarity inversion, pin swap, half-duplex, 8×
  oversampling and half-bit or one-and-a-half-bit stops. i.MX LPUART has
  one- and two-stop-bit settings, fixed DE timing and no pin swap. Call
  `set_transmit_direction` after flushing when using i.MX single-wire
  mode. STM32 LPUART uses its own baud generator and has no LIN break
  detection. The STM32 USART detects breaks in its 8N1 LIN mode.
- `read_until_idle` is available on the polling and async byte receivers.
  The async TX/RX halves accept typed `write_dma`/`read_dma` operations.
  `RingBufferedUartRx` implements `embedded_io_async::Read` for byte IPC.
  The DMA caller supplies coherent, DMA-accessible storage. STM32 also
  requires a link node.
- Register-image tests cover frame setup, and the STM32 ring test drives a
  fake DMA counter across a wrap. [HWCHK-E1.1](../../verification/uart-runs.md)
  specifies the pending 7E1, 9N1, CTS/RTS and million-byte IPC board runs.

## SUP-E1.2 SPI

**Where it stands.** `Spi<'d, M>` is a controller with 8-bit words, `Mode`,
`lsb_first`, `frequency`, and (i.MX) `pcs`. It is interrupt-driven on `Async`, with no
DMA.

**Plan.**

- **E1.2a Word sizes.** Make `Spi` generic over a word type (`u8`, `u16`, `u32`;
  STM32 `CFG1.DSIZE` 4–32 bits, LPSPI `TCR.FRAMESZ`). Implement `embedded_hal::spi::SpiBus<W>`
  per word, as Embassy does. Moving data through the FIFOs at the frame width needs
  STM32's `TXDR`/`RXDR` accessed at the word size; the generated PAC already has the
  register, so this is a driver change.
- **E1.2b DMA.** Add `transfer_dma`/`write_dma`/`read_dma` behind `TxDma`/`RxDma`, with
  both channels taken for full duplex. LPSPI needs `DER.TDDE`/`RDDE`; STM32 needs
  `CFG1.TXDMAEN`/`RXDMAEN` and the `TSIZE` count, which the interrupt path already
  sets.
- **E1.2c Half-duplex and single-direction.** TX-only and RX-only (STM32
  `CFG2.COMM`; LPSPI `TCR.TXMSK`/`RXMSK`), and bidirectional half-duplex on one data
  line (STM32 `COMM = 3` with `CR1.HDDIR`; LPSPI `CFGR1.PINCFG`/`OUTCFG`).
- **E1.2d Hardware NSS.** Let the block drive chip select. STM32 needs
  `CFG2.SSOE`/`SSOM`/`MSSI`/`MIDI`; LPSPI needs `TCR.PCS` with `CFGR1.PCSPOL`.
  Constructors take the `nss`/`pcs<n>` pin. The `embedded-hal-bus` software CS path
  stays the default, because it shares a bus between devices.
- **E1.2e Target (peripheral) mode.** Add a separate `SpiTarget<'d, M>` type, not a
  config flag, since its API (wait for the controller, fill before CS) differs. On
  STM32 it needs `CFG2.MASTER = 0` and an `SSM`/`SSI` choice; on LPSPI,
  `CFGR1.MASTER = 0`. Async only, with DMA.
- **E1.2f CRC.** STM32 hardware CRC (`CFG1.CRCEN`, `CRCPOLY`, `TXCRC`/`RXCRC`) as
  an option on `Config`. LPSPI has none, so this is STM32 only.
- **E1.2g I2S (STM32MP2).** The SPI block's I2S mode (`I2SCFGR`), as an `I2s` type
  in `hal-stm32mp2::spi::i2s` with the `ck`, `ws`, `sdo`/`sdi` and `mck` pins and a
  circular DMA writer and reader. The i.MX counterpart is SAI, which is `SUP-E2`.

**Evidence.** Register-image tests for each mode; a trybuild case that `transfer_dma`
on a channel without `TxDma<T>` fails. `HWCHK-E1.2` runs MOSI–MISO loopback at 8, 16
and 32 bits by DMA. On boards with two SPI instances, a second instance acts as target.

## SUP-E1.3 I2C

**Where it stands.** `I2c<'d, M>` (STM32MP2 `I2c<'d, T, M>`) is a controller with
7-bit addresses, blocking and async, timing from `clock_hz` and a standard/fast
choice. It is the reference driver for `SUP-A4`.

**Plan.**

- **E1.3a 10-bit addressing.** Implement `embedded_hal::i2c::I2c<TenBitAddress>` (STM32
  `CR2.ADD10`/`HEAD10R`; LPI2C `MTDR` with the `11110xx` header). This is a small,
  self-contained change.
- **E1.3b Timing.** Compute STM32 `TIMINGR` from the kernel clock, the bus speed and
  board `rise_ns`/`fall_ns` (defaults from the I2C specification), using the
  algorithm in ST's `I2C_Timing_Configuration` tool as Embassy and Linux's
  `i2c-stm32f7.c` do. For LPI2C, compute `MCCR0`/`MCFGR1.PRESCALE` the same way, as
  Linux's `i2c-imx-lpi2c.c` does. Add Fast-mode Plus (1 MHz). On STM32MP2 that is
  the I2C block's own `CR1.FMP` (the IR has it; earlier STM32 families put it in
  SYSCFG), and the pads need the matching drive strength from `pinctrl`.
- **E1.3c Async DMA.** Add `write_dma`/`read_dma`/`write_read_dma` (STM32
  `CR1.TXDMAEN`/`RXDMAEN`; LPI2C `MDER`). They are worth it only for transfers longer
  than the FIFO, so `write_read` keeps the interrupt path below 16 bytes.
- **E1.3d Target mode.** Add a separate `I2cTarget<'d, M>` (STM32 `OAR1`/`OAR2` with
  `ADDR` events; LPI2C's slave registers `SCR`/`SAMR`/`SSR`). Its API is Embassy's
  `listen()` returning a `Command` (read, write, general call), then `respond_*`. Async
  only. A controller and target on one instance at once (STM32 dual role) is out of
  scope until asked for.

**Evidence.** Golden `TIMINGR`/`MCCR0` values for 100 kHz, 400 kHz and 1 MHz at the
DK and FRDM kernel clocks, checked against Linux's computed values. `HWCHK-E1.3` runs
two instances on one board as controller and target, plus a 10-bit read from a device
or the second instance.

## SUP-E1.4 DMA

**Status.** MP25 exposes all four LPDMA channels with separate typed requests.
The OP-TEE snippet stages the channel CID grants and the M33 clock gate. Both
HALs apply `TransferOptions` when starting a transfer and build finite
scatter-gather lists through `ScatterGatherBuilder`. The
[board runs](../../verification/dma-runs.md) are pending.

**Plan.**

- **E1.4a LPDMA (STM32MP2).** LPDMA is the same `dma_channel` IP with four channels
  and its own request table. `gen_peripherals.py` gains LPDMA singletons for the cores
  that reach it (not the MP23 parts that fuse it off), and the `DmaTable` gains its
  rows. `dma.rs` needs only the base table. The RIF CID check is the same one HPDMA
  channels have.
- **E1.4b Priority.** Add a `priority` field on the transfer options (HPDMA
  `CxCR.PRIO`; eDMA `DCHPRI`). eDMA4/5 also have a channel arbitration group, which
  stays at reset.
- **E1.4c Linked lists and scatter-gather.** Add one builder per family, as
  `embassy-mcxa`'s `ScatterGatherBuilder` does for eDMA. eDMA TCDs chain with
  `ESG`/`DLAST_SGA`. HPDMA uses `CxLLR` with nodes in memory the channel can reach,
  so on STM32MP2 a node must live in RAM the RIF grants to the channel's CID. The
  builder takes `&'static mut [DmaNode]` and checks placement. STM32 nodes have
  four-byte alignment and must share a 64 KiB window. eDMA3/4 TCDs require
  32-byte alignment, and eDMA5 uses a 64-byte-aligned TCD format.
- **E1.4d RIF CID configuration (STM32MP2).** Today the HAL checks a channel's CID and
  refuses a channel not granted to the core. Setting `CxCIDCFGR` belongs to the secure
  world (OP-TEE), so the HAL keeps checking and `consortium-cfg` keeps staging the
  grant in `stm32mp2-rif.dtsi.snippet`. This item extends that snippet to LPDMA
  channels and changes nothing at runtime.

**Evidence.** Register-image tests for LLR and TCD chains; a host test that a
three-node scatter list produces the expected writes. `HWCHK-E1.4` runs a three-segment
memory-to-memory gather into one buffer on each family, and an LPDMA transfer on the
MP25 DK.

## SUP-E1.5 CAN

**Status.** E1.5a–d are implemented. Both HALs retain their classic constructors
and offer `new_fd` and `new_blocking_fd` for CAN FD. Configure exact standard or
extended identifiers with `Filters`, and use `FdcanTransport::new_filtered` to
pass the transport's receive identifier to the controller constructor. An
opt-in transmit FIFO accepts multiple frames in submission order. On STM32MP2,
`region_bytes` sizes the message RAM reservation. The
[board runs](../../verification/can-runs.md) are pending.

**Plan.**

- **E1.5a i.MX 9 RX FIFO.** Use FlexCAN's enhanced RX FIFO where the block has it
  (i.MX 93/95 `ERFCR`, 20 elements). Otherwise use the legacy six-deep FIFO
  (`MCR.RFEN`). This removes the one-mailbox overrun the AGENTS notes warn about, and
  should come first, since the FDCAN IPC transport suffers from it today.
- **E1.5b Hardware acceptance filters.** Add a `Filters` type programmed at
  construction (STM32 standard/extended filter elements in `CAN_SRAM`; FlexCAN
  `RXIMR`/ERF filter elements), with a pass-everything default. The FDCAN IPC
  transport then programs its receive identifier, and its software check stays as a
  second line.
- **E1.5c More transmit buffers.** Add a TX FIFO or queue of up to 32 elements on
  FDCAN (`TXBC`) and several FlexCAN transmit mailboxes, so `CanTx::transmit` does not
  wait for the previous frame. Ordering stays FIFO; priority queueing is out of scope.
- **E1.5d CAN FD.** Add FD frames up to 64 bytes with bit-rate switching
  (`CCCR.FDOE`/`BRSE`, the data bit timing `DBTP`; FlexCAN `FDCTRL`/`FDCBT`). It needs a
  second timing config and an `FdFrame` type that implements `embedded_can::Frame`, so
  the kernel seam is unchanged. The transport's `padded_len` already handles FD
  quantization. `CAN_SRAM` partitioning on STM32MP2 grows with the element size, so
  `can::region_bytes` computes the reservation for each configuration.

**Evidence.** Register and message-RAM image tests for filters and FD elements; the
FDCAN transport's `loopback` test under both feature sets, unchanged. `HWCHK-E1.5`
runs a 1000-frame burst with no overrun on i.MX (the run that shows the FIFO fixed),
then FD at 2 Mbit/s data phase between two boards or in loopback.

## SUP-E1.6 Timers

**Status.** E1.6a–c are implemented. The STM32MP2 HAL uses the generated TIM
register API. `InputCapture::new` and `PwmInput::new` take
`CaptureInterruptHandler<T>` bound to the timer's capture/compare vector or
global vector. Both drivers use `new_blocking` for blocking capture. The i.MX 9
TPM provides `Qei` and `OnePulse`. The [board runs](../../verification/timer-runs.md)
are pending.

**Plan.**

- **E1.6a Generated STM32MP2 TIM PAC.** Add `("consortium-pac-stm32mp2", "timer")`
  from `stm32mp/tim_v1.yaml` to `gen_blocks.py`, with IR patches for the advanced
  versus general-purpose variants if the dump merges them. Port the timer modules to
  the typed fields. This is first because every other STM32 timer change would
  otherwise be written against the hand-written module twice.
- **E1.6b Async capture on STM32MP2.** Give `InputCapture` and `PwmInput` an `Async`
  mode: `wait_for_rising_edge`, `wait_for_falling_edge` and `wait_for_any_edge` over
  the timer's typed `cc` line (`timer::Lines.cc`), as the GPIO edge driver does over
  EXTI.
- **E1.6c QEI and one-pulse on i.MX 9.** TPM quadrature mode (`QDCTRL`) as `Qei`, and
  one-pulse (`CONF.CSOO`) as `OnePulse`, with the same API shape as STM32MP2's.
- **E1.6d Other time drivers on i.MX 9.** This means a TPM- or LPTMR-backed Embassy
  driver, which `time_driver` would name. It is narrow now that SysTick (`SUP-D5`)
  covers any core without LPIT1. It waits for a user who needs a low-power time base
  that runs in a sleep mode where SysTick stops.

**Evidence.** `just pac-verify` for the regenerated block; the existing timer tests
ported to the generated API; `HWCHK-E1.6`, which reads a quadrature encoder (or two
GPIOs driven in quadrature) on both families and measures one async capture period.

## SUP-E1.7 HSEM mutexes

Low priority: HSEM is frozen in favor of IPCC for doorbells.

**Where it stands.** `consortium_core::bell::hsem` uses HSEM only as a doorbell.

**Plan.** Add `hal-stm32mp2::hsem::Hsem` with `try_lock(id) -> Option<Guard>` (1-step
read lock, `RLR`), `lock(id).await` over the semaphore's free interrupt, and the guard
unlocking on drop with the core's `COREID` and process ID. Semaphores used by the HSEM
doorbell are excluded at the type level: the doorbell owns its index as a singleton,
and `consortium-cfg` gives `[peripheral.hsem]` users the rest. An RIF-filtered
semaphore refused for this core is `ClaimError`.

**Evidence.** Register-image tests; `HWCHK-E1.7` has the A35 and the M33 contend for
one semaphore, with Linux using `hwspinlock`.

## Estimates

| Item       | Estimate  | Note                               |
| ---------- | --------- | ---------------------------------- |
| `SUP-E1.1` | 6–8 days  | E1.1e is half of it                |
| `SUP-E1.2` | 8–10 days | E1.2g (I2S) is 3 of them           |
| `SUP-E1.3` | 6–8 days  | E1.3d (target mode) is half of it  |
| `SUP-E1.4` | 5–7 days  |                                    |
| `SUP-E1.5` | 7–9 days  | E1.5a alone is 2 days              |
| `SUP-E1.6` | 6–8 days  | E1.6a is 3 days, mostly IR patches |
| `SUP-E1.7` | 2 days    |                                    |

Each estimate excludes its board run.
