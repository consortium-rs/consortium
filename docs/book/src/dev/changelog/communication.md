# Communication Changelog (`COM`)

What each finished `COM` item delivered, how it was verified and what it carried forward,
under the date it was done. The [Communication roadmap](../roadmap/communication.md) orders the work, and
the [project changelog](index.md) has one line per item.

Work from before the roadmap existed is in the [project changelog](index.md).

## Dec 30, 2026

- **COM-B1.7.** [RPMsg passed](../verification/log/dec-30-hardware-evaluation.md) on STM32MP257F-DK, FRDM-IMX93 and FRDM-IMX95: `pair` with restarts, C peers in both directions and the comparison with shared memory.
- **COM-B1.8.** Debug logging passed over IPCC and MU: traffic without a console, ten minutes under logging pressure with dropped records, application and firmware restarts, and a panic record.
  Not covered: detaching only the console while the application runs, and a total drop count. Both moved to [INT-D](../roadmap/integration.md#int-d-observability).
- **COM-A3.** Not run, for lack of a USB-UART adapter, a CAN transceiver and a cable. It continues as [COM-C1](../roadmap/communication.md#com-c-wired-links).

## RPMsg counter interoperability

The C client and C responder tests now run under `consortium-ipc-rpmsg`.
Both directions pass counter messages through `RpmsgRemote` and the host
virtqueues. Unix datagrams connect the fixture to the C processes.
The tests cover malformed requests, corrupt replies and counter wraparound.
The example protocol stays in `examples/shared/rpmsg/common` as an unpublished
workspace member and a test-only dependency of the transport.

Both tests passed with the default and `unix` features in
`just test communication host`. Run them alone with
`cargo test -p consortium-ipc-rpmsg --test remote interop::`.
The [R7 and R8 board runs](../verification/index.md#rpmsg-board-runs)
passed on 30 December 2026.

## Dec 26, 2026

- **COM-A3 test suites.** The [wired runbook](../verification/index.md#wired-ipc-com-a3)
  covers W1–W9 on i.MX 93 and STM32MP25. All three peer modes passed
  against the Rust transports over host pipes. CAN FD now accepts the
  three zero padding bytes on a 20-byte control frame containing a
  16-byte hello and its header. Both CAN feature sets passed regression
  tests. Physical verification remains open.

- **COM-B3 Wired endpoints.** [Manifest wiring](../../content/guide/manifest.md#wired-endpoints)
  installs UART, classic CAN and CAN FD endpoints. Replace `consortium-ipc-fdcan`
  with `consortium-ipc-can`, the `ipc-fdcan` runtime feature with `ipc-can`, and
  `FdcanTransport` and its halves with `CanTransport`, `CanTransportTx` and
  `CanTransportRx`. The i.MX 93 and STM32MP25 wired manifests passed
  `csti check`. Host tests cover validation, ownership and reconnect.
  The available Linux tree lacks the STM32 M33 remoteproc node. Verify
  STM32 boot with OpenSTLinux and run board traffic under COM-A3.

- **COM-C2.6 Formal CI and model links.** [The drift check](../communication/formal.md#com-c26-model-links-and-evidence)
  verifies 35 bidirectional references. The workflow reports revisions for
  the evidence table. Local negative controls cover renamed functions,
  changed mappings and missing actions. [PR #132](https://github.com/consortium-rs/consortium/pull/132)
  and the [merged revision](https://github.com/consortium-rs/consortium/actions/runs/51918633167)
  passed the formal workflow including the negative controls.

- **COM-C2.7 Production handshake.** [Stateright](../communication/formal.md#com-c27-production-handshake)
  explored 26,708 states with up to two restarts. Stateright and TLC both
  caught the missing nonce comparison. Both erased-echo replays passed.
  The Cortex-M probe grew by 20 bytes with unchanged caller frame size.

- **COM-C2.5 Framing and slot bounds.** [Kani harnesses](../communication/formal.md#com-c25-framing-and-slot-bounds)
  check UART framing, classic CAN and CAN FD reassembly and shared slot reads.
  The receive path caps the copy at the channel capacity and rejects oversized
  lengths even when the prefix CRC matches. The host regression previously
  overwrote the extra destination byte and now passes. The formal job checks
  seeded UART overflow and CAN sequence faults.

- **COM-C2.4 Rust wait paths.** [Loom checks](../communication/formal.md#com-c24-wait-paths-with-loom)
  exercised Type-A service, cancellation, `park_until` and GPIO registration
  with a bound of two preemptions. All seven seeded faults triggered the
  expected assertions. The formal workflow runs the same checks.

- **COM-C2.2 Waiting and acknowledgement.** [TLC checks](../communication/formal.md#com-c22-waiting-and-acknowledgement)
  caught a stale UIO mask and a pending IPCC acknowledgement reported as
  a delivery error. The service now holds the register lock across the
  status read and mask. Acknowledgements use `notify_peer`. Both host
  regressions failed before the fixes. The kernel, communication, support
  and UIO suites passed afterwards. Hardware IRQ timing remains unverified.

- **COM-C2.3 AArch64 ordering.** [Eight herd7 cases](../communication/formal.md#com-c23-aarch64-memory-ordering)
  cover publication, reuse and descriptor magic. An acquire now orders the
  raw descriptor header read. Checked optimized AArch64 assembly, the
  communication host suite and Clippy. The model assumes coherent Normal
  memory in one shareability domain. Board verification remains open.

- **COM-C2.1 CIPC model.** Added [TLC checks](../communication/formal.md)
  and the formal workflow. Ordered slot publication and reuse with fences.
  The secondary retries an erased echo even when the primary nonce repeats.
  The firmware-style regression failed before the fix and the communication
  host suite passed after it. See COM-C2.3 for AArch64 ordering.

- **COM-B1.7 C peers.** Added [counter examples](../../content/reference/communication/index.md#foreign-peers)
  and R7/R8 in the [runbook](../verification/index.md#rpmsg-board-runs).
  Host datagram tests cover both directions. Rust release builds passed with
  a synthetic STM32MP257F-DK device tree, FRDM-IMX93, FRDM-IMX95 and
  i.MX 95 EVK trees. Verified the FRDM M7 TCM layout and compiled the
  RPMsg DTBs against NXP linux-imx `95410b04686f`. Cross-compiled the Linux
  C client and all three OpenAMP images. The FRDM M33 and M7 ELFs announced
  the service, rejected a bad version and replied to three counter requests
  under Arm emulation. Physical board runs remain pending.
- **COM-B1.7 and COM-B1.8 software.** Added the [board suites](../verification/index.md#rpmsg-board-runs)
  and [logging backends](../../content/reference/communication/index.md#debug-output). Host tests cover
  CDBG v1 images, loss counters, queue saturation, transmit reservation and
  generated initialization. Both decoders read the same test record against
  the i.MX 93 release ELF. Hardware acceptance is pending.
- **COM-B1.6.** [Generated RPMsg channels](../../content/guide/manifest.md#rpmsg)
  use the typed transceiver API on Linux and firmware. The builder can omit
  either foreign endpoint while retaining Linux BSP output. Snapshots cover
  both local endpoints and each foreign role on STM32MP25, i.MX 93 and
  i.MX 95. Tests check address allocation, manifest errors, missing BSP
  reservations and mailbox generation. Release builds against the i.MX 93
  FRDM and i.MX 95 EVK Linux trees passed ELF checks and device tree
  compilation. The i.MX 93 secure stage keeps Linux’s resource table secure
  and exposes only the four driver fields required for attachment.
  The STM32MP25 RPMsg release build passed strict ELF validation and
  device tree compilation with a synthetic BSP. Board runs remain under COM-B1.7.
- **STM32MP23 and STM32MP25 vector placement.** Generated `memory.x` starts
  `FLASH` at the vector origin and pins `_stext` to the code window. Tests
  check both profiles. The STM32MP25 ELF has `.isr_vectors` at `0x80100000`,
  `.text` at `0x80101000` and `.resource_table` at `0x812f7000`.

## Dec 25, 2026

- **IPC crate names.** All four transports now use `consortium-ipc-*`.
  For memory, UART and FDCAN, remove `transport-` from Cargo package names
  and paths, and `transport_` from Rust imports and MCU runtime re-exports.
  For example, use `consortium-ipc-memory` in `Cargo.toml` and
  `consortium_ipc_memory` in Rust. Regenerate endpoint modules with
  `csti build`. The runtime features `ipc-shm`, `ipc-uart` and `ipc-fdcan`
  and the wire formats are unchanged.

- **COM-B1.4.** The `unix` feature adds the Tokio Linux adapter. Temporary
  sysfs trees exercise remoteproc selection, ambiguous services, delayed
  discovery and open errors. Linux `SOCK_SEQPACKET` tests cover stale replies,
  schema mismatch, packet boundaries, short buffers, full queues, cancellation
  and peer loss. Actual BSP driver binding and restarts need board runs.
- **COM-B1.3.** Firmware announces once and responds to Linux's first hello.
  A changed nonce preserves the next handshake across reunification.
  Host tests cover both startup orders, mismatch replies, application restart,
  data identical to a control packet and the first raw foreign message.
  The [user guide](../../content/reference/communication/index.md#rpmsg) covers both modes.

- **COM-B1.2.** The controller remote multiplexes endpoint addresses over
  two Linux-owned rings. Host tests exercise the IPCC busy interval, shared
  mailbox lines, deferred notifications, cancellation and a stalled reader.
  The crate built for ARMv6-M, ARMv7E-M and ARMv8-M Mainline. STM32MP25 ELF
  checks found the table at `0x812f7000` with a 140-byte writable table for
  RPMsg and a 68-byte trace table otherwise. The MP23 profile uses the same
  page. Firmware still wires the remote manually. The DK echo test, discovery
  and generated endpoints remain in the [plan](../stale/com-b1-rpmsg.md).

- **COM-B1.1.** `consortium-ipc-rpmsg` encodes RPMsg headers and name-service
  messages and implements both sides of a virtio split ring. Host tests cover
  Linux layout offsets, full and empty queues, 16-bit wrap, out-of-order
  completion, malformed entries and notification suppression. Loom models
  the index and flag race. The optional OpenAMP test passed with each Rust
  role against STM32CubeMP2's `virtqueue.c` using host libmetal stubs.
  The communication host suite and crate Clippy checks passed. The crate
  built for ARMv6-M, ARMv7E-M and ARMv8-M Mainline. Mailbox delivery and
  memory ordering on hardware still need board runs.

## Dec 18, 2026

- **COM-A2.** `Schema::SCHEMA` combines ordered field names, nested schemas, array
  lengths and enum variants. `IpcSafe` has `Schema` as a supertrait and its derive
  implements both; `#[derive(Schema)]` covers types that cannot be `IpcSafe`, such
  as `prost` messages (`Option`, and with `alloc` `String` and `Vec`, have schemas). Generated memory endpoints add both directions in
  primary order, the codec format and MTU. rkyv includes archived endianness,
  alignment and pointer width. CIPC v2 exchanges both fingerprints and reports
  mismatches to both callers. UART and FDCAN exchange a 16-byte hello as control
  frames (UART's complemented channel byte, FDCAN's reserved header kind, segmented
  to fit classic CAN), which their data paths drop. A hello is acknowledged with its
  run nonce echoed, so a side that starts first still connects and an earlier
  round's acknowledgement is ignored. Update both endpoints together. The fingerprint covers
  structure, so applications still own versioning and custom serialization changes.
  Verified with derive snapshots, generated endpoint tests, schema mismatches
  and UART and CAN loopbacks, including a peer that starts late and a reconnect
  after a refused hello. Wired board runs remain in COM-A3.
- **COM-A1.** _Done._ `RkyvCodec` validates on both feature paths. Without `alloc` it
  calls `rkyv::api::low::access`, whose validator keeps no shared-pointer map (the only
  part of `bytecheck` that needs a heap) and rejects shared pointers, which `IpcSafe`
  types cannot hold anyway; with `alloc` it keeps `rkyv::access`. The unvalidated
  `access_unchecked` path is gone, and with it `TrustedArchive`, its blanket impls,
  `#[derive(TrustedArchive)]` and the `consortium-macros` `codec` feature: no unsafe
  marker remains to vouch for a frame. The no-`alloc` bound is now
  `T::Archived: CheckBytes<LowValidator<'_, rancor::Error>>`, which rkyv's derive
  provides. A new test corrupts an archived `bool` and checks both paths refuse it;
  `cargo test -p consortium-core` passed with `rkyv` alone and with `rkyv,alloc`.
