# Maintenance Changelog (`CLN`)

What each finished `CLN` item changed and how it was checked. The
[roadmap](../roadmap/maintenance.md) orders the work.

## CLN-G1 Cog bindings

The [standalone package](https://github.com/consortium-rs/cogcore-sys)
owns bindgen, the Cog 0.19.1 source snapshot at `b19d72a`, the C headers
and licenses. The WebKit adapter keeps the safe wrappers and uses the
[existing 0.8.0 release](https://crates.io/crates/cogcore-sys/0.8.0).
The registry checksum, both license files and vendored sources were checked.
The publisher discovers 26 packages and excludes the bindings.

The WebKit and HMI suites passed in a clean AArch64 Linux workspace
without the bindings checkout. The unpacked standalone archive passed its
native test against WPE WebKit 2.52.4. The Armv7 library built against
Debian WPE WebKit 2.48.3 headers and its tests passed `cargo check`.
Bindgen produced eight warnings about 32-bit C size parameters. The
target size assertion passed. The standalone CI workflow runs native
amd64 and arm64 tests and links Armv7 tests. Hosted runs remain pending.

## Hardware runbook

The [hardware runbook](../verification/index.md) now groups the suite
procedures, connector map and [physical jumpers](../verification/index.md#header-wiring).
Each family owns its RPMsg interop manifests. The selector reuses the checked-in
endpoints and stages board overrides under `target/`. The wired links, UART
loopback, timer and DK serial buses use expansion or onboard connectors.
BSP import releases pinctrl claims for the exact controllers disabled in
the generated Linux tree. Other consumers still reserve their pads.
The i.MX93 probe leaves the PMIC on LPI2C2 and uses LPI2C4. DK P5 now
checks active-high LD9, and SPI6 covers 8- and 16-bit frames. The C firmware
built for all three targets, and both FRDM images passed emulated counter
exchanges. All six COM-A3 suites linked and staged. The DK builds skipped
the remoteproc check because the local kernel tree lacks M33 support.
Verify with OpenSTLinux before running on hardware. Physical runs remain pending.

## Dec 30, 2026

- **Formal checks.** TLA+ tools are pinned to 1.7.4. Upstream rebuilds the
  1.8.0 jar on every push, which broke the checksum. All 20 model checks give
  the expected results.
- **CI.** Host tests run in parallel jobs by layer, with the toolchain in two.
  A new push cancels the PR's older checks. `host crate tests` stays the
  required check and passes only if every job does.
- **Dependencies.** Semver-compatible Rust updates, `libloading` 0.9 in the
  OpenAMP test, and the scripts lockfile. PocketJS moves to 0.18, so bundles
  built with 0.17 must be rebuilt. It has not run on a display.
- **Publishing.** `publish.py` sends new crates first, after the updates they
  need. When either allowance runs out or crates.io refuses a publish, it
  continues with the other kind.
- **Roadmap.** [2027](../roadmap/index.md) runs in 42-day cycles, one minor
  release each. Finished 2026 plans are archived.

## Dec 26, 2026

- **CLN-D.** Both implementation steps are complete. The
  [hardware runbook](../verification/index.md) tracks physical checks separately.
- **CLN-D1.** [Family projects](../verification/index.md#project-map) separate
  examples from board tests. Each suite selects its own endpoints and the runner
  grades an explicit stage list. The 32 migrated IR snapshots are unchanged.
  Checked all 52 projects and staged i.MX 93 bring-up against Linux. No board
  runs were performed for this migration.

- **CLN-D2.** [Endpoint generation](../../content/guide/build-and-deploy.md#endpoint-generation-and-editor-setup)
  now publishes modules and linker maps in per-configuration directories
  under `target/consortium/generated/`. The fingerprint covers the manifest,
  Cargo inputs, builder and protocol versions, and the rendered results of
  schema and chip resolution. Publication uses a project lock and atomic
  file replacement. The CLI sends path metadata directly to the caller.
  Standalone Cargo checks stage the module in Cargo's `OUT_DIR` so
  rust-analyzer can index endpoints outside the project workspace.
  The templates, examples and RPMsg harness use the runtime macros.
  Linker snapshots now live with the configuration tests.

  Checked all 34 example manifests with `csti generate`, all nine Rust app
  and firmware crates with standalone Cargo checks, and representative
  projects with `csti check`. Built and staged the wired i.MX 93 example
  and a new i.MX 93 project. Verified concurrent generation, unchanged
  rebuilds, missing outputs, manifest switches, missing CLI diagnostics
  and prepared builds without CLI recursion. Confirmed rust-analyzer
  completion and go-to-definition for `init` on Linux and Cortex-M33.
  The toolchain, composition and maintenance suites passed. Board runs
  remain under [COM-C1](../roadmap/communication.md#com-c-wired-links).

## Dec 25, 2026

- **CLN-E.** The [User Guide](../../content/guide/index.md) now leads into
  six reference chapters. Development Notes separate implementation details,
  hardware evidence and active plans from [historical designs](../stale/index.md).
  `AGENTS.md` covers the shared kernel and routes contributors to area-specific
  assistance. Crate overviews and READMEs were reviewed across all 25 packages.
  Checked the rendered book, internal links, local rustdoc builds and host suites.

## Dec 19, 2026

- **CLN-F2.** _Done._ The toolchain's dependencies on layer crates are facts only (rule
  R5), each through a `facts` module of pure data and `const fn`s.

  | Before                                                                                                      | After                                                                                                               |
  | ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
  | `consortium-cfg` → `consortium-ipc-transport-memory` with default features (`std`, UIO, `tracing`)          | `default-features = false`; reads only `facts` (`CHANNEL_NUM_MAX`, `SLOT_HEADER`, `slot_offset`, `slot_stride`, …)  |
  | Slot geometry spread over `descriptor.rs` and `slot.rs`                                                     | `consortium_ipc_transport_memory::facts`, re-exported at the crate root as before                                   |
  | `consortium-cfg` reads `consortium_pmi_cmse::__stage::{Clock, Pad, version}` (the macro's hidden internals) | `consortium_pmi_cmse::facts::{Clock, Pad, Op, ABI_VERSION, version}`; `__stage` re-exports them for `stage!`        |
  | `consortium-builder` → `consortium-tee` for `TEE_UUID_ENV`                                                  | `consortium_cfg::config::TEE_UUID_ENV` beside `CSTI_*_ENV`; `consortium-tee` is a dev-dependency checking agreement |

  Generated code is unchanged: `ConnectError`, `impl_channel!`, `install` and `stage!`
  were never dependencies but names in the toolchain's output contract, which
  [Architecture](../architecture.md#the-toolchains-facts) now states. `consortium_tee::TEE_UUID_ENV`
  stays for TA build scripts. `encode_pad` is used only by `consortium-cfg`'s tests,
  through the existing `mimx93` dev-dependency, as are `__stage::{gate_count, rows}`.

  Checked: `cargo test` for `consortium-ipc-transport-memory` (also its
  `--no-default-features` `async_atomic_waker_test`), `consortium-pmi-cmse` (with and
  without `mimx93`), `consortium-data`, `consortium-builder` and `consortium-cfg` with
  `CI=1 INSTA_UPDATE=no` (UI crates included; the `sm` test still needs the `imx-sm`
  submodule this checkout lacks); `cargo clippy --all-targets -D warnings` on the touched
  crates; `consortium-pmi-cmse --features mimx93` on thumbv8m and the memory transport
  `--no-default-features` on thumbv7em and thumbv8m (with `defmt`).

- **CLN-F1.** _Done._ The workspace is described as four layers (Toolchain, Support,
  Communication, Expansion) over a contract kernel (`consortium-core`, `consortium-hal`,
  `consortium-macros`), with composition roots above them; [Architecture](../architecture.md)
  is the normative page. Two code changes bring the kernel and the wired transports in
  line with it.

  | Before                                                                      | After                                                                                              |
  | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
  | `consortium_hal::nvic` over `cortex-m`; `consortium-hal` depends on it      | `<hal>::nvic` in each chip HAL; `consortium-hal` has no architecture dependency                    |
  | `typelevel::Interrupt` calls the NVIC directly                              | `typelevel::Interrupt::Controller: InterruptController`, exposed as `<hal>::interrupt::Controller` |
  | `consortium_hal::nvic::Irq`                                                 | `consortium_hal::line::Irq`, re-exported as `<hal>::nvic::Irq`                                     |
  | `consortium_hal::interrupt::InterruptExt` over `cortex_m::InterruptNumber`  | `<hal>::nvic::InterruptExt` over the HAL's `IrqNumber` (the PAC `Interrupt` enum and `Irq`)        |
  | FDCAN's own `CanFrame`/`CanTx`/`CanRx`, chip newtypes `CanBusTx`/`CanBusRx` | `consortium_hal::bus::can`, implemented by each chip HAL on `can::CanTx`/`CanRx<'_, Async>`        |
  | UART and FDCAN chip features, re-exports and optional chip-HAL dependencies | None: both transports depend only on the kernel                                                    |

  Generated code calls `<hal>::nvic::…` instead of `<hal>::hal::nvic::…`; the committed
  melt-pot `consortium.gen.rs` files, the `consortium-cfg` snapshots and UI crates were
  regenerated. Under `std` the seam's futures must be `Send`, so STM32MP2's CAN halves
  now keep the `CAN_SRAM` base as an address rather than a `*mut u8`. Each transport's
  tests compile both chip HALs' halves into it as dev-dependencies, and the thumb
  `check-ipc-m7`/`-m8` recipes check the chip HALs directly where they used to reach
  them through the transports' chip features. This reverses the FDCAN part of `CLN-B`.

  Checked: `cargo test` for `consortium-hal`, both chip HALs (every chip feature), both
  wired transports (every feature set) and `consortium-cfg` (UI crates included; the
  `sm` test needs the `imx-sm` submodule, which this checkout lacks); `cargo clippy
--all-targets -D warnings` on the touched crates; every `check-ipc-m7`/`-m8` line on
  thumbv7em and thumbv8m; `cargo check` of the four melt-pot firmware crates.
  `CLN-F2` (the toolchain's facts edges) and `CLN-F3` (architecture-neutral `Line`
  naming) stay open.

  Follow-up the same day: kernel crates compile Consortium-defined interfaces
  unconditionally and gate items defined over an external crate's traits.
  `consortium-hal`'s `embedded-can` dependency is behind a `can` feature (`bus::can`),
  and `embedded-hal`/`-async` behind an `embedded-hal` feature (`bus::i2c`, `bus::spi`,
  `gpio::Error`'s impl); both chip HALs enable both, the FDCAN transport `can`. Core
  already gated its `gpio` doorbell and codecs. `thiserror`, `embassy-sync` (needed on
  the CM0+) and the macros' `heck` stay as they are. Every crate's README and crate
  documentation gained a "Place in the architecture" section, and stale passages about
  transport chip features, the time-driver feature and interrupt vectors were corrected.

## Dec 18, 2026

- **CLN-C.** _Done._ Fewer type parameters on the typed IPC layer, and the features
  nothing uses removed.

  | Before                                              | After                                                                       |
  | --------------------------------------------------- | --------------------------------------------------------------------------- |
  | `Channel<D, T, Tr, C>` with `Direction`, `Tx`, `Rx` | `Sender<T, Tr, C>`, `Receiver<T, Tr, C>`                                    |
  | `Transceiver<TyTx, TyRx, TrTx, TrRx, C>`            | `Transceiver<P: Protocol, Tr: Split>`                                       |
  | `ChannelError<C: Codec, Tr: TransportError>`        | `ChannelError<CE, TE>`, `core::error::Error` when both are                  |
  | `recv() -> ReceivedMessage<'_, T, C>`               | `recv() -> C::Decoded<'_>`                                                  |
  | inherent `split()` on each transport                | `consortium_core::Split`, implemented by memory, UART and FDCAN             |
  | memory `Instance::{TxMsg, RxMsg, Codec}`            | `Instance: Protocol`; `Connected<T> = Transceiver<T, InstanceTransport<T>>` |

  `Sender` and `Receiver` carry no bounds and a `PhantomData<fn(&T) -> C>` marker, so
  `Send`/`Sync` no longer depend on the message type; `ipc::sealed` went with
  `Direction`. `Protocol` names `Tx`, `Rx` and `Codec` once per endpoint; `Split`
  leaves its halves unbounded, because a half implements its transport trait only under
  conditions of its own (a `Send` doorbell, matching IO errors). `Transceiver::split_from`
  splits and builds both halves; the memory crate's `Transceiver::new` wrapper is gone,
  since `Protocol` cannot be inferred from the halves. A zero-copy `Decoded<'_>` still
  pins the scratch buffer through `recv`'s `&mut self`.

  Features removed: `time-driver-lpit` on `consortium-hal-imx9` (generated `init()`
  installs the driver, as STM32MP2 already did) and with it the generated i.MX
  `Config::time_driver` knob; the `stm32mp2xx` aliases on both runtimes;
  `consortium-runtime-mcu`'s `ipc` alias for `ipc-shm`; `consortium-runtime-app`'s
  `hmi`, which enabled `consortium-hmi` but re-exported nothing; and
  `consortium-macros`' `codec`, whose only macro was `TrustedArchive` (`COM-A1`).

  Generated code changes only on i.MX controller cores, where the time-driver bring-up
  is no longer behind `config.time_driver`; `impl_channel!` keeps its arguments.
  Checked in the full container: `cargo test` for `consortium-core`, the three
  transports (each feature set), `consortium-cfg` (UI crates included), `csti` and
  `consortium-macros-impl`; `just cargo-lint`.

## Dec 16, 2026

- **CLN-B.** _Done._ The workspace goes from 45 crates to 26. Nothing was added; every
  item either moved into the crate that uses it or was removed.

  | Before                                                                                                    | After                                                                        |
  | --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
  | `consortium-{codec,ipc,runtime,tee}-macros{,-impl}`, `consortium-log-macros`, `consortium-macros-helpers` | `consortium-macros` (one feature per family) and `consortium-macros-impl`    |
  | `consortium-log`                                                                                          | `consortium_core::log` (`log-defmt`, `log-tracing`)                          |
  | `consortium-codec`                                                                                        | `consortium_core::codec` (`postcard`, `prost`, `rkyv`, `alloc`)              |
  | `consortium-ipc`                                                                                          | `consortium_core::ipc`                                                       |
  | `consortium-dts`                                                                                          | `consortium_cfg::dts`                                                        |
  | `consortium-cfg-common`                                                                                   | `consortium-data` (`config`, `database`); `TEE_UUID_ENV` to `consortium-tee` |
  | `consortium-hmi-input`                                                                                    | `consortium_hmi::input`; the bridge is behind a default `std`                |
  | `cogcore`                                                                                                 | `consortium_hmi_webkit::cog`                                                 |
  | `consortium-ipc-transport-fdcan-embedded`                                                                 | chip features on `consortium-ipc-transport-fdcan`                            |
  | `consortium-runtime-sys`                                                                                  | hand-written `consortium_runtime_mcu::rsc_table`                             |
  | `consortium-ffi`, `consortium-ort`, `consortium-runtime-spl`                                              | removed (stubs; `COM-B2` brings FFI back)                                    |

  The log facade had to move into core rather than merge with `consortium-dbg`: core
  logs through it and `dbg` depends on core, so the merge would have been a cycle.
  `consortium-ipc` followed the codecs into core because, with them there, it was only
  vocabulary over core's traits; the transports stay separate, so core still owns no
  wire protocol. `consortium-cfg-common` went whole into `consortium-data` rather than
  splitting, because its `database` types need `Party`, `VisibleCore`, `MemoryRegion`
  and the core-name newtypes from `config`. `dbg`, `tee` and `hmi` stay crates: each has
  a consumer that is not a runtime (host decoders, TAs, the PocketJS shell on macOS).

  Behaviour changes: `consortium-ipc`'s `alloc` and `futures` features gated nothing and
  are gone; core's `log-tracing` does not imply `alloc`, so rkyv keeps its trusted path
  unless `alloc` is asked for; the resource table drops its flexible array members, with
  its section layout unchanged and every struct size asserted at compile time. Firmware
  builds no longer need libclang (only `cogcore-sys` still runs bindgen).

  Checked in the full container: `cargo check --workspace --all-targets` (WebKit
  included), the `ipc`, `cfg`, `tee`, `dbg`, `codec`, `pmi` and `hmi` host bundles,
  `check-ipc-m8`/`m7`, `cargo test -p consortium-builder -p csti`, and `defmt` firmware
  checks of `consortium-runtime-mcu`, `consortium-hal-stm32mp2` and `consortium-dbg`.
  Snapshot contents are unchanged apart from renamed files and paths. The RISC-V checks
  did not run: the container image has no `riscv32imc` target.
