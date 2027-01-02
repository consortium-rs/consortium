# Maintenance (MNT)

## MNT-A Workspace health

- [ ] **A1 Baseline** _(v0.10)_ Baseline the dependency graph, feature matrix, public API size, build times and generated Rust size before structural changes.
- [ ] **A2 CLI consolidation** _(v0.11)_ Complete the [CLI consolidation](archive/2026/simplify.md#cln-g2-move-csti-into-consortium-builder). Preserve the `csti` binary and builder API, gate CLI dependencies behind `cli` and verify installation, packaging and library-only builds.
- [ ] **A3 Portable `Line`** _(v0.17)_ Review portable `Line` naming with SUP-D when the first Cortex-R implementation can test the abstraction. Recheck existing Cortex-M bindings.

## MNT-B Hardware automation

- [ ] **B1 Run records** _(v0.10)_ Capture fixture capabilities, board ID, image checksums, wiring and peer versions alongside each run, as in the [December runs](archive/2026/board-runs.md). Distinguish failed, skipped and blocked stages.
- [ ] **B2 Bench automation** _(v0.11)_ Automate power cycling, serial capture, timeouts and evidence export where the fixture permits. Redact device identifiers. Replay a failed stage without losing its original log.
- [ ] **B3 Restart modes** _(v0.12)_ Add INT-A restart modes only after recording cold-start results. Compare runs by board, configuration and reset method.
- [ ] **B4 Header test board** _(unscheduled)_ Replace the jumper wires on the three kits' 40-pin headers with connections set over USB. See the [requirements](../verification/header-test-board.md). It waits for a prototype of the switch matrix. B1 records its wiring, and B2 drives it.

## MNT-C Continuous integration

- [ ] **C1 Test matrix** _(v0.11)_ Exercise host tests, representative firmware feature sets, generated artifacts and negative configuration cases. Add EXP-A1 as an end-to-end job.
- [ ] **C2 Formal checks** _(v0.13)_ Review [formal checks](../communication/formal.md) after a stable advisory month. Promote reliable checks and measure state-space costs before extending slot and acknowledgement models.
- [ ] **C3 Selective runs** _(unscheduled)_ Run only the tests and formal checks that a change affects. Start it when the tests take clearly longer than the linters, which always run. On December 31, 2026 the slowest test job, `toolchain cfg`, took about as long as the linters.
  - Compare a pull request with its base and a push with the previous commit. Skip a job only if it passed there, otherwise run it.
  - Choose crates from the Cargo dependency graph, dev-dependencies included. Add the files that tests read outside their crate, such as `examples`, `references` and `submodules/imx-sm`.
  - Run everything for the lockfile, toolchain, `justfile`, workflows, unknown files, manual runs and the weekly formal run.
  - Keep the three required check names reporting on every pull request.

## MNT-D Releases

- [ ] **D1 Tested combinations** _(v0.17)_ Publish tested toolchain, BSP, SDK and board combinations. Check package order, clean installation and example builds. Attach checksums and migration notes to distributed artifacts.

## MNT-E Documentation

- [ ] **E1 First-use path** _(every cycle)_ Test the path from installation through first message and first peripheral on each reference platform. Keep learning examples separate from hardware fixtures. Link delivered changes and evidence in the [changelog](../changelog/index.md).

## MNT-F Benchmarks

- [ ] **F1 Workloads** _(v0.16)_ Establish comparable workloads for latency distributions, throughput, CPU time, RAM, flash and power. Record clock, placement, compiler profile and sample count. Measure run-to-run variation before setting regression limits.

## MNT-G Simulation

Run firmware in [Renode](https://github.com/renode/renode) without a board, for the three chips on our boards. Renode has no platform file for any of them,
but it models their controller cores and many related peripherals. Each item simulates the controller core only. A script plays the Linux side of the doorbell and shared memory.

| ID     | Chip                               | Cycle | To demonstrate                                                                                                                                                                        |
| ------ | ---------------------------------- | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| MNT-G1 | i.MX 93 · `MIMX9352CVVXMAB`, M33   | v0.12 | Blink, the time driver and a shared-memory channel across repeated firmware restarts, in CI. Compare Renode's i.MX RT700 MU, eDMA and LPUART models with this chip before using them. |
| MNT-G2 | i.MX 95 · `MIMX9596XVTXNAC`, M7    | v0.14 | The G1 checks, with interrupt steering and a scripted System Manager that answers the SCMI requests of generated initialization, including a refused grant.                           |
| MNT-G3 | STM32MP257 · `STM32MP257FAK3`, M33 | v0.16 | The G1 checks, with new IPCC, RIF and clock models. Reuse Renode's STM32H7 and related models where the registers match.                                                              |

- G1 is the pilot. Record what the models cost to write and maintain, and adjust G2 and G3 from it.
- A simulator pass is not a board result. It never changes a [support level](support.md#support-levels) and is labelled "simulated".
- Write models from the reference manual, not from our drivers or chip data, and check each against a board log. Otherwise both sides can share one mistake.
- Expect it to catch faults in initialization, interrupts, wakeups, IPC and restarts. Clock rates, cache behavior, bus faults, boot ROM behavior and latency stay with the boards.
- Offer new peripheral models to Renode, so that we do not maintain them alone.
- Simulating Linux and firmware together is not planned. Renode has no Cortex-A35 for STM32MP2. Review it after G3.
