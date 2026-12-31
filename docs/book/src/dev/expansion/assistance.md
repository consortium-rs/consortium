# Expansion assistance

Consult [Expansion](index.md) for current designs. Coordinate generated entry
points with [composition](../composition/assistance.md) and staging with the
[toolchain](../toolchain/assistance.md).

Run `just test expansion host` for both TEE and HMI in the full Linux image.

## Trusted execution

Read the [Expansion reference](../../content/reference/expansion/index.md) and check current signatures in
`consortium-tee` and the `tee` family of `consortium-macros-impl`.

In `consortium-tee/src/param.rs`, primitives map directly to
`TeeParamSlot::Primitive` for any codec. Serialized slots use the codec chosen
by `#[tee_command(codec = …)]`. Keep a missing codec a compile error for
serialized types. The client allocates the Memref before invoking the TA.
Size `#[tee(max_size = N)]` for the worst-case encoding when the derive's
1024-byte default is unsuitable. Test the limit and an oversized input.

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

Keep client-only dependencies behind `ca`. The TA and Linux client use the
same Linux target triple, so a target-specific dependency alone can still
pull `std` into a TA and conflict with the panic handler in `optee_utee`.

`just test expansion tee` checks the shared TA library on
`aarch64-unknown-none` to catch accidental `std` dependencies before running
the host tests. To exercise the Linux-targeted TA binary too, set
`TA_DEV_KIT_DIR` and run `csti check --manifest examples/imx93/melt-pot/Consortium.toml`.
Confirm that the trusted application step ran.

Check the trybuild cases in `consortium-tee` and
expansion snapshots in `consortium-macros-impl`. Keep
`consortium-tee/tests/support/optee_utee_mock.rs` aligned with the typed API
used by `tests/tee_command_ta.rs`. The host recipe exercises TA expansion.
Check client changes with the appropriate Linux and OP-TEE dependencies.

## HMI

Keep service registration and response futures in `consortium-hmi` independent
of the backend and executor. Preserve the `no_std`, `IpcSafe` input model in
`consortium_hmi::input`.

- Keep raw Cog bindings in the [standalone repository](https://github.com/consortium-rs/cogcore-sys).
  Consume published releases from crates.io. In `consortium-hmi-webkit::cog`,
  expose GLib/GIO types through safe wrappers and document ownership, refcounts
  and lifetimes at each unsafe block. Verify debug URL and packaged dist behavior.
- See the [Expansion reference](../../content/reference/expansion/index.md). Keep the Rust
  PocketJS crates and the npm framework in `examples/pocket-hmi` on matching
  versions. Check both JS and pak staging in `dist/hmi/`, then verify
  `PocketApp::from_env`, frame-boundary delivery and CPU raster output.
- Run `just test expansion hmi` on Linux with Cog/WPE/WebKit installed. For portable
  changes use `cargo test -p consortium-hmi` and
  `cargo check -p consortium-hmi --no-default-features`. Test the native backend
  with `cargo test -p consortium-hmi-pocket`.
