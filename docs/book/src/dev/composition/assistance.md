# Composition root assistance

See the [runtime guide](../../content/guide/runtime.md) for callers and
[toolchain assistance](../toolchain/assistance.md) for generation. Make changes
in `consortium-cfg/src/emit/rust/`, the runtime crates or macro implementation.
Regenerate endpoint files through `csti`.

## Entry and initialization

`consortium-macros` (feature `runtime`) + `consortium-macros-impl` provide the
runtime entry-point attribute macros, re-exported by the runtime crates behind their
`macros` feature (default on). Firmware writes `#[consortium_runtime_mcu::main] async fn
main(spawner: Spawner)`; applications write `#[consortium_runtime_app::main] async fn
main()`. Either may return `()` or `Result<(), E: core::fmt::Debug>`. The macro only
stacks the executor attribute (`embassy_executor::main` / `tokio::main`, resolved through
the user crate's own dependency) and dispatches the outcome through `MainOutcome`. It
does not call generated initialization. An error is logged, then MCU parks with `wfi` or
the application exits non-zero. There is no `#[fail]` macro or name-shadow dispatch.

For application and firmware crates, keep `consortium_builder::build_script::configure()`
in `build.rs` and the runtime's `include_generated!()` at the crate root.
The [Cargo harness](../../content/guide/build-and-deploy.md#endpoint-generation-and-editor-setup)
selects the generated directory through `CSTI_OUT_DIR`.

Generated `consortium.gen.rs` exposes Embassy-shaped resources. `Config` is
`#[non_exhaustive]`, has public boolean fields, and has a hand-written `Default` enabling
every manifest-selected step. MCU `init(Config) -> (Peripherals, Channels)` is
infallible; AP `init(Config) -> Result<(Peripherals, Channels), ConsortiumInitError>` is
fallible because UIO opening and debug-console construction can fail. MCU knobs are
`logger`, `mpu` and `nvic` (plus `clock_check` where clocks are checked); a core with a
supported timer always brings up its time driver. AP knobs are `tracing`, `uio_irqs`, and
`dbg_console`. Cache enablement has no knob: a cached manifest window always enables the
required cache policy.

Keep the generated peripheral bundle limited to resources assigned to the core.
Install the claim backend before constructing drivers. Generate Type-A service
vectors alongside the time driver, enable the HAL's `rt` feature and check the
PAC vector names. Cores without PAC vector coverage need handwritten vectors.

## Endpoint lifetime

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

Keep Unix fd readiness tests independent of Linux UIO mapping. Drain and re-arm
the interrupt count before dispatching registered services. Type-A services
mask asserted lines before waking. GPIO services wake their `GpioSignal`.

On firmware preserve `no_std`, static scratch storage and the packed Linux
remoteproc ABI in `consortium-runtime-mcu`'s `rsc_table`. Check resource table
sizes and the linked `.resource_table` section when changing the layout.

## Build and verify

For every new example manifest, including HIL projects, follow the
[IR snapshot procedure](../toolchain/assistance.md#example-manifest-snapshots)
and commit the reviewed snapshot with the manifest.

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
workspace, or relative to `CSTI_MANIFEST_PATH` for a `unified` one, so the generated
`consortium.gen.rs` carries no build-host path. A nested manifest with several firmware
crates uses `CSTI_MANIFEST_PATH` for images under the project root.

Run `just test composition host` for runtimes, entry macros and shared example
messages. Add `just test toolchain host` for generated artifacts. Exercise the affected
endpoint with `csti check` and use `csti build` for linked artifacts. Review
regenerated files for host-specific paths. Follow the
[board procedure](../verification/assistance.md) for boot and IRQ behavior.
