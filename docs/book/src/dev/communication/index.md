# Communication Layer

The communication layer carries typed messages between cores and chips: the transport
traits and `ipc` module in `consortium-core`, and the transports
`consortium-ipc-transport-memory`, `-uart` and `-fdcan`. The current trait stack,
transports and doorbells are documented in the
[IPC introduction](../../content/introduction/ipc.md) and in each crate's README. The
register model of each doorbell (IPCC, MU and HSEM) is documented on its
`consortium_core::bell` module, next to the shared wait protocol.

Work is ordered in the [Communication roadmap](../roadmap/communication.md); finished items
are in the [Communication changelog](../changelog/communication.md).

## Proposals

- [IPC QoS Design](ipc-qos-design.md): priority and back-pressure across channels. Not
  implemented and not on the roadmap.

The original layering vision is kept under [Stale](../stale/ipc-design.md).
