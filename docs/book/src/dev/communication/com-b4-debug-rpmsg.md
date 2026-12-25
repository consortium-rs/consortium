# COM-B4 Debug logging over RPMsg

**Open.** Start after [COM-B1](com-b1-rpmsg.md). The
[Communication roadmap](../roadmap/communication.md#com-b-after-the-clean-out)
tracks delivery. All new crate names, interfaces and manifest fields below
are proposals. Existing deployments continue to use shared memory.

A Linux application should be able to read firmware `defmt` logs through
the RPMsg link it already uses for IPC. A board that needs logs before
Linux connects, or a panic record after the MCU halts, should keep the
shared-memory ring. Select one backend per logging core.

## COM-B4.1 Shared logger and decoder

Capture the current behavior in tests before moving code. The firmware
logger in `crates/consortium-dbg/src/logger.rs` stages one encoded frame
between `acquire` and `release`. On Linux, `DefmtSession::push_packet`
already consumes frame bytes independently of how they arrived.

| Crate                   | Responsibilities                                                                                                  |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `consortium-dbg`        | One global logger, `defmt` encoding, sink contract, optional panic handler, host ELF context and decoding session |
| `consortium-dbg-memory` | CDBG descriptor, packet layout, ring access, overflow and panic flags, epoch, breadcrumbs and mapped host reader  |
| `consortium-dbg-rpmsg`  | Local queue, RPMsg endpoint, loss reporting, reconnect handling and Linux packet reader                           |

Both backends depend on `consortium-dbg`. The RPMsg backend also depends on
COM-B1's transport. The runtimes and generated initialization select and
install the backend. Keep the shared crate independent of both backends
and chip HALs. Keep Linux and ELF dependencies out of firmware builds.

- Finish encoding before offering a frame to the sink. Its synchronous
  operation accepts or rejects the whole borrowed slice before returning.
  A deferred writer must copy it into owned storage. No allocation, waiting,
  or recursive logging is allowed on the producer path.
- Preserve the current 255-byte encoded frame limit initially. Count an
  oversized frame once and discard it whole. Keep `flush` bounded even
  when no peer exists. Calls before logger initialization remain harmless.
- Register one global logger and at most one panic handler per firmware
  binary. Preserve the double-panic guard. Expose a bounded panic hook so
  the memory backend can latch its flag without imposing a ring on RPMsg.
- Feed complete encoded frames into the shared decoder. Keep the matching
  firmware ELF per core. Surface loss, restart and panic events separately
  from frame bytes so the console can report them without decoding metadata.

**Exit check.** A fake sink receives exactly one frame per successful
release. Exercise overflow, reentrancy, pre-init logging and a sink that
always refuses writes. Decode captured frames against the same ELF before
and after the extraction.

## COM-B4.2 Preserve the memory backend

Move the ring implementation and `HostRing` to `consortium-dbg-memory`.
Preserve CDBG v1 magic, offsets, packet sizes, cursor ordering, wraparound,
coherent mapping requirements and epoch semantics. Retain early startup
initialization, the overflow latch, panic marker and reset breadcrumbs.
A short host buffer must leave the packet available for a second read.

Keep existing memory manifests and runtime defaults working. Inventory
direct imports of `consortium_dbg::logger`, `ring`, `descriptor`, `host` and
breadcrumb helpers. Update generated paths, tests and examples together.
Use runtime re-exports where compatible. Document any direct Rust import
changes in the migration notes before releasing the split.

**Exit check.** Read saved v1 images with the new reader and compare new
writer output against pre-split fixtures, including a full ring and a
restarted writer. Existing memory-only firmware must build without RPMsg.

## COM-B4.3 Bounded RPMsg delivery

Use a dedicated Consortium endpoint on the COM-B1 link between firmware
and Linux. Share its resource table, virtqueues and interrupt handling.
Use the normal `rpmsg-raw` discovery and [hello exchange](com-b1-rpmsg.md#between-two-consortium-ends)
with a debug protocol fingerprint. Keep application endpoints independent
of console readiness.

### Producer and drain task

1. Initialize a fixed-capacity firmware queue before starting the endpoint.
   While disconnected, drop frames and count them. Never wait for Linux
   in firmware startup, an interrupt handler or a logger callback.
2. When connected, copy complete frames into free slots and wake a drain
   task. On overflow, drop the incoming frame. Never overwrite a slot
   currently being drained.
3. The task attempts a non-blocking send outside the logger critical
   section. If the line is busy or no debug buffer is available, discard
   that frame, count it and yield. Bound work per poll. Do not spin, hold
   a transport buffer across a wait, or log a send failure through the sink.
4. On panic, make at most one immediate attempt if the endpoint is ready
   and can be accessed safely. Park without waiting for a task, handshake,
   acknowledgement or retry. Queued records can be lost when the core halts.

### Protect application traffic

[COM-B1's backpressure policy](com-b1-rpmsg.md#decisions) lets one endpoint
retain every buffer on a shared ring. A separate endpoint address alone
cannot isolate logs. Before enabling shared operation, require COM-B1 to
enforce a debug transmit budget at buffer acquisition. Reserve capacity
for application and control traffic and give waiting application sends
priority. Reclaim debug credits only when the peer returns the buffers.

Start with at most one outstanding debug buffer per shared outbound ring.
If the transport cannot enforce the reservation, reject that shared
configuration until it can. Keep ordinary IPC delivery semantics unchanged.
Consume and release inbound debug control buffers promptly, even when the
console is disabled or restarting.

### Frames, loss and restart

Propose one complete encoded frame per data message. COM-B1 allows 495
payload bytes between Consortium peers after its control byte. A proposed
little-endian header uses one byte each for version and flags, then a
32-bit sequence and a 32-bit cumulative drop count. A maximum-sized
record occupies 265 bytes. Include the format and size in the fingerprint.
Reject malformed lengths and unknown versions before calling the decoder.

Advance the sequence for each attempted frame. Include the count of local
drops on the next successful send. Treat sequence gaps as evidence of
loss without adding them to the same reported drops twice. Specify and
test counter wraparound. A final drop or panic may never reach Linux.

Bind decoder state to the negotiated session. On a new hello, discard
queued frames from the old peer, reset sequence tracking and start a new
decode session. On remoteproc removal, close the stale device and repeat
discovery for the same core and endpoint. A Linux console restart must
work without restarting application IPC.

## COM-B4.4 Manifest and runtime integration

Extend `consortium-data`'s `DbgCore` and lower it into a backend-specific
configuration in `consortium-cfg`. Preserve the existing `[dbg]` host
modes `auto` and `interface`. An omitted backend selects memory.

Proposed RPMsg spelling, assuming an existing COM-B1 Linux–CM7 channel
named `sensor` whose own address differs from `0x101`:

```toml
[dbg.cm7]
backend = "rpmsg"
link = "sensor"
address = 0x101
mtu = 255
```

Here `link` identifies the underlying bus through an existing channel.
The debug endpoint owns a distinct address. `mtu` bounds encoded frame
bytes before the debug header. Confirm the spelling against COM-B1's
final link model before stabilizing the schema.

- Validate memory windows only for memory. Reject mixed backend fields,
  missing or foreign links, wrong cores, reserved or duplicate addresses,
  insufficient payload space and unsupported buffer isolation. Reuse
  COM-B1's address allocator and mailbox ownership checks.
- Generate memory initialization in its existing order. For RPMsg, install
  the queue, register the endpoint once and schedule the drain task without
  delaying other channels. Emit no debug-only shared window or UIO mapping.
- Update `consortium-runtime-mcu` and `consortium-runtime-app` feature wiring,
  generated imports and builder ELF staging. Linux `auto` forwards decoded
  events to `tracing`. In `interface` mode the caller drives the reader.
  Keep the existing memory reader API for memory configurations.
- Test one Linux process consuming logs from different cores using different
  backends. A missing RPMsg console must not stop other readers.

## COM-B4.5 Verification and completion

| Scenario                                                | Required result                                                                                  |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| Memory compatibility                                    | Existing manifests, captured CDBG images, restart detection and panic flags pass unchanged       |
| No Linux listener, full queue or busy notification line | Producer returns immediately, storage stays bounded and the next delivered record reports loss   |
| Slow reader and sustained logging                       | Application traffic continues with debug credits exhausted. Control handshakes still complete    |
| Linux reconnect or firmware restart                     | Rediscovery succeeds, stale records are discarded and the correct ELF decodes the new session    |
| Oversize, malformed or dropped record                   | No partial frame reaches the decoder. The next complete record decodes                           |
| Panic with interrupts masked or drain task stopped      | Firmware parks without waiting. Memory retains the marker and RPMsg delivery remains best effort |

Add fake-ring and saturation tests to `just test communication host`,
manifest diagnostics and generated snapshots to `just test toolchain host`,
and runtime feature combinations to `just test composition host`. Build
firmware with each backend separately and with logging disabled.

After [COM-B1 board runs](com-b1-rpmsg.md#com-b17-board-runs), repeat the
congestion, reconnect and panic cases on an STM32MP2 IPCC board and an
i.MX MU board. Record firmware and BSP versions, queue capacity, returned
credits, drop counts, application progress and observed panic output in
the [engineering logs](../verification/log/index.md). Close COM-B4 only
after both families pass and the migration guide describes the observed
limits of early boot and panic reporting.
