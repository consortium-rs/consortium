# Maintenance (MNT)

## MNT-A Workspace health

- [ ] **A1 Baseline** _(v0.10)_ Baseline the dependency graph, feature matrix, public API size, build times and generated Rust size before structural changes.
- [ ] **A2 CLI consolidation** _(v0.11)_ Complete the [CLI consolidation](archive/2026/simplify.md#cln-g2-move-csti-into-consortium-builder). Preserve the `csti` binary and builder API, gate CLI dependencies behind `cli` and verify installation, packaging and library-only builds.
- [ ] **A3 Portable `Line`** _(v0.17)_ Review portable `Line` naming with SUP-D when the first Cortex-R implementation can test the abstraction. Recheck existing Cortex-M bindings.

## MNT-B Hardware automation

- [ ] **B1 Run records** _(v0.10)_ Capture fixture capabilities, board ID, image checksums, wiring and peer versions alongside each run, as in the [December runs](archive/2026/board-runs.md). Distinguish failed, skipped and blocked stages.
- [ ] **B2 Bench automation** _(v0.11)_ Automate power cycling, serial capture, timeouts and evidence export where the fixture permits. Redact device identifiers. Replay a failed stage without losing its original log.
- [ ] **B3 Restart modes** _(v0.12)_ Add INT-A restart modes only after recording cold-start results. Compare runs by board, configuration and reset method.

## MNT-C Continuous integration

- [ ] **C1 Test matrix** _(v0.11)_ Exercise host tests, representative firmware feature sets, generated artifacts and negative configuration cases. Add EXP-A1 as an end-to-end job.
- [ ] **C2 Formal checks** _(v0.13)_ Review [formal checks](../communication/formal.md) after a stable advisory month. Promote reliable checks and measure state-space costs before extending slot and acknowledgement models.

## MNT-D Releases

- [ ] **D1 Tested combinations** _(v0.17)_ Publish tested toolchain, BSP, SDK and board combinations. Check package order, clean installation and example builds. Attach checksums and migration notes to distributed artifacts.

## MNT-E Documentation

- [ ] **E1 First-use path** _(every cycle)_ Test the path from installation through first message and first peripheral on each reference platform. Keep learning examples separate from hardware fixtures. Link delivered changes and evidence in the [changelog](../changelog/index.md).

## MNT-F Benchmarks

- [ ] **F1 Workloads** _(v0.16)_ Establish comparable workloads for latency distributions, throughput, CPU time, RAM, flash and power. Record clock, placement, compiler profile and sample count. Measure run-to-run variation before setting regression limits.
