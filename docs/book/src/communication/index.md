# Communication

Consortium carries typed messages over four transports. The message type
and codec define the bytes. The link determines the wiring, buffering and
delivery guarantees.

| Link          | Endpoint agreement                                    | Buffering and failure behavior                                                                            |
| ------------- | ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Shared memory | Window, directions, schema, MTU and doorbell lines    | One slot per direction. A plain send to an occupied slot returns `NoChannel`.                             |
| UART          | Serial parameters, channel, schema and MTU            | Separate RX and TX scratch buffers. COBS delimiters and CRC32 let reception resume after a damaged frame. |
| CAN or CAN FD | Bus timing, schema, MTU and opposite identifier pairs | The receiver reassembles segments. A sequence gap discards an incomplete message.                         |
| RPMsg         | Linux remoteproc, service, firmware address and mode  | Linux supplies the buffers. A stalled endpoint can hold all 16 receive buffers on a link.                 |

The manifest generates shared-memory endpoints. UART and FDCAN are also
available directly as Rust transport APIs. Wired peers exchange a hello
before data traffic. The caller controls the connection timeout.

## RPMsg

Declare the [channel and party types](../content/guide/manifest.md#rpmsg)
and include the generated module on each Consortium endpoint. Keep the
usual `consortium-core` codec features and `consortium-ipc-memory` dependency
for typed channels. Add `consortium-ipc-rpmsg` on each side and enable its
`unix` feature on Linux. Use a Tokio runtime with I/O and timers enabled.

After `init`, pass the returned channel token to the same API on either side.

```rust,ignore
let mut sensor = consortium_ipc_memory::Transceiver::connect(channels.SENSOR).await?;
```

Generated firmware maps the resource table, rings and buffers as
non-cacheable and services the mailbox interrupt. The first connection
waits for Linux to start the device and negotiate name service. Channels
share one remote and each announces its own address. Linux searches
`/sys/class/rpmsg` for the service and destination under the selected
remote processor. The number in `/dev/rpmsgN` can change on restart.
Both Consortium endpoints check the protocol fingerprint before data flows.

The control byte leaves **495 bytes** for each Consortium message. A short
receive buffer returns `BufferTooSmall`. Retry with a larger buffer to get
the same packet. Set your own deadlines for connection and traffic. A
nonblocking Linux write retries with a 1–16 ms delay when the ring is full.
A hung peer can leave a request pending indefinitely.

When an application restarts, firmware receives `PeerRestarted`. Linux
reports the same error when the device disappears. Use
`consortium_ipc_memory::Transceiver::reconnect(sensor).await?` to answer
the retained hello or rediscover the device.

### Foreign peers

Setting `foreign = true` selects `Params::Foreign`. There is no hello
or tag, so **496 bytes** are available. Linux sends first. The controller
learns the peer address on connection and returns that first message on
the first receive. Linux can omit the destination with `None` when the
service name is unique on that remote processor.

For a custom service such as `vendor-echo` without a dedicated kernel driver,
load `rpmsg_char` and install a rule such as
`/etc/udev/rules.d/80-rpmsg-echo.rules` on the target before starting firmware.
Check that the BSP exposes `driver_override` and the `rpmsg_chrdev` driver.

```udev
ACTION=="add", SUBSYSTEM=="rpmsg", KERNEL=="virtio*", ATTR{name}=="vendor-echo", ATTR{driver_override}="rpmsg_chrdev", RUN+="/bin/sh -c 'echo %k > /sys/bus/rpmsg/drivers_probe'"
```

Reload the rules with `udevadm control --reload-rules`. The application
needs read and write access to the resulting device. A busy device is
already open in another process. The adapter never changes driver bindings.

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
