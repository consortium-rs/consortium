# Architecture

**Status:** decided 2026-12-19. This page is the normative description of how the
workspace is divided and how its parts may depend on one another. The roadmap orders
work; this page says where that work belongs. The user-facing summary is the guide's
[System Architecture](../content/guide/architecture.md); the April vision it replaces
is kept under [Stale](stale/architecture.md).

## The shape in one picture

```text
 ┌─────────────┐  emits   ┌─────────────────── composition roots ───────────────────┐
 │  Toolchain  │ ───────► │ generated consortium.gen.rs                             │
 │ data · cfg  │          │ consortium-runtime-app · -runtime-mcu                   │
 │ builder ·   │          │ application and firmware crates                         │
 │ csti        │          └───────┬────────────────────┬────────────────────┬───────┘
 │             │                  ▼                    ▼                    ▼
 │             │          ┌───────────────┐    ┌───────────────┐    ┌───────────────┐
 │             │          │    Support    │    │ Communication │    │   Expansion   │
 │             │          │ PACs · chip   │    │ memory · uart │    │ tee · hmi     │
 │             │          │ HALs · PMI    │    │ can · dbg     │    │ (npu · cry)   │
 │             │          │ backends      │    │ rpmsg · (ffi) │    │               │
 └──────┬──────┘          └───────┬───────┘    └───────┬───────┘    └───────┬───────┘
        ▼                         ▼                    ▼                    ▼
 ┌──────────────────────────────── contract kernel ─────────────────────────────────┐
 │ consortium-core · consortium-hal · consortium-macros                             │
 │ regions · doorbells · transport traits · wait · codec · log ·                    │
 │ ipc · singletons · interrupt lines and bindings · bus seams ·                    │
 │ claim · pmi                                                                      │
 └──────────────────────────────────────────────────────────────────────────────────┘
```

Consortium has **four layers**, a **contract kernel** below them, and **composition
roots** above them:

- The **kernel** defines every interface two layers share. It is not a layer: it owns
  no subsystem, and every layer may depend on it.
- The **layers** own subsystems. They never depend on one another; each implements or
  consumes kernel contracts.
- The **composition roots** are the only places where two layers meet in one program.

Hardware verification is not a layer. It checks every layer and is a practice with its
own track (`BRD`) and notes ([Board Verification](verification/index.md)).

## The contract kernel

The kernel is the "standardized interface" through which the layers communicate. A
kernel crate is:

1. **chip-agnostic**: no register map of any chip family (the [exceptions](#kernel-exceptions)
   are listed and justified);
2. **architecture-neutral**: no interrupt controller, no core peripheral, no
   architecture crate as an unconditional dependency;
3. **protocol-free**: it defines how something crosses a boundary, never what the
   bytes or calls mean; and
4. **closed downward**: it depends only on other kernel crates and external crates.

Within a kernel crate, interfaces Consortium defines are always compiled, and items
defined in terms of an external crate's traits are opt-in features: core's `gpio`
(`embedded-hal`) and its codec families, `consortium-hal`'s `can` (`embedded-can`) and
`embedded-hal`. A dependent enables the seams it implements or consumes, so a crate
that needs none of them never compiles their dependencies. External crates that back a
Consortium-defined interface are not gated: `embassy-hal-internal` (`Peri`),
`critical-section`, `embassy-sync` (`SharedBus`, wakers on cores without
compare-and-swap) and `thiserror`.

| Crate               | Holds                                                                                                                                                                                                              | Used on                           |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------- |
| `consortium-core`   | `Region`, the descriptor header, `Doorbell`/`Chan`/`Side`, the transport traits (`Send`/`Recv`, `Try*`, `Connect`, `Split`, `AckSendTransport`), `wait`, `codec`, `log`, `ipc`                                     | Everywhere: firmware, Linux, host |
| `consortium-hal`    | Peripheral singletons (`peripherals!`, `Peri`), `Line`/`Irq`, typed interrupt bindings and the `InterruptController` seam, `mode`, `bus` (including the CAN frame seam), `claim`, `pmi` provider traits, `timeout` | Firmware cores                    |
| `consortium-macros` | The one proc-macro facade, one feature per family                                                                                                                                                                  | Everywhere                        |

The kernel is three crates rather than one because their audiences differ. Everything
links `consortium-core`, including Tokio applications and host tools;
`consortium-hal` brings `embassy-hal-internal`, `embassy-sync` and `critical-section`,
which only firmware wants. A crate boundary for "heavy dependencies most users should not
compile" is one of the reasons [Simplify](roadmap/simplify.md) accepts.

`consortium-macros-impl` holds every expansion, including ones whose meaning belongs to a
layer (`tee_service!`'s dispatch is a TEE protocol). That is the proc-macro exception: a
proc-macro must be its own crate, so each family's expansion lives there behind its
feature and is owned by the layer it serves.

### Mechanisms and protocols

The distinction that keeps the layers apart is between a **mechanism**, how bytes or
calls cross a boundary, and a **protocol**, what they mean. Mechanisms are kernel;
protocols belong to layers. Two layers that use the same mechanism therefore share the
kernel, not each other.

| Mechanism (kernel)                                | Protocols on it (layer)                                                                                 |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `Region` + `Doorbell` (a mailbox)                 | CIPC descriptor and slots (Communication); SCMI shared-memory transport, later RPMI (Support, PMI)      |
| `Region` alone, through `TrySend`/`TryRecv`       | CDBG debug ring (Communication)                                                                         |
| Byte stream (`embedded-io-async`, Tokio IO)       | COBS/CRC UART framing (Communication)                                                                   |
| Frame link (`consortium_hal::bus::can`)           | CAN segmentation (Communication)                                                                        |
| Interrupt line (`Line`, `InterruptController`)    | Every driver's handler (Support)                                                                        |
| Clock and pad claim (`claim`)                     | RCC/RIF registers, the i.MX 93 secure stage, SCMI `CLOCK_CONFIG_SET` (Support)                          |
| Secure-gateway call (Armv8-M non-secure callable) | The PMI stage ABI (Support); planned CRY calls (Expansion, `EXP-D`). Not yet a kernel module: see below |
| C ABI                                             | C interop for `IpcSafe` types (Communication, `COM-B2`)                                                 |

## The layers

| Layer         | Owns                                                                        | Crates today                                                                                                       | Track       |
| ------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ | ----------- |
| Toolchain     | The manifest, chip databases, validation, lowering, code generation, builds | `consortium-data`, `consortium-cfg`, `consortium-builder`, `csti`                                                  | `SUP` today |
| Support       | Implementations for specific silicon                                        | `consortium-pac-*`, `consortium-hal-imx9`, `consortium-hal-stm32mp2`, `consortium-pmi-scmi`, `consortium-pmi-cmse` | `SUP`       |
| Communication | Moving typed messages between cores and chips                               | `consortium-ipc-memory`, `-uart`, `-can`, `-rpmsg`, `consortium-dbg-memory`, `consortium-dbg-rpmsg`; later FFI     | `COM`       |
| Expansion     | Services built for an application                                           | `consortium-tee`, `consortium-hmi`, `-hmi-webkit`, `-hmi-pocket`; later NPU and CRY                                | `EXP`       |

### Toolchain

Endpoint crates use `consortium-builder` as a host build dependency with
only the `build-script` feature. The adapter reads prepared output or runs
`csti generate`. The default `pipeline` feature owns validation, rendering
and compilation. Neither runtime depends on the builder.

The toolchain turns a `Consortium.toml` into running endpoints. It runs on the build
host and never on a target, so it is the one layer that does not link into firmware. Its
interface with the other layers is **its output**: the manifest schema it accepts, the
names generated code calls (`impl_channel!`, `install`, `bind_interrupts!`,
`nvic::set_priority`, `claim::install`, `stage!`), and the build-time environment it
injects (`CSTI_*`, `CONSORTIUM_HMI_*`, `CONSORTIUM_TEE_UUID`).
Those names are part of each layer's public API: renaming one is a toolchain change too.

Toolchain work currently carries `SUP` IDs (`SUP-B1`, `SUP-F`, `SUP-G`), because owning
peripherals and generating their `init()` is Support's critical path. Its notes stay
under [Support Layer](support/index.md) (`support/cfg/`).

### Support

Support is every implementation that names a chip: the generated PACs, the chip HALs
with their drivers and their interrupt controller, and the PMI backends. A support crate
**implements** kernel contracts; it never declares one that another layer must
implement. That is what lets a transport take a chip HAL's driver without either crate
knowing the other.

### Communication

Communication carries typed messages over shared memory, UART, CAN and
RPMsg. Firmware can also send encoded `defmt` frames over a memory ring or
a dedicated RPMsg endpoint.
`consortium-ipc-rpmsg` uses `consortium-core` for non-cacheable regions,
transport traits and the `TxReady` mailbox interface. Linux is the host.
The `unix` feature enables the Linux Tokio adapter over `rpmsg_char`.
Generated modules use the endpoint storage and `Instance` contract in
`consortium-ipc-memory` for both transports. Only memory channels implement
`MemoryInstance`. RPMsg firmware shares one `remote::Bus` per controller.
`HostRing` models the kernel's queues for tests. The C/Rust interoperability
tests use the example counter protocol (`rpmsg-common`) as a dev-dependency.
FFI (`COM-B2`) is planned. The layer consumes the kernel's
transport traits and mechanisms and names no chip: wired transports take any driver
implementing the kernel's byte or frame seam.

The debug backends have different dependencies because they share different
parts of the communication stack.

- `consortium-dbg-memory` and `consortium-ipc-memory` each depend on
  `consortium-core`. CDBG and CIPC share region and descriptor primitives.
  CDBG owns its ring layout, cursors, restart epoch and panic marker. A
  memory logger can run before any IPC channel connects.
- `consortium-dbg-rpmsg` depends on `consortium-ipc-rpmsg`. Its endpoint
  shares the application's virtqueues and mailbox. The transport enforces
  priority when taking a descriptor. The debug backend owns frame queuing,
  drop accounting and the decision to discard a refused send.

The MCU runtime owns the global logger and optional panic handler. The app
runtime owns ELF decoding and console scheduling. Neither backend depends on
a runtime. See [debug logging](communication/com-b1-rpmsg.md#com-b18-debug-logging).

### Expansion

Expansion is what an application uses on top of the platform: the TEE shim, the HMI, and
later NPU inference (`EXP-C`) and Cortex-M crypto (`EXP-D`, CRY). The
[Expansion roadmap](roadmap/expansion.md) describes the planned backends.
The kernel supplies the shared contracts. For example, the TEE's parameter conversion uses
the kernel's `codec`, and the HMI's input events are `IpcSafe`.
On Linux, `consortium-hmi-webkit` owns the safe Cog wrappers and uses
[`cogcore-sys`](https://github.com/consortium-rs/cogcore-sys) from crates.io
for raw bindings and bundled Cog Core sources.

## Rules

**R1: layers depend only downward.** A layer crate's published dependencies are the
kernel, crates of its own layer, and external crates. Dev-dependencies are exempt: a test
may check one layer against another (`consortium-ipc-can`'s
`tests/chip_halves.rs` compiles both chip HALs' CAN halves into the transport), and cargo
strips dev-dependencies from the published manifest.

**R2: mechanisms in the kernel, protocols in a layer.** When two layers need the same way
across a boundary, the mechanism moves into the kernel and each protocol stays where it
is.

**R3: a binding speaks a specification, never a peer.** `consortium-pmi-scmi` implements
SCMI, not "the i.MX System Manager"; the same client would talk to any SCMI platform.
`consortium-pmi-cmse` should likewise speak a secure-gateway ABI, so the server behind it
can be Consortium's generated stage or TF-M without the support layer depending upward on
the expansion layer.

**R4: the kernel defines, support implements.** A seam that a chip HAL must implement for
another layer's sake lives in the kernel, so the chip HAL implements it on its own types
and the orphan rule needs no adapters. A support crate that declared such a seam would
force every consumer into newtypes or an upward dependency.

**R5: the toolchain reads facts and emits code.** It may depend on a layer crate only for
host-buildable facts: constants, `const fn` layout calculations, encoders that the
generated code must agree with. It never runs a layer's behavior. Such facts live in a
`facts` module of the layer crate (pure data and `const fn`s, with no `unsafe` and no
hardware access), and the toolchain reads them with the crate's default features off
([below](#the-toolchains-facts)).

**R6: layers meet only in composition roots.** Generated `consortium.gen.rs`,
`consortium-runtime-app`, `consortium-runtime-mcu`, and the user's application and
firmware crates are where a transport is handed a chip HAL's driver, a TEE session is
opened beside a channel, or a PMI backend is installed before the first driver. A
runtime crate may depend on any layer; no layer crate may depend on a runtime.

## Worked examples

### Platform management

PMI looks like it crosses layers: on i.MX 95 it talks to the System Manager over a
mailbox, as IPC does, and on i.MX 93 it calls the secure world through veneers, which
looks like FFI. It crosses none:

| Part                                       | Where       | Depends on                                                                              |
| ------------------------------------------ | ----------- | --------------------------------------------------------------------------------------- |
| `consortium_hal::{claim, pmi}`             | Kernel      | `consortium-core`                                                                       |
| `consortium-pmi-scmi` (SCMI agent)         | Support     | `consortium-core` (`Region`, `Doorbell`, `TrySend`/`TryRecv`, `wait`), `consortium-hal` |
| `consortium-pmi-cmse` (stage and services) | Support     | `consortium-hal`                                                                        |
| Each chip HAL's claim backend              | Support     | `consortium-hal`                                                                        |
| Installing the backend before any driver   | Composition | generated `init()`                                                                      |

The SCMI agent and the shared-memory transport are both protocols on the kernel's
mailbox mechanism. Neither depends on the other: they are built from the same `Region`
and `Doorbell` types, and `consortium-cfg` keeps them off each other's lines
(`CFG0702`). PMI is a support **service**: its interface is in the kernel (`claim` for
drivers, `pmi` for user code), and its backends are bound per platform by mechanism
(SCMI, CMSE, later RPMI).

The secure-gateway mechanism is still inside `consortium-pmi-cmse` (hand-written
assembly, because the CMSE ABIs are not stable Rust). When PMI and CRY share that gateway on Cortex-M33,
move the common veneer mechanism into the kernel (R2). Support keeps the PMI ABI,
platform setup and hardware drivers. Expansion defines CRY calls and key policy.
The generated secure image composes the services without a dependency between
layers. The proposed direct Cortex-M7 path to ELE needs no CMSE gateway.

### Wired transports

Before 2026-12-19 both wired transports carried chip glue. The UART transport re-exported
each chip HAL's `uart` module behind chip features; the FDCAN transport declared its own
`CanTx`/`CanRx` traits, so it needed per-chip newtypes (`CanBusTx`, `CanBusRx`) to
implement them on the HALs' halves. Both made communication depend on support.

Now neither names a chip:

- **UART.** The seam is `embedded-io-async`, which both chip HALs already implement on
  `Uart`, `BufferedUart` and their halves. The transport's `UartRead`/`UartWrite` are
  blanket-implemented over it (or Tokio's IO under `std`), so the re-exports carried
  nothing.
- **CAN.** The frame seam (`CanFrame`, `CanTx`, `CanRx`) moved to
  `consortium_hal::bus::can`. Each chip HAL implements it on its own
  `can::CanTx<'_, Async>`/`can::CanRx<'_, Async>`, and the transport re-exports the
  traits. Pass the halves to `CanTransport::new(chan, tx_id, rx_id, tx, rx, rx_buf, mtu)`.

Generated firmware `init()` consumes the assigned drivers for
[dedicated wired endpoints](../content/guide/manifest.md#wired-endpoints).
It installs a filtered CAN or CAN FD controller, or a UART with optional
RTS/CTS and receive DMA. The MCU runtime re-exports the selected transport
through `ipc-can` and `ipc-uart`. Handwritten composition remains available.

### Interrupts

The kernel names lines and binds them, and the chip HAL drives the controller:

- `consortium_hal::line::{Line, Irq}` say how a source reaches the core.
- `consortium_hal::interrupt::typelevel::Interrupt` carries a line's number **and its
  controller** (`type Controller: InterruptController`), so `enable()`, `pend()` and
  `set_priority()` reach hardware without the kernel naming any.
- Each chip HAL's `nvic` module drives the Cortex-M NVIC, implements
  `InterruptController` as `nvic::Nvic`, exposes it as `interrupt::Controller` for
  `typelevel_interrupts!`, and provides `InterruptExt` for the PAC's `Interrupt` enum.
  A RISC-V HAL would provide a PLIC or CLIC module in the same place.
- Generated code calls `<hal>::nvic::…` for priorities and enables, through the chip HAL
  it already names.

## Kernel exceptions

Two kinds of target-specific code live in `consortium-core`, because both the Linux
runtime and firmware need them and they must sit below the chip HALs and
`consortium-runtime-app` alike:

- **Type-A bell register models** (`bell::ipcc`, `bell::mu`, `bell::hsem`), behind core's
  chip features. The Linux side drives them through UIO (`BellA::new_mapped`) without
  linking a chip HAL. Moving them out would need a support crate that both the chip HALs
  and `consortium-runtime-app` depend on.
- **Cache maintenance** for `CachedRegion` (AArch64 and Cortex-M7), gated on the target
  architecture rather than a feature.

The kernel's vocabulary still says "NVIC" in one place: `Line::Nvic(n)` and
`Line::nvic()`. Renaming them to an architecture-neutral spelling touches every generated
peripheral map, so it waits for the first non-Cortex-M HAL.

## The toolchain's facts

The toolchain depends on two layer crates, each only through a `facts` module, and on no
layer crate's runtime side (`CLN-F2`, done 2026-12-19):

| Edge                                       | Facts                                                                                                                                 | Why the toolchain needs them                                                   |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `consortium-cfg` → `consortium-ipc-memory` | `facts`: `CHANNEL_NUM_MAX`, `DESCRIPTOR_LENGTH`, `SLOT_ALIGNMENT`, `SLOT_HEADER`, `slot_stride`, `slot_offset`, `required_region_len` | Sizing and validating each `[[ipc.channel]]` window against the CIPC layout    |
| `consortium-cfg` → `consortium-pmi-cmse`   | `facts`: the table records (`Op`, `Clock`, `Pad`), `ABI_VERSION` and `version`                                                        | Emitting the version the non-secure `Cmse` expects from the generated `stage!` |

Both dependencies have default features off, so neither the transport's `std`/UIO side
nor the `mimx93` claim backend is compiled into the toolchain. Names generated code
calls (`impl_channel!`, `install`, `ConnectError`, `stage!`, `Cmse`) are not
dependencies: they are the toolchain's output contract (see [Toolchain](#toolchain)).

Build-environment names belong to that contract too. `consortium_cfg::config` defines
`CSTI_MANIFEST_PATH_ENV`, `CSTI_MCU_PATH_ENV` and `TEE_UUID_ENV`; `consortium-tee`
keeps its own `TEE_UUID_ENV` for TA build scripts, and `consortium-builder`'s tests,
with `consortium-tee` as a dev-dependency, check that the two agree.

Edges that look like departures but are allowed: `consortium-data`'s dev-dependency on
`consortium-pmi-scmi` and `consortium-cfg`'s on the chip HALs, the runtime sides of its
`facts` crates and `consortium-runtime-app` (R1, tests), the runtimes' dependencies on
every layer (R6), and every crate's dependency on the kernel.

## Checking a change

- **New crate.** Name its layer first. If it belongs to none, it is a kernel crate (and
  must meet all four kernel properties) or a composition root.
- **New dependency between workspace crates.** Allowed if it points into the kernel, stays
  within a layer, starts at a composition root, or is a dev-dependency. Otherwise move the
  shared part into the kernel (R2, R4) or the wiring into a composition root (R6). From
  the toolchain, a dependency on a layer crate reads that crate's `facts` module only,
  with default features off (R5).
- **New seam a chip HAL implements.** Put the traits in `consortium-hal` (firmware-only)
  or `consortium-core` (also needed on Linux or the host).
- **New generated call.** It names a layer crate's public API, so that API is now part of
  the toolchain contract; keep it stable or change both sides together.
