# Communication (`COM`)

## COM-A Horizon 1

- **`COM-A1` Validated rkyv decode without `alloc`.** Done (2026-12-18). The no-`alloc` path calls
  `access_unchecked` because `bytecheck` was believed to need `alloc`. The locked rkyv
  0.8.18 has `rkyv::api::low::access` with a validator that has no shared-pointer map, so
  it validates without `alloc`; `IpcSafe` already rules out pointers. `TrustedArchive`
  then becomes an opt-in fast path or goes away. _Days._
- **`COM-A2` Schema fingerprint at `Connect`.** Done (2026-12-18). Detects the two sides being built from
  different message crates, which remoteproc makes possible (reloading the controller
  core under a running application, or rolling back the rootfs alone).
  - The `IpcSafe` derive emits `const SCHEMA: u64`, a structural hash (field names, types,
    order, enum variants, recursively) computed in a `const fn`.
  - A channel's fingerprint combines the Tx and Rx types, the codec and its format
    features (rkyv endianness, pointer width, alignment) and the MTU.
  - Generated code passes it through `Connect::Params`. The shared-memory primary
    publishes it in the descriptor and the secondary refuses a mismatch, as for
    `AckMismatch`. This is a descriptor format change.
  - UART and FDCAN need a hello frame, so their `Connect` stops being a no-op.
  - Consortium only detects a mismatch. Compatibility between versions (an enum of
    versions, migration steps) stays user code.
  - Depends on `SUP-R2`: a fingerprint checked once at `Connect` misses a peer reloaded
    later.
- **`COM-A3` Wired transports on hardware:** UART and FDCAN on MP25 and i.MX 93, as graded
  HIL stages.

## COM-B After the clean-out

- **`COM-B1` RPMsg transport.** Three purposes: interop when either side is C; a standard
  environment the vendor BSPs already ship, which needs less device-tree editing and so
  makes it easier to start; and a drop-in path to `-memory` later.
  - The Linux side is file I/O on `rpmsg_char`. The large piece is a `no_std` virtio vring
    and RPMsg stack for the controller core; the resource table's vdev entry already
    exists in `consortium-runtime-mcu`.
  - Links run between Linux and a controller core, or between two controller cores. Either
    end can be non-Consortium code.
  - The name-service announcement is a rendezvous, so it implements `Connect`.
  - The kernel mailbox drivers (`stm32_ipcc`, `imx_mu`) take the whole block, so one IPCC
    or MU instance is either all RPMsg or all UIO. The manifest should reject a mix.
  - Interop needs a codec C can read (`repr(C)`, or nanopb through `ProstCodec`).
  - The drop-in claim covers the traits only: RPMsg's default payload is 496 bytes, the
    kernel copies every message, and there is no `AckSendTransport`.
  - _Plan:_ [COM-B1](../communication/com-b1-rpmsg.md).
- **`COM-B2` FFI: C interop and a Zenoh bridge.** `consortium-ffi` was a stub (removed in `CLN-B`) whose
  [design note](../stale/arch-ffi.md) describes Python and C++ worker pools, which is not AMP.
  It becomes two things: C headers for `IpcSafe` types and a C API over the transports,
  which is what `COM-B1`'s C peers need; and a Zenoh bridge that publishes channels off the
  board.
- **`COM-B3` Wired transports in the manifest.** `[[ipc.channel]]` describes shared memory
  only, so wired links are set up by hand. Add them to the manifest and generated
  `init()`, then the transport-side features (CAN acceptance filters and i.MX 9 receive
  FIFO come from `SUP-E1.5`; UART receive DMA and flow control from `SUP-E1.1`).

## COM-C Prospective

- **`COM-C1` Zero-copy `-memory`.** A send that loans the slot (write in place, then
  commit) and a receive that borrows it until the guard drops, as `Receiver::recv`'s
  `Decoded<'_>` already borrows the scratch buffer. Depends on `COM-A1`: reading a peer's memory in place is only sound with
  validation, and the slot must stay the receiver's for the whole borrow.
  _Plan:_ [COM-C1](../communication/com-c1-zero-copy.md).
- **`COM-C2` Formal models of the IPC protocols.** TLA+ (or P) for the slot handshake,
  acknowledgement, `park_until`'s lost-wakeup ordering and peer restart, starting with the
  properties a functional-safety case would cite; Kani for the
  framing code (COBS, CRC, FDCAN segmentation never panic and round-trip); `loom` for the
  waker paths.
  _Plan:_ [COM-C2](../communication/com-c2-formal-models.md).
- **`COM-C3` New protocols.** SPI is the natural next wired transport (target mode needs
  DMA). SDIO is rare between these cores. BLE and 802.15.4 are links to other devices and
  stay in IPC, which covers chip-to-chip links as well as core-to-core ones (an STM32MP257
  driving an STSPIN32G4 over UART or FDCAN); they become concrete with the i.MX 93W
  (`BRD-A2`).
