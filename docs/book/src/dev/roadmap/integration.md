# Integration (INT)

## INT-A Warm resets

Recover from a controller restart while Linux runs and from a Linux reboot
while firmware runs. The [2026 protocol work](archive/2026/support.md#sup-r-warm-resets-from-either-side)
covers session changes. The remaining work concerns what survives outside IPC.

- [ ] **A1 · SUP-R0** Build the [survival matrix](../verification/sup-r-rerun-plan.md) by board, reset direction and memory placement. Record TCM, SRAM and DDR contents, cache state, interrupt masks, clocks, grants and active DMA.
- [ ] **A2 · SUP-R6** Define safe quiesce and reclaim sequences per family. Check i.MX 93 Secure-stage TCM and CCM grants and delayed SysTick wakes, i.MX 95 SM ownership and STM32MP2 isolation. Protect the running peer from stale writes and unintended peripheral resets.
- [ ] **A3 · SUP-R5** Add explicit runner modes. For each supported case require five consecutive recoveries without a power cycle. Verify fresh IPC and debug sessions, timers and real peripheral traffic. Report unsupported reset directions and memory layouts explicitly.

Keep the [cold-start procedure](board-runs.md) for every unqualified combination.

## INT-B Multiple controllers

- [ ] Start with STM32MP257 M33 and M0+, then eligible i.MX 94 cores after SUP-C. Assign memory, DMA, interrupts and debug channels to individual endpoints. Vary boot order and restart one controller while its peers exchange traffic.

## INT-C Coordinated suspend and resume

- [ ] Combine SUP-B retention rules with INT-A recovery. Negotiate idle, drain transfers, arm wake sources and restore channels. Test a wake during entry, refused suspend and a peer restart while asleep. Measure time to the first valid reply.

## INT-D Observability

- [ ] Expose endpoint state, build identity, grants, reset reason and transport counters through `csti status`, `logs` and `monitor`. Correlate timestamps across a restart and show gaps or dropped records. Detach and reattach the debug console while application traffic continues, and record the total number of dropped log records (from `2026/COM-B1.8`).

## INT-E Reference systems

- [ ] Start with an industrial CAN gateway that survives a peer restart. Follow with a display using EXP-B and an inference client using EXP-D. Publish a manifest, wiring, workload, expected output and recovery test for each.
