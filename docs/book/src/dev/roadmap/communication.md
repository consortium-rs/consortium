# Communication (COM)

Start with the [board runs](board-runs.md#communication-checks). Reuse the
graded workloads to compare new endpoints against known peers.

## COM-A C interoperability

- [ ] **A1** Generate C headers for supported `IpcSafe` types. Check size, alignment, offsets and schema identity from Rust and C. Reject unsupported layouts.
- [ ] **A2** Define a versioned transport API with explicit buffer ownership, static storage, connect, send, receive, close and stable error codes. Preserve frame boundaries on would-block and undersized buffers.
- [ ] **A3** Build reference C peers for memory, RPMsg, UART and CAN where supported. Test both directions, incompatible schemas and reconnect against Rust endpoints.

## COM-B MCU shared memory

- [ ] Run the memory transport on STM32H7x5, STM32H7x7 and i.MX RT11xx AMP pairs. Accept caller-provided memory regions, cache handling and doorbells. Test concurrent traffic, visibility and peer restart. Keep this entirely in Communication with no Consortium chip HAL port.

## COM-C Wired MCU adapters

- [ ] Bind UART and CAN capabilities from `embassy-stm32`, `embassy-nrf`, `embassy-nxp` and `esp-hal` as available. Start with one UART peer, then reuse W1–W9 for supported links. Keep chip configuration in the application.

## COM-D Zenoh bridge

- [ ] Map selected Linux channels to Zenoh keys and back. Configure direction, schema, queue limits and drop policy. Test loop prevention, saturation and network loss while local traffic continues. Ship independently of the C API.

## COM-E Zero-copy memory

- [ ] Follow the [loan design](../communication/com-c1-zero-copy.md). Validate before borrowing, commit sends explicitly and prevent slot reuse until release. Exercise cancellation and peer reset. Compare latency, throughput and memory with the copied path before adoption.

## COM-F SPI transport

- [ ] After target-mode DMA verification, define readiness, framing and resynchronization. Grade short transactions, overload and peer resets. Consider SDIO only with a concrete peer.

## COM-G Wireless links

- [ ] Evaluate BLE and IEEE 802.15.4 with an available radio, including SUP-C2.2. Measure fragmentation, loss, reconnection and power against the application budget.

## COM-H Cross-core mutual exclusion

Deferred beyond scheduled work. Specify ownership, memory ordering, fairness,
timeouts and recovery after a peer reset before choosing an implementation.
Doorbells signal changes. Exclusive ownership requires a separate arbitration
rule that works across cores. No HSEM mutex driver is planned.
