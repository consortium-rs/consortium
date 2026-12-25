# COM-B1 RPMsg transport and debug logging

[COM-B1](../roadmap/communication.md#com-b-after-the-clean-out) covers typed
IPC and optional firmware logging over the same RPMsg link. Steps 1–7
establish the transport and verify interoperability on hardware.
[COM-B1.8](#com-b18-debug-logging) then adds a `defmt` endpoint. Shared
memory remains the default for debugging.

Application and debug endpoints share discovery, address allocation and
restart handshake. Application messages retain backpressure. Debug frames
may be dropped to protect application traffic. The crate names, interfaces
and manifest extensions below are proposed.

## Transport overview

_Transport baseline reviewed on 2026-12-19 against `518f423e`._

RPMsg is the message bus Linux already has for talking to a controller core. The vendor
board packages ship it, and C firmware uses it through OpenAMP or `rpmsg_lite`. This plan
adds `consortium-ipc-rpmsg`: a Linux half over `/dev/rpmsgN`, and a `no_std`
half that implements a controller core's end of the virtio rings. A controller core can
take either end, so two controller cores can also talk to each other without Linux.

A link has a **host** and a **remote**, in OpenAMP's terms. The host owns the buffers and
starts the bus. Linux is always the host. Between two controller cores, the manifest's
`primary` is the host. Either end may be a program that does not use Consortium, which this
plan calls _foreign_.

When COM-B1 is done:

- `pattern = "rpmsg"` on an `[[ipc.channel]]` gives the same typed `Transceiver` on both
  cores as `pattern = "memory"` does, with no UIO node and no custom shared window;
- a channel works between Linux and a controller core, and between two controller cores;
- in both cases either end can be foreign: a stock Linux driver or program, or OpenAMP
  firmware as host or remote;
- a manifest that gives one mailbox block to both RPMsg and UIO is rejected;
- STM32MP25, i.MX 93 and i.MX 95 have passed a graded board run;
- firmware can send debug frames over RPMsg without blocking application traffic.

RPMsg does not replace `-memory`. The kernel copies each message, a payload is at most 496
bytes, and there is no acknowledged send.

### Where things stand

#### In the workspace

- `consortium-runtime-mcu::rsc_table` declares the kernel's resource-table structs and
  links `RSC_TABLE` into every firmware image. It already advertises an RPMsg vdev: name
  service feature, two rings of 16 buffers, alignment 16, addresses left to the host.
  Nothing reads the table back, so Linux brings the bus up and no one answers.
- `RSC_TABLE` is an immutable `static`, but Linux writes status, features and ring
  addresses into it. Firmware must read it with volatile loads from memory Linux can
  write.
- `IpcPattern` has one variant, `Memory`. The Linux emitter deletes the remoteproc node's
  `mboxes`, because UIO takes the mailbox. RPMsg needs the opposite.
- `ipc::hello` is the fingerprint exchange that UART and FDCAN use in `Connect`.
- The submodule `STM32CubeMP2` contains OpenAMP (BSD) and an STM32MP257F-DK echo example.

**The STM32MP2 resource table overlaps a ring.** The chip database puts
`.resource_table` at `0x812f8000` on MP25. The DK's device tree reserves that same address as
`vdev0vring0`. Linux loads the table there, then clears the ring when the RPMsg driver
probes, which wipes the table. It is harmless today only because nothing reads the table
back. The MP23 database entry has the same address. This is read from the sources, not
observed on a board.

#### In Linux

Read in mainline 7.4-rc4, ST's `v6.6-stm32mp` and NXP's `lf-6.12.y`.

**Rings.** Linux is the virtio driver and owns the buffers. Firmware is the device: it takes
_available_ buffers and returns them as _used_.

| Ring     | Carries           | Firmware                                    |
| -------- | ----------------- | ------------------------------------------- |
| `vring0` | firmware to Linux | takes an empty buffer, fills it, returns it |
| `vring1` | Linux to firmware | takes a full buffer, reads it, returns it   |

- A buffer is 512 bytes: a 16-byte header (`src`, `dst`, `reserved`, `len`, `flags`) and
  496 of payload. Mainline can now negotiate the size (`VIRTIO_RPMSG_F_BUFSZ`). Both
  vendor kernels have it fixed at 512.
- Linux loads the table, starts the core, and only then creates the rings. Firmware must
  wait for `DRIVER_OK` in the table's status byte before it touches a ring.
- If Linux receives a buffer with a wrong length, it stops draining the ring and does not
  return that buffer. A framing bug in our send path therefore stalls the link, rather
  than losing one message.

**Names and addresses.** Firmware announces a service by sending its name and address to
address 53. Linux then creates a device and binds a driver by name.

- The character driver binds to `rpmsg-raw` on all three kernels. Mainline also accepts
  `rpmsg_chrdev`. Every such device has the same `name`, so `/sys/class/rpmsg/rpmsgN/dst`,
  the firmware's address, is what tells them apart.
- Linux picks its own address, from 1024 up, and does not announce it. Firmware learns it
  from the first message it receives, so **Linux must speak first**.

**The character device.**

- One `read` returns one message, and silently cuts it if the buffer is short.
- When firmware stops, `read` and `write` give `EPIPE`, and the device node goes away.
- A blocking `write` waits up to 15 seconds for a buffer. A non-blocking one returns
  `EAGAIN`. In the two vendor kernels the virtio bus has no `poll` operation, so
  **`POLLOUT` is never reported** and waiting for it would hang.

**Mailboxes.** How a notification arrives differs by vendor:

|                         | STM32MP2 (IPCC)                           | i.MX 93/95 (MU)                              |
| ----------------------- | ----------------------------------------- | -------------------------------------------- |
| Block in the board tree | IPCC1                                     | MU1 on i.MX 93, MU7 on i.MX 95               |
| `vring0` line           | channel 0, both directions                | `TR1`/`RR1`, both directions                 |
| `vring1` line           | channel 1, both directions                | the same line                                |
| Which ring              | the channel                               | ring index << 16 in the word, to firmware    |
| On receipt, Linux       | runs the handler, **then** frees the line | reads the word, **then** checks every ring   |
| If firmware never acks  | the mailbox queue fills                   | each Linux sender waits for a 100 ms timeout |

Two things follow, and both shape the design:

1. **On IPCC, "busy" does not mean "will be seen".** Linux may have finished scanning the
   ring and not yet freed the channel. If firmware publishes a message in that gap and
   finds the channel busy, skipping the ring loses the message until the next one.
   `Ipcc`'s `BUSY_IS_PENDING` is right for our own peers and wrong here. On MU the order
   is the safe one.
2. **On i.MX both rings share one line.** A bell line has one waiter, but a link has at
   least a sender and a receiver. The bells' `LineWait` cannot be used as it is.

#### Between two controller cores

Read in ST's copy of OpenAMP, `STM32CubeMP2`. Of the chips we support, only STM32MP25 has two
controller cores for user code, the CM33 and the CM0+.

- The rings and buffers work as with Linux. The remote code path is the same one, so a
  remote cannot tell which kind of host it has.
- There is no remoteproc, so nothing loads the resource table. The remote writes it into
  shared memory with a status of 0. The host finds it there, fills in the ring addresses,
  adds the empty buffers and sets `DRIVER_OK`.
- **Nothing orders that start.** If the host runs first, it can accept a table left from the
  last run. The remote then overwrites it, the status returns to 0, and both wait.
- OpenAMP's host does not announce itself either, so the host must speak first here too.
- OpenAMP gives an endpoint an address from 1024 up unless the program asks for another. A
  foreign remote is therefore found by service name, not by address.
- ST ships no CM33-to-CM0+ RPMsg example. Its CM0+ demo uses IPCC2 as a bare doorbell.

### Decisions

Decision 6 and two-core links follow the direction given on 2026-12-19. The rest are
proposed here.

1. **Add three crates and retire `consortium-dbg`.** Steps 1–7 introduce
   the transport. Step 8 moves the debug backends into Communication
   crates and puts logger and decoder policy in the existing runtimes.

   | Crate                    | Status   | Responsibilities                                                                         |
   | ------------------------ | -------- | ---------------------------------------------------------------------------------------- |
   | `consortium-ipc-rpmsg`   | New      | Shared wire types, `no_std` remote and host modules, and a Linux adapter behind `unix`   |
   | `consortium-dbg-memory`  | New      | CDBG descriptor, ring reader and writer, overflow and panic flags, epoch and breadcrumbs |
   | `consortium-dbg-rpmsg`   | New      | Local queue, debug endpoint, loss reporting, reconnect handling and Linux packet reader  |
   | `consortium-runtime-mcu` | Existing | Global logger, `defmt` encoding, backend installation and optional panic handler         |
   | `consortium-runtime-app` | Existing | ELF loading, decoding sessions, restart handling and console forwarding                  |

   Only the RPMsg debug backend depends on `consortium-ipc-rpmsg`. Neither
   backend depends on a runtime. Firmware builds exclude Linux and ELF
   dependencies. The split adds two net members to the [workspace count](../roadmap/simplify.md#workspace-size).

2. **Write both ring ends in Rust.** Binding OpenAMP would bring libmetal and a C
   toolchain into every firmware build, and each end of a split ring is small. Before
   starting, check for maintained `no_std` crates. The host end (virtio's driver side) is
   the likelier one to exist.
3. **Service the interrupt in the vector.** The generated vector acknowledges the line and
   wakes every endpoint. It needs no background task, frees Linux's mailbox at once, and
   handles both the shared MU line and several endpoints on one ring.
4. **Never publish while the line is busy.** A send first checks that the line is free,
   and otherwise reports `WouldBlock` without touching the ring. No message can then
   be published without a notification.
5. **Every channel is announced as `rpmsg-raw` at a fixed address.** That needs no udev
   rule and no driver binding, and works on all three kernels. `service = "..."` overrides
   the name, for a peer that expects one.
6. **Either party can be foreign, and the manifest says which.** `foreign = true` on a party
   means no code is generated for it and its endpoint sends exactly the user's bytes.
   Without it, both ends are Consortium: `Connect` checks schema fingerprints and detects
   restarts. Both parties foreign is an error, since there would be nothing to generate.
7. **512-byte buffers only.** Offering `VIRTIO_RPMSG_F_BUFSZ` would make the MTU depend on
   the kernel. Revisit when the vendor kernels have it.
8. **Stall, never drop.** A slow endpoint keeps the buffers it has not read. With several
   endpoints on one ring it can then hold all 16 and stop the others. That matches
   `-memory`'s back-pressure, and is documented on the crate.

The [COM-B1.8](#com-b18-debug-logging) debug endpoint
needs bounded access to shared buffers. Ordinary IPC keeps the backpressure
policy above.

### COM-B1.1 Wire format and rings

_Files:_ `src/wire.rs`, `src/vring.rs`.

- The RPMsg header and the name-service message, encoded little-endian with explicit
  offsets. No packed references.
- `RemoteRing`, the device end of a split ring, built from base, count and alignment with
  the kernel's `vring_init` layout. It can take an available buffer, return a used one in
  any order, and say whether the driver wants a notification
  (`VRING_AVAIL_F_NO_INTERRUPT`).
- `HostRing`, the driver end over the same layout. It clears the ring, offers buffers,
  collects used ones by descriptor index, and reads the opposite flag
  (`VRING_USED_F_NO_NOTIFY`). It checks returned indices and lengths in the same way.
- Every ring access is volatile, with the fences the virtio specification asks for. The one
  that is easy to miss is a full barrier between writing the used index and reading the
  driver's flag. The ring lives in memory mapped non-cacheable.
- Everything read from the ring is untrusted: a descriptor index is checked against the
  count, a buffer against the window the manifest gives, and a length against 512. A
  failure is an error, not a panic or a stray access.

_Evidence:_ the two ends run against each other over heap memory: index wrap past 65,535,
full and empty rings, out-of-order return, and each kind of corrupt descriptor. Both were
written from one reading of the format, so layout offsets are also compared with constants
taken from the kernel header, and each end runs against OpenAMP's `virtqueue.c` in an
optional test that needs the submodule and a C compiler. A `loom` test covers the index and
flag race.

### COM-B1.2 The controller-core remote

_Files:_ `src/remote.rs`; `consortium-runtime-mcu/src/rsc_table.rs`; `database/memory/`.

#### The resource table

- Make the table readable at run time: a handle that does volatile reads of `status`,
  `gfeatures` and each ring's `da`.
- Emit the vdev entry only when the manifest has an RPMsg channel. Firmware without one
  then stops advertising a bus it does not serve.
- Move the STM32MP2 table out of the ring's window. This goes first, and is worth doing
  even if the rest of COM-B1 waits.

#### `RpmsgRemote`

One per core, in a generated `static`, with its state behind a critical section.

- **Receive.** The drain takes each available buffer, reads its destination, and queues the
  descriptor index on that endpoint. The message stays where it is until `recv` copies it
  out and returns the buffer. An unknown destination is logged and its buffer returned.
- **Send.** Check the line, take an empty buffer, write header and payload, return it, and
  ring if the driver wants it. If any step cannot proceed, nothing is published.
- **Notify.** Returning a receive buffer also rings, when the driver asks, since a Linux
  writer may be waiting for it. Here the line can be busy after the buffer is already
  returned. The device remembers the owed ring and retries it on the next interrupt, send
  or receive, and the waiting `recv` retries it with a yield.

#### Interrupts

`service_interrupt::<H>()` for this device differs from the bells' version. It
acknowledges each of the link's lines, then wakes all endpoints, and leaves the lines
armed. It uses the existing `BellHw` register models, so there is no new MMIO code.
Acknowledging comes before the scan, so a notification that lands during the scan raises
the interrupt again.

Each half implements `TrySendTransport` or `TryRecvTransport`. Its async form is a
waker-then-recheck loop over the endpoint's wakers. When the line is busy, no interrupt is
coming, so a sender yields and retries, which is `Readiness::Yield`.

_Evidence:_ the COM-B1.1 driver model, extended with a mailbox that can free its line
before or after scanning. One test places a send exactly in the IPCC gap, and it must
fail if decision 4's check is removed. Others cover two endpoints with one not reading, and
both rings on one line. All run as `no_std` on the development host, and the crate builds
for `thumbv8m.main`, `thumbv7em` and `thumbv6m`, which has no compare-and-swap.

### COM-B1.3 `Connect`, restarts and foreign peers

#### Between two Consortium ends

```text
firmware                                   Linux
wait for DRIVER_OK
announce "rpmsg-raw" at the address  --->  device /dev/rpmsgN appears
                                           find it by dst, open it
learn Linux's address, check         <---  Hello(fingerprint, nonce)
Ack(fingerprint, nonce)              --->  check
```

- Each frame starts with one byte that says control or data. A data message could
  otherwise look like a hello. The largest payload is then 495 bytes.
- The messages are `ipc::hello`'s. Its `exchange` sends from both ends, which firmware
  cannot do before it knows an address, so add a responder form beside it.
- Firmware announces an address once per bus start. Announcing it again is an error in
  Linux, so a reconnect waits for a new hello.

#### Restarts

| Event                     | Firmware sees            | Linux sees                            |
| ------------------------- | ------------------------ | ------------------------------------- |
| Application restarts      | a hello with a new nonce | a fresh `Connect`                     |
| remoteproc stops firmware | a reset                  | `EPIPE`, then a new device to look up |
| Firmware hangs            | nothing                  | nothing until the 15 s write timeout  |

Links between two controller cores have their own rules, in
[COM-B1.5](#com-b15-the-controller-core-host). The first two rows return
`PeerRestarted`, and the caller reunites the halves and connects again, as for `-memory`.
Detaching from a running core and attaching to one that the bootloader started are out of
scope.

#### With a foreign party

There is no control byte and no hello, and the payload limit is 496 bytes. The rest depends
on which end is ours:

| Ours                 | Foreign end                        | `Connect` finishes when                       |
| -------------------- | ---------------------------------- | --------------------------------------------- |
| Remote               | Linux driver, program, or C host   | the first message arrives, giving the address |
| Linux application    | C firmware                         | the named device exists and is open           |
| Host on a controller | C firmware on the other controller | the named service is announced                |

- As a remote, that first message is kept, and is the first one `recv` returns.
- As a host or a Linux application, the user must send first, because the remote does not
  know our address until then. The documentation says so.
- A foreign remote is found by service name. `address` is optional there, and needed only
  when two of its endpoints share a name.
- The codec must be one the foreign end can read. `ProstCodec` with nanopb works today. A
  `repr(C)` codec and generated C headers belong to `COM-B2`.

_Evidence:_ host tests for both modes: either end starting first, mismatched fingerprints
failing on both ends, an application restart, and a data message whose bytes equal a hello.

### COM-B1.4 The Linux half

_Files:_ `src/linux.rs`.

- **Discovery.** Search `/sys/class/rpmsg` for a device with the channel's name and address,
  under the remoteproc the manifest names, since two cores may use the same address. If
  it is not there yet, look again every 50 ms. `Connect` has no timeout of its own.
- **Other service names.** Linux gives a character device only to `rpmsg-raw`. Foreign
  firmware that announces another name needs the character driver bound through the
  device's `driver_override` file. The user guide gives a udev rule; we do not do it at run
  time, because it needs root.
- **Receive.** A non-blocking descriptor in Tokio's `AsyncFd`. Always read into a full
  496-byte buffer, so that the kernel never cuts a message.
- **Send.** A non-blocking `write`. On `EAGAIN`, retry on a short timer with back-off. Do
  not wait for `POLLOUT`, for the reason above, and do not use a blocking `write`, which
  cannot be cancelled.
- **Errors.** `EPIPE`, `ENETRESET` and `ENODEV` become `PeerRestarted`. `EBUSY` on open
  means another process has the endpoint, and says so. `EACCES` names the device node.

_Evidence:_ the code is generic over the sysfs root and the opened descriptor, so a
temporary directory and a `SOCK_SEQPACKET` socket pair cover discovery, message boundaries,
`EAGAIN` and peer loss on any Linux host. The kernel's real behaviour is only checked in
COM-B1.7.

### COM-B1.5 The controller-core host

_Files:_ `src/host.rs`.

`RpmsgHost` is the other role, with the same endpoints, interrupt handling and send check as
`RpmsgRemote`. It differs in this:

- **Memory.** It owns one shared window holding the table, both rings and the buffers. The
  default of 16 buffers each way needs about 17 KiB, and the largest window the CM0+ can
  reach is LPSRAM3, at 16 KiB. The count is therefore set per link, as a power of two. Eight
  each way need about 9 KiB.
- **Start.** Wait for a valid table whose status is 0, set the ring addresses, clear the
  rings, offer the buffers, then set `DRIVER_OK` and ring.
- **Names.** It is the name service: an announcement is matched to a channel by service name
  and, if given, address. Unknown names are logged and ignored.
- **Addresses.** Descriptors carry the host's address for a buffer. Both cores must see the
  window at the same address, since a foreign remote will not translate. A manifest where
  they differ, such as a secure and a non-secure core, is rejected.

On the remote side, a two-core link adds one thing to COM-B1.2: the firmware writes its table
into the window at start-up, where with Linux the loader does it.

#### Starting in either order

`DRIVER_OK` alone is not trusted, because of the stale-table case above:

- The host keeps checking the status until a channel is announced. If the status has gone
  back to 0, the remote has just started, so the host sets everything up again.
- After that, a status the host did not write means the remote restarted. Every endpoint
  returns `PeerRestarted` and the host starts again.
- A host that restarts alone finds a table that is already in use. It sets `NEEDS_RESET`. A
  Consortium remote watches for that, returns `PeerRestarted`, and publishes a fresh table.
- OpenAMP's remote checks `NEEDS_RESET` only before its first start. So with a foreign
  remote, restarting only the host also means restarting the remote. This limit is
  documented.

_Evidence:_ host tests over one heap window with both roles: each start order, a stale table
from a finished run, a window of random bytes, and each side restarting alone during
traffic. The optional OpenAMP test of COM-B1.1 runs as remote against `RpmsgHost`, and as
host against `RpmsgRemote`.

### COM-B1.6 Manifest and generated code

```toml
[[ipc.channel]]
name           = "sensor"
doorbell       = "ipcc1"
pattern        = "rpmsg"
primary        = "linux"
secondary      = "cm33"
party.linux    = { type = "Command" }
party.cm33     = { type = "SensorReading" }
config.address = 0x100
config.service = "rpmsg-raw"
mtu            = 256

# Two controller cores. The CM0+ runs C firmware built elsewhere.
[[ipc.channel]]
name           = "lp"
doorbell       = "ipcc2"
pattern        = "rpmsg"
primary        = "cm33"
secondary      = "cm0p"
party.cm33     = { type = "PowerMode" }
party.cm0p     = { type = "PowerStatus", foreign = true }
config.memory  = { base = 0x000C4000, length = 0x4000 }
config.buffers = 8
config.service = "power"
codec          = "prost"
mtu            = 128
```

- `type` is what a party sends, so a foreign party still states one. It is decoded with the
  channel's codec, and must be a type our side can read.
- A foreign party needs no entry in `[endpoints]`. A foreign Linux party leaves Linux to its
  own drivers, but the device tree and kernel settings are still generated.
- `config.address` is optional. Without it, our remotes' channels are numbered from `0x100`
  in name order. 53 is the name service, and addresses from 1024 up are handed out by the
  host. Between two Consortium ends the address identifies the channel.
- `config.service` defaults to `rpmsg-raw`, and is required when the remote is foreign.
- `config.memory` and `config.buffers` are for links without Linux, where `memory` is
  required. Channels between the same two cores share one link and must agree on both. With
  Linux, the kernel chooses the memory.
- `chan`, `ack_chan`, `config.cache` and `config.ack` are rejected for this pattern.
  `IpcEndpoint::chan` becomes optional in the schema.
- The chip database gains, per family, the mailbox lines of the table above and the ring
  and buffer windows. The memory overlap check includes the windows.

New diagnostics:

| Reported when                                                          |
| ---------------------------------------------------------------------- |
| RPMsg and memory channels name the same doorbell block                 |
| RPMsg is used on a block or core with no mailbox data in the database  |
| Two channels on one core share an address, or one is 53 or 1024 and up |
| `mtu` is over 495 bytes, or 496 with a foreign party                   |
| Linux is the secondary, or both parties are foreign                    |
| A link without Linux has no window, or one too small for its buffers   |
| The two cores see that window at different addresses                   |
| Channels on one link disagree on window, buffer count or host          |
| The remote is foreign and `service` is missing                         |
| The selected board tree has no ring or buffer reservation for the core |

Generated output:

- **Device tree.** Keep or write the remoteproc node's `mboxes` and `mbox-names`, keep its
  ring and buffer regions, and emit no UIO node for the block. The existing deletion stays
  for manifests with only memory channels.
- **Kernel.** `REMOTEPROC`, `RPMSG_VIRTIO`, `RPMSG_CHAR` and the family's mailbox driver in
  the kernel configuration fragment.
- **Firmware.** The `RpmsgRemote` or `RpmsgHost` static, the vector, and a non-cacheable MPU
  region over the rings and buffers, on cores that have an MPU setup today. The CM0+ has no
  generated vector, so its firmware writes the one-line vector by hand, as for `-memory`. On i.MX 93 the DRAM windows also join the secure stage's grant
  table.
- **Application.** Nothing to map. `Channels` and `Transceiver::connect` look the same as
  for `-memory`, which needs the endpoint's `Instance` trait split into a common part and a
  memory part.

_Evidence:_ snapshots for the three families, for the two-core link, and for each position of
the foreign party; one failing manifest per diagnostic, and
unchanged output for every existing manifest, apart from the vdev entry and the moved table.

### COM-B1.7 Board runs

Graded stages, run with `scripts/hil/run.sh`, on STM32MP257F-DK first, then the two i.MX
boards:

1. The bus comes up, every channel connects, and messages of 1, 255 and the maximum number
   of bytes echo unchanged.
2. Both directions run at full load for ten minutes, with sequence numbers and no loss. On
   STM32MP2 this is the test for the IPCC gap.
3. One endpoint stops reading. The others resume when it continues.
4. The application restarts, then the firmware does through remoteproc, ten times each,
   without a cold reset.
5. **C firmware, our Linux half:** ST's OpenAMP echo, rebuilt to announce `rpmsg-raw`.
6. **Our firmware, stock Linux:** a channel whose `linux` party is foreign, with
   `service = "rpmsg-tty"`, used from a shell.
7. **CM33 to CM0+, both ours,** on the STM32MP257F-DK: stages 1 and 2, then each core
   restarted alone.
8. **CM33 to CM0+, one in C:** OpenAMP as the remote on the CM0+, then as the host on the
   CM33. ST has no such example, so we write both test programs.

Stages 5, 6 and 8 are the only evidence that does not rest on our own reading of the protocol
at both ends. Stages 7 and 8 wait for the CM0+ to have had its first board run. The run also
records round-trip time and throughput beside `-memory`, for
the user guide's comparison.

The boards' fixed images give the mailbox to UIO, so this run needs a different device tree,
and the RPMsg modules must be in the kernel. Agree on that before the first run.

### COM-B1.8 Debug logging

A Linux application should be able to read firmware `defmt` logs through
the RPMsg link it already uses for IPC. A board that needs logs before
Linux connects, or a panic record after the MCU halts, should keep the
shared-memory ring. Select one backend per logging core.

#### Runtime ownership and frame submission

Capture the current behavior in tests before moving code. The firmware
logger in `crates/consortium-dbg/src/logger.rs` stages one encoded frame
between `acquire` and `release`. On Linux, `DefmtSession::push_packet`
already consumes frame bytes independently of how they arrived.

Move the encoder and global logger into `consortium-runtime-mcu`. Generated
startup installs the selected writer. The logger submits bytes through
`consortium_core::TrySendTransport`, already implemented by `RingWriter`.
For RPMsg, implement that contract on the local queue. A successful call
means the queue accepted the frame, without promising delivery to Linux.
Keep the concrete writer types out of the logger and select the backend
at initialization. Keep panic and overflow signaling separate from the
kernel transport traits.

Move `DefmtContext` and `DefmtSession` into `consortium-runtime-app`.
Expose them through an optional decoder feature that builds with default
features disabled and requires neither remoteproc nor a running console.
Migrate `examples/utils/defmt-host` to this feature and the memory reader.

- Finish encoding before offering a frame to the sink. Its synchronous
  operation accepts or rejects the whole borrowed slice before returning.
  A deferred writer must copy it into owned storage. No allocation, waiting,
  or recursive logging is allowed on the producer path.
- Preserve the current 255-byte encoded frame limit initially. Count an
  oversized frame once and discard it whole. Keep `flush` bounded even
  when no peer exists. Calls before logger initialization remain harmless.
- Register one global logger and at most one panic handler per firmware
  binary. The MCU runtime masks interrupts, guards against double panic
  and halts the core. Expose a bounded panic hook so
  the memory backend can latch its flag without imposing a ring on RPMsg.
- Feed complete encoded frames into the shared decoder. Keep the matching
  firmware ELF per core. Surface loss, restart and panic events separately
  from frame bytes so the console can report them without decoding metadata.

**Exit check.** A fake sink receives exactly one frame per successful
release. Exercise overflow, reentrancy, pre-init logging and a sink that
always refuses writes. Decode captured frames against the same ELF before
and after the extraction.

#### Preserve the memory backend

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

Retire `consortium-dbg` only after both backends work. Update the CLI's
project templates, generated initialization, runtime features, workspace
tests and release scripts. Remove the old workspace package and direct
dependency edges together. Previously published versions remain available.
Do not introduce a forwarding crate.

**Exit check.** Read saved v1 images with the new reader and compare new
writer output against pre-split fixtures, including a full ring and a
restarted writer. Existing memory-only firmware must build without RPMsg.

#### Bounded RPMsg delivery

Use a dedicated Consortium endpoint on the COM-B1 link between firmware
and Linux. Share its resource table, virtqueues and interrupt handling.
Use the normal `rpmsg-raw` discovery and [hello exchange](#between-two-consortium-ends)
with a debug protocol fingerprint. Keep application endpoints independent
of console readiness.

##### Producer and drain task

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

##### Protect application traffic

[COM-B1's backpressure policy](#decisions) lets one endpoint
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

##### Frames, loss and restart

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

#### Manifest and runtime integration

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

#### Verification and completion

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
firmware with each backend separately and with logging disabled. Build
the standalone decoder, generate a fresh project and check its imports.
Verify the workspace dependency graph contains no `consortium-dbg` package
and neither backend pulls in a runtime.

After [COM-B1.7 board runs](#com-b17-board-runs), repeat the
congestion, reconnect and panic cases on an STM32MP2 IPCC board and an
i.MX MU board. Record firmware and BSP versions, queue capacity, returned
credits, drop counts, application progress and observed panic output in
the [engineering logs](../verification/log/index.md). Close COM-B1.8 only
after both families pass and the migration guide describes the observed
limits of early boot and panic reporting.

### Order and size

| Item       | Needs                     | Size   |
| ---------- | ------------------------- | ------ |
| Table move | —                         | Small  |
| `COM-B1.1` | —                         | Medium |
| `COM-B1.2` | B1.1, table move          | Large  |
| `COM-B1.3` | B1.2                      | Medium |
| `COM-B1.4` | wire types from B1.1      | Medium |
| `COM-B1.5` | B1.2, B1.3                | Medium |
| `COM-B1.6` | B1.2, B1.4; two-core B1.5 | Large  |
| `COM-B1.7` | B1.1–6 and board images   | Large  |
| `COM-B1.8` | B1.7 board runs           | Large  |

`COM-B1.5` can follow the Linux path. Nothing in the first five board stages needs it, but the
role names and the per-party `foreign` key belong in the first version of the manifest.

Do one early board check after B1.2: hand-written firmware on the STM32MP257F-DK that
announces one endpoint and echoes to `cat` and `printf`. It tests the rings, the table and the
mailbox together before any generated code depends on them.

### Risks

- **A wrong barrier works on a desk and fails under load.** The host tests cannot show
  hardware reordering. Stage 2 is the check, and it must run on the Cortex-M7 too.
- **i.MX 93 DRAM access.** The board tree puts the rings at `0xa4000000`. The chip database
  describes no DRAM the CM33 can reach, and whether the access-control settings allow it
  has not been checked. If not, the rings move to OCRAM.
- **Kernel differences.** ST's and NXP's trees were read at one branch each. The plan avoids
  everything that differed between them and mainline (`POLLOUT`, buffer size, the second
  driver name), but the boards may run other versions.
- **IPCC2 is shared with Linux.** It has two processor sides, and on the DK's device tree
  Linux's mailbox driver uses it to reach the CM0+. Whether the CM33 can take that side,
  and what Linux then loses, such as the CM0+'s shutdown request, must be checked in the
  reference manual before COM-B1.5 starts.
- **No `rpmsg_lite` source here.** NXP's C firmware often uses it, and it was not read. As a
  remote to Linux it follows the kernel's format. Its layout between two controller cores
  may differ from OpenAMP's, so that case is not claimed.
- **One block per pattern.** Moving a board's channels from `-memory` to RPMsg one at a time
  needs a second mailbox block. STM32MP21 and MP23 have only IPCC1 in the database.

### Open questions

- Is 16 buffers per direction right with Linux? It allows up to 256. The DK's buffer window holds 48
  in all.
- Should `foreign = true` also be allowed on memory channels? `COM-B2`'s C API would make a
  C peer possible there, with the same key.
