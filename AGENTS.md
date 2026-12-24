# Consortium Project Assistance Guide

Consortium is a Rust workspace for heterogeneous multiprocessing systems, especially
SoCs that pair a Linux-capable A-core with Cortex-M, Cortex-R, or RISC-V real-time
cores. The repository is early-stage and moving quickly. Prefer reading the current
crate sources and manifests over relying on older docs, examples, or design notes.

## Architecture

The workspace is four **layers** over a **contract kernel**, with **composition
roots** above them. `docs/book/src/dev/architecture.md` is the normative description
(decided 2026-12-19, `CLN-F`); read it before adding a crate or a dependency between
workspace crates.

- **Contract kernel** — the only interfaces two layers share. Chip-agnostic,
  architecture-neutral, protocol-free, and depending only on other kernel crates.
  - `consortium-core` owns the primitives below every subsystem: shared-memory regions,
    the descriptor header, doorbells (the `Doorbell` trait, `Chan`, `Side`, the Type-A
    bells, and the GPIO doorbell), the transport traits (async, non-blocking `Try*`,
    `Connect`, `Split`, `AckSendTransport`), and the `wait` helpers over them. Beside
    those it holds the vocabulary every layer shares: `codec` (codec families used by
    IPC and TEE parameter conversion), `log` (the common `defmt`/`tracing` facade used by
    generated and cross-platform code), and `ipc` (typed channels, transceivers and
    `IpcSafe`, re-exporting the doorbell and transport vocabulary).
  - `consortium-hal` is the firmware-side kernel: peripheral singletons, interrupt lines
    (`Line`, `Irq`) and typed bindings over the `InterruptController` seam, `mode`, `bus`
    (including the CAN frame seam `bus::can`), the `claim` seam and the `pmi` provider
    traits (clock, pin control, power, reset).
  - In kernel crates, Consortium-defined interfaces are always compiled, and items
    defined over an external crate's traits are opt-in: `consortium-hal`'s `can`
    (`embedded-can`, `bus::can`) and `embedded-hal` (`bus::i2c`, `bus::spi`,
    `gpio::Error`'s impl), core's `gpio` and codec features. Chip HALs enable both
    `consortium-hal` features; the FDCAN transport enables `can`.
  - `consortium-macros` is the single `proc-macro` facade (one feature per family: `ipc`,
    `log`, `runtime`, `tee`); `consortium-macros-impl` holds every expansion and its
    snapshot tests.
- **Toolchain** — `consortium-data` owns the current `Consortium.toml` schema (`config`)
  and the chip databases; `consortium-cfg` owns validation, lowering, and the
  DTS/UIO-oriented transpilers (its `dts` module is the DTS language tooling);
  `consortium-builder` and `csti` build and stage. Its interface with the other layers is
  its output: the manifest schema, the names generated code calls, and the build
  environment it injects.
- **Support** — every implementation that names a chip: generated PAC crates, the chip
  HALs for i.MX9 and STM32MP2 (drivers, and the NVIC as each HAL's interrupt
  controller), and the PMI backends `consortium-pmi-scmi` (an SCMI agent over core's
  region and doorbell primitives) and `consortium-pmi-cmse`.
- **Communication** — `consortium-ipc-transport-memory` (the descriptor/slot
  shared-memory transport), `consortium-ipc-transport-uart` (COBS/CRC-framed wired IPC
  for embedded and Unix serial backends), `consortium-ipc-transport-fdcan` (segmented
  wired IPC over CAN frames), and `consortium-dbg` (shared-memory `defmt` logging and an
  optional panic handler). No transport names a chip.
- **Expansion** — `consortium-tee` (trusted execution environment contracts) and the
  HMI: `consortium-hmi` owns the backend-neutral command bridge,
  `consortium-hmi-webkit` adapts it to Cog/WPE WebKit, and `consortium-hmi-pocket`
  provides the native PocketJS prototype; `consortium_hmi::input` is the shared
  `no_std`, `IpcSafe` input-event model. Planned: NPU inference (`EXP-C`) and
  Cortex-M crypto (`EXP-D`, CRY, late). CRY uses a Consortium call interface with
  Secure M33 services on STM32MP2 and i.MX 93, and direct ELE access on i.MX 95
  M7 where permitted. PSA compatibility is optional. See
  `docs/book/src/dev/roadmap/expansion.md` for the hardware prerequisites.
- **Composition roots** — generated `consortium.gen.rs`, `consortium-runtime-app`,
  `consortium-runtime-mcu`, and application/firmware crates. The only places two layers
  meet.

Rules, in short:

1. A layer crate's published dependencies are the kernel, its own layer and external
   crates. Dev-dependencies may cross layers (tests check one layer against another);
   runtimes may depend on anything; nothing depends on a runtime.
2. Mechanisms (how bytes or calls cross a boundary) are kernel; protocols (what they
   mean) belong to a layer. SCMI and CIPC are two protocols on the same region-plus-
   doorbell mechanism and do not depend on each other.
3. A seam a chip HAL implements for another layer's sake lives in the kernel, so the HAL
   implements it on its own types with no newtypes: `bus::can` for FDCAN,
   `embedded-io-async` for UART, `InterruptController` for interrupts.
4. A binding speaks a specification, never a peer implementation (SCMI, not "the System
   Manager").
5. The toolchain may depend on a layer crate only for host-buildable facts (constants,
   `const fn` layouts, encoders), read from that crate's `facts` module with default
   features off: `consortium_ipc_transport_memory::facts` and
   `consortium_pmi_cmse::facts` today (`CLN-F2`). Build-environment names
   (`CSTI_*_ENV`, `TEE_UUID_ENV`) are the toolchain's, in `consortium_cfg::config`.
6. Hardware verification is a practice (`BRD`, HIL), not a layer.

## Commands

```bash
# List project recipes
just

# Install/update local toolchains used by recipes
just setup

# Run host-side checks
just check

# Run focused subsystem checks
just test ipc host
just test tee host
just test hmi host
just test cfg host
just test dbg host
just test codec host
just test hal host
just test pmi host

# Run host-side lint bundle
just lint

# Apply Rust, frontend, Python, and TOML fixers/formatters
just fix

# Serve documentation locally
mdbook serve docs/book/
```

Use `cargo test -p <crate>` for focused validation while iterating. Full-workspace
commands can hit platform-sensitive crates or code that is mid-migration.

## Manifest clock units

Manifest `clock` rates, `expect`, `tolerance`, and peripheral or device
`frequency` are integer hertz. Reject strings with unit suffixes, percentage
strings, and fractional numbers. TOML digit separators such as `64_000_000`
are supported.

## Host Execution Policy

Run non-Rust-build work on the host by default. This includes Git and GitHub
operations, Python scripts, `release.py`, `publish.py`, `uv`/`uvx`, Vite+,
manifest and lockfile updates, formatting, and non-Rust linters.

- On macOS, always run Rust builds, tests, Clippy, and publish verification
  through `just linux-full '...'`. Run everything else directly on the macOS
  host unless a task explicitly requires Linux.
- On Linux, use the standard host environment and normal `just`/`cargo`
  commands.
- On Windows, run Rust build transactions inside WSL. Host-capable tooling may
  run natively.

The `justfile` is the command index, but verify recipes against current crates before
copying them into new docs.

The current target-oriented recipes include A-core Linux (`aarch64-unknown-linux-gnu`,
`armv7-unknown-linux-gnueabihf`), M-core bare-metal (`thumbv8m.main-none-eabihf`,
`thumbv7em-none-eabihf`), and RISC-V (`riscv32imc-unknown-none-elf`,
`riscv32imac-unknown-none-elf`, `riscv32imafc-unknown-none-elf`) checks/builds.
A-core, TEE, HMI, UIO, Cog, WebKit, and Yocto/OpenSTLinux flows are Linux/SDK oriented.

## Workspace Shape

| Layer         | Crates                                                                                                                                                         |
| ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Kernel        | `consortium-core` (regions, descriptor header, doorbells, transport traits, `wait`, `codec`, `log`, `ipc`), `consortium-hal`, `consortium-macros` (+ `-impl`)  |
| Toolchain     | `consortium-data` (schema and databases), `consortium-cfg` (validation, lowering, emitters, `dts`), `consortium-builder`, `csti` (in `crates/consortium-cli/`) |
| Support       | `consortium-pac-imx9`, `consortium-pac-stm32mp2`, `consortium-hal-imx9`, `consortium-hal-stm32mp2`, `consortium-pmi-scmi`, `consortium-pmi-cmse`               |
| Communication | `consortium-ipc-transport-memory`, `consortium-ipc-transport-uart`, `consortium-ipc-transport-fdcan`, `consortium-dbg`                                         |
| Expansion     | `consortium-tee`, `consortium-hmi` (bridge, `input`), `consortium-hmi-webkit` (with the `cog` wrapper), `consortium-hmi-pocket`, `cogcore-sys`                 |
| Composition   | `consortium-runtime-app`, `consortium-runtime-mcu`, generated `consortium.gen.rs`                                                                              |
| Examples      | `examples/melt-pot/*` for i.MX93, i.MX95, and STM32MP25 app/MCU/TA/shared message crates                                                                       |

The root workspace includes `crates/*` and `examples/melt-pot/shared`. Per-endpoint
example crates under `examples/melt-pot/{imx95,stm32mp25}/{app,mcu,ta}` (and
`imx95/mcu-scmi`, the SUP-B2.4 SCMI check firmware) are excluded
because the builder pipeline generates `src/consortium.gen.rs` for them and resolves
their artifacts outside plain workspace `cargo check`.

## Codecs

`consortium_core::codec` has no default codec feature. Available families are
feature-gated on `consortium-core`:

- `postcard` exposes `PostcardCodec`.
- `prost` exposes `ProstCodec`.
- `rkyv` exposes `RkyvCodec`. Decode validates on both paths: `rkyv::access` with
  `alloc`, `rkyv::api::low::access` (no shared-pointer map) without it (`COM-A1`).
  There is no unvalidated path and no `TrustedArchive` marker.

`CodecFor<T>` owns the associated `Decoded<'buf>` type, so channel and TEE code should
avoid assuming decode always produces an owned `T`.

## IPC Core

The current IPC trait stack is:

```text
Doorbell       - hardware/software signal for waking a remote processor
SendTransport  - byte send half; writes bytes and rings the doorbell
RecvTransport  - byte receive half; waits for the doorbell and reads bytes
Connect        - readiness rendezvous with the remote end, run before traffic
Split          - full-duplex transport -> owned send and receive halves
CodecFor<T>    - serialization family for a message type
Protocol       - an endpoint's Tx and Rx message types and their codec
Sender/Receiver - typed endpoint over one transport half
Transceiver<P, Tr> - typed send/receive endpoint over a Protocol and a Split transport

AckSendTransport - optional: a send that resolves once the peer has taken the message
TrySend/TryRecv  - optional: a frame-atomic hand-off that never waits
```

The transport traits (everything above except `CodecFor`, `Protocol`, `Sender`,
`Receiver` and `Transceiver`) are defined at `consortium-core`'s root and re-exported by its `ipc`
module, so subsystems beside IPC — SCMI (`SmtTransport`), the debug ring
(`RingWriter`/`RingReader`) — share them without depending on the channel layer.

**The non-waiting pair is the common base of every memory-backed link.**
`TrySendTransport`/`TryRecvTransport` hand one frame over in one synchronous step
and report an occupied buffer (or an empty one) as `TryError::WouldBlock`, never
waiting and never truncating, so they are callable from an ISR, a `defmt` logger,
or a panic handler. A transport implementing them gets its async form from
`consortium_core::wait::park_until` (check, arm the doorbell line, poll once,
re-check, park — the one implementation of that ordering) and a blocking form from
`wait::spin_until`, which takes an `expired` closure because a blocking call cannot
be wrapped in an outer timeout. `SharedMemoryTransport` implements the pair; its
async `send` still reports an occupied slot as `Error::NoChannel`. Wired transports
(UART, FDCAN) do not implement it: a frame longer than the FIFO cannot be handed
over atomically.

`consortium-core` is `no_std` unless `std` is enabled; `std` makes `MaybeSend` require
`Send` and implies the `log-tracing` backend, `defmt` implies `log-defmt`, and the two
`log-*` features select a logging backend alone. Keep core traits usable from
firmware-side code.

`Sender<T, Tr, C>` and `Receiver<T, Tr, C>` do not allocate. Callers provide a
`&'static mut [u8]` scratch buffer sized for the transport MTU. `Sender` methods require
`SendTransport`; `Receiver::recv` requires `RecvTransport` and returns the codec's
`Decoded<'_>` directly, so a zero-copy value (rkyv's `&Archived`) borrows the scratch
buffer through `&mut self`. Errors are `ChannelError<C::Error, Tr::Error>`.

`Connect` is the standard bring-up entry point for transports that must agree with a
peer before carrying traffic. It is deliberately narrow: it means "wait until the far
side is ready", so it is async, it has no timeout (callers own the deadline), and it is
called once before any send/recv and before `split()`. Its associated `Params` carries
only what is negotiated; anything identifying the link belongs in the constructor.
`SharedMemoryTransport` implements it per `Side` (the primary publishes the descriptor
and confirms the secondary's session after validation). Generated channels include
a structural fingerprint in `DescriptorLayout`, built from each message type's
`Schema` (`#[derive(IpcSafe)]` implements it; `prost` messages take
`#[derive(Schema)]`). UART and FDCAN instead exchange a 16-byte hello as control
frames (UART: the complemented channel byte; FDCAN: the reserved header kind),
which their data paths drop. Each side sends a hello with a run nonce and finishes
on the peer's hello (which it acknowledges) or on an acknowledgement echoing its
nonce, so the side that starts first, whose hello nobody heard, still connects.
Local bring-up is _not_ `Connect`: peripherals keep constructor + config +
typestate, and their ordering stays in `consortium-cfg`'s generated `init()`; doorbells
keep `bind_service`.

`Transceiver<P: Protocol, Tr: Split>` wraps a `Sender` over `Tr::Tx` and a `Receiver`
over `Tr::Rx` (`TxOf<P, Tr>` / `RxOf<P, Tr>`). `Protocol` names `Tx`, `Rx` and `Codec`
once per endpoint; `Split` is how every transport (memory, UART, FDCAN) hands out its
owned halves, with no bound on them, so code that uses a half states the bound it
needs. `Transceiver::split_from(transport, chan_tx, chan_rx, tx_buf, rx_buf)` splits
and builds both; `Transceiver::new` pairs halves already built. The memory endpoint's
`Instance` has `Protocol` as a supertrait, so a generated channel marker is its own
`P` and `Connected<T>` is `Transceiver<T, InstanceTransport<T>>`.

`IpcSafe` rejects address-space-local constructs such as pointers, references, function
pointers, `usize`, and `isize`. Add reusable `syn`/AST helpers to
`consortium-macros-impl`'s `helpers` module; keep domain-specific derive logic in that
macro's own module, behind its family feature on `consortium-macros`.

### UART IPC

The UART family is the first wired, Type-B transport: byte arrival is the notification,
so it has no separate `Doorbell` or `Side`. `consortium-ipc-transport-uart` implements
the shared protocol as `COBS(chan | payload | CRC32-LE) + 0x00`, with one logical
`Chan` per transport and explicit RX/TX scratch buffers derived with `rx_buf_len()` and
`tx_buf_len()`.

The crate defaults to `std`. The transport is written once against its own
`MaybeSend`-bounded `UartRead`/`UartWrite` seam (`io.rs`), and `std` only selects which
blanket impl backs it: Tokio `AsyncRead`/`AsyncWrite` (`Unpin + Send`) under `std`,
`embedded-io-async` (0.7) without. The two blankets cannot coexist, hence the feature.
Both backends live in the same crate: the `unix` feature (implies `std`) adds a `unix`
module that opens raw 8N1 `/dev/tty*` devices with `tokio-serial` and provides
pseudo-terminal pairs for tests. On firmware it takes any `embedded-io-async` driver.
The crate has no chip code and no chip features: both chip HALs implement
`embedded-io-async` on their `uart` drivers, so the application (or generated `init()`)
takes `BufferedUart` from the chip HAL and passes its halves in;
`tests/loopback_embedded.rs` compiles both HALs' halves into the transport as
dev-dependencies. The
`BufferedUart` RX path is IRQ-buffered: the application binds the UART line to
`uart::BufferedInterruptHandler<T>` with the HAL's `bind_interrupts!` macro and passes
the binding to the constructor. The handler drains the FIFO into a ring between
transport polls; TX stays direct interrupt-driven. Use `BufferedUart::new` with
static storage or `BufferedUart::with_buffer` for a borrowed receive ring.
`consortium-runtime-mcu` re-exports the transport behind its `ipc-uart` feature.

### FDCAN IPC

The FDCAN family is the second wired, Type-B transport, and differs from UART in three
ways worth knowing before touching it.

First, **there is no `embedded-io-async` seam**: `embedded-can` 0.4 is blocking/`nb` only,
and a bus carries frames rather than bytes. The kernel therefore declares the
`CanTx`/`CanRx`/`CanErrorType`/`CanFrame` seam in `consortium_hal::bus::can` (with
`CanFrame` blanket-implemented for every `embedded_can::Frame`), each chip HAL implements
it on its own `can::CanTx<'_, Async>`/`can::CanRx<'_, Async>`, and
`consortium-ipc-transport-fdcan` re-exports the traits. The seam is in the kernel, not
the transport, so the chip HALs need no newtypes (architecture rule 3).

Second, **there is one impl family, not two**. `embedded_io_async`'s futures cannot be
proven `Send` generically, so a transport generic over a foreign IO trait would need
parallel `std`/`no_std` impls; because the seam's futures are declared `MaybeSend`, the
bounds live on `CanTx`/`CanRx` and one set of transport impls serves both (UART does the
same with `UartRead`/`UartWrite`). Under `std` a chip HAL's halves must therefore be
`Send`, which is why STM32MP2's keep the `CAN_SRAM` base as an address, not a pointer;
`tests/chip_halves.rs` checks both HALs. `tests/loopback.rs` runs unchanged under
`--no-default-features`, which is the evidence for that claim — keep it that way.

Third, **there is nothing to frame or checksum**: the controller already delimits frames and
CRCs them, so the framing layer only segments and reassembles. One header byte per frame,
`[kind:2 | low:6]`, where `low` is a payload length on a `Single` and a wrapping sequence
number on a `Continue`; a `First` frame spends two more bytes on a `u16` total length. The
`Single` length is explicit rather than implied by the DLC because CAN FD quantizes the DLC
above 8 bytes, so a short FD frame arrives padded. For the same reason the transmit path
pads each segment up to a representable length (`padded_len`) before calling
`CanFrame::build` — a no-op on classic CAN, required on FD, and invisible to the receiver.

`Chan` does not go on the wire. Each half binds a CAN identifier — the transmit half stamps
it, the receive half drops anything else — and the two directions must use different ones,
since both halves see every frame on the bus. `FdcanTransport::new` rejects equality with
`Error::SameIdentifier`; a controller in loopback/self-reception mode echoes every frame
back, so a shared identifier would self-reassemble. `FdcanTransport::new_filtered` hands the
controller factory an exact receive filter to apply through `Config::filters`. The receive
half also checks identifiers in software.

Corruption is not an error, as in UART: a foreign identifier, remote frame, reserved kind,
sequence gap, orphan continuation, or over-MTU length is logged, drops the partial message,
and resynchronizes on the next `Single`/`First`. `Error` has no `Eof` — a CAN bus has no peer
to close it.

Only the receive half takes a buffer (`rx_buf_len`); frames are fixed-size, so the transmit
path stages each one on the stack. There is no `tx_buf_len`.

The crate has no chip code and no chip features: split the chip HAL's `Can<'d, Async>`
and pass both halves to `FdcanTransport::new`. It installs no `#[interrupt]` handlers: the application binds the line
(i.MX `CANn`, STM32MP2 `FDCANn_IT0`) to the HAL's `can::InterruptHandler<T>` and passes
the binding to `Can::new`. `consortium-runtime-mcu` re-exports the transport behind `ipc-fdcan`.

Both chip HALs split `Can` into `CanTx`/`CanRx` halves with separate wakers.
STM32MP2 receives into an eight-element FIFO and i.MX 9 uses the 20-element enhanced
FIFO. Both support exact hardware acceptance filters, opt-in FIFO-ordered transmit
buffers, and CAN FD through `Can::new_fd`. For a custom STM32MP2 message RAM partition,
use `can::region_bytes(&config, fd)` to size the instance's reservation.

### Shared Memory IPC

Shared memory is split across two crates:

- `consortium-core` defines the `Region` trait and concrete `UncachedRegion`
  and `CachedRegion` types. `UncachedRegion` represents a non-cacheable mapping;
  `CachedRegion` performs AArch64 or Cortex-M7 data-cache maintenance.
- `consortium-ipc-transport-memory` defines the `CIPC` descriptor layout, channel table,
  slot header protocol, descriptor init/complete helpers, and
  `SharedMemoryTransport<S, D, R>`.

`SharedMemoryTransport` is generic over a `Side`, a `Doorbell`, and a region implementing
`RegionSharedMemoryTransportable`. Currently `UncachedRegion` and `CachedRegion` implement that
transport marker.

The descriptor uses absolute channel directions (`PrimaryToSecondary` and
`SecondaryToPrimary`) and resolves them relative to the `Side` type. `Primary` is the
Linux/A-core convention, and `Secondary` is the firmware/M-core convention in current
examples and tests. Slot starts and strides are 64-byte aligned so independently
written directions never share a maintained cache line; manifest validation ensures
each window contains the aligned descriptor and bidirectional slot pair. Generated CM7
initialization invalidates and enables the data cache when any channel sets
`config.cache = true`.

`SharedMemoryTransport::split()` returns `SharedMemoryTransportTx` and
`SharedMemoryTransportRx`. Use these halves when building a simultaneous `Sender` and
`Receiver` from one transport.

**Acknowledged sends are opt-in and additive.** `SendTransport::send` is fire-and-forget
on every channel and always will be; a channel built with `new_acked` (from
`config.ack = true`) also implements `consortium-core`'s separate `AckSendTransport`, whose
`send_acked` resolves only once the peer has drained _that_ slot and reports
`Error::PeerIntegrityError` when the peer took the message and rejected its CRC.

Two flags carry this, at two levels, and conflating them is the mistake to avoid. The
descriptor channel entry's `FLAG_CHAN_ACK_CAPABLE` is a _capability_ — "both ends wired
acknowledgement lines" — agreed once in the handshake so a mismatched pair fails at
`connect` with `DescriptorError::AckMismatch` rather than hanging. Whether an individual
message wants acknowledging is `FLAG_ACK_REQUESTED` in that message's _slot_ header, set
by `send_acked` and never by `send`, so a capable channel costs nothing extra for
fire-and-forget traffic. The receiver rings for exactly the messages that asked —
including on the integrity-error path, since a corrupt frame still frees the slot and a
parked sender must be woken either way.

Acknowledgement takes **its own pair of doorbell lines**, one per core, rather than reusing
the data lines. Every line carries exactly one waiter: the hardware doorbells hold a single
`AtomicWaker` per line, arm and disarm it unrefcounted, and _consume_ the status on the
first poll, so one edge reaches one waiter no matter what. The receive half is already
parked on the data line. Reclaiming those two channels would mean reworking per-line waker
fan-out, arm/disarm refcounting, and status acknowledgement in the `bell` protocol —
deliberately not attempted.

Three behaviours worth knowing: two peers both awaiting an acknowledgement with neither
draining the other direction deadlock (the acknowledgement comes from the peer's receive
path, so it must be running); a cancelled `send_acked` loses the confirmation, not the
message; and a plain `send` in flight makes `send_acked` return `Error::NoChannel` rather
than park, because an unacknowledged message frees its slot silently and there would be no
edge to wait for.

Shared-memory tests live under `crates/consortium-ipc-transport-memory/tests/` and cover
sync descriptor layout, Tokio futures, split halves, codec-backed channels, atomic-waker
no-std-shaped futures, Embassy-style polling, and end-to-end primary/secondary exchange.
Prefer extending these heap-backed or fake-doorbell tests before requiring hardware.

### Doorbells

Doorbells provide wakeup/signaling and should keep MMIO safety invariants documented.
All of them live in `consortium-core`, below IPC, so any subsystem that signals another
core (IPC, and SCMI-style platform management) uses the same bells. There are two kinds:

- **Type-A bells** — IPCC, MU, and (frozen) HSEM — live in `consortium_core::bell`,
  behind core's chip features (`mimx93`/`mimx95`/`mimx952`, `stm32mp21x`/`23x`/`25x`).
- **`consortium_core::gpio`** (feature `gpio`) is a single-channel GPIO doorbell. Both paths wait
  on a `GpioSignal` (a pending flag plus one `AtomicWaker`) that the application wakes
  from whatever observes the edge: its IRQ handler on firmware, a `bind_service` closure
  on Linux.

**A Type-A bell is one protocol over a per-block register model.** A block implements
only `unsafe trait BellHw`: `CHANNELS`, `PHYS_BASE`, `line(id)`, `ring`,
`raw_pending`, `ack`, `arm`/`disarm`, `asserted`/`disarm_all`, and a per-line `waker`
table, where status bit `n` is channel `n`. Everything else is written once in
`bell/mod.rs`: `BellA<H>` implements `Doorbell` and `ChanValidate` (one bounds check),
`LineWait<H>` is the one wait future, and `service_interrupt::<H>()` (no_std) /
`BellA::service_interrupt()` (std) is the one ISR core, which masks every asserted line
**before** waking. Fences, critical sections, and waker registration belong to the
generic — a `BellHw` impl never does them. `std` and `no_std` share one wake mechanism:
each block's per-line `AtomicWaker` table (`BellHw::waker`), woken by the firmware vector
or by the UIO IRQ task alike; there is no Tokio `Notify` in the bells. The protocol,
and why each step of its poll order is load-bearing, is documented on `bell/mod.rs` and
tested once against an in-memory `FakeBell` in `bell/tests.rs`; a block's own tests only
check its register mapping. Read both before changing any block.

- `bell::ipcc` — STM32 IPCC (`stm32mp21x`/`23x`/`25x`); `IpccDoorbell<S, N>`. `ring`
  reports `BellError::Busy` while the previous signal is unconsumed. The recommended
  STM32MP2 doorbell, and the first validated on hardware.
- `bell::mu` — NXP i.MX MU (`mimx93`/`mimx95`/`mimx952`, mutually exclusive); `MuDoorbell<S, N>`.
  Channels `0..4` are GI lines and `4..8` RF lines (`MuLine`); neither reports `Busy` — a
  pending GI is idempotent and an RF ring whose `TRn` is still full is skipped.
  `consortium_hal_imx9::bell::mu` also opens the window's i.MX 93 LPCG clock gate. Validated on i.MX 93
  hardware (September 2026, before the `bell` port).
- `bell::hsem` — STM32 HSEM (`stm32mp23x`/`25x`); `HsemDoorbell<S, 1>`. Frozen: prefer
  IPCC. `ring` is a 1-step read-lock then unlock, and reports `Busy` when another core
  holds the semaphore. `S` is the interrupt bank (`Tertiary` is C3). Not validated on
  hardware.

The `bell` ports kept each block's register sequences but changed how they are driven
(one generic wait/ISR, and `disarm_all` masks with one read-modify-write per register),
so earlier bring-ups need a re-run on the current code before they count for it.

Core's chip features select the Type-A register layouts and base tables. Each chip HAL
forwards its chip selection to core and its PAC. Firmware uses
`consortium_hal_imx9::bell::mu` or `consortium_hal_stm32mp2::bell::{ipcc, hsem}`,
which consume the peripheral singleton and check the instance at compile time. MU
also checks the window type. The Linux runtime selects the chip on core and uses
`BellA::new_mapped` with UIO.

Plan: `docs/book/src/dev/support/hal/sup-c1-stm32mp2.md`.

**A bell's `Side` is its register window or bank, not the transport's descriptor role.**
For an i.MX MU, `Primary` means MUA and `Secondary` means MUB — which half of the block
this core drives — while `SharedMemoryTransport`'s `Primary`/`Secondary` is the
shared-memory protocol's role, chosen by the manifest's `primary`/`secondary`. On both
i.MX 93 and i.MX 95 the A-core is on MUA and the M-core on MUB, so they coincide for the
documented `primary = "linux"`, but a manifest that swaps the roles keeps the windows.
`impl_channel!` takes the two as independent type parameters and `consortium-cfg` lowers
them separately: the window comes from each party's `window:` field in the chip database
(`Transceiver::doorbell_window`), the role from the manifest. Conflating them fails
the HAL MU constructor's `MuWindow<Side = S>` bound. The i.MX 93 CM33's chip map exposes both
`MU1_MUA`/`MU1_MUB` (and MU2's), so the database, not the dump, picks MUB. A
single-window block (HSEM, IPCC) has no `window_length` and its marker keeps meaning the
core bank, so it still follows the role.

`Doorbell::wait` is RPITIT (`-> impl Future<Output = Result<Chan, Self::Error>> + MaybeSend`),
like `SendTransport`/`RecvTransport`. `LineWait` is a named future because its `Drop`
disarms its line on cancel (a `select!` timeout, a dropped `recv`) — **disarm only**,
never acknowledge, or an unconsumed notification is lost. The trade is that the future
type is unnameable through the trait, so a receive loop holds it as a local across an
`.await`. `consortium_core::wait::park_until` is the one implementation (the
shared-memory transport and the SCMI agent drive every wait through it), and its
ordering is
load-bearing — create the wait future, poll it **once** through a `poll_fn` to register
the waker, re-scan the slots, and only then park on it. Awaiting it directly registers and
parks in one step, which reopens the lost-wakeup race the `RacyDoorbell` test covers (the
fan-out `notify_waiters()` stores no permit).

No doorbell installs `#[interrupt]` handlers, and none exposes an `rt` feature.
`consortium-cfg` **generates** each Type-A vector into `consortium.gen.rs`'s
`__consortium_vectors` module from the manifest, alongside the time-driver vector, as
`bell::service_interrupt::<bell::<block>::<Block><S, N>>()` — the window is
`BellHw::PHYS_BASE`, so no MMIO base appears in generated code — and binds the AP side
with `uio.bind_service(move || db.service_interrupt())`. Enable the _HAL's_ `rt` feature
(`consortium-hal-*/rt`) so the `#[interrupt]` macro and PAC vector table are available to
that code. A core the chip PAC's shipped interrupt table does not describe (STM32MP2's
CM0+) has no `Interrupt` variant to name and keeps writing its vectors by hand. The
relevant vectors are HSEM and IPCC1_RX/IPCC2_RX (non-secure), and the MU lines a core
drives (i.MX93 CM33 `MU1_B`/`MU2_B`; i.MX95/952 CM7 `MU5_A`/`MU7_B`/`MU8_B`).

## Platform Management (PMI)

PMI is how a core obtains clocks, pins, power domains, and resets it does not own. (Not
HMI: PMI is the platform's control plane.) On STM32MP2 and i.MX 93 a controller core
writes those registers itself; on i.MX 95/952 the System Manager owns them and the M7
must ask over SCMI; RISC-V platforms may answer RPMI. The design note is
`docs/book/src/dev/support/pmi/index.md`.

**The claim seam** (decided 2026-12-08; HAL side implemented 2026-12-10, SUP-C1.3a) in
`consortium-hal::claim`:

- **The trait.** `ClaimBackend` has `clock_enable`/`clock_disable` over a per-chip
  `ClockKey` (the RCC gate, the LPCG offset, or the System Manager clock id), with
  `PadApplier` as its supertrait. Enable and disable only: no rate operation.
- **The HAL side.** `Claims<N>` is the backend slot plus per-key reference counts;
  each chip HAL keeps one static behind `claim::install`/`take` (refused while any
  claim is held). On STM32MP2, safe constructors call `claim::check::<T>()` (the RIF
  CID filter) and every constructor `claim::enable::<T>()`, keeping the returned
  `Claim` guard as a field so the gate is released after the driver's `Drop`; split
  halves each hold a reference, and the time driver and doorbells never release.
  The built-in path sets `EN` and `LPEN` (a clock gated in sleep stops an async
  driver in WFI) and restores the bits it found. A refusal is each driver's
  `ConfigError::NotGranted(ClaimError)` or a `ClaimError`, so raw constructors are
  fallible. `assign_pins!` goes through the installed backend. GPIO pins claim their
  bank's clock first (SUP-C1.5a). On i.MX 93 the CMSE clock claim also clears the
  gate's CCM root `OFF` bit, which Linux's `clk_disable_unused` sets on every root
  no Linux driver holds, and never sets it again; the HAL's CCM rate read ignores
  `OFF`. On i.MX 93 every constructor claims its LPCG
  through the seam (MU and LPIT1 for good), with no built-in fallback
  (`ClaimError::NoBackend`): generated `init()` installs `consortium-pmi-cmse`'s
  `Cmse`, or `hal-imx9::claim::Registers` for the all-secure opt-out (SUP-C2.6).
  On i.MX 95/952 the key is the instance's System Manager clock id (`SCMI_CLOCKS`
  in the generated map, SUP-C3.3), claimed with `CLOCK_CONFIG_SET`, except a
  shared root: LPIT1's BUSAON is read but never gated, since the M7 holds no `SET`
  right on it. GPIO banks have no System Manager clock, so their pins claim nothing.
- **The backends** depend on `consortium-hal`, never the reverse:
  - STM32MP2: built-in registers (the RIFSC CID check, then `rcc::enable`);
  - i.MX 93: `consortium-pmi-cmse`, the generated secure stage plus CMSE services,
    written by hand in assembly because the CMSE ABIs are not stable Rust. For a
    `remoteproc` restart to work, the stage grants non-secure code only system TCM
    blocks 3–14 (`RAM`) and 20–28 (`RAM2`), and CCM/ANATOP's MBC policy keeps secure
    write access (`0x6644`); other blocks or `0x0044` reset the SoC on the next start
    (FRDM P7, 2026-12-21, cause unknown). Don't widen either without a P7 rerun;
  - i.MX 95/952: `consortium-pmi-scmi`, sharing one client with user code's provider.
- **Rate requests** (extended 2026-12-10). A `clock = <Hz>` request or pinned `source`
  on a controller-core peripheral is `CFG0811` on every family, i.MX 95/952 included:
  the seam gates and ungates, never sets a rate or parent. A `[clock.<node>]` entry
  with settings describes what the board's firmware (or Linux) programs and claims
  nothing. A rate the controller core needs is its firmware's to change (decided
  2026-12-10): over its own IPC channel to the A-core application, or on i.MX 95/952
  with `ClockProvider::set_rate` on `consortium-pmi-scmi` (the snippet keeps the M7's
  `exclusive` right for this). Consortium standardizes a path only on demand.
- **Claim site** (decided 2026-12-08): driver constructors call `claim::enable::<T>()`
  and `Drop` releases. Generated `init()` only installs the backend, and a refusal is
  `ConfigError::NotGranted`.

Plans: `docs/book/src/dev/support/pmi/secure-stage.md` and the
`hal/stage-c-*.md` pages.

`consortium-hal::pmi` holds the user-facing seam: `ClockProvider`,
`PinctrlProvider`, `PowerProvider`, and `ResetProvider`, each async (RPITIT +
`MaybeSend`, `&mut self` — one request per handle) over opaque `u32` identifiers
(`ClockId`, `PinId`, …) that the backend numbers. It was the `consortium-pmi` crate
until 2026-12-10, merged so both seams (`claim` for drivers, `pmi` for user code)
live in one crate; `consortium-hal`'s `std` feature makes `MaybeSend` require `Send`.
Backends are split by mechanism, not chip: `consortium-pmi-scmi` (the SCMI spec)
and `consortium-pmi-cmse` (Armv8-M TrustZone). Neither depends on a chip HAL; chip
data reaches them as keys from the chip HAL and tables from `consortium-cfg`.

`consortium-pmi-scmi` is the SCMI agent, layered like the spec: `header` (message id
7:0, type 9:8, protocol 17:10, token 27:18), `status` (0 … −12, vendor codes at −128 and
below with NXP's −129 named `CrcError`, plus `Unknown`), `smt` (the Shared Memory
Transport window over any `Region`: status at 0x04 with free/error bits, NXP
`impStatus`/`impCrc` at 0x08/0x0c, flags 0x10, length 0x14, header 0x18, payload 0x1c),
`transport::SmtTransport<R, D>`
(the window plus doorbell as a Consortium transport), and `client::Client<R, D>` over
any `Doorbell`. `SmtTransport` is built on core's non-waiting pair:
`try_send_message` writes a request into a free channel and rings (`WouldBlock` while
the platform owns it), `try_recv_message` reads the reply once the platform frees the
channel (`WouldBlock` until then, and with no request outstanding — the free bit alone
cannot tell "replied" from "nothing sent"). Its waiting forms are core's helpers over
that attempt: `recv_message` is `park_until` on `Completion::Doorbell(line)` or a
yield-between-polls loop on `Completion::Poll`, and `blocking_recv_message` is
`spin_until` with a caller deadline. The message API keeps the header apart from the
payload so a pinctrl request (up to ~2 KB) is written straight into the window;
`TrySendTransport`/`TryRecvTransport` are thin adapters viewing the same exchange as one
`header | payload` frame. `Client::call` builds the header, maps a busy channel to
`Error::ChannelBusy`, waits through the transport, and checks the response echoes the
request's protocol, message, and token. `Client::blocking_call` is the same exchange
for code with no executor; a missed deadline is `Error::TimedOut` and leaves the
channel busy until the platform frees it. BASE, CLOCK, PINCTRL, POWER, and RESET are
implemented;
`CLOCK_CONFIG_SET` queries the clock protocol version once and sends the 12-byte layout
from 3.0 on, as Linux does. Message ids and payloads were checked against Linux's
`drivers/firmware/arm_scmi`, and Base and Power also against Arm's `arm-scmi` crate
(a reference, not a dependency); keep them checked against a source, not memory.

Every window access is an aligned 32-bit volatile load or store, because the i.MX MU
SRAM is ECC-protected and a byte store becomes a read-modify-write; an odd-length
payload's last word is padded locally. `Smt::new` leaves `impStatus`/`impCrc` alone.
`Smt::with_check(region, SmtCheck::Crc32)` is for System Manager channels configured
`check=crc32`: it writes kind 3 and the CRC over header and payload, and verifies both
on the reply (`ProtocolError::SmtCheckMismatch`/`SmtCrcMismatch`). The CRC is the
System Manager's `CRC_Crc32` (IEEE CRC32, nibble table), implemented locally so the
controller core does not carry a 1–16 KiB table; its vectors come from that C code.
`try_recv_message` fences (`Acquire`) between seeing the free bit and reading the
reply. A message longer than the window is refused before anything is written; the
System Manager's 128-byte buffers take 104 (header plus 100 payload bytes), so a large
pinctrl request must be split to the window.

The i.MX 95/952 record is the chip database's `platform.scmi` (MU5 window `a`, lines
0–2, SMT buffers at canonical `0x04611000` + 0x80 × n, which the M7 reaches through the
non-secure peripheral alias at `0x44611000`, `check: crc32`); `consortium-cfg` reserves
those for `Owner::Platform(ScmiAgent)` and rejects an `[[ipc.channel]]` that claims them
(`CFG0702`). The plan is `docs/book/src/dev/support/pmi/sup-b2-imx95-binding.md`.

The BASE check of that binding passed on an FRDM-i.MX95 on 2026-12-07 (SUP-B2.4; firmware
`examples/melt-pot/imx95/mcu-scmi`, manifest `Consortium.scmi.toml`, graded as `HIL S1`
by `scripts/hil/run.sh imx95 dist-scmi`). It showed agent 1 `M7`, the same answers
polled and doorbell-completed, and a corrupted CRC refused with −129. Compare SCMI name
fields only up to their NUL, because the System Manager leaves the bytes after it as
residue. The same firmware's `HIL S2` checks the agent's clock, pin and peripheral rights
against the tables imx-sm generates from `mx95frdmrpmsg.cfg`, and passed the same day:
clock permissions, an enable/rate/disable on LPUART3, `Denied` on LPI2C1's clock and
`UART1_RXD`, and bus errors on LPUART1 and LPI2C1 caught with `CCR.BFHFNMIGN` under
`FAULTMASK` instead of faulting the core.

Generated M7 `init()` builds the agent from that record (SUP-C3.1, `analysis::scmi` and
`emit::rust::scmi` in `consortium-cfg`) right after `<hal>::init()`: `bell::mu` on the
`MU5_MUA` singleton, the buffer at the core's alias, one blocking, polled BASE
`PROTOCOL_VERSION` (a silent System Manager panics `init()`), then a `SharedClient`
(`consortium-pmi-scmi::shared`). Its `ScmiClaims` handle is installed with
`claim::install` before any driver; `Peripherals::PLATFORM` is the `ScmiPlatform`
handle (the async providers, doorbell-completed, typed `PlatformProvider`). Each request
leases the client for one exchange, so the two users never interleave: a request while
the other holds it is `ClaimError::Busy` / `Error::ChannelBusy`. `ScmiClaims` polls for
its blocking calls and restores the client's completion. The MU5 completion line joins
the doorbell vector table, so `MU5_A` is a generated vector. The blocking helpers are
typed methods on `Client` (`blocking_protocol_version`, `blocking_clock_enable`/
`_disable`, `blocking_pin_setting`, `blocking_pin_configure`); the provider traits stay
async.

`ScmiClaims` is also the pad applier (SUP-C3.2), once given the chip HAL's
`pinctrl::IOMUXC` (`IomuxcLayout`: daisy base `0x408` on i.MX 95, `0x460` on i.MX 952,
plus the pad-control encoder), so `assign_pins!` is emitted for the M7 as on STM32MP2.
The System Manager accepts only NXP's OEM pinctrl types — `MUX` 192, `CONFIG` 193,
`DAISY_ID` 194, `DAISY_CFG` 195 (`sm/rpc/scmi/rpc_scmi_pinctrl.c`) — never the spec's
standard ones, and forgets a `DAISY_ID` at the end of its message, so the splitter keeps
it with its `DAISY_CFG`. Pin id is the mux offset / 4. `CONFIG` replaces the whole pad
word, so partial settings read it first with `PINCTRL_SETTINGS_GET`.

Rates (SUP-C3.3/C3.4): `CLOCK_RATE_GET` needs no right in imx-sm, so generated `init()`
reads every clock the M7 uses or `expect`s with a polled `ScmiClaims::clock_rate`, right
after the agent, checks them under `Config::clock_check`, and installs
`hal-imx9::clock::Clocks`. `T::frequency()`, the generated `HwConfig` rates and the
LPIT1 time driver read that snapshot, never live; there is no `LPIT1_RATE`. With a
controller endpoint, a checked `expect` on a node with no System Manager clock id is
`CFG0805`.
Not built yet: the platform/server role, notifications and delayed responses, NXP vendor protocols, a
register backend, and RPMI.

`tests/fake_server.rs` drives the agent against a scripted platform over a heap-backed
`UncachedRegion`; extend it before reaching for hardware. Under `defmt`,
`Doorbell::Error` must be `Format`, so the host test's fake doorbell builds only
without it — lint the `defmt` configuration with `--lib`.

## HAL and PAC

`consortium-hal` is the firmware-side kernel crate: `no_std`, chip-agnostic and
architecture-neutral (no `cortex-m` dependency). It holds the singleton machinery, the
traits generated chip metadata and drivers agree on (`Peripheral`, `ClockControl`,
`InterruptSource`, `MonotonicTimer`), interrupt lines (`line::{Line, Irq}`) and typed
bindings, the `bus` seams, `claim` and `pmi`. Register access of any kind, the interrupt
controller included, lives in a chip HAL. Each chip HAL's `nvic` module drives the
Cortex-M NVIC (`enable`, `set_priority`, …, over `IrqNumber`: the PAC `Interrupt` enum or
an `Irq`), implements the kernel's `interrupt::InterruptController` as `nvic::Nvic`, and
exposes it as `interrupt::Controller`, which `typelevel_interrupts!` names for every line
type; `InterruptExt` is `nvic`'s too, re-exported from `interrupt`. Generated code calls
`<hal>::nvic::…`. A RISC-V HAL would put its PLIC/CLIC in the same place.

`consortium-pac-imx9` and `consortium-pac-stm32mp2` are generated `no_std` PAC crates.
Their chip features are `mimx93`/`mimx95`/`mimx952` (default `mimx95`) and
`stm32mp21`/`stm32mp257` (default `stm32mp257`), respectively. `just pac-regen` regenerates every PAC output end to
end — chip dumps and IR under `crates/consortium-data/database/{chip,peri}/`, the
per-family pin-mux/DMA-request databases under `database/signal/` (from
`STM32_open_pin_data` and MCUX's `fsl_iomuxc.h`/eDMA headers), the PACs'
`interrupts/` and `peripherals/`, and the HALs' `src/peripherals/<chip>.rs` — from the
vendor submodules, with the pinned chiptool (`just setup-chiptool`). `just pac-verify`
fails if the committed files differ from a fresh run. Corrections the parsers cannot
make are patches, each headed with its reason: `scripts/pac/patches/<submodule>/` for
vendor headers, `scripts/pac/patches/ir/` for the IR and chip dumps (applied before the
interrupt/singleton generators), and `scripts/pac/patches/generated/` for the Rust.
Never hand-edit the outputs; add or update a patch and re-run.

ST and NXP ball maps are inputs to the PAC pipeline. Keep them out of the
generated outputs. The usual database formatting applies.

After the IR patches, `scripts/pac/annotate_chips.py` adds up to three keys to each
chip-dump peripheral, read by `consortium_data::chipmap` as `PeripheralEntry::irqs`,
`::clock` and `::rifsc` (STM32MP2's RIFSC entry, from ST's ResourcesManager header): every
NVIC line the peripheral raises (with its `signal`, e.g. `FDCAN1_IT1`
→ `IT1`), and the clock gate this core opens for it (`rcc` per die from the CMSIS
header on STM32MP2, `lpcg` from MCUX on i.MX 93, `scmi` SM root ids on i.MX 95/952,
each with `shared`). An interrupt line that no rule or table entry accounts for fails
the run; attribute it, or mark it unowned, in the family's `IrqTable`. The i.MX 93
HAL's `clock::lpcg` reads the generated `LPCG` table in `peripherals/imx93.rs`, and
`just pac-test` checks those offsets against Linux's `clk-imx93.c`. The data's
consumers are SUP-C0.1 (enable/reset) and SUP-A3 (multi-line bindings); register versions are
deferred until a driver needs them.

The i.MX9 register IR is deduplicated by layout across families, in the order
i.MX 93, i.MX 95, i.MX 952 (`consolidate_identical_imx9_peripherals` in
`parse_nxp.py`). A block whose layout matches an earlier family's reuses that file —
`_v1` for the i.MX 93/95 shared layout, otherwise the `_<family>` file of the family
that introduced it — so a `_mimx95` file may also describe i.MX 952. Only a different
layout gets a file of its own (`_mimx952`), and only those blocks get a separate PAC
module (`<block>_mimx952.rs`), which `peripherals/mod.rs` mounts under the shared
module name when `mimx952` is selected. Descriptions are not part of the comparison.

The STM32MP2 register IR follows the same rule with MP25's CM33 header as the
reference (`emit_blocks` in `parse_stm32.py`), so every `_v1` file is MP25's layout.
MP23 and the CM0+ share that die and may only omit registers (MP23's header drops the
CFGRs of the instances it fuses off); anything more fails the run. MP21 is a die of
its own (RM0506): each of its blocks whose layout differs gets `_stm32mp21.yaml`, and
the generated ones (`rcc`, `i3c`) are mounted under the shared module name when the
PAC's `stm32mp21` feature is selected. `pac-test` fails if a generated block gains a
per-die IR file that `BLOCKS` and `peripherals/mod.rs` do not pick up, for either
family.

`consortium-hal-imx9` and `consortium-hal-stm32mp2` re-export the shared HAL and their
PAC crates (with `default-features = false`), re-export `interrupts`/`Interrupt` and the
`rt`-gated `#[interrupt]` macro, and expose ADC, CAN, DMA, GPIO, I2C, I3C, PWM, SPI,
timer, UART, and watchdog modules (STM32MP2 adds LPTIM; hal-imx9 adds `irqsteer` on
i.MX 95/952). As in Embassy, driver modules have no features: every one is always
compiled, and a binary pays only for what it constructs. Which core owns a peripheral is
settled by the manifest and the singletons, so a feature per driver would isolate
nothing. The Embassy time drivers are not features either: generated `init()` installs
the global `embassy-time-driver` (the features went in `CLN-C`). They also
own the chip-selection features forwarded to the PAC:
`mimx93`/`mimx95`/`mimx952` (hal-imx9, default `mimx95`) and `stm32mp21x`/`stm32mp23x`/`stm32mp25x`
(hal-stm32mp2, default `stm32mp25x`, where `stm32mp23x`/`stm32mp25x` both map to the PAC's
`stm32mp257`; MP23 is the same die and reference manual, RM0457, but mounts its own
generated singleton map without the instances its datasheet rules out, such as I2C3–6,
FDCAN3, LPDMA and IPCC2). i.MX 952 (`mimx952`) is a separate die, not an i.MX 95
variant: its WAKEUP-domain instances (LPUART3–8, CAN2/3, LPI2C3–8, TPM3–6, LPIT2, MU7/8)
sit at other addresses and it has no CAN4/5, so it has its own interrupt table and
singleton map; it shares i.MX 95's System Manager clock model and eDMA request numbers,
so drivers take the i.MX 95 paths (LPIT1's rate is read at boot, as on i.MX 95). Its MU block is i.MX 95's register map
with a new `VER` (`0x0406_000F`), the same party windows and interrupt lines, and the
same System Manager grants (DDR `0x88000000..0x8A000000` for the M7 and Linux, no
OCRAM for the M7); only MU7/MU8 moved, to `0x42050000`/`0x42350000` (IMX952RM Rev 2).
It is not yet validated on hardware. Keep these crates firmware-friendly: `no_std`, narrow unsafe blocks, and
chip-specific details inside the chip HAL rather than the shared HAL traits.

### Peripheral Singletons

Drivers take ownership of a peripheral, not its address. `<hal>::init()` hands out
the chip's singletons once as a `Peripherals` struct, and each driver's constructor
consumes the one it drives:

```rust
let p = consortium_hal_imx9::init();
let i2c = consortium_hal_imx9::i2c::I2c::new_blocking(p.LPI2C1, 24_000_000, i2c::Config::default())?;
let heartbeat = consortium_hal_imx9::gpio::Gpio::new(p.GPIO2).pin(0);
```

No driver takes an MMIO base and no constructor is `unsafe`. `peripherals::<NAME>::steal()`
is the escape hatch for bring-up outside `init()`; it carries the exclusivity obligation
the safe path discharges.

`src/peripherals/<chip>.rs` in each chip HAL is generated by
`scripts/pac/gen_peripherals.py` from the same `consortium-data` chip dumps that feed
`gen_interrupts.py`, and mounted by `lib.rs` as the private `chip` module. It declares
the singletons (`consortium_hal::peripherals!`) and invokes each driver's
`impl_<driver>!` macro with that instance's base and interrupt lines; the driver module owns the
macro, so the generated file is data only. `consortium_hal::peripherals!` is
`embassy_hal_internal::peripherals!` minus the per-type `defmt::Format` derive (one
`.defmt.*` link section per marker overruns the Mach-O section limit on `defmt`-enabled
macOS host builds) and minus the `no_mangle` once-guard (two chip HALs can land in one
binary, as they do in the `consortium-cfg` UI tests). Per-instance interrupt state lives behind
`Instance::state()`, and a migrated driver's handler is reached only through a binding
(`bind_interrupts!(struct Irqs { LPI2C1 => i2c::InterruptHandler<peripherals::LPI2C1>; })`),
not a `static` or a public `on_interrupt` function. i.MX9
eDMA channels have no dump entry, so the generator synthesizes `<CONTROLLER>_CH<n>`
singletons from the layout table in `dma.rs`; STM32MP2 dumps list channels directly.
Re-run the generator (not hand edits) after changing a chip dump.

### Interrupt Lines and IRQSTEER

Each driver's `Instance` carries `const LINES: Lines`, a struct the driver declares with
`consortium_hal::lines!`: one `Option<Line>` field per interrupt signal its block raises
(`can::Lines { irq, error }`, STM32MP2 `timer::Lines { irq, up, cc, brk, trg_com }`, …),
`None` where this core gets no such line. A `consortium_hal::line::Line` is `Nvic(n)` or
`Steered { input, output, line }`. `gen_peripherals.py` fills the fields from the chip
dump's `irqs` records through each binding's signal table and fails on a signal no table
maps; `just pac-test` checks every generated line against the dump. Code that must mask
only its own source takes `line.nvic()`, which is `None` for a steered line, since masking
an IRQSTEER output silences every input on it.

On the i.MX 95/952 CM7, NVIC lines 224 and up are the outputs of IRQSTEER, and sources the
chip dump numbers 240 and up are its inputs, 64 to an output (i.MX 952 routes ordinary
peripherals such as LPSPI9 and GPT2–5 only this way). `consortium-hal-imx9::irqsteer`
holds free functions over the chip's one block, not a driver: `enable(Steered)` unmasks
the input, enables the output and its NVIC line; `pending(output)` yields the asserted,
unmasked inputs for that output's vector to dispatch. Nothing is acknowledged there:
sources are level-sensitive and each peripheral's `on_interrupt` clears its own. The
register model (words indexed from the top, as Linux's `irq-imx-irqsteer.c`) passed on
all 10 outputs of an FRDM-i.MX95 by forcing inputs through `CHn_SET`, with no channel
enable needed. Steered source _n_ (240 and up) is input `n - 234`, not `n - 240`:
MU7_A (244), MSGINTR1 (246) and MSGINTR2 (247) asserted inputs 10, 12 and 13. The
generator (`Steer(first=240, base=234)`) and `consortium-data` use it; i.MX 952 is
assumed to number alike.
`consortium-cfg` generates a vector per IRQSTEER output used by manifest-owned HAL
drivers. Each vector reads pending inputs once and dispatches their typed handlers.
Generated Type-A doorbells require a direct NVIC line.

Typed bindings (SUP-A4) cover every driver with an async path, and passed on MP25 and
i.MX 93 hardware on 2026-12-05; the i.MX 95 I2C check waits for SUP-C, because its
System Manager does not grant the M7 LPI2C1. The plan is `docs/book/src/dev/support/hal/sup-a4-typed-interrupts.md`. I2C, in both HALs, is the
reference driver for the rest: `I2c<'d, M>` (STM32MP2 `I2c<'d, T, M>`) with `M` one of
`mode::{Blocking, Async}`, built by `new_blocking(peri, clock_hz, Config)` or
`new(peri, Irqs, clock_hz, Config)` (both return `Result<_, ConfigError>`). The async
constructor enables the line and keeps it in the driver, `Drop` disables the block and
that line, `SetConfig` reprograms it, and the async API exists only on `Async`.
`tests/interrupt_trybuild.rs` in each HAL covers the compile errors. `consortium-cfg`
emits one `Irqs` struct per covered core for its manifest-owned async drivers and
sets the CPU priority once per vector. UART binds both receive modes. Declare i.MX
eDMA ownership by channel singleton (for example, `[peripheral.edma5_2_ch0]`). SPI (`Spi<'d, M>`), I3C (`I3c<'d, M>`, which takes `clock_hz` as an
argument, not a `Config` field) and CAN (`Can<'d, M>`) follow the same shape in both
HALs, all erased; STM32MP2 CAN's constructors stay `unsafe` for the message-RAM window.
UART and CAN keep their line and half count in `State` because their halves split, and
their handlers do nothing unless an async driver is live. DMA, ADC, LPTMR/LPTIM and the
timer DMA paths are migrated too, and GPIO edges (SUP-D1, below); no driver keeps a
public `on_interrupt`.
The mode parameter has no default on any driver: `new` is defined only on the `Async`
type and `new_blocking` only on the `Blocking` one, so either infers its mode with no
annotation, while a signature naming the type spells it (`DmaChannel<'_, D, Async>`).
`consortium_hal::interrupt` holds the traits:
`InterruptController` and `typelevel::{Interrupt, Handler, Binding, InterruptSignal}`;
`typelevel::Interrupt` carries `IRQ` and `type Controller`. Each
generated map declares one type per PAC line (`typelevel_interrupts!`). Each
`impl_<driver>!` line entry is `field: Line::… => TYPE`, where `TYPE` is the line the
core takes the source on (a steered source's IRQSTEER output), and
`impl_signals!` turns that into `InterruptSignal<module::signal::field>`, checked at
compile time against the `Line`. `lines!` emits those `signal` markers. Each HAL's
`bind_interrupts!` defines the vectors as `#[unsafe(no_mangle)] extern "C"` functions
and accepts several handlers per line. `<hal>::interrupt::{enable_line, disable_line}`
act on a `Line`. Under `rt` the HAL root re-exports `cortex_m_rt::interrupt` (the
attribute only), since the `interrupt` name in the type namespace is now that module.

**GPIO edges (SUP-D1).** A `[gpio]` pin with `interrupt` on a controller core is assigned
with `gpio::assign_interrupt` as `Assigned<'static, gpio::InterruptMode<peripherals::PAD>>`,
and `Input::new(pin, Irqs)` builds `Input<'_, Async>` (`Wait`, plus `wait()` for the
manifest edge and polarity-aware `wait_for_active`/`_inactive`). The manifest edge is the
hardware edge, programmed once; a wait for an edge it does not cover is
`gpio::Error::EdgeNotEnabled`. Handlers clear flags and `EdgeSlot::record()`; a wait
completes only on a recorded edge after it armed, never on a mask bit, because Linux can
change those. STM32MP2 takes each pad on its `EXTI1_n` line (`InterruptHandler<PAD>`,
the CM33's `C2IMR1`; shared-register read-modify-writes rely on the line's RIF entry).
i.MX pins select the port's interrupt 1 (`ICR.IRQS`, bound as `GPIOn_1 =>
InterruptHandler<GPIOn>`), leaving interrupt 0 and `ISFR[0]` to `gpio-vf610`, and set
`ICR.LK` so Linux's probe cannot zero them; a locked pin's edge stays armed until reset.
On i.MX 93 the secure stage's pad claim also sets `ICNS.NSE1` (stage ABI 2). The CM0+
has no typed binding, so `interrupt` on its pins is `CFG0108`. Plan:
`docs/book/src/dev/support/hal/sup-d1-gpio-edges.md`.

GPIO, watchdogs, and the general-purpose timers take `Peri<'d, T>` through
their existing `new` constructors. GPIO pins keep the port singleton's lifetime
after the port handle goes out of scope. Timer mode wrappers and DMA rings carry
the timer's lifetime through conversions. Dropping the timer stops its counter.
STM32MP2's low-level `Timer::free` requires an owned singleton and hands off
the raw PAC handle with the counter in its current state.

### Typed DMA Requests

DMA requests are traits on channel singletons, as in Embassy. Each driver module
declares its request traits with `crate::dma::dma_trait!` (`i2c::TxDma<T>`,
`timer::Dma<T, C>`, `lptim::UpdateDma<T>`, …). The generated `peripherals/<chip>.rs`
then implements them through `dma_trait_impl!`, from the `dma` rows of
`database/signal/<family>.json`. The generator's per-family `DmaTable` in
`gen_peripherals.py` maps each signal to a trait, and fails on a signal it neither maps
nor skips. The impls follow each controller's routing:

- i.MX eDMA3 routing is fixed, so request _n_ is implemented for `DMA3_CH<n>` only.
- eDMA4 and eDMA5 route any request, so their impls are blanket over the
  `Dma4Channel`/`Dma5Channel` markers.
- STM32MP2 HPDMA impls are blanket over `dma::HpdmaChannel`. The MP25 LPDMA
  channels implement requests from their own table. The manifest reserves each
  channel, and the platform emitter stages its CID grant for OP-TEE.

Async DMA constructors take a typed completion binding. On i.MX, bind the
controller error vector once to `<Channel as dma::Instance>::ErrorHandler`.
It records and acknowledges errors for the controller's live async channels.
A shared eDMA source stays enabled until the last channel using it drops.
Use `new_with_polled_errors` for i.MX95 EDMA5_3, whose generated map exposes
completion inputs but lacks an error source; its pending futures re-wake on every
poll to check the error status, so the executor does not sleep while one is
outstanding. HPDMA handles completion and errors on the channel vector. Circular
streams need the interrupt handler to count buffer laps.

A one-shot transfer arms only the completion and error interrupts, once, at setup. Its
handler masks and wakes but leaves the flags for the future to clear, so a poll that
re-enables a source (as the STM32MP2 HPDMA future once did with half-transfer) re-fires
the vector on the still-set flag: MP25 took 20 entries for one transfer before the fix,
one after (`HWCHK-IRQ dma`, December 2026).

Drivers use `&mut DmaChannel<'_, D, Async>` with a bound such as `D: TxDma<T>` and read
`D::REQUEST`. A timer channel whose request depends on it is a marker value
(`timer::Ch0`, `lptim::Ch1`). The erased `AnyDmaChannel<'_, M>` keeps the raw
`unsafe` transfers that take an explicit `DmaRequest`. Both handles keep the
peripheral borrow until drop. `just pac-test` checks every generated impl
against its signal row, and `tests/dma_trybuild.rs` in each HAL covers request
mismatches.

Each chip HAL's `defmt` feature enables `consortium-hal/defmt`, `consortium-core/defmt`
and `embedded-hal/defmt-03`, and every public non-generic config, error and enum type
derives `defmt::Format` behind it (`#[cfg_attr(feature = "defmt", derive(defmt::Format))]`;
CAN `Frame` formats by hand). Give new public types the same derive.

`consortium_hal_stm32mp2::uid::uid()` (SUP-D2) reads the 96-bit ID from OTP words 5–7
through the BSEC shadow registers (`BSEC_BASE` in the generated chip map), checking
`OTPVLDR` and claiming the BSEC clock; `Uid::serial` matches U-Boot's `serial#`. On the
STM32MP257F-DK's OpenSTLinux image the M33 is denied BSEC: the read is an illegal access
(IAC ID 177) that OP-TEE turns into a panic and SoC reset (2026-12-21), so the DK's
runtime run leaves D3 out. On STM32MP2 any RIF-denied access resets the board this way
rather than faulting the core; the serial console shows the IAC ID. The i.MX 9 ID comes
from the ELE `GET_INFO` call (`SUP-D2.1`).

STM32MP2 support is cut 2 only. On STM32MP23/25, `init()` reads `DBGMCU_IDCODE` on the
M33 and panics on cut 1 (`REV_ID` `0x1000`). The CM0+ skips the check, and MP21 has no
cut 1.

Type-A firmware constructors in the chip HAL's `bell` module consume a
`Peri<'static, T>`. `mu` and `ipcc` check the singleton's instance number against
the returned doorbell type, and `mu` also checks the register window. The
constructors use core's `BellHw::PHYS_BASE` to preserve the register window and
security alias. See Doorbells for the Linux UIO path.

Generated `init(Config)` calls `<hal>::init()` once and moves fields out of it: to the
time driver, to IPC doorbells, or into the generated endpoint-local `Peripherals`
allowlist. The full HAL bundle never escapes generated init. The STM32MP25 CM0+ uses its
`IPCC2` singleton and supplies its doorbell vector by hand.
`[peripheral.*]` entries with `secure = true` are rejected because the singletons carry
only the non-secure alias.

## Configuration

The authoritative current schema is in `consortium-data/src/config/` (re-exported as
`consortium_cfg::config`), not in the
older melt-pot example manifests. Use `crates/consortium-cfg/Consortium.example.*.toml`
and `consortium-cfg/src/session.rs` tests as the best references.

Current top-level schema:

- `[profile]` contains required `chip`, `shared`, and `deploy_root`; optional `devkit`
  selects a board DTS by full file stem in the `csti build --linux` checkout,
  `sysroot` selects the Linux target
  sysroot, `kernel_recipe` enables generation of a kernel `.bbappend`, and
  `time_driver` names the timer behind the controller-core Embassy time driver, timer
  vector, and `defmt::timestamp!`: omitted means the family default (STM32MP2 TIM2,
  i.MX 9 LPIT1), and every controller core gets one. `true` and `false` are rejected;
  a timer other than the default is `CFG0901` until SUP-C takes its rate from the
  clock IR. `"systick"` (SUP-D5) backs every controller core with its own SysTick,
  claiming nothing (on i.MX 95/952 the M7 root's rate is read over SCMI into the
  snapshot, `SUP-D5.1`), and a core with no
  supported timer (the STM32MP25 CM0+) falls back to it with a note. A SysTick core
  never sleeps (`SUP-D5.2`): SysTick lost time across `WFE` on the i.MX 93 CM33
  (2026-12-21), so `csti` sets `CONSORTIUM_NEVER_SLEEP` on that firmware's `cargo` run,
  `#[consortium_runtime_mcu::main]` then spawns a self-waking task, and the
  `systick_never_sleeps` lint (`CFG0901`, warn) says so. `workspace` (`nested`, the default, or
  `unified`) says where endpoint crates put `target/`: `nested` means each crate has its
  own, and `unified` means every endpoint is a member of one Cargo workspace rooted
  beside `Consortium.toml`, which must then contain a root `Cargo.toml` with a
  `[workspace]` table (`resolve_workspace` checks this). The melt-pot examples use
  `nested`.
- `[dts] base` optionally overrides the board source. `csti build --linux <DIR>`
  supplies the BSP's DTS/DTSI sources and dt-bindings; use the kernel the board runs
  (OpenSTLinux, NXP `linux-imx`), not mainline. The pipeline preprocesses and resolves
  the board source only to look things up (remoteproc node by `compatible`, mailbox
  node by address, nodes already claiming a shared window) and never reprints it. It
  emits `consortium.dtsi` (reserved memory, UIO nodes, the doorbell edited in place,
  the remoteproc fixup) and a wrapper `<board>-consortium.dts` that includes the board
  source and then that file, which `dtc` compiles. Boot-firmware inputs (STM32MP2 RIF
  and flexgen, the i.MX 95 SM configuration) are stage-C snippets the user pastes,
  because their list properties and files cannot take an include. On STM32MP2,
  `consortium-cfg::emit::platform::stm32mp2` stages the RIF entries every grant needs as
  `dist/platform/stm32mp2-rif.dtsi.snippet` with a `README.md` saying where each goes; a
  grant no RIF unit can express is `CFG0706`, and two owners for one unit `CFG0707`.
  On i.MX 95/952, `emit::platform::imx95` stages the System Manager configuration lines
  (`dist/platform/imx95-sm.cfg.snippet` or `imx952-…`, plus `README.md`) by logical
  machine (`name="M7"`, `name="AP"`): peripherals, MU windows, eDMA channels, `PIN_<pad>`
  and `DATA`/`EXEC` memory ranges, never `CLK_*` (owning a device carries its clock).
  Names come from `consortium_data::sm` (`database/platform/<family>-sm.json`, generated
  by `scripts/pac/parse_sm_nxp.py`, which joins `imx-sm`'s resources to the CM7 dump by
  MBC slot address); a grant with no name is `CFG0708`. `tests/sm.rs` checks every
  melt-pot i.MX 95 manifest's lines against `mx95frdmrpmsg.cfg`. One resolved tree,
  `[board]`/devkit presets and complete boot-firmware files are deferred to SUP-D
  (`docs/book/src/dev/support/cfg/pipeline.md`).
- `[endpoints]` maps runtime endpoint names to artifact roots.
- `[dbg.<core>]` declares a defmt logger on coprocessor `<core>` (e.g. `[dbg.cm33]`)
  and contains `memory = { base, length }` and `mtu`. The AP is always the host that
  decodes the logs, so there is no `[dbg.ap]`; a coprocessor with no table has no debug.
  An optional top-level `[dbg] mode` (`auto`/`interface`, default `auto`) selects how
  the AP consumes the rings: `auto` generates a console that forwards decoded defmt
  frames to `tracing`; `interface` returns reader handles for the integrator. The
  field flattens alongside the `[dbg.<core>]` tables.
- `[[ipc.channel]]` contains `name`, `doorbell`, `pattern`, `primary`, `secondary`,
  `party.<name>`, `config.memory`, optional controller-side `config.cache` (default
  `false`), optional `config.ack` (default `false`), `mtu`, and optional `codec`
  (default `postcard`). `config.ack` makes `send_acked` available on the channel and
  requires each party to declare an `ack_chan` beside its `chan`; those extra doorbell
  channels go through the same bounds and duplicate checks as the data lines.
- `[tee]` contains the OP-TEE UUID.
- `[hmi]` contains `engine` (`cog` or `pocket`), `backend`, optional `debug`,
  `source`, `build`, and optional `app`. `app` names the PocketJS entry to build
  (the mounted `-main` entry, e.g. `hero-main`) and is required when
  `engine = "pocket"`; `Hmi::validate` also rejects `pocket` + `backend = "drm"`
  (no DRM shell yet). `[hmi.logical]` contains `width` and `height` for the
  logical UI viewport and defaults to `480` × `272`; the builder passes these
  dimensions to the Pocket runtime.
- `[executor.<name>]` (SUP-D2) contains `core`, `interrupt` (the PAC `Interrupt` name
  on that core) and `priority` (the NVIC priority byte; generated vectors use `0x80`).
  Generated code emits a `static` `embassy_executor::InterruptExecutor`, its vector in
  `__consortium_vectors`, the priority in `init()` under `config.nvic`, and
  `executors::<name>()`, which starts it and returns its `SendSpawner`; the firmware
  enables `embassy-executor`'s `executor-interrupt`. `CFG1001` rejects a core without a
  PAC interrupt table, an unknown or IRQSTEER-steered line, a line two executors share,
  and a line raised by anything already claimed (peripheral, doorbell, DMA channel, GPIO
  port, EXTI line, time-driver timer). It is checked in `resolve::executor` after every
  other claim and emitted from the manifest by `emit::rust::executor`.
- `[peripheral.<name>]` contains `owner`, `secure`, optional `frequency`, optional
  `clock`, and optional `pin.<signal> = "<pad>"` declarations. `clock = <Hz>` requests
  a kernel-clock rate; from SUP-C every family's controller core rejects it as
  `CFG0811` and takes `expect` instead (decided 2026-12-10); the table form adds
  `source`, or replaces the request with `expect`/`tolerance`, and `check = false`
  drops its runtime check. Keys are the vendor's
  signal names (`sda`, `tx`; NXP LPSPI uses `sin`/`sout`, not `miso`/`mosi`) and
  values the vendor's pad names (`PA2`, `UART1_RXD`). The pin resolver checks them against
  `consortium_data::signal`: the pad must carry `<NAME>_<SIGNAL>`, be bonded out in the
  package the `[profile] chip` part number implies (`stm32mp257fak3` is VFBGA424; a
  shorter chip name skips this), and be assigned once.
- `[clock.<node>]` names a vendor clock node. On an oscillator, `rate` and `mode`
  declare what is fitted (STM32MP2 HSE 16–48 MHz, LSE 32.768 kHz; i.MX takes only its
  24 MHz crystal); MSI takes `freqsel`; an STM32MP2 PLL takes explicit parameters, never
  a solved rate; any node takes `expect`, which never claims it. Nodes not listed
  belong to the board. Planned in SUP-C1.3b: on STM32MP2 and i.MX 93, settings on a node
  (PLL parameters, a root's `source`/`div`) describe what the board programs and claim
  nothing. `csti check --emit clocks` prints the resolved tree, and
  `--format dot` emits it as a Graphviz graph (`dot -Tsvg` renders it). The design
  and its SUP-B gaps are in `docs/book/src/dev/support/cfg/pipeline.md#clocks`.
- `csti check --emit resources` lists resources by owner, then shared resources and
  the memory map. It supports text output only. Use the melt-pot boards'
  `Consortium.rich.toml` manifests to inspect the Linux and controller split.

`compile_with_diagnostics` parses the manifest, resolves `[profile] chip` through embedded
hardware databases, and validates doorbell availability, visible parties, channel
bounds, duplicate doorbell channels, region bounds/overlap/MPU alignment, debug regions,
peripheral owners, and peripheral pin assignments. Each shared window must also be
reachable by every core that uses it (both channel parties; a debug ring's core and the
AP): the memory database's `visible` list per region, which on i.MX 95 follows NXP's
System Manager grants rather than the bus. Regions are `sram`, reached through the
chip's security alias, or `dram`, addressed physically by every core. Peripheral
windows in the memory database (a doorbell party's `memory`, a `platform.scmi`
channel's `shmem`) are canonical offsets too: a core adds `peripheral.aliases` for its
world (i.MX 95/952: non-secure `0x4000_0000`, secure `0x5000_0000`), as
`consortium-cfg` does when it lowers doorbell windows. Firmware that hard-codes one of
these values must add the alias itself: the first SUP-B2.4 run used MU5's canonical SMT
buffer `0x04611000` as an M7 address and bus-faulted; the M7 reaches it at
`0x44611000`, where NXP's CM7 header puts `MU5_MUA`. i.MX 95 shares
DDR `0x88000000..0x8A000000` (the M7 has no OCRAM grant), and the FRDM's rpmsg SM
config only lets Linux load CM7 firmware into TCM. `consortium-data` carries generated
per-core chip maps, per-family signal maps (`signal`: pads, mux, packages, DMA
requests), peripheral descriptions, and memory databases. Its signal data derives from
ST/NXP BSD-3-Clause sources, so the crate is `Apache-2.0 AND BSD-3-Clause` with a
`NOTICE`. Linux DTS sources are never bundled.

`consortium-cfg` compiles manifests to `Frozen`. Its shared analyses provide the UIO
layout, memory contracts, controller setup, and vectors for the Rust and Linux emitters.
The builder reads build settings through `Frozen::manifest()` and stages the artifacts.
Keep config changes centered on schema types first, then resolution and validation,
then analyses and emitters. Update snapshot tests under
`crates/consortium-cfg/tests/` when generated output intentionally changes.

### Build and Packaging Pipeline

The user-facing CLI binary is `csti`; `csti build` runs the end-to-end
`Consortium.toml` pipeline. It compiles the Linux application, controller firmware,
optional TA and HMI; post-processes firmware for Linux remoteproc; generates endpoint
modules, DTS/Kconfig/boot integration, and a systemd unit; then assembles a local
`dist/` staging tree. It does not deploy directly to a live target.

`csti fetch` is the pipeline's network half: it resolves the same Cargo projects the
build plan does (firmware per remote core, TA, application) and runs `rustup target add`
per distinct triple, `cargo fetch --target <triple>` per project, and the HMI frontend's
package install (`vp`/`npm install`, or `bun install` for Pocket; override with
`CONSORTIUM_HMI_FETCH_CMD`). `csti build --offline` then passes `--offline` to every
cargo invocation. Unlike `pipeline::plan`, `pipeline::fetch` needs no codegen and no
OP-TEE toolchain. `CargoOptions { release, offline }` is the shared carrier for cargo
flags across the three Rust stages.

`csti check` (`pipeline::check`) is the pipeline's `cargo check`: it validates the
manifest, writes each endpoint's `consortium.gen.rs`/`memory.x`, and runs `cargo check`
per project with the same targets and injected env as a build — no link, objcopy,
signing, HMI build, `dist/`, or `dtc`. `--linux` is optional (the DTS is only rendered
when given), and the TA is skipped rather than failing when `TA_DEV_KIT_DIR` is unset.
Because the AP module `include_bytes!`es each `[dbg.<core>]` firmware's
`*_original.elf`, an unbuilt one is replaced by an empty `<name>_check.elf` stand-in
beside the cargo output until the next `csti build` regenerates the module. Host provisioning — the OP-TEE dev kit, a Yocto
sysroot, kernel sources for `dtc`, BitBake's downloads — stays outside `fetch`.

Firmware post-processing renames `.vector_table` to the remoteproc-expected
`.isr_vectors` section. Outputs include the deployable ELF and debug/original artifacts.
An i.MX 93 image with the secure stage is also checked by `compile/secure_stage.rs`:
only the stage may run in or load into its TCM blocks, the SAU table's
non-secure-callable region is exactly the veneers, and `MSPLIM` is the secure stack's
base. `--skip-remoteproc-check` does not relax these.
The staged tree can contain `app/`, `firmware/`, `ta/`, `www/`, `dts/linux/`, `kernel/`,
`platform/`, `boot/`, and `systemd/`, plus a generated BitBake recipe. CLI
flags support staging the tree into a recipe `files/` directory and invoking or dry-running BitBake. Keep the
builder's planning, compilation, staging, and external BitBake hand-off boundaries clear.

### Build-Time Configuration

Memory layout has one source: generated code. Controller firmware gets its IPC region
base and its `[dbg.<core>]` ring baked into generated `init()` (which calls
`ConsortiumLogger::init(base, len)`), and the Linux application reaches the same memory
through its UIO devices; no `CONSORTIUM_IPC_*` or `CONSORTIUM_DBG_*` variable exists. The
builder still injects what generated code cannot know — `CONSORTIUM_HMI_*` and
`CONSORTIUM_TEE_UUID` — read with `option_env!`/`env!`, with numeric values emitted as
decimal strings.

Every endpoint `cargo` invocation (application, firmware, TA) also receives two
build-host directories: `CSTI_MANIFEST_PATH` (the absolute directory holding
`Consortium.toml`) and `CSTI_MCU_PATH` (the absolute firmware crate root, set only when
the manifest declares exactly one). The generated AP module `include_bytes!`es each
`[dbg.<core>]` ELF as `concat!(env!("CSTI_MCU_PATH"), "/target/...")` for a `nested`
workspace, or relative to `CSTI_MANIFEST_PATH` for a `unified` one, so the committed
`consortium.gen.rs` carries no build-host path. A nested manifest with several firmware
crates has no single `CSTI_MCU_PATH` and falls back to absolute paths.

`consortium-hmi-webkit` (engine `cog`) reads `CONSORTIUM_HMI_DIST` and optional
`CONSORTIUM_HMI_DEBUG_URL`; the Cog build command is selected by
`CONSORTIUM_HMI_BUILD_CMD`, then `vp`, then `npm`. `consortium-hmi-pocket` (engine
`pocket`) reads `CONSORTIUM_HMI_POCKET_BUNDLE` and `CONSORTIUM_HMI_POCKET_PAK`
(on-target `{deploy_root}/hmi/<app>.{js,pak}`), plus
`CONSORTIUM_HMI_LOGICAL_WIDTH` and `CONSORTIUM_HMI_LOGICAL_HEIGHT`, via
`PocketApp::from_env`; its build
runs `bun node_modules/@pocketjs/framework/tools/build.ts <entry> --outdir=<build>` from
`[hmi] source`, where `<entry>` is `./<app>.tsx`/`.ts` if that file exists there and the
bare `<app>` otherwise (a demo shipped in the npm package, such as `hero-main`); override
with `CONSORTIUM_HMI_BUILD_CMD`. `csti fetch` installs the package with `bun install`.
The builder stages the bundle+pak into `dist/hmi/`. `examples/pocket-hmi` is the
in-repo PocketJS project (`status-main`), used by the headless test and the `kiosk`
example.

The build pipeline writes `src/consortium.gen.rs` into generated endpoint crates. The
example app/MCU crates use `include!("consortium.gen.rs")`; do not expect plain cargo
commands to work for those crates before the pipeline has generated that file.

### Runtime Layers

`consortium-runtime-app` is Linux-oriented, but its UIO interrupt dispatch is split out
into a portable `irq` module gated `cfg(unix)` (not `target_os = "linux"`), so the
`[fd readiness -> user-space fan-out]` slice is socketpair-testable on macOS as well as
Linux; the real `/dev/uioN` mapping and device lifecycle stay in the Linux-only `uio`
module. The crate exposes remoteproc support, optional UIO-backed IPC (`ipc-shm`),
optional debug (`dbg`), and optional TEE (`tee`). `UioDevice::open(uio_id, enable_irq)`
opens the device, maps regions (`mmap` for register/doorbell windows, `mmap_zeroed` for
zero-initialized data windows), and runs `irq::irq_loop`: wait for the fd to become
readable, drain the 4-byte interrupt count, re-arm the interrupt with a 4-byte write, then
fan the wakeup out to every registered doorbell service. Bind every doorbell with
`bind_service(Arc<dyn Fn()>)`: a Type-A bell registers a service that masks its asserted
lines _before_ waking, so a level-sensitive line does not immediately re-fire the UIO IRQ
when the loop re-arms; a GPIO doorbell's service only wakes its `GpioSignal`.

`consortium-runtime-mcu` is `no_std`, re-exports debug and shared-memory IPC pieces
behind features, and provides small helpers such as `static_buf!` for scratch buffers.
Its default features are `ipc-shm` and `macros`. It also exposes `rsc_table`: the kernel's
resource-table structs declared by hand (`#[repr(C, packed)]`, sizes asserted at compile
time, no flexible array members), while `SharedResourceTable` and `RSC_TABLE` emit an RPMsg-vdev-plus-trace table in the firmware `.resource_table`
section. Keep packed-layout access and Linux remoteproc ABI requirements explicit.

### Entry Macros and Generated Resources

`consortium-macros` (feature `runtime`) + `consortium-macros-impl` provide the
runtime entry-point attribute macros, re-exported by the runtime crates behind their
`macros` feature (default on). Firmware writes `#[consortium_runtime_mcu::main] async fn
main(spawner: Spawner)`; applications write `#[consortium_runtime_app::main] async fn
main()`. Either may return `()` or `Result<(), E: core::fmt::Debug>`. The macro only
stacks the executor attribute (`embassy_executor::main` / `tokio::main`, resolved through
the user crate's own dependency) and dispatches the outcome through `MainOutcome`. It
does not call generated initialization. An error is logged, then MCU parks with `wfi` or
the application exits non-zero. There is no `#[fail]` macro or name-shadow dispatch.

Generated `consortium.gen.rs` exposes Embassy-shaped resources. `Config` is
`#[non_exhaustive]`, has public boolean fields, and has a hand-written `Default` enabling
every manifest-selected step. MCU `init(Config) -> (Peripherals, Channels)` is
infallible; AP `init(Config) -> Result<(Peripherals, Channels), ConsortiumInitError>` is
fallible because UIO opening and debug-console construction can fail. MCU knobs are
`logger`, `mpu` and `nvic` (plus `clock_check` where clocks are checked); a core with a
supported timer always brings up its time driver. AP knobs are `tracing`, `uio_irqs`, and
`dbg_console`. Cache enablement has no knob: a cached manifest window always enables the
required cache policy.

`Peripherals` is generated locally rather than re-exporting the HAL's full bundle. On
firmware it contains exactly the uppercase singleton fields declared in
`[peripheral.*]`; doorbells and the time-driver timer are consumed internally and never
exposed. A core with a platform backend also gets `PLATFORM`: `consortium_pmi_cmse::Cmse`
on an i.MX 93 with the secure stage, the SCMI `PlatformProvider` on the i.MX 95/952 M7.
A peripheral whose clock has a stated rate in the IR gets
`<NAME>_CLOCK_HZ`, and I2C gets `<NAME>_FREQUENCY` (for example
`LPI2C1_CLOCK_HZ`/`LPI2C1_FREQUENCY`), and users construct drivers themselves. On AP it
contains platform owners (`uio` and the optional debug console), with the debug field
declared first for safe drop order. Neither `Peripherals` nor `Channels` implements
`Drop`, because partial moves such as `p.GPIO2` and `c.SENSOR` are intentional.

`Channels` contains one `Peri<'static, channels::NAME>` per uppercase endpoint. Generated
init installs the unsplit transport and two take-once scratch buffers into that
instance's `EndpointState`, then returns the singleton bundle. Connect is per endpoint:
`Transceiver::connect(c.SENSOR).await?` is the concise spelling, while
`Endpoint::new(c.SENSOR).connect().await?` supports deferred or spawned bring-up. Both
guarantee `Connect::connect` precedes `SharedMemoryTransport::split()`. A peer that never
appears therefore stalls only the endpoint being connected. On the AP the region is a
`consortium_runtime_app::uio::UioRegion`, which holds an `Arc<UioDevice>` for its own window
and (via `.keep`) the doorbell's. `UioDevice` unmaps its windows on drop, and both transport
halves clone the region, so the link keeps everything it touches mapped; the transport itself
carries no lifetime bookkeeping.

Controller init still resets a configured CDBG ring, configures MPU/NVIC, enables CM7
data cache for cached windows, and brings up the Embassy time driver (STM32MP2 TIM2 /
i.MX9 LPIT1, or SysTick), emitting its registration (`<hal>::time_driver!` or
`<hal>::systick_time_driver!`; no HAL registers a driver itself), the matching vector
and `defmt::timestamp!`. The SysTick path is `consortium_hal::time::ReloadTimeDriver`
(feature `time-driver`, which both chip HALs enable) over each HAL's `systick`
register model, at the processor clock its `systick::core_frequency()` reads live. See
`consortium-cfg`'s `components/time.rs` and the melt-pot MCU examples. STM32MP2's
time driver takes TIM2's kernel rate from `peripherals::TIM2::frequency()` (the
generated rate snapshot, else a live RCC read). On the DK that rate is 200 MHz: the
timer groups are not dividers but a multiple of their APB clock (RM0457 §21.8.65/66,
`consortium_data::clock::stm32_timer_group_mul`). The ~3× fast time base seen on Dec 5,
2026 came from an assumed 64 MHz and still needs a DK re-run on current firmware.

`consortium-builder` owns the pipeline for compiling application, firmware, TA, and HMI
artifacts from a `Consortium.toml` session. It bridges the current config schema into
generated endpoint modules and compile-time environment variables; prefer extending
`consortium-cfg` lowering first, then the builder pipeline.

## TEE

`consortium-tee` is `no_std` with `alloc`. The default feature is `ca`, but CA error
exports are gated to Linux non-test builds. The `ta` feature is host-agnostic and is used
by host-side macro/parameter tests.

`TeeParam<C = NoCodec>` converts Rust values to and from `TeeParamSlot`. Primitive
values map to TEE value slots and implement `TeeParam<C>` for any `C`. Serialized values
map to memref slots and require a `CodecFor<T>` implementation. `#[derive(TeeParam)]`
generates serialized support; `#[tee(max_size = N)]` overrides the default serialized
buffer bound.

The TA side targets `optee_utee` 0.10's **typed parameter API**, not the deprecated
`optee_utee::deprecated::Parameters`. `tee_service!`'s `invoke_command` takes
`&mut ParametersAny<'_>` (one entry point, a layout per command), so a TA's
`#[ta_invoke_command]` hook takes that and `#[ta_open_session]` takes `ParametersNone`.
Each generated dispatcher checks all four slots with the typed accessors — unused slots
must be `None` — and takes its output accessor _before_ calling the handler, so a bad
layout is `BadParameters` with no handler side effect. Memrefs are only copied
(`read_to_vec`, `set_output`, `write_at`), never borrowed from Normal-World memory, and
the expansion has no `unsafe`. Two wire details follow from GlobalPlatform's single
Memref size field: outputs report their exact written length via `set_output`, and a
serialized `&mut T` slot carries a 4-byte length frame (`consortium_tee::inout`) because
its buffer is pre-sized to `MAX_SIZE`. A serialized input over `MAX_SIZE` is rejected
before it is copied. `RkyvCodec` cannot reach a slot at all: the `TeeParam` derive needs
an owned `Decoded<'buf> = Self`.

When changing TEE macros, update trybuild coverage and insta snapshots in the macro
implementation crate before relying on the proc-macro facade. `tests/tee_command_ta.rs`
runs the TA expansion against `tests/support/optee_utee_mock.rs`, a host stand-in whose
signatures follow the real typed API; keep the two in step when `optee_utee` changes.

## Debug Logging

`consortium_core::log` is a `no_std` macro facade with optional `defmt` and `tracing`
backends (core's `log-defmt` / `log-tracing` features, implied by its `defmt` / `std`).
The macros are exported at core's root and re-exported from `log`. Both may be enabled, or neither (no-op). `log` also carries Embassy's `fmt.rs` shim
(SUP-D2): `log::{panic, unreachable, todo, assert, assert_eq, assert_ne, debug_assert*,
unwrap}` forward to `core` without `log-defmt` and to `defmt::panic!` with it, naming
the expression rather than formatting values; firmware-side code (the chip HALs) uses
them instead of `.expect`/`panic!`. Use the portable format-string plus
positional-arguments subset in shared code; backend-specific `defmt` hints and
`tracing` fields are only safe when that backend is exclusively enabled. Arguments must
not have side effects because disabled log calls do not evaluate them.

`consortium-dbg` implements defmt-over-shared-memory with `CDBG` descriptors. Its
default features are `host` and `logger`; `decode` adds `defmt-decoder` and implies
`host`. The ring comes from generated controller `init()`, which calls the `unsafe`
`ConsortiumLogger::init(base, len)`; until then (or in a binary that never calls it)
every log call is a no-op.

The ring is also a Consortium transport: `consortium_dbg::ring::RingWriter<R: Region>`
implements core's `TrySendTransport` (append a frame, never wait; a full ring is
`WouldBlock` with `Overflow` latched, a frame that can never fit is
`RingError::FrameTooLarge`) and `RingReader<R: Region>` implements `TryRecvTransport`
(copy into a caller buffer, no allocation; a frame longer than the buffer stays unread
as `RingError::BufferTooSmall`). Both require a coherent region and refuse a
`CachedRegion` (`RingError::NonCoherentRegion`): `write_ptr`, `read_ptr` and `flags`
share one cache line, and packet consumed bits share lines with payload, so a clean
from either side would write back the other's stale fields. Cached peers would need a
`CDBG` format change that puts independently written state on separate lines. The
reader re-checks `capacity` and `read_ptr` on every attempt, since the other core can
write them. `RingReader::drain` takes only the frames present when it starts (one
`write_ptr` snapshot), so a writer that keeps pace cannot hold the host's drain loop.
Every frame the logger emits goes through `RingWriter::try_send` (over an
`UncachedRegion`, as before), and `HostRing` is a `Vec`-returning wrapper over
`RingReader`, so `Descriptor::try_read_frame` is the one read path. The ring has no
doorbell: a reader that wants to wait polls or uses `wait::spin_until`. `try_send` must
not log — it runs inside the `defmt` logger.

Preserve descriptor discipline when changing debug transport behavior. Host-side tests
cover descriptor initialization, ring read/write behavior, decoding fixtures, and
overflow/error flags; `tests/ring.rs` covers the transport view.

Before the logger starts, the i.MX 93 secure stage reports through the ring's header.
`consortium_dbg::breadcrumb` decodes that marker and any saved fault, and `HostRing`
returns it as `HostError::SecureStage`. Its layout is written by `consortium-pmi-cmse`'s
`reset.rs`; keep the two in step, and write nothing else there before the logger.

The optional panic handler emits an error packet, latches panic status in the debug
descriptor, then waits with the target architecture's WFI instruction.

## HMI

`consortium-hmi` is the portable application-service registry and response-future
contract. It contains no Cog, GLib, WebKit, PocketJS, or Tokio runtime state.
`consortium-hmi-webkit` is Linux-only and exposes `KioskApp` plus the shared `Bridge`;
in debug builds it can load `CONSORTIUM_HMI_DEBUG_URL`, otherwise it serves the compiled
dist path from `CONSORTIUM_HMI_DIST`. `consortium-hmi-pocket` is the native prototype:
it hosts a PocketJS JS/pak pair, mounts the bridge into QuickJS, delivers responses at
frame boundaries, and rasterizes on the CPU through `FrameRenderer` (`pocket-raster`,
RGBA8 or XRGB8888, no GPU). Its optional `shell` feature adds a thin `winit` window
host (`run`/`ShellConfig`, Wayland/X11 on Linux and Cocoa on macOS) that drives
`PocketApp::frame_pad` and presents the same raster through `softbuffer`; the `kiosk`
example runs a built `<app>-main.{js,pak}` in it, and `PocketApp::from_env` loads the
pair from the builder-injected env vars. The `csti build` pipeline supports
`engine = "pocket"` end to end (bun build, `<app>.js`/`.pak` verification, `dist/hmi/`
staging, env injection); it does not yet provide the production DRM/KMS + seat/`libinput`
shell.
`cogcore-sys` owns raw bindgen output and vendored Cog/WPE/WebKit headers;
`consortium_hmi_webkit::cog` wraps a small safe subset and keeps WebKit/WPE types mostly
opaque.

Cog/WPE work needs Linux Cog, GLib/GIO, WPE, and WebKit development packages. On hosts
without those packages, prefer formatting, source review, and narrow tests that do not
link Cog/WebKit. Use a properly provisioned Linux machine (or `just linux-full`)
for binding generation and wrapper validation.

When extending the `cog` module, prefer `glib`/`gio` types for public GLib/GIO interop, keep
raw ownership and refcounting inside the safe wrapper layer, and document each unsafe
block with the pointer lifetime or ownership invariant.

## Testing Guidance

- Use `cargo test -p <crate>` for focused host-side validation.
- Use `just test ipc host` for the current host IPC bundle.
- Use `just test hal host` for each chip HAL's tests and trybuild suites, run once per
  chip feature (`mimx93`/`mimx95`/`mimx952`, `stm32mp21x`/`stm32mp23x`/`stm32mp25x`);
  CI runs it with `just test pmi host`.
- Use `just test pmi host` for the provider traits, the SCMI agent's fake-platform
  tests and the CMSE services (a host model of their bodies, plus `tests/elf.rs`,
  which links a CM33 fixture image and checks the veneers and exit sequence), and
  `just check-pmi-m` for the controller-core targets.
- Use `cargo test -p consortium-ipc-transport-memory --no-default-features --test async_atomic_waker_test`
  for the no-std-shaped shared-memory future path.
- UART protocol changes should run `cargo test -p consortium-ipc-transport-uart`,
  `cargo test -p consortium-ipc-transport-uart --no-default-features`, and
  `cargo test -p consortium-ipc-transport-uart --features unix` for pseudo-terminal
  integration (Linux only; the `pty_e2e` test is compiled out elsewhere).
- FDCAN protocol changes should run `cargo test -p consortium-ipc-transport-fdcan` and
  the same with `--no-default-features`. Both must pass: the second is what proves the
  one-impl-family claim, since it runs the identical `loopback` test as `no_std`.
- Use trybuild and insta snapshots for proc-macro behavior.
- Snapshot changes are accepted automatically outside CI and reviewed in git:
  `.cargo/config.toml` sets `INSTA_UPDATE=always`, and `consortium-cfg`'s
  `tests/conf.rs` rewrites `artifacts.snap` whenever `CI` is unset
  (`UPDATE_SNAPSHOTS=0` forces it to fail instead). CI sets `INSTA_UPDATE=no` and
  `CI`, so a mismatch fails there.
- Use fake MMIO, heap-backed regions, and mock doorbells for protocol logic.
- Keep hardware, SDK, UIO, remoteproc, OP-TEE runtime, and Cog/WebKit checks separate
  from default host checks.
- Do not assume Linux-only crates or no-std target checks work on every developer
  machine.

## Linux Builds on macOS (Apple `container`)

The `*-a64` / `*-a32` recipes refuse to run on a non-Linux host, and the Linux-only
crates (`consortium-runtime-app`, `cogcore-sys`, `consortium-hmi-webkit`) cannot be
compiled on macOS at all. On Apple Silicon, Apple `container` boots a _native_
arm64 Linux VM, so `aarch64-unknown-linux-gnu` is a **native** build there and the
melt-pot manifests' `[profile] sysroot = "/"` resolves to the image root — no Yocto
SDK and no cross linker are involved for the 64-bit A-core.

`Dockerfile.linux` defines two stages, driven by the `just linux-*` recipes:

- `base` (`just linux-image`) — Rust toolchains, `uv`, Vite+, `dtc`,
  `arm-none-eabi-objcopy`, and `just`. Enough for the `*-a64` / `*-a32`
  recipes and repository tooling. The Rust toolchain is the channel pinned in
  `rust-toolchain.toml` (staged into the build context by the recipe), so the
  `--rm` containers never re-download it; rebuild the image after a toolchain bump.
- `full` (`just linux-image-full`) — adds WPE WebKit/Cog from the
  consortium-rs/wpe-kiosk-stack-prebuilt `.deb` and an OP-TEE 4.10.0 TA dev kit.
  Enough for a full `csti build` of melt-pot. The `.deb` (~45 MB) is fetched on
  demand by `just setup-wpe-deb` into the gitignored `assets/`; it is not part of
  `just setup`, since most hosts never build this image. Point
  `CONSORTIUM_WPE_DEB` at an existing copy to skip the download.

```bash
just linux-setup                        # start services + builder with a routable DNS
just linux-image-full                   # build the full image
just linux-full just check-ipc-a64      # run a repo recipe inside the full container
just linux-full 'cargo build -p consortium-hmi-webkit'
```

Things that are easy to get wrong here:

- **DNS.** `--dns` is not cosmetic. On a host whose VPN hands out fake-ip DNS (the
  198.18.0.0/15 pool), the VM inherits an address it cannot route and every network
  call _hangs silently_ rather than failing. The recipes pass `--dns` for this;
  override with `CONSORTIUM_LINUX_DNS`.
- **Do not set a global `CARGO_TARGET_DIR`.** The melt-pot example crates are
  excluded from the workspace so they build into per-crate `target/` dirs, and the
  build pipeline looks for their ELFs at exactly those paths. The recipes instead
  mount a named volume over `/workspace/target`, which also keeps Linux artifacts
  out of the macOS `./target` tree — sharing one target dir between host and
  container makes every switch a full rebuild.
- **Ubuntu 24.04, not Debian bookworm.** The prebuilt WPE stack needs GLIBC_2.38
  and libicu74.
- **The HMI frontend still builds on the host.** `website/` uses pnpm `catalog:`
  deps and `vp`, and `node_modules/` lives in the mounted repo, so a Linux install
  would clobber the macOS one. Build the frontend on the host, then set
  `CONSORTIUM_HMI_BUILD_CMD=/bin/true` so the container consumes the existing dist.
  `CONSORTIUM_HMI_FETCH_CMD=/bin/true` does the same for `csti fetch`'s install step.
- **The kernel tree is mounted at `/root/linux`.** `linux-run`/`linux-shell` mount
  host `~/Developer/linux` (override with `CONSORTIUM_LINUX_KERNEL`), shallow-cloning
  torvalds/linux there first if it is missing, so `csti build` inside the container
  takes `--linux /root/linux`. Build endpoints with `csti build`, not a raw
  `cargo build` in the endpoint crate: only the pipeline regenerates
  `consortium.gen.rs`/`memory.x`, injects the build env, and post-processes firmware.
- Running the pipeline rewrites the committed `src/consortium.gen.rs`. Its debug-ELF
  `include_bytes!` paths are relative to `CSTI_MCU_PATH`, so they no longer differ
  between host and container, but review other regenerated output before committing.

## Style and Tooling

- Rust edition is 2024 across the workspace.
- Workspace lints deny undocumented unsafe blocks and unsafe-operation shortcuts.
- Keep unsafe blocks narrow and explain the hardware, memory, aliasing, or ABI invariant.
- Inside `quote!`, use `/// SAFETY:` and `///` continuation lines. These survive
  token stringification and prettyplease. `consortium_cfg::render` restores them
  to ordinary comments in the generated Rust.
- `cargo fmt` handles Rust formatting.
- Taplo uses two-space TOML indentation and a 100-column width.
- `typos.toml` configures spelling checks.
- `.ls-lint.yml` defines crate, test, doc, script, board, and simulator naming rules.

When updating docs, use crate names, features, APIs, and schema fields present in the
current workspace. The mdBook lives under `docs/book/`. Its user-facing pages are under
`docs/book/src/content/`; everything for maintainers is the Development Notes part under
`docs/book/src/dev/`, laid out by roadmap track:

- `architecture.md` — the contract kernel, the four layers, the dependency rules and
  their known departures. Normative: update it with any change to a crate's layer or to
  a dependency between workspace crates.
- `roadmap/` — `index.md` (IDs, rules, horizons, decisions, old ID map) and one
  sub-roadmap per track: `support.md`, `communication.md`, `expansion.md`, `boards.md`,
  `simplify.md`.
- `changelog/` — `index.md` (the project-wide timeline) and one changelog per layer:
  `support.md` (`SUP`), `communication.md` (`COM`), `expansion.md` (`EXP`), `boards.md`
  (`BRD`), `maintenance.md` (`CLN`).
- `support/`, `communication/`, `expansion/` — the layers' designs, plans and decisions
  (`support/hal/`, `support/pmi/`, `expansion/tee/`, …). The toolchain layer's notes are
  under `support/cfg/` and `support/chip-database/`, since the Support track orders its
  work.
- `verification/` — the HIL procedure and plans, vendor errata, and the dated
  engineering logs (`verification/log/`).
- `maintenance/` — the clean-out track and how these notes are kept.
- `stale/` — superseded notes, listed in the order they were written, each with a banner
  naming what replaced it. Move a note there when the code stops following it; do not
  edit it further.

Engineering logs and stale notes are history; the other notes are useful context, but
verify them against current source before making them normative.

Work is ordered in one place: `docs/book/src/dev/roadmap/` (the index and its
sub-roadmaps). Its IDs are `TRACK-<stage><step>.<item>` (`SUP-C1.3`, `COM-A2`), with
tracks `SUP`, `COM`, `EXP`, `BRD` and `CLN`; use them in code comments, diagnostics and
docs. Layer folders hold the detailed plans, named after the item they implement
(`support/hal/sup-c1-stm32mp2.md`), and never order work themselves. The roadmap's old ID
map translates IDs in commit messages and dated logs (`P2.6`, `C9.3`, `M5`, `B8.4`,
`Track R`).

When an item finishes, mark it `Done (YYYY-MM-DD)` in its sub-roadmap and in its plan,
and write nothing else there about what was done. The description (what landed, how it
was verified, what moved to a later item) goes into the layer's changelog under
`docs/book/src/dev/changelog/` under that date. Every `Done` carries a date. Each
finished item also gets one dated line in `docs/book/src/dev/changelog/index.md`, the
project-wide timeline (which also covers work from before the roadmap), linking to the
layer changelog for detail.

## Dependency Policy

Use credible crates for common functionality, especially in tests. Before adding a
dependency, ensure the crate is compatible with Apache-2.0-friendly licensing and with
the relevant `no_std`/`alloc`/`std` target constraints.

## Publishing

`docs/PUBLISHING.md` is the release runbook. The constraints worth knowing before
touching a manifest:

- The CLI publishes as **`csti`**, not `consortium-cli` — that name, and the bare
  `consortium` name, are taken on crates.io by unrelated projects. Its sources stay
  in `crates/consortium-cli/`, so cargo invocations use `-p csti`.
- Every intra-workspace **dependency and build-dependency carries both `path` and
  `version`**, which is what lets cargo rewrite them to registry requirements.
  **Dev-dependencies are deliberately path-only**: cargo strips those from the
  published manifest, which keeps test-only edges (such as `consortium-cfg` →
  `consortium-runtime-app`) out of the publish graph. Do not add versions to them.
- `consortium-hmi-pocket` depends on the crates.io PocketJS crates
  (`pocketjs-core`, `pocket-runtime`, `pocket-guest-rquickjs`, `pocket-raster`) at the
  version of the npm `@pocketjs/framework` pinned in `examples/pocket-hmi/package.json`;
  bump both together, since the guest rejects a bundle of another binding
  generation. It declares its own `rust-version = "1.93"` because
  those crates require it. `melt-pot-shared` is `publish = false` as an example crate.
- MSRV is `rust-version = "1.87"` in `[workspace.package]`, enforced by clippy's
  `incompatible_msrv` on every `just lint`. Raise it rather than `#[allow]`-ing.
- `cogcore-sys` and `consortium-data` redistribute vendor material and carry
  compound SPDX expressions instead of inheriting `Apache-2.0`.
- `just publish-dry` requires Linux — `cogcore-sys` cannot build on macOS at all.
  Use `just publish-dry-host` for the partial macOS run.

<!--VITE PLUS START-->

# Using Vite+, the Unified Toolchain for the Web

This project is using Vite+, a unified toolchain built on top of Vite, Rolldown, Vitest, tsdown, Oxlint, Oxfmt, and Vite Task. Vite+ wraps runtime management, package management, and frontend tooling in a single global CLI called `vp`. Vite+ is distinct from Vite, and it invokes Vite through `vp dev` and `vp build`. Run `vp help` to print a list of commands and `vp <command> --help` for information about a specific command.

Docs are local at `node_modules/vite-plus/docs` or online at https://viteplus.dev/guide/.

## Review Checklist

- [ ] Run `vp install` after pulling remote changes and before getting started.
- [ ] Run `vp check` and `vp test` to format, lint, type check and test changes.
- [ ] Check if there are `vite.config.ts` tasks or `package.json` scripts necessary for validation, run via `vp run <script>`.
- [ ] If setup, runtime, or package-manager behavior looks wrong, run `vp env doctor` and include its output when asking for help.

<!--VITE PLUS END-->
