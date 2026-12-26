# SUP-E1: Per-Driver Parity with Embassy

**Status:** E1.1–E1.6 are implemented and await hardware verification. E1.7 remains planned. Roadmap items:
[`SUP-E1.1`–`E1.7`](../../roadmap/support.md#sup-e-hal-breadth). The gap list it works
from is the [gap analysis](../../stale/references/embassy-gap.md#sup-e-breadth).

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
  fake DMA counter across a wrap. [HWCHK-E1.1](../../verification/index.md#uart-loopback)
  specifies the pending 7E1, 9N1, CTS/RTS and million-byte IPC board runs.

## SUP-E1.2 SPI

**Implemented.** The byte constructors still return `Spi<'_, M, u8>` with the word
type defaulted. Use `new_word` or `new_blocking_word` for `u16` or `u32`. Both HALs
provide blocking and asynchronous `SpiBus<W>`. STM32 also accepts frame sizes
from 4 to 32 bits within the selected FIFO access width and instance capability.

- The async controller takes typed channels in `transfer_dma`, `write_dma`
  and `read_dma`. `SpiTarget` takes the same pair of channels for an exchange.
  The application arms the target before the controller selects it.
- `Config::wiring` selects full duplex, transmit only, receive only, or a shared
  bidirectional data line. Use separate reads and writes on the shared line.
  STM32 uses MOSI for controller half-duplex. i.MX uses SOUT.
- Generated hardware chip select through the device API remains available.
  STM32 can also drive an assigned NSS pin directly with `HardwareNss`, including
  polarity and inter-frame timings. i.MX selects one of the configured PCS lines.
- STM32 `crc_polynomial` enables hardware CRC at the selected frame width.
  `spi::i2s::I2s` uses circular DMA for transmit or receive with the assigned I²S
  pins, and accepts either an external bit clock or a generated sample clock.

Register-image and compile-fail tests cover configuration and DMA request typing.
[HWCHK-E1.2](../../verification/index.md#serial-buses) exercises 8- and 16-bit DMA on the DK header. A 32-bit transfer needs a full SPI instance on a separate fixture. Board runs are pending.

## SUP-E1.3 I2C

**Implemented.** Both HALs support blocking and asynchronous seven- and ten-bit
controller transactions. `Config::rise_ns` and `fall_ns` override the I²C
specification edge limits used to calculate TIMINGR or MCCR0. Rates through
Fast-mode Plus are supported. For STM32 at 1 MHz, configure the SCL and SDA pads
for fast open-drain switching through pinctrl.

- Typed async DMA handles write, read and repeated-start write/read.
  Phases shorter than 16 bytes use the interrupt path. The STM32 async methods
  have an `_async` suffix to preserve the existing blocking DMA entry points.
- `I2cTarget::listen` reports a write, read or general call. The caller responds
  through `respond_to_write` or `respond_to_read`. Address matching accepts either
  address width. Target and controller roles each own their instance.

Host tests cover timing register images at 100 kHz, 400 kHz and 1 MHz.
[HWCHK-E1.3](../../verification/index.md#serial-buses) exercises a controller,
target, repeated START and ten-bit addressing. Board runs are pending.

## SUP-E1.4 DMA

**Status.** MP25 exposes all four LPDMA channels with separate typed requests.
The OP-TEE snippet stages the channel CID grants and the M33 clock gate. Both
HALs apply `TransferOptions` when starting a transfer and build finite
scatter-gather lists through `ScatterGatherBuilder`. The
[board runs](../../verification/index.md#dma-scatter) are pending.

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
extended identifiers with `Filters`, and use `CanTransport::new_filtered` to
pass the transport's receive identifier to the controller constructor. An
opt-in transmit FIFO accepts multiple frames in submission order. On STM32MP2,
`region_bytes` sizes the message RAM reservation. The
[board runs](../../verification/index.md#can-loopback) are pending.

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
TPM provides `Qei` and `OnePulse`. The [board runs](../../verification/index.md#timer-loopback)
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
