# Integration (INT)

## INT-A Warm resets

Recover from a controller restart while Linux runs and from a Linux reboot
while firmware runs. The [2026 protocol work](archive/2026/support.md#sup-r-warm-resets-from-either-side)
covers session changes. The [plan](../verification/int-a-warm-resets.md) covers what survives outside IPC.

- [ ] **A1 Survival matrix** _(v0.10)_ Build the survival matrix by board, reset direction and memory placement. Record TCM, SRAM and DDR contents, cache state, interrupt masks, clocks, grants and active DMA.
- [ ] **A2 Quiesce and reclaim** _(v0.11)_ Define safe quiesce and reclaim sequences per family. Check i.MX 93 Secure-stage TCM and CCM grants and delayed SysTick wakes, i.MX 95 SM ownership and STM32MP2 isolation. Protect the running peer from stale writes and unintended peripheral resets.
- [ ] **A3 Runner modes** _(v0.12)_ Add explicit runner modes. For each supported case require five consecutive recoveries without a power cycle. Verify fresh IPC and debug sessions, timers and real peripheral traffic. Report unsupported reset directions and memory layouts explicitly.

Keep the [cold-start procedure](../verification/index.md#procedure) for every unqualified combination.

## INT-B Multiple controllers

- [ ] **B1 Second controller** _(v0.15)_ Start with STM32MP257 M33 and M0+, then eligible i.MX 94 cores after SUP-C. Assign memory, DMA, interrupts and debug channels to individual endpoints. Vary boot order and restart one controller while its peers exchange traffic.

## INT-C Coordinated suspend and resume

- [ ] **C1 Suspend protocol** _(v0.17)_ Combine SUP-B retention rules with INT-A recovery. Negotiate idle, drain transfers, arm wake sources and restore channels. Test a wake during entry, refused suspend and a peer restart while asleep. Measure time to the first valid reply.

## INT-D Observability

- [ ] **D1 Endpoint state and logs** _(v0.17)_ Expose endpoint state, build identity, grants, reset reason and transport counters through `csti status`, `logs` and `monitor`. Correlate timestamps across a restart and show gaps or dropped records. Detach and reattach the debug console while application traffic continues, and record the total number of dropped log records (from `2026/COM-B1.8`).

## INT-E Reference systems

- [ ] **E1 Gateway, display and inference** _(v0.18)_ Start with an industrial CAN gateway that survives a peer restart. Follow with a display using EXP-B and an inference client using EXP-D. Publish a manifest, wiring, workload, expected output and recovery test for each.

## INT-F Other runtimes

Firmware uses Embassy and the application uses Tokio on Linux. Transports and drivers wait on standard Rust wakers,
so another firmware executor changes entry points and generated initialization, not the channels. Another operating system also replaces the interrupt, memory mapping and firmware loading code.

- [ ] **F1 Executor-neutral firmware** _(v0.11)_ Return the RPMsg debug task from `init()` as a future instead of spawning it on an Embassy `Spawner`. Expose the keep-awake task the same way. Document starting firmware without `#[consortium_runtime_mcu::main]`, and run one memory channel on another executor. Embassy stays the default.
- [ ] **F2 RTIC** _(v0.13)_ Reserve RTIC dispatchers and hardware tasks in the manifest, so `csti check` rejects a vector that generated code already owns. Decide which side sets each interrupt priority, and give the PACs what RTIC expects, starting with `NVIC_PRIO_BITS`, which they do not define. Build a shared-memory example that exchanges messages from an RTIC task, then evaluate it on one board against the Embassy version.
- [ ] **F3 QNX on the application cores** Best effort, in the steps below.

### QNX

Consortium supplies the QNX code and tests what it can without a board. As with [new chips](support.md#support-levels), the board run has no cycle and never holds a release.
Until one passes, QNX is labelled "not run on hardware".

- [ ] **F3.1 Build** _(v0.14)_ Build `consortium-core`, the memory transport and `consortium-runtime-app` for QNX SDP 8.0 with Tokio. Put the Linux-only code, such as UIO and remoteproc, behind a platform boundary.
- [ ] **F3.2 Memory and interrupts** _(v0.16)_ Map shared regions and device registers, and deliver doorbell interrupts through QNX. Keep the doorbell logic shared with Linux. Test with fakes, and under QEMU where possible.
- [ ] **F3.3 Hardware evaluation** _(unscheduled)_ Establish who loads and restarts the firmware without remoteproc, and who applies the pin, clock and memory grants that the device tree carries on Linux. Then exchange typed messages with unchanged firmware. Decide on generated configuration and RPMsg from the results.

F3.1 needs a QNX license whose terms fit the project. [QNX Everywhere](https://qnx.com/getqnx) is free for non-commercial use only.
F3.3 needs a supported board. QNX publishes support for the [i.MX 93 EVK](https://www.qnx.com/developers/docs/BSP8.0/com.qnx.doc.bsp.nav/topic/bsp.nxp.i.mx93.html)
and [i.MX 95 EVK](https://www.qnx.com/developers/docs/BSP8.0/com.qnx.doc.bsp.nav/topic/bsp.nxp.i.mx95.html), not for our FRDM boards, and we found none for STM32MP2.
Rust lists its [QNX 8.0 target](https://doc.rust-lang.org/rustc/platform-support/nto-qnx.html) as in progress.

### Other executors

Contributions are welcome. An executor is listed as supported once an example exchanges messages on a board and builds in CI.

| Executor                                                         | Position                                                                                                                                                           |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [lilos](https://docs.rs/lilos)                                   | Candidate for the second executor in F1. It is small and targets Cortex-M. It keeps time on SysTick, which our time driver can also use, so only one may claim it. |
| [edge-executor](https://docs.rs/edge-executor)                   | Also a candidate for F1, for firmware that has an allocator.                                                                                                       |
| [Zephyr](https://github.com/zephyrproject-rtos/zephyr-lang-rust) | On request. Zephyr owns startup, vectors and drivers, so only the channels would run there, not the HAL or generated `init()`.                                     |
| FreeRTOS                                                         | On request, under the same limits as Zephyr. C firmware can use COM-A instead.                                                                                     |
| smol and other Linux executors                                   | Not planned. The interrupt service, RPMsg and UART use Tokio's I/O types.                                                                                          |
