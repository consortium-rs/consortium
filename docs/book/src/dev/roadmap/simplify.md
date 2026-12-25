# Simplify (`CLN`)

The workspace had 45 members before `CLN-B` and 26 after. Prefer extending an
existing crate when a module or feature meets the need. A separate crate
can be justified by proc-macro requirements, publishing or licensing,
incompatible build targets, or heavy dependencies that most users can skip.

- [ ] **`CLN-A` Measurements.** Record the crate graph, feature matrix, public
      API size, compile times and generated Rust size together.
- [x] **`CLN-B` Crate consolidation.** [Done (2026-12-16)](../changelog/maintenance.md#dec-16-2026).
- [x] **`CLN-C` API cleanup.** [Done (2026-12-18)](../changelog/maintenance.md#dec-18-2026).
- [ ] **`CLN-D` Generated code and examples.** Reduce `consortium.gen.rs` and
      separate application examples from hardware fixtures (`CLN-D1`).
- [x] **`CLN-E` Documentation.** [Done (2026-12-25)](../changelog/maintenance.md#dec-25-2026).
      The [guide](../../content/guide/index.md) and six reference chapters cover
      the current workspace. Contributor assistance lives alongside the source.
- [ ] **`CLN-F` [Architecture](../architecture.md).**
  - [x] `CLN-F1` Kernel interrupt and CAN interfaces, with chip glue in the HALs.
        [Done (2026-12-19)](../changelog/maintenance.md#dec-19-2026).
  - [x] `CLN-F2` Toolchain dependencies on host-buildable facts.
        [Done (2026-12-19)](../changelog/maintenance.md#dec-19-2026).
  - [ ] `CLN-F3` Architecture-neutral `Line` naming with the first non-Cortex-M HAL.
- [ ] **[CLN-G Package consolidation](#cln-g-package-consolidation)**

## CLN-G Package consolidation

Both steps are open and can land independently. The final toolchain has
three library packages. `consortium-data` owns schema and chip data,
`consortium-cfg` builds the [SUP-F2 browser adapter](../support/cfg/sup-f-configurator.md#sup-f23-the-wasm-binary),
and `consortium-builder` builds the native CLI.

### CLN-G1 Extract cogcore-sys

Move the raw bindings, vendored Cog sources, headers, build script and
license notices together to a standalone repository. Keep the safe Cog
wrappers and HMI integration in `consortium-hmi-webkit`.

1. Preserve the crates.io package name, ownership and release history.
   Replace inherited workspace metadata with standalone values and document
   the vendored revision and native dependencies.
2. Establish independent Linux CI for the packaged sources and bindings.
   Verify the host, AArch64 and Armv7 builds against the supported WPE SDKs.
3. Switch `consortium-hmi-webkit` to a verified registry release before
   removing the local package. Update the lockfile, host and cross-target
   recipes, publishing order and Rust upgrade checks.

**Exit check.** Run the WebKit integration tests from a clean checkout
without a sibling bindings repository. Verify the published package includes
the C sources and licenses and that the release pipeline no longer publishes it.

### CLN-G2 Move csti into consortium-builder

Keep the builder library API and the executable name `csti`. Move the CLI
entry point and command modules to `crates/consortium-builder/src/bin/csti/`.
Declare a binary target with `required-features = ["cli"]`. Make CLI-only
dependencies such as `clap` and `dialoguer` optional. Library consumers
should get the existing default behavior without pulling in the CLI.

The proposed source installation command after migration is

```sh
cargo install consortium-builder --features cli --bin csti
```

Existing `cargo install csti` commands will still resolve the old package.
Document the transition in the final standalone release and installation
guide. Update Cargo package selectors in CI, recipes, tests, release scripts
and binary installation metadata. Keep the existing `csti` archive names,
target triples and executable paths.

**Optional installers.** Consider `install.sh` for Linux and macOS and
`install.ps1` for Windows. Both should select a supported release asset,
accept a pinned version and destination, verify the published checksum
before installation and fail clearly on unsupported targets. Include
checksum publication in the release workflow before shipping installers.

**Exit check.** Build the library without CLI dependencies. Run command
and template tests with `cli` enabled, install from the packaged source,
and smoke-test `csti --version` and project creation from release archives.
Retire the standalone workspace package once those paths work.

## Workspace size

Prefer **30 or fewer workspace members**. The projection reaches 30
with the four proposed NPU and CRY packages. If a change would exceed 30, explain why an existing crate or
feature cannot meet the requirement. The count alone does not block a
necessary addition.

| Milestone                                                                | Change                                                     | Workspace members |
| ------------------------------------------------------------------------ | ---------------------------------------------------------- | ----------------: |
| Current                                                                  | 25 packages under `crates/` and `examples/melt-pot/shared` |                26 |
| [CLN-G1](#cln-g1-extract-cogcore-sys)                                    | Consume `cogcore-sys` from the registry                    |                25 |
| [CLN-G2](#cln-g2-move-csti-into-consortium-builder)                      | Build `csti` inside `consortium-builder`                   |                24 |
| [COM-B1.1–7](../communication/com-b1-rpmsg.md)                           | Add `consortium-ipc-rpmsg`                                 |                25 |
| [COM-B1.8](../communication/com-b1-rpmsg.md#com-b18-debug-logging)       | Add both debug backends and retire `consortium-dbg`        |                26 |
| [SUP-F2.3](../support/cfg/sup-f-configurator.md#sup-f23-the-wasm-binary) | Build the WASM binary inside `consortium-cfg`              |                26 |
| [EXP-C](expansion.md#exp-c-npu-inference)                                | Add `consortium-npu`                                       |                27 |
| [EXP-D1](expansion.md#exp-d1-service-boundary)                           | Add `consortium-cry`                                       |                28 |
| [EXP-D2](expansion.md#exp-d2-stm32mp2)                                   | Add `consortium-cry-stm32mp2`                              |                29 |
| [EXP-D3 and EXP-D4](expansion.md#exp-d3-imx-93)                          | Add `consortium-cry-imx9` for both i.MX targets            |                30 |

Count `workspace_members` from `cargo metadata --no-deps --format-version 1`.
Additional binary targets and registry dependencies do not add members.
The projection assumes no other net package changes.
