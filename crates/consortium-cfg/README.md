# consortium-cfg

Turns a `Consortium.toml` manifest into validated configuration, generated Rust, and
Linux integration artifacts.

This is the crate that makes Consortium's "explicit cross-core contracts" idea pay
off. A manifest declares what the system _is_ — which cores exist, which memory
windows they share, which doorbell rings which — and this crate checks that against
the chip's real capabilities, then emits the bring-up code and device-tree nodes that
make it so. Firmware and application authors never write the address arithmetic, the
UIO ids, or the doorbell wiring by hand.

## Read-only inspection

`inspect` and `pipeline::inspect_for_linux` retain diagnostics and the furthest
available graph. Pass the inspection to `emit::view::View::render` for the clock,
pinout or ownership report. `emit::html::render` embeds the report in an offline
page. Build emitters and `eda::check` require successful compilation.

## Place in the architecture

**Toolchain.** Validation, lowering and the emitters. Its interface with the other
layers is what it emits: the names generated code calls in a layer crate
(`impl_channel!`, `bind_interrupts!`, `<hal>::nvic::…`, `claim::install`, `stage!`)
are part of that crate's public API, so a rename there is a change here too. It links
into no target.

It depends on a layer crate only for host-buildable facts, each through that crate's
`facts` module with default features off: `consortium_ipc_transport_memory::facts` (the
CIPC window geometry that sizes and validates channel windows) and
`consortium_pmi_cmse::facts` (the secure stage's table records and version hash). Its
dev-dependencies on the chip HALs, both `facts` crates' runtime sides and
`consortium-runtime-app` are tests that compile or check generated code, which is
allowed.

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.

## Pipeline

```text
Consortium.toml
  → parse → resolve → legalize → freeze
  → shared analyses
  ├─ emit::rust  → consortium.gen.rs and memory.x
  └─ emit::linux → consortium.dtsi and its wrapper DTS
```

`compile_with_diagnostics` returns a `Frozen` configuration or source-labeled
diagnostics. `Frozen::analyses` computes the UIO and firmware memory layouts,
controller setup, and interrupt routing once for the emitters and builder.

Schema types (re-exported here as `config`), chip databases, per-core chip maps, and vendor device trees come from
[`consortium-data`](../consortium-data) (re-exported here as `database`, `chipmap`,
`signal` for historical paths). [`consortium-builder`](../consortium-builder) drives this
and adds compilation, staging, and packaging.

## What validation catches

`compile_with_diagnostics` resolves `[profile] chip` through the embedded databases and then
rejects manifests asking for things the chip cannot do. The `CfgError` variants are
the interesting part of this crate's contract:

- a doorbell the chip does not have, or a doorbell channel outside its range;
- a channel whose party is not a visible core, or has no declared endpoint;
- two channels claiming the same doorbell channel;
- memory regions out of bounds, overlapping, or misaligned for the MPU;
- debug regions colliding with IPC regions;
- a peripheral owned by a core that cannot reach it — checked against the _per-core_
  chip map, so the filter is the peripherals that core's CMSIS view actually contains;
- `[peripheral.*]` with `secure = true`, since the chip HAL's singletons carry only the
  non-secure alias.

Catching these at manifest-parse time is the whole point: each would otherwise surface
as a silent bus error or a link that never wakes, on hardware, at 3am.

## Where the fixed decisions live

The UIO analysis fixes the AP-side address layout for the firmware, NVIC, and
Linux DTS outputs.

- **every device gets its `uioN` id by ascending mapped base** — the aggregate IPC
  shared-memory device, one device per distinct doorbell, and the aggregate debug-ring
  device — so ids follow the memory map the kernel enumerates;
- **within the IPC device, a region's `mmap_id` is its index in channel-declaration
  order**, and a doorbell always exposes its register window as `mmap_id` 0.

These are conventions rather than discoveries, which is why they are written down in
one place: three separate outputs have to agree on them.

## Emitters

`emit::rust` consumes the controller setup, vectors, and UIO layout to generate
bring-up code. Its linker-script renderer consumes the remoteproc memory
contract shared with the ELF validator. `emit::linux` consumes the UIO layout and
the same memory contract to generate the DTS.

- **Emitted `unsafe` blocks carry their justification as a `///` doc comment,** not a
  `//` comment. `proc_macro2` discards `//` comments because they are not tokens (a
  `///` comment survives as a `#[doc]` attribute), so `render` rewrites the doc lines
  back into ordinary comments after formatting. That is what keeps the rationale
  attached and satisfies `clippy::undocumented_unsafe_blocks` in the generated crate.
- **Items referencing a chip HAL are gated to `target_arch = "arm"`,** because the host
  trybuild harness never links one.

### Two design details worth understanding

**The AP zeroes the shared window; controller cores do not.** A carveout is `no-map`
reserved memory that survives a warm reboot, so a previous run's descriptor and slot
bytes could read as valid `CIPC` state. The AP is the primary in the descriptor
handshake, so it takes the first touch (`mmap_zeroed`).

**A doorbell singleton moves only once.** Two transceivers may share one doorbell block
(disjoint channels of the same MU or IPCC), so `emit::rust::ipc`'s `DoorbellSource` gives the
first user the constructor parameter and has later ones borrow from it. The AP has no
singletons at all — it reaches doorbells through UIO `mmap`.

## Generated code

The output is `src/consortium.gen.rs` in each endpoint crate, which the crate
`include!`s. It defines `Config`, `Peripherals`, `Channels`, and a synchronous
`init(config)` that:

1. resets the CDBG ring when the core has a `[dbg.<core>]` logger;
2. applies the selected MPU, NVIC, tracing, UIO, and time-driver policy;
3. installs each unsplit IPC transport behind its generated channel singleton;
4. returns the endpoint's peripheral allowlist and channel bundle.

The user connects channels independently with `Transceiver::connect(c.NAME).await`
or the deferred `Endpoint::new(c.NAME).connect().await` spelling.

Because a generated crate cannot be `cargo check`ed before the pipeline has run, the
melt-pot endpoint crates are excluded from the workspace.

## Device-tree output

`csti build --linux <DIR>` preprocesses the BSP board source and reads it, without
reprinting it, to find the remoteproc node (by `compatible`), the mailbox node at each
doorbell's address, and any enabled node already claiming a shared window. It emits:

- `consortium.dtsi`: reserved memory, UIO nodes, the doorbell's mailbox edited in place
  through its label, and the remoteproc fixup;
- `<board>-consortium.dts`: `#include "<board>.dts"` then `#include "consortium.dtsi"`,
  which the builder preprocesses and compiles with `dtc`.

Use `[dts] base` to select another BSP board source. Boot-firmware inputs (STM32MP2
RIF and flexgen, the i.MX 95 System Manager configuration) will be snippets the user
adds to their own files; complete generated trees are SUP-D of the
[configuration pipeline](../../docs/book/src/dev/support/cfg/pipeline.md).

## Adding to the schema

Work outward, because each step's tests depend on the previous: schema types in
`consortium-data`'s `config` → claims and validation in `resolve` → shared IR and its
backends. Update the diagnostic and IR snapshots under `tests/` when they change.

## Testing

```bash
cargo test -p consortium-cfg
just test cfg host
```

`tests/` holds `insta` snapshots of generated output plus a `trybuild` UI harness.
Update snapshots (`cargo insta review`) when generated output changes on purpose — the
snapshot diff is how a codegen change becomes reviewable.

The board-tree tests in `tests/linux_dts.rs` need a kernel checkout:
`CONSORTIUM_TEST_KERNEL` compiles every melt-pot wrapper with `dtc`, and
`CONSORTIUM_SNAPSHOT_KERNEL` checks the generated `consortium.dtsi` files against
`tests/snapshots/dts_fragments/` from Linux commit
`9437ee8b6cf607e883b36e44bd755968daaebd48` (`UPDATE_SNAPSHOTS=1` regenerates them). With the tree mounted at
`/root/linux`:

```bash
just linux-full 'CONSORTIUM_TEST_KERNEL=/root/linux CONSORTIUM_SNAPSHOT_KERNEL=/root/linux cargo test -p consortium-cfg --test linux_dts'
```

Mainline lacks the STM32MP257 remoteproc node the vendor BSP has, so the mailbox
removal is also tested with a fixture.

`Consortium.example.mimx95.toml`, `Consortium.example.stm32mp257.toml`, and
`tests/diag/` are the best references for current manifest syntax.

## License

Apache-2.0. See [LICENSE](../../LICENSE).
