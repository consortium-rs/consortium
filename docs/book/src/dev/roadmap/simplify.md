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

## Workspace size

Prefer **30 or fewer workspace members**. The current plan leaves room for
one more member within that preference. If a change would exceed 30,
explain why an existing crate or feature cannot meet the requirement.
The count alone does not block a necessary addition.

| Milestone                                                               | Change                                                                          | Workspace members |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------- | ----------------: |
| Current                                                                 | 25 packages under `crates/` and `examples/melt-pot/shared`                      |                26 |
| [COM-B1](../communication/com-b1-rpmsg.md)                              | Add `consortium-ipc-rpmsg`                                                      |                27 |
| [COM-B1.8](../communication/com-b1-rpmsg.md#com-b18-debug-logging)      | Add `consortium-dbg-memory` and `consortium-dbg-rpmsg`, retire `consortium-dbg` |                28 |
| [SUP-F2.3](../support/cfg/sup-f-configurator.md#sup-f23-the-wasm-crate) | Add `consortium-cfg-wasm`                                                       |                29 |

Count `workspace_members` from `cargo metadata --no-deps --format-version 1`.
This includes unpublished members such as the planned WASM package.
The projection assumes no other net additions after COM-B1.
