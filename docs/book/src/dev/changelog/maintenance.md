# Maintenance Changelog (`CLN`)

What each finished `CLN` item changed and how it was checked. The
[roadmap](../roadmap/simplify.md#simplify-cln) orders the work.

## Dec 18, 2026

- **CLN-C** (part). `Channel<D, T, Tr, C>` becomes `Sender<T, Tr, C>` and
  `Receiver<T, Tr, C>`, with no bounds on either struct and a `PhantomData<fn(&T) -> C>`
  marker, so `Send`/`Sync` no longer depend on the message type; `Direction`, `Tx`,
  `Rx` and the `ipc::sealed` module are gone. `ChannelError<CE, TE>` takes the codec and
  transport error types directly and implements `core::error::Error` when both do.
  `ReceivedMessage` is removed: `Receiver::recv` returns `C::Decoded<'_>`, whose borrow
  of `&mut self` still pins the scratch buffer for rkyv's `&Archived`. `Transceiver`
  drops its codec bound. Generated code reaches the API only through `impl_channel!` and
  `Connected<T>`, so `consortium-cfg`'s snapshots are unchanged. The `Protocol` and
  `Split` steps and the feature clean-out remain.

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
