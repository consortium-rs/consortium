# Communication

Consortium carries typed messages over three transports. The message type
and codec define the bytes. The link determines the wiring, buffering and
delivery guarantees.

| Link          | Endpoint agreement                                    | Buffering and failure behavior                                                                            |
| ------------- | ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Shared memory | Window, directions, schema, MTU and doorbell lines    | One slot per direction. A plain send to an occupied slot returns `NoChannel`.                             |
| UART          | Serial parameters, channel, schema and MTU            | Separate RX and TX scratch buffers. COBS delimiters and CRC32 let reception resume after a damaged frame. |
| CAN or CAN FD | Bus timing, schema, MTU and opposite identifier pairs | The receiver reassembles segments. A sequence gap discards an incomplete message.                         |

The manifest generates shared-memory endpoints. UART and FDCAN are also
available directly as Rust transport APIs. Wired peers exchange a hello
before data traffic. The caller controls the connection timeout.

## What does a successful send mean?

A shared-memory `send` publishes the frame and signals the peer. It does
not establish that the application processed the command. With `config.ack`
and separate acknowledgement lines, `send_acked` waits for the peer to
drain the slot. A CRC rejection produces `PeerIntegrityError`. An application
that needs confirmation of an action still needs a reply message.

For example, a motor controller can drain a speed request before the motor
reaches its target. The acknowledgement releases the transport slot. A
later telemetry message reports measured speed.

Both receive paths must run if both sides wait for acknowledgements.
Cancelling a wait cannot recall an already published frame.

## Debug output

Firmware `defmt` output uses a separate coherent ring. A full ring drops
frames and records overflow so logging cannot block the controller. Decoding
requires the matching firmware ELF. The host observes records when it drains
the ring, which can be later than the events themselves.

See [IPC](../content/introduction/ipc.md), [channel configuration](../content/guide/manifest.md#ipcchannel)
and [runtime connections](../content/guide/runtime.md#per-channel-connection).
