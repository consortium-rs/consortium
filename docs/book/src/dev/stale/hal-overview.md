# On-Chip Peripheral Drivers

> **Stale.** Written 2026-07-22, moved here 2026-12-16. The July overview of the chip HALs. Driver modules no longer have features, and constructors claim clocks through `consortium-hal::claim`; the [Support Layer](../support/index.md) and the HAL crate docs describe the current drivers.

Alongside the cross-core IPC contracts, Consortium ships firmware-side drivers for the
on-chip peripherals a controller core drives directly. They live in the chip HAL crates —
`consortium-hal-imx9` for the NXP i.MX 9x family and `consortium-hal-stm32mp2` for the
STMicroelectronics STM32MP2 family — layered over the generated PAC crates and the small
shared `consortium-hal` trait crate.

Each chip HAL exposes a module per peripheral class, and each module is behind a Cargo
feature so a firmware image only compiles the drivers it uses. The current set is `adc`,
`can`, `dma`, `gpio`, `i2c`, `i3c`, `pwm`, `spi`, `timer`, `uart`, and `watchdog`; all
are enabled by default alongside the crate's default chip selection. STM32MP2 also
exposes `lptim`, and each chip HAL carries the `timer_driver` Embassy time driver used by
generated firmware bring-up. The crates are `no_std`, keep their unsafe blocks narrow, and hold chip-specific
detail inside the chip HAL rather than in the shared traits.

## A common shape

The drivers follow one construction and execution pattern, so moving between peripherals —
and between the two chip families — stays predictable.

- **Construction consumes a peripheral singleton.** `<hal>::init()` hands out the chip's
  singletons once as a `Peripherals` struct, and a driver's `new` constructor takes the
  one it drives (`I2c::new_blocking(p.LPI2C1, …)`). The singleton type carries the instance's
  register base, NVIC line, and — through the sealed `Instance::state()` — the
  per-instance interrupt bookkeeping (an `embassy_sync::waitqueue::AtomicWaker` and any
  flags), so no constructor takes an address or a `static` and none is `unsafe`. The one
  exception is STM32MP2 CAN, whose shared message-RAM window has no singleton yet.
  On i.MX 93 each constructor also opens the peripheral's CCM gate first (see
  `clock::lpcg`), because Linux closes every gate no kernel driver claims.
- **The blocking path needs no interrupts.** Every driver implements the relevant
  `embedded-hal` (or `embedded-can`) blocking trait, and those methods work purely by
  polling hardware registers. This is the simplest way to bring a peripheral up. Each
  poll loop is bounded by a `consortium_hal::timeout::Timeout` poll budget (the
  driver's `Config::timeout` or `set_timeout`), so a stuck bus surfaces as `Error::Timeout` instead of a hang.
- **The async path is opt-in and IRQ-driven.** The same drivers implement the
  `embedded-hal-async` traits. Every driver with an async path (ADC, CAN, DMA, I2C, I3C,
  LPTIM/LPTMR, SPI, UART) has an async constructor, `new`, that takes a
  `bind_interrupts!` struct routing the instance's line to the module's
  `InterruptHandler<T>`, enables the line, and gives a `Driver<'d, Async>`;
  `new_blocking` gives a `Driver<'d, Blocking>` without the async methods. Neither
  needs a type annotation, but a signature that names the driver spells its mode. GPIO
  edge interrupts are not wired yet (SUP-D1), so GPIO keeps its `on_interrupt::<T>()`.
- **The application owns the vector table.** Per the workspace convention shared with the
  core doorbells, no HAL crate installs interrupt handlers. The application's
  `bind_interrupts!` defines each vector it binds, and the async constructor enables
  the line. Enable the chip HAL's `rt` feature to pull in the PAC vector table those
  vectors land in.
- **Drivers can be rebuilt.** Constructors take `Peri<'d, T>`, so
  `p.LPI2C1.reborrow()` builds a driver that gives the singleton back when dropped.
  `Drop` disables the block and the line the constructor enabled, a dropped timer stops
  its counter, and CAN, I2C, I3C, SPI and UART implement
  `embassy_embedded_hal::SetConfig` for the shared-bus helpers.

The sections below introduce the two bus drivers that most benefit from a conceptual
overview. GPIO, I2C, UART, DMA, and the Embassy time driver follow the same construction
and blocking/async split.

## Doorbells

The chip HALs provide firmware constructors for MU, IPCC, and HSEM. These functions
consume the corresponding peripheral singleton and use the physical register window
defined in `consortium-core`. For MU, the singleton type also selects the register
window. Generated firmware passes the singleton during `init()`. Linux uses the
same core doorbell type with the virtual address from UIO. See the
[runtime guide](../../content/guide/runtime.md#what-initconfig-owns) for Cargo
feature selection.

## CAN

The CAN drivers present a classic (non-FD) 2.0A/2.0B controller through the
`embedded-can` traits: blocking transfers via `embedded_can::nb::Can`, and async
`Can::transmit` / `Can::receive` on a `Can<'d, Async>`, whose constructor takes the
binding for `can::InterruptHandler<T>` (i.MX `CANn`, STM32MP2 `FDCANn_IT0`). The bit rate
must be reachable with the fixed 16-quantum bit time, or the constructor returns
`ConfigError::BitrateOutOfRange`; `SetConfig` changes it on an unsplit driver. Both drivers deliberately implement a minimal, fixed mailbox
layout as a first cut; FD frames, extra mailboxes, and hardware acceptance filtering are
left as room to grow, and the receive filter accepts every identifier.

`Can::split` hands out independent `CanTx` and `CanRx` halves for code that transmits and
receives concurrently — `consortium-ipc-transport-fdcan` is the motivating caller. The
halves drive disjoint registers and storage and park on separate wakers in the shared
per-instance state; a single waker would let whichever half registered last clobber the other's
registration and strand it. The last half dropped disables the controller and its line.

The two families differ in how message storage is arranged, reflecting the underlying IP:

- **i.MX 9x (FlexCAN).** `Can::new` takes the `CANn` singleton, the binding, its
  clock, and a `Config`.
  The driver uses a fixed two-mailbox layout: message buffer 0 transmits and message
  buffer 1 receives every frame. With only one receive mailbox, a frame arriving before
  the previous one is read is reported as `Error::Overrun` and lost, so a burst needs a
  task already parked in `receive`. FlexCAN's RX FIFO would remove the constraint.
- **STM32MP2 (FDCAN / Bosch M_CAN).** The `unsafe` constructors additionally take the
  shared CAN message-RAM base and this instance's byte offset within it.
  The SoC gives all FDCAN instances one shared `CAN_SRAM` window, so the caller
  partitions that window by handing each instance a distinct message-RAM offset, leaving
  at least `can::REGION_BYTES` between them. Within its slice, the driver lays out an
  eight-element receive FIFO 0 followed by a single dedicated transmit buffer, using
  8-byte classic elements. The FIFO is deep enough that a back-to-back burst — what a
  segmenting transport emits for one large message — survives a receiver that is not
  already parked. Every source is routed to interrupt line 0 (`FDCANx_IT0`).

## SPI

The SPI drivers are byte-oriented, full-duplex masters exposed through the
`embedded-hal` `SpiBus` trait (blocking) and its `embedded-hal-async` counterpart (async,
on an `Spi<'d, Async>`). `Spi::new_blocking` takes the instance's singleton, its kernel
clock, and a `Config`; `Spi::new` also takes the `bind_interrupts!` struct that routes
the instance's line to `spi::InterruptHandler<T>`. Frames are eight bits, and chip-select handling
reflects each IP's model:

- **i.MX 9x (LPSPI).** The driver drives one hardware chip-select (`PCS`) and holds it
  asserted for the duration of each `SpiBus` call via `TCR.CONT`, releasing it on the
  final word of the call.
- **STM32MP2 (SPI2S v2).** The driver uses software slave management (`CFG2.SSM` +
  `CR1.SSI`) so the peripheral stays a master without driving a hardware `NSS` line —
  chip-select is the caller's to manage with a GPIO. Each `SpiBus` method programs
  `CR2.TSIZE` with the frame count and issues a single `CR1.CSTART`, so it reads as one
  hardware transaction; buffers longer than the 16-bit `TSIZE` field are split into
  back-to-back transactions.

Both drivers are structured so a DMA-backed data path can be layered on later — the byte
primitives push through the transmit data register and drain the receive data register —
but the interrupt-and-polling path is the default and only path today.

## I3C

Both chip HALs expose controller-mode I3C through their `i3c` module. The common public
shape supports I3C SDR and legacy-I2C private transfers, repeated-start transactions,
broadcast CCCs, RSTDAA, and ENTDAA. `I3c::new_blocking(peri, clock_hz, Config)` gives
the polling operations; `I3c::new` also takes the binding for `i3c::InterruptHandler<T>`
on the instance's `irq` line and adds the async ones. `Config` holds the three bus rates
and the poll `timeout`, and `SetConfig` changes them on a live driver.

The NXP implementation follows Embassy MCXA's controller engine, which uses the same NXP
I3C IP as i.MX 9. The STM32MP2 implementation follows the STM32CubeMP2 LL/HAL controller
sequence and uses the same Embassy-style waker contract as the other Consortium drivers.
Target mode, HDR transfers, IBI handling, and DMA are not part of this first controller
implementation.

## Where drivers fit

These drivers cover the mechanics of talking to a peripheral. Deciding _which_ core owns a
peripheral, and enforcing that ownership across cores and secure domains, is the job of the
[Resource Partition Isolation subsystem](rpi.md), which drives peripheral
ownership from `Consortium.toml` and the generated device tree. A controller core reaches
the peripherals its manifest assigns to it through `context.peripherals`, populated by the
generated `init()`.
