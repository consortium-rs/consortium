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

## Shared memory

The primary side writes a descriptor into the window. The secondary side checks its
version, channel count and MTU, then acknowledges it. This happens once per channel, in
`connect`, and has no timeout of its own. Peers built from different message types, codecs
or MTUs refuse to connect.

Linux maps the window uncached through UIO. Firmware also uses it uncached by default. On a
Cortex-M7, `config.cache = true` keeps the data cache on and adds the needed cache
maintenance. The doorbell carries no data. It only tells the peer to look at the window.

## Wired links

A UART frame carries the channel number, the message and a CRC32 in COBS encoding, and ends
with a zero byte. A CAN message longer than one frame is split, with one header byte in each
frame for the order. Each CAN direction needs its own identifier. Set `config.data_bitrate`
to use CAN FD, which carries up to 64 bytes in a frame instead of 8.

Declare a [wired endpoint](../../guide/manifest.md#wired-endpoints)
and take the matching channel from generated MCU `init()`.

```rust,ignore
let mut serial = consortium_ipc_memory::Transceiver::connect(channels.SERIAL).await?;
let mut bus = consortium_ipc_memory::Transceiver::connect(channels.BUS).await?;
```

Each call waits for its peer's hello. Set a deadline or start connections
in separate tasks if either peer can be absent. For manual wiring use
`consortium_ipc_uart::UartTransport` or `consortium_ipc_can::CanTransport`.

## RPMsg

Declare the [channel and party types](../../guide/manifest.md#rpmsg)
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

The [counter examples](https://github.com/consortium-rs/consortium/tree/main/examples/shared/rpmsg/common)
use `rpmsg-raw` at address 256. In `examples/<family>/ipc-rpmsg-c-linux`, a C program
writes to rpmsg_char and the Rust controller replies. In
`examples/<family>/ipc-rpmsg-c-firmware`, a Rust client sends the same requests to a C
OpenAMP controller. Both send one eight-byte packet per datagram. The first
two bytes are version 1 and opcode 1 (request) or 0x81 (reply). A two-byte
sequence and four-byte counter follow in little-endian order. The reply
preserves the sequence and increments the counter with wraparound.
Use fixed byte arrays in Postcard so the C side can read those offsets directly.

Start on STM32MP257F-DK. The [board runs](../../../dev/verification/index.md#rpmsg-board-runs)
use the same protocol on i.MX 93 and i.MX 95. The [C firmware](https://github.com/consortium-rs/consortium/tree/main/examples/shared/rpmsg/c-firmware)
includes startup for all three boards and host emulation tests for both FRDM images.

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

Choose one backend per controller. Linux embeds the matching firmware ELF
for each core. A process can read memory logs from one core while another
core's RPMsg endpoint is absent.

**Memory** is the default. Keep the existing `memory` and `mtu` fields for
early boot, reset breadcrumbs and panic markers. The coherent CDBG v1 ring
retains records until read or reinitialized. A full ring latches overflow.
The next firmware initialization advances the epoch and clears old packets.

**RPMsg** uses a dedicated endpoint on an existing Linux-hosted link. For
a Consortium channel named `sensor` on CM7, with address 257 available, use

```toml
[dbg.cm7]
backend = "rpmsg"
link = "sensor"
address = 257
mtu = 255
```

Omit `address` for automatic allocation. Both peers must use Consortium.
The endpoint shares the mailbox and virtqueues. It needs no debug window
or UIO mapping. Enable `dbg-rpmsg` on both runtimes and call firmware
`init(Config::default(), spawner)` with the Embassy spawner from `main`.
Memory-only firmware keeps its one-argument call.

The queue holds eight encoded frames, each limited by `mtu` (1–255 bytes).
A missing console, congestion or overflow can lose logs. Firmware makes
at most one immediate panic send. It never waits for delivery. Logs before
logger installation are discarded. A later record can report loss, but a
final drop or panic may go unobserved. In the
[December 2026 runs](../../../dev/changelog/communication.md#dec-30-2026) the panic text
arrived on all three boards, and logs were dropped under full load.

In `auto` mode keep the returned peripherals alive. Each RPMsg reader
repeats discovery after device removal and forwards frames to `tracing`.
In `interface` mode call `peripherals.rpmsg_console[0].run(callback).await`
on a local executor. The callback receives frames, connection changes,
loss, malformed records and panic events. Drive each core concurrently.
Memory readers remain in `peripherals.dbg_console`.

### Migrating from consortium-dbg

Regenerate endpoint sources with `csti` after updating Cargo dependencies.
The former package has no forwarding crate.

| Former import or feature                                       | Current location                                                                                                                         |
| -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `consortium_dbg::logger::ConsortiumLogger`                     | `consortium_runtime_mcu::logger::ConsortiumLogger` with `dbg` or `dbg-rpmsg`                                                             |
| `panic-handler`, `arch-cortex-m`                               | Enable `panic-handler` on the MCU runtime only if firmware has no handler. A custom handler can call `logger::panic_hook()`.             |
| `ring`, `descriptor`, `packet`, `host::HostRing`, `breadcrumb` | `consortium_dbg_memory` or the runtime's `dbg` re-export. Disable default features on firmware.                                          |
| Direct shared-memory logger helpers                            | `consortium_dbg_memory::firmware::MemoryWriter`                                                                                          |
| `host::DefmtContext`, `host::DefmtSession`, decoder errors     | `consortium_runtime_app::decoder::{DefmtContext, DefmtSession, DecodeError}` with `default-features = false` and `features = ["decode"]` |

The standalone decoder needs only frame bytes and the ELF. See
`examples/utils/defmt-host` for a memory reader that uses it.

See [channel configuration](../../guide/manifest.md#ipcchannel)
and [runtime connections](../../guide/runtime.md#per-channel-connection).
