# Simplify (`CLN`)

> **2026 archive · 26 December.** Status and IDs below belong to the original plan.
> See the [2027 roadmap](../../index.md) for current priorities and the
> [board checklist](../../board-runs.md) for outstanding evidence.

The workspace had 45 members before `CLN-B` and 26 after. Prefer extending an
existing crate when a module or feature meets the need. A separate crate
can be justified by proc-macro requirements, publishing or licensing,
incompatible build targets, or heavy dependencies that most users can skip.

- [ ] **`CLN-A` Measurements.** Record the crate graph, feature matrix, public
      API size, compile times and generated Rust size together.
- [x] **`CLN-B` Crate consolidation.** [Done (2026-12-16)](../../../changelog/maintenance.md#dec-16-2026).
- [x] **`CLN-C` API cleanup.** [Done (2026-12-18)](../../../changelog/maintenance.md#dec-18-2026).
- [x] **[CLN-D Generated code and examples](#cln-d-generated-code-and-examples).** [Done](../../../changelog/maintenance.md#dec-26-2026).
- [x] **`CLN-E` Documentation.** [Done (2026-12-25)](../../../changelog/maintenance.md#dec-25-2026).
      The [guide](../../../../content/guide/index.md) and six reference chapters cover
      the current workspace. Contributor assistance lives alongside the source.
- [ ] **`CLN-F` [Architecture](../../../architecture.md).**
  - [x] `CLN-F1` Kernel interrupt and CAN interfaces, with chip glue in the HALs.
        [Done (2026-12-19)](../../../changelog/maintenance.md#dec-19-2026).
  - [x] `CLN-F2` Toolchain dependencies on host-buildable facts.
        [Done (2026-12-19)](../../../changelog/maintenance.md#dec-19-2026).
  - [ ] `CLN-F3` Architecture-neutral `Line` naming with the first non-Cortex-M HAL.
- [ ] **[CLN-G Package consolidation](#cln-g-package-consolidation)**

## CLN-D Generated code and examples

The [COM-A3 wired suites](../../../verification/index.md#wired-ipc-com-a3) use the family
projects and explicit HIL runner from `CLN-D1`. Track generated Rust size under `CLN-A` and move repeated
logic into runtime helpers where possible.

### CLN-D2 Generate endpoint files under target

[Done (2026-12-26)](../../../changelog/maintenance.md#dec-26-2026).
See [endpoint generation and editor setup](../../../../content/guide/build-and-deploy.md#endpoint-generation-and-editor-setup)
for migration and configuration.

- [x] **CLN-D2.1** Share endpoint generation across `generate`, `check` and `build`.
- [x] **CLN-D2.2** Return versioned JSON for the project or a selected endpoint.
- [x] **CLN-D2.3** Isolate configurations, serialize publication per project and
      restore missing files without touching unchanged outputs.
- [x] **CLN-D2.4** Run the installed CLI from the lightweight Cargo harness
      when the caller has not prepared the endpoint.
- [x] **CLN-D2.5** Include generated Rust through both runtimes and expose
      firmware linker maps to Cargo.
- [x] **CLN-D2.6** Verify Cargo invalidation, concurrent generation and
      rust-analyzer completion and navigation for Linux and Cortex-M.
- [x] **CLN-D2.7** Migrate templates, examples and RPMsg fixtures. Keep
      linker expectations under the configuration crate's test snapshots.

### CLN-D1 Separate examples and hardware tests

Completed. See the [project map](../../../verification/index.md#project-map). Directory names describe shared platform behavior.
Each manifest still selects a concrete chip and board. Grouping a chip here
does not establish hardware support.

| Directory under `examples/` | Family                              | Scope                                                                                      |
| --------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------ |
| `stm32mp25/`                | STM32MP21, STM32MP23, STM32MP25     | STM32MP2                                                                                   |
| `imx93/`                    | MIMX93, MIMX93W, potentially MIMX91 | i.MX 9 without a dedicated system manager. Limit any MIMX91 work to Expansion and SUP-F/G. |
| `imx95/`                    | MIMX95, MIMX952, MIMX937, MIMX94    | i.MX 9 with a dedicated system manager                                                     |

- [x] Give each applicable example (`blink`, `ipc-memory`, `ipc-rpmsg`,
      `ipc-uart`, `ipc-can`, `scmi`, `melt-pot`) its own directory,
      `Consortium.toml` and endpoint crates. Keep board setup in
      `examples/<family>/shared/` and reusable application, protocol and
      test logic in `examples/shared/`.
- [x] Put independent graded projects under `examples/<family>/hil/<suite>/`.
      Separate bring-up, platform, runtime, DMA, timer, UART and CAN driver
      checks from IPC suites. Select suites explicitly in `scripts/hil/`
      and preserve existing stage IDs. Remove generated Rust parsing from
      build scripts and log-string inspection from suite discovery.
- [x] Map every existing manifest to a project. Update workspace paths,
      build recipes, RPMsg staging, CI, snapshot discovery and runbooks.
      Check each migrated project and compare stage coverage before retiring
      the old layout.

## CLN-G Package consolidation

The Cog bindings are external. The CLI move remains open. The final toolchain has
three library packages. `consortium-data` owns schema and chip data,
`consortium-cfg` builds the [SUP-F2 browser adapter](../../../support/cfg/sup-f-configurator.md#sup-f23-the-wasm-binary),
and `consortium-builder` builds the native CLI.

### CLN-G1 Extract cogcore-sys

Completed. [Implementation and verification](../../../changelog/maintenance.md#cln-g1-cog-bindings).
The [standalone crate](https://github.com/consortium-rs/cogcore-sys) owns
the raw bindings, vendored sources, licenses and Linux CI.
`consortium-hmi-webkit` retains the safe wrappers and consumes the published
`cogcore-sys` 0.8.0 release. No sibling checkout is required.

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

Prefer **30 or fewer workspace members**. Both shared example packages
count even though neither publishes. The projection counts separate clients for
TF-M and NXP ELE so each can use its own SDK bindings. Revisit the count before
adding the last backend.

| Milestone                                                                      | Change                                          | Workspace members |
| ------------------------------------------------------------------------------ | ----------------------------------------------- | ----------------: |
| Current after [CLN-G1](#cln-g1-extract-cogcore-sys)                            | 26 publishable packages and two shared examples |                28 |
| [CLN-G2](#cln-g2-move-csti-into-consortium-builder)                            | Build `csti` inside `consortium-builder`        |                27 |
| [SUP-F2.3](../../../support/cfg/sup-f-configurator.md#sup-f23-the-wasm-binary) | Build the WASM binary inside `consortium-cfg`   |                27 |
| [EXP-C](expansion.md#exp-c-npu-inference)                                      | Add `consortium-npu`                            |                28 |
| [EXP-D1](expansion.md#exp-d1-service-boundary)                                 | Add `consortium-cry`                            |                29 |
| [EXP-D2](expansion.md#exp-d2-stm32mp2)                                         | Add `consortium-cry-tfm`                        |                30 |
| [EXP-D3 and EXP-D4](expansion.md#exp-d3-imx-93)                                | Add `consortium-cry-ele` for i.MX               |                31 |

Count `workspace_members` from `cargo metadata --no-deps --format-version 1`.
Additional binary targets and registry dependencies do not add members.
The projection assumes no other net package changes.
