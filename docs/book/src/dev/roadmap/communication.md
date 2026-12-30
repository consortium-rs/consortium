# Communication (COM)

The [2026 board runs](board-runs.md#communication-checks) are closed. Reuse their
graded workloads to compare new endpoints against known peers.

## COM-A C interoperability

- [ ] **A1** Generate C headers for supported `IpcSafe` types. Check size, alignment, offsets and schema identity from Rust and C. Reject unsupported layouts.
- [ ] **A2** Define a versioned transport API with explicit buffer ownership, static storage, connect, send, receive, close and stable error codes. Preserve frame boundaries on would-block and undersized buffers.
- [ ] **A3** Build reference C peers for memory, RPMsg, UART and CAN where supported. Test both directions, incompatible schemas and reconnect against Rust endpoints.

## COM-B MCU shared memory

- [ ] Run the memory transport on STM32H7x5, STM32H7x7 and i.MX RT11xx AMP pairs. Accept caller-provided memory regions, cache handling and doorbells. Test concurrent traffic, visibility and peer restart. Keep this entirely in Communication with no Consortium chip HAL port.

## COM-I One MU1 orientation on i.MX 93

The factory tree gives Linux side B of MU1 (`0x44230000`) and leaves side A to the M33. RPMsg follows it. Memory channels used the
reverse until 30 December 2026. The database now gives them the same sides, and the
[board runs](../verification/log/dec-30-hardware-evaluation.md#steps-213-and-214-memory-channels-with-the-m33-on-side-a) pass. i.MX 95 already matches its factory tree.

- [x] Done (2026-12-30). After RPMsg passes on the factory tree, move the M33 to side A for memory channels too. Change the MU1 and MU2 parties, clock and UIO node in the chip database, then drop the RPMsg `window` override and the checks that name `MU1_B`.
- [x] Generate a `simple-pm-bus` parent for the MU1 and MU2 UIO nodes. `generic-uio` does not enable the side B clock. Done (2026-12-30)
- [ ] Repeat the i.MX 93 UART, timer and wired UART runs. The memory and platform runs pass. The rebuilt suites are staged.

## COM-C Wired links

C1 is `2026/COM-A3`. It needs a 3.3 V USB-UART adapter, and for CAN a transceiver on the DK and a cable to a second CAN node.

- [ ] **C1** Grade [W1–W9](../verification/index.md#wired-ipc-com-a3) on STM32MP25 and i.MX 93 with a physical peer: UART first, then classic CAN and CAN FD separately. Include startup, error recovery, reconnect, latency and throughput.
- [ ] **C2** Bind UART and CAN capabilities from `embassy-stm32`, `embassy-nrf`, `embassy-nxp` and `esp-hal` as available. Start with one UART peer, then reuse the C1 checks for supported links. Keep chip configuration in the application.

## COM-D Zenoh bridge

- [ ] Map selected Linux channels to Zenoh keys and back. Configure direction, schema, queue limits and drop policy. Test loop prevention, saturation and network loss while local traffic continues. Share queue policies with COM-E6. Ship independently of the C API.

## COM-E Advanced IPC

One [plan](../communication/com-e-advanced-ipc.md) covers these items, their order and the evidence each needs. Decide memory placement
first: on STM32MP25 it cut the round trip by 14 times. E1–E3 and E4.1 need no layout change.
No quarter is assigned yet.

- [ ] **E1 Baseline** Measure copies, CRC, notifications, throughput and worst latency on all three boards, from DDR and on-chip RAM.
- [ ] **E2 Hardware CRC** Enable the AArch64 CRC instruction on Linux (E2.1), then the CRC peripheral on controller cores (E2.2, after [SUP-A1](support.md#sup-a-new-drivers)). Try slicing-by-4 with its 4 KiB of tables in fast memory (E2.3). Keep CRC-32 and a software fallback.
- [ ] **E3 Burst copies** Use multi-word copies on controller cores (E3.1). Evaluate write-combining on Linux (E3.2), including the kernel mapping and stronger barriers it needs.
- [ ] **E4 Batching** Send several frames per notification: RPMsg first (E4.1), then a multi-slot memory ring (E4.2) and a batch API (E4.3). Extend the formal models before the layout changes.
- [ ] **E5 Zero-copy** Follow the [loan design](../communication/com-c1-zero-copy.md) on the layout from E4. Validate before borrowing, commit sends explicitly and prevent slot reuse until release. Exercise cancellation and peer reset. Compare latency, throughput and memory with the copied path before adoption.
- [ ] **E6 QoS** Add channel priorities, full-queue policies, age limits and drop counters. Prove that a saturated background channel cannot starve an urgent one. Settle its layout needs before E4.2 is final.

## COM-F SPI transport

- [ ] After target-mode DMA verification, define readiness, framing and resynchronization. Grade short transactions, overload and peer resets. Consider SDIO only with a concrete peer.

## COM-G Wireless links

- [ ] Evaluate BLE and IEEE 802.15.4 with an available radio, including SUP-C2.2. Measure fragmentation, loss, reconnection and power against the application budget.

## COM-H Cross-core mutual exclusion

Deferred beyond scheduled work. Specify ownership, memory ordering, fairness,
timeouts and recovery after a peer reset before choosing an implementation.
Doorbells signal changes. Exclusive ownership requires a separate arbitration
rule that works across cores. No HSEM mutex driver is planned.
