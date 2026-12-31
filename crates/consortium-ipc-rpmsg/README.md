# consortium-ipc-rpmsg

Allocation-free RPMsg framing and virtio split rings for non-cacheable shared
memory. The controller remote is `no_std`. Enable `unix` on Linux for the
Tokio host adapter. Provide a critical-section implementation on firmware.

## Generated channels

Declare [an RPMsg channel](https://book.csti.dev/content/guide/manifest.html#rpmsg)
and add this crate alongside `consortium-ipc-memory`. Generated firmware
installs the mailbox during initialization and attaches the shared bus on
first connect. Both sides use `Transceiver::connect(channels.SENSOR).await`.

## Low-level remote setup

1. Map the resource table, both rings and the buffer pool as non-cacheable.
   Wait for `rsc_table::rpmsg().and_then(|table| table.driver())` in
   `consortium-runtime-mcu`. Give the wait a deadline.
2. Install one `RpmsgRemote<H, 16, E>` per core. Pass `driver.rings` to
   `attach` in TX, RX order. Supply independent board bounds in `Memory`,
   alignment 16, the E distinct local addresses and the two mailbox channel
   IDs. Repeat the ID for a shared line. Keep Linux from resetting the
   rings while the device is in use.
3. Route the mailbox interrupt to `service_interrupt()`, then call `arm()`.
   Check the name-service feature (bit 0) and bind each address once with
   `channel(local, RAW_SERVICE)`. For a manually addressed raw link,
   `endpoint(local, destination)` gives nonblocking and async halves without
   name service or handshake.

## Connect and reconnect

On Linux, construct `linux::Linux::new(index, RAW_SERVICE, Some(local))`
with the remoteproc index and firmware address. Run `Connect::connect` under
a caller-owned deadline, then `Split::split`. Use `Params::Consortium(hash)`
on both sides for a fingerprint check and a 495-byte payload limit.
Use `Params::Foreign` with an external peer for unmodified 496-byte frames.
Linux always sends first. Firmware retains a foreign peer's first message.

A short receive buffer leaves the message queued for retry. On
`PeerRestarted`, use `remote::Channel::reunite` or `linux::Linux::reunite`
and connect again. See the [user guide](https://book.csti.dev/content/reference/communication/index.html#rpmsg)
for discovery and driver binding. Run `cargo test -p consortium-ipc-rpmsg
--features unix` on Linux to include socket and discovery tests.

## Low-priority traffic

On a negotiated Consortium channel, firmware can use
`ChannelTx::try_send_low_priority` for best-effort traffic. All such
endpoints share one outstanding descriptor per outbound ring. Linux must
return it before another low-priority send can succeed. A waiting regular
sender or only one available buffer also causes `WouldBlock`. The caller
decides whether to discard or retry the frame.

## Testing the rings

Use `Layout::new` to size a ring. The driver initializes `HostRing<N>` before
the device attaches `RemoteRing<N>`. Each role needs a separate local handle
with the same power-of-two descriptor count, alignment and buffer address
window. Keep that window separate from ring storage. Each descriptor names
one contiguous buffer of at most 512 bytes. The caller owns address translation,
direction checks and volatile payload access.

1. The driver offers a free descriptor. The device takes it and can retain
   it until the application is ready, which can stall other endpoints.
2. The device completes descriptors in any order. The driver collects each
   by its original index. A malformed entry leaves the cursor unchanged.
3. A true result from offer or complete requests a peer notification. After
   enabling interrupts or kicks, recheck the queue before sleeping.

Run `cargo test -p consortium-ipc-rpmsg` for host tests. With STM32CubeMP2
checked out and a C compiler available, add `--test openamp -- --ignored`
to exercise each side against OpenAMP's virtqueue implementation.
