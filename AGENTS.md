# Consortium Project Assistance Guide

Consortium is a Rust workspace for heterogeneous multiprocessing systems, especially
SoCs that pair a Linux-capable A-core with Cortex-M, Cortex-R, or RISC-V real-time
cores. The repository is early-stage and moving quickly. Prefer reading the current
crate sources and manifests over relying on older docs, examples, or design notes.

## Working in this repository

- Check the working tree before editing. Preserve unrelated changes, including
  changes to generated files and snapshots. Review the final diff for incidental rewrites.
- Start with the affected crate's manifest, source and tests. Check the current
  `justfile` before copying a recipe. Treat dated logs and stale notes as history.
- Read the relevant assistance chapter below before editing a subsystem. For work
  across boundaries, read both sides. Follow links into design notes as needed.
- Keep changes focused. Update the owning source, generator or schema and its tests
  together. Avoid hand-editing generated output.
- Report what you checked and what still needs a target, SDK or board.

## Architecture

[Architecture](docs/book/src/dev/architecture.md) defines the contract kernel,
four layers and composition roots. Read it before adding a crate or changing a
dependency between workspace crates. Update it when changing those relationships.

### Contract kernel

The kernel owns shared mechanisms and vocabulary. Keep its interfaces chip-agnostic,
architecture-neutral and protocol-free. Its workspace dependencies stay in the kernel.
Check callers in [Communication](docs/book/src/dev/communication/assistance.md)
and [Support](docs/book/src/dev/support/assistance.md) before changing shared
traits. IPC and SCMI share wait and region code.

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

#### Transport and channel changes

- Start in `consortium-core/src/transport/`. Keep `TrySendTransport` and
  `TryRecvTransport` frame-atomic and synchronous. Return `TryError::WouldBlock`
  without truncating or waiting. ISR, panic and logger callers rely on this.
- Keep async bounds usable without an allocator. With `std`, `MaybeSend` requires
  `Send`. Check both feature sets when changing a future or its captured state.
- Run `Connect` once before traffic and `Split`. Keep negotiated parameters in
  `Params`, link identity in the constructor and deadlines with the caller.
  Put bounds on the halves a caller uses.
- In `consortium-core/src/ipc/`, preserve the borrow from `Receiver::recv` through its scratch
  buffer. `Sender` and `Receiver` use caller-provided static buffers sized for
  the MTU. `Protocol` pairs message types with a codec.

#### Wakeup and cancellation tests

Read `consortium-core/src/bell/mod.rs` and `bell/tests.rs` before changing
a Type-A block. Keep MMIO sequencing in `BellHw`. Keep fences, critical sections,
waker registration and bounds checks in the generic implementation.

1. In `wait::park_until`, check for work, create the wait future, poll it once
   to register, check for work again, then park. Awaiting immediately can lose
   a publish during registration. Exercise `RacyDoorbell` in the memory
   transport's `tests/async_tokio/recv.rs`.
2. Mask every asserted line before waking. Dropping a pending `LineWait` disarms
   the line without acknowledging it. Each line has one waiter. Test cancellation
   and subsequent delivery against `FakeBell`.
3. Keep block tests focused on register mappings. Firmware vectors and Linux
   UIO services share this logic. Check [composition](docs/book/src/dev/composition/assistance.md)
   if changing the service interface.

#### Portable logging

Use `consortium_core::log` in shared code. Core's `defmt` enables `log-defmt`
and `std` enables `log-tracing`. Both can be active, and disabling both skips
argument evaluation. Keep side effects outside log calls. Use positional
arguments or implicit captures. Reserve structured fields and typed format
hints for code that enables only the corresponding backend.

In firmware use the facade's `panic!`, assertion and `unwrap!` macros so failure
reporting follows the selected backend. Keep the
[debug ring's write path](docs/book/src/dev/communication/assistance.md#debug-ring) free of logging.

#### Codecs and macros

`consortium_core::codec` has no default codec feature. Available families are
feature-gated on `consortium-core`:

- `postcard` exposes `PostcardCodec`.
- `prost` exposes `ProstCodec`.
- `rkyv` exposes `RkyvCodec`. Decode validates on both paths: `rkyv::access` with
  `alloc`, `rkyv::api::low::access` (no shared-pointer map) without it (`COM-A1`).
  There is no unvalidated path and no `TrustedArchive` marker.

`CodecFor<T>` owns the associated `Decoded<'buf>` type, so channel and TEE code should
avoid assuming decode always produces an owned `T`.

Keep reusable `syn` helpers in `consortium-macros-impl/src/helpers.rs` and gate
each family on the facade. Check `IpcSafe` rejection of pointers, references,
function pointers and pointer-sized integers. Check schema fingerprints when
changing derives, including the separate `Schema` derive for prost messages.

Run `just test kernel host` for shared contracts. Inspect trybuild errors and
macro snapshots. Add `just test communication host` for transport changes and
`just test support host` for shared waits, provider changes or driver seams.

### Where to work

| Area               | Responsibility                                                                 | Assistance                                                     |
| ------------------ | ------------------------------------------------------------------------------ | -------------------------------------------------------------- |
| Toolchain          | Manifest schema, chip data, validation, code generation, builds and staging    | [Toolchain](docs/book/src/dev/toolchain/assistance.md)         |
| Support            | Chip PACs, HAL drivers, interrupt controllers and platform management backends | [Support](docs/book/src/dev/support/assistance.md)             |
| Communication      | Memory, UART and FDCAN transports, shared debug logging                        | [Communication](docs/book/src/dev/communication/assistance.md) |
| Expansion          | Trusted execution, HMI bridge, input model and UI backends                     | [Expansion](docs/book/src/dev/expansion/assistance.md)         |
| Composition roots  | Generated initialization, runtimes, applications and firmware                  | [Composition](docs/book/src/dev/composition/assistance.md)     |
| Board verification | Hardware bring-up, repeatable runs and evidence                                | [Verification](docs/book/src/dev/verification/assistance.md)   |
| Maintenance        | Tooling, Linux containers, documentation and publishing                        | [Maintenance](docs/book/src/dev/maintenance/assistance.md)     |

### Dependency rules

1. Published layer dependencies stay within that layer, the kernel and external
   crates. Dev-dependencies may cross layers. Composition roots bring layers together.
   Runtimes may depend on any layer. Other workspace libraries must not depend on runtimes.
2. Keep shared mechanisms in the kernel and protocols in their layers. SCMI and
   CIPC share regions and doorbells. Bind to the specification independently.
3. Put a shared driver interface in the kernel or use an established external trait.
   HALs implement it directly on their types. Keep chip names out of transports.
4. The toolchain can use another layer's host-buildable constants, layouts and
   encoders through its `facts` module with default features off. Build environment
   names belong in `consortium_cfg::config`.

## Development requirements

### Host execution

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

Run the commands below from the repository root. Apply the host policy to the
Rust commands throughout the linked chapters. For example, on macOS use
`just linux-full 'just test communication host'`. Split mixed lint bundles so non-Rust
tools run on the host. Keep frontend installs on the host too.

### Workspace and tools

- The workspace includes `crates/*`, `examples/shared` and `examples/shared/rpmsg/common`. Build excluded
  endpoint crates through `csti build` so generated modules and build variables exist.
  The CLI lives in `crates/consortium-cli` and its Cargo package is `csti`.
- Use Rust 2024 and the pinned toolchain. Respect the workspace MSRV and any
  crate-specific override. Keep firmware paths usable with their declared
  `no_std`, allocation and feature constraints.
- Prefer established crates for common functionality. Check licensing for Apache-2.0
  compatibility. Workspace dependencies and build-dependencies need both `path` and
  `version`. Keep workspace dev-dependencies path-only.
- Keep unsafe blocks narrow. Explain the hardware, memory, aliasing or ABI invariant
  in a safety comment. In `quote!`, use `/// SAFETY:` and `///` continuation lines
  so `consortium_cfg::render` can restore comments after formatting.
- Use `cargo fmt` for Rust, Taplo for TOML and Vite+ (`vp`) for frontend work.
  Check `package.json` and `vite.config.ts` for project tasks.

### Commands

| Task                               | Command                                              |
| ---------------------------------- | ---------------------------------------------------- |
| List recipes or set up local tools | `just` or `just setup`                               |
| Run focused tests                  | `cargo test -p <package>` or `just test <area> host` |
| Run host checks                    | `just check`                                         |
| Inspect lint and formatting steps  | `just --show lint` and `just --show fix`             |
| Build or serve the book            | `mdbook build docs/book` or `mdbook serve docs/book` |

Host areas are `kernel`, `toolchain`, `support`, `communication`, `expansion`,
`composition` and `maintenance`. Use `just test expansion tee` or
`just test expansion hmi` for one subsystem. The full expansion suite needs
Cog/WPE. Run `just test maintenance host` directly on the host for Python tests.

Prefer focused checks while iterating. Whole-workspace builds can include
platform-specific crates. Never assume all chip features can be enabled together.

### Documentation and review

- User guidance lives in `docs/book/src/content/`. Keep developer guidance under
  `docs/book/src/dev/` and register new chapters in `docs/book/src/SUMMARY.md`.
  Keep subsystem instructions in the relevant assistance chapter and link to
  designs for details. Keep this file focused on shared rules.
- The six layer references in `docs/book/src/content/reference/` describe current behavior for
  application authors. Keep implementation details in Development Notes.
  Check the [roadmap](docs/book/src/dev/roadmap/index.md) before archiving a plan.
  Keep unfinished work active and preserve engineering logs.
  Link delivered work and verification from the [changelog](docs/book/src/dev/changelog/index.md).
- Exercise the affected feature combinations and error paths. Prefer host fakes
  for logic and record hardware verification separately.
- Review snapshot changes explicitly. Local insta and configuration tests can
  accept new output automatically. Check `git status --short` and `git diff --check`
  before finishing.
