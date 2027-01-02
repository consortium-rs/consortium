# Communication Layer

The communication layer carries typed messages between cores and chips: the transports
`consortium-ipc-memory`, `-uart`, `-can` and `-rpmsg`, and the `defmt` backends
(`consortium-dbg-memory`, `consortium-dbg-rpmsg`). The traits they implement (the transport traits, `Doorbell`, the
`ipc` module, and the CAN frame seam in `consortium_hal::bus::can`) are in the contract
kernel; see [Architecture](../architecture.md). The transports name no chip: a wired
transport takes any driver implementing the kernel's byte or frame seam, and the chip
HALs implement those on their own drivers. The current trait stack,
transports and doorbells are documented in the
[Communication reference](../../content/reference/communication/index.md) and in each crate's README. The
register model of each doorbell (IPCC, MU and HSEM) is documented on its
`consortium_core::bell` module, next to the shared wait protocol.

The [transport reference](../../content/reference/communication/index.md) covers delivery guarantees.
[Communication assistance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/communication/assistance.md) lists implementation constraints and
test cases. The [changelog](../changelog/communication.md) records protocol revisions.

## Active plans

The [Communication roadmap](../roadmap/communication.md) tracks [advanced IPC](com-e-advanced-ipc.md) (COM-E):
hardware CRC, burst copies, batching, [zero-copy transfers](com-e5-zero-copy.md) and QoS.
[HAL adapters](com-c-hal-adapters.md) (COM-C2) connect the transports to Embassy's HALs and `esp-hal`.

See the [formal checks](formal.md) for commands, model bounds and CI evidence. The finished plans for
[RPMsg and debug logging](../stale/com-b1-rpmsg.md) and [formal models](../stale/com-c2-formal-models.md) are in Stale.
