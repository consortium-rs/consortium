# Composition

The application and firmware meet the generated system at `init`. The
entry macro starts an executor. The generated module selects the resources
that belong to this endpoint. A connection brings up a particular peer.

## Startup sequence

| Step                       | Linux application                                                         | Controller firmware                                                                  |
| -------------------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Enter `main`               | Tokio runs the application future.                                        | Embassy supplies a spawner.                                                          |
| Call generated `init` once | Opens UIO windows and interrupt services. Setup failures return an error. | Takes peripheral singletons, installs platform access and configures local hardware. |
| Receive resources          | Returns `Peripherals` and `Channels` inside a `Result`.                   | Returns the two bundles directly.                                                    |
| Connect one channel        | Waits for its peer and obtains a typed transceiver.                       | Performs the matching handshake before splitting the transport.                      |

A peripheral field represents exclusive access. A channel field is a
single-use token. Startup can finish with a peer offline because local
initialization and channel connection are separate operations.

## An offline sensor

If the application awaits `SENSOR` before starting its UI, that task waits
for the sensor. Moving the connection into a separate task lets the UI
report the disconnected state. The deadline belongs to the caller. Other
channels can connect independently.

The Linux runtime keeps the mappings used by a connection alive through
its halves. Debug services also need their owning resources. On firmware,
generated vectors handle configured doorbells and timekeeping. Additional
application devices can require their own typed interrupt bindings.

See [Generated Runtime](../content/guide/runtime.md) for both entry points
and [Toolchain](../toolchain/index.md) for the files that supply `init`.
