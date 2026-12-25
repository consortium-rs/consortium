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

The [transport reference](../../communication/index.md) covers delivery guarantees.
[Communication assistance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/communication/assistance.md) lists implementation constraints and
test cases. The [changelog](../changelog/communication.md) records protocol revisions.

## Active plans

The [Communication roadmap](../roadmap/communication.md) tracks
[COM-B1 RPMsg](com-b1-rpmsg.md), its follow-up
[COM-B4 debug logging over RPMsg](com-b4-debug-rpmsg.md), and prospective work on
[COM-C1 zero-copy transfers](com-c1-zero-copy.md) and
[COM-C2 formal models](com-c2-formal-models.md).
