# Communication Layer

The communication layer carries typed messages between cores and chips: the transports
`consortium-ipc-transport-memory`, `-uart` and `-fdcan`, and the `defmt` debug ring
(`consortium-dbg`). The traits they implement (the transport traits, `Doorbell`, the
`ipc` module, and the CAN frame seam in `consortium_hal::bus::can`) are in the contract
kernel; see [Architecture](../architecture.md). The transports name no chip: a wired
transport takes any driver implementing the kernel's byte or frame seam, and the chip
HALs implement those on their own drivers. The current trait stack,
transports and doorbells are documented in the
[IPC introduction](../../content/introduction/ipc.md) and in each crate's README. The
register model of each doorbell (IPCC, MU and HSEM) is documented on its
`consortium_core::bell` module, next to the shared wait protocol.

Work is ordered in the [Communication roadmap](../roadmap/communication.md); finished items
are in the [Communication changelog](../changelog/communication.md).

## Plans

- [COM-B1 RPMsg Transport](com-b1-rpmsg.md): typed channels over RPMsg, with Linux or
  between two controller cores, and with non-Consortium code on either end. Not implemented.
- [COM-C1 Zero-copy `-memory`](com-c1-zero-copy.md): writing and reading messages in the
  slot, after fixes to slot alignment and ordering, and a measurement. Not implemented.
- [COM-C2 Formal Models](com-c2-formal-models.md): TLA+ for the memory protocol, litmus
  tests for its fences, `loom` for waiting, and Kani for framing. Not implemented.

## Proposals

- [IPC QoS Design](ipc-qos-design.md): priority and back-pressure across channels. Not
  implemented and not on the roadmap.

The original layering vision is kept under [Stale](../stale/ipc-design.md).
