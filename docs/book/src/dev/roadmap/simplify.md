# Simplify (`CLN`)

The workspace had 45 members before `CLN-B` and 26 after. A crate boundary is justified by a proc-macro, publishing
or licensing (`*-sys` crates, `consortium-data`'s BSD-3-Clause data); a target split a
feature cannot express; or heavy optional dependencies most users should not compile.
Anything else merges.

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

The target at roadmap completion is **fewer than 30 workspace members**.
Count the `workspace_members` returned by `cargo metadata --no-deps --format-version 1`,
including `examples/melt-pot/shared`. Excluded example projects and external
dependencies do not count.

| Change                                                                          | Projected members |
| ------------------------------------------------------------------------------- | ----------------: |
| Current workspace, 25 packages under `crates/` and the shared example           |                26 |
| Add `consortium-ipc-rpmsg`                                                      |                27 |
| Add `consortium-dbg-memory` and `consortium-dbg-rpmsg`, retire `consortium-dbg` |                28 |

This projection covers [COM-B1](../communication/com-b1-rpmsg.md) alone.
The remaining tracks together have room for one more net member. Account
for planned additions and consolidations in `CLN-A` before committing to
new package boundaries, particularly for new chip families and expansion services.
