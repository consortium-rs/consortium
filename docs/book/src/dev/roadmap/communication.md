# Communication (`COM`)

## COM-A Horizon 1

- [x] **`COM-A1` Validated rkyv decode without `alloc`.** [Done (2026-12-18)](../changelog/communication.md#dec-18-2026).
      The low-level validator checks the archive before borrowing it.
- [x] **`COM-A2` Schema fingerprint at `Connect`.** [Done (2026-12-18)](../changelog/communication.md#dec-18-2026).
      Shared memory exchanges fingerprints in CIPC v2. UART and FDCAN
      exchange hello frames. Applications still own schema migration.
- [ ] **`COM-A3` Wired transports on hardware:** UART and FDCAN on MP25 and i.MX 93, as graded
      HIL stages.

## COM-B After the clean-out

- [ ] **`COM-B1` RPMsg transport.** Three purposes: interop when either side is C; a standard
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
  - _Plan:_ [COM-B1](../communication/com-b1-rpmsg.md#com-b1-rpmsg-transport).
- [ ] **`COM-B2` FFI: C interop and a Zenoh bridge.** `consortium-ffi` was a stub (removed in `CLN-B`) whose
      [design note](../stale/arch-ffi.md) describes Python and C++ worker pools, which is not AMP.
      It becomes two things: C headers for `IpcSafe` types and a C API over the transports,
      which is what `COM-B1`'s C peers need; and a Zenoh bridge that publishes channels off the
      board.
- [ ] **`COM-B3` Wired transports in the manifest.** `[[ipc.channel]]` describes shared memory
      only, so wired links are set up by hand. Add them to the manifest and generated
      `init()`, using the CAN filters and receive FIFO from `SUP-E1.5` and
      UART receive DMA and flow control from `SUP-E1.1`.

- [ ] **`COM-B4` [Debug logging over RPMsg](../communication/com-b1-rpmsg.md#com-b4-debug-logging).**
      Start after COM-B1. Keep shared memory as the default. Share the logger
      and decoder across memory and RPMsg backends. A missing or slow console
      must never block firmware or exhaust application IPC buffers.
  - [ ] `COM-B4.1` Extract the frame sink and shared host decoder.
  - [ ] `COM-B4.2` Move CDBG v1 into `consortium-dbg-memory`.
  - [ ] `COM-B4.3` Add bounded delivery in `consortium-dbg-rpmsg`.
  - [ ] `COM-B4.4` Generate backend selection and integrate the Linux console.
  - [ ] `COM-B4.5` Verify congestion, loss reporting, restarts and panic behavior.

## COM-C Prospective

- [ ] **`COM-C1` Zero-copy `-memory`.** A send that loans the slot (write in place, then
      commit) and a receive that borrows it until the guard drops, as `Receiver::recv`'s
      `Decoded<'_>` already borrows the scratch buffer. Depends on `COM-A1`: reading a peer's memory in place is only sound with
      validation, and the slot must stay the receiver's for the whole borrow.
      _Plan:_ [COM-C1](../communication/com-c1-zero-copy.md).
- [ ] **`COM-C2` Formal models of the IPC protocols.** TLA+ (or P) for the slot handshake,
      acknowledgement, `park_until`'s lost-wakeup ordering and peer restart, starting with the
      properties a functional-safety case would cite; Kani for the
      framing code (COBS, CRC, FDCAN segmentation never panic and round-trip); `loom` for the
      waker paths.
      _Plan:_ [COM-C2](../communication/com-c2-formal-models.md).
- [ ] **`COM-C3` New protocols.** SPI is the natural next wired transport (target mode needs
      DMA). SDIO is rare between these cores. BLE and 802.15.4 are links to other devices and
      stay in IPC, which covers chip-to-chip links as well as core-to-core ones (an STM32MP257
      driving an STSPIN32G4 over UART or FDCAN); they become concrete with the i.MX 93W
      ([BRD-A5](boards.md#brd-a-hardware-evaluation)).
