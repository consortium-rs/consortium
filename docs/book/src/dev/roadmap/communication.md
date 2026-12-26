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
  - Linux is always the host (`primary`). Each link has one controller core as
    the remote (`secondary`). Reject controller-to-controller links and reversed roles.
    Either end can use non-Consortium code without changing its role.
  - The name-service announcement is a rendezvous, so it implements `Connect`.
  - The kernel mailbox drivers (`stm32_ipcc`, `imx_mu`) take the whole block, so one IPCC
    or MU instance is either all RPMsg or all UIO. The manifest rejects a mix.
  - Interop needs a codec C can read (`repr(C)`, or nanopb through `ProstCodec`).
  - The drop-in claim covers the traits only: RPMsg carries 495 bytes between Consortium peers or 496 with a foreign peer, the
    kernel copies every message, and there is no `AckSendTransport`.
  - The [crate split](../communication/com-b1-rpmsg.md#decisions) retires `consortium-dbg`
    and adds `consortium-ipc-rpmsg`, `consortium-dbg-memory` and `consortium-dbg-rpmsg`.
  - [x] **[COM-B1.1 Wire format and rings](../communication/com-b1-rpmsg.md#com-b11-wire-format-and-rings).**
        [Done (2026-12-25)](../changelog/communication.md#dec-25-2026).
  - [x] **[COM-B1.2 Controller-core remote](../communication/com-b1-rpmsg.md#com-b12-the-controller-core-remote).**
        [Done (2026-12-25)](../changelog/communication.md#dec-25-2026).
  - [x] **[COM-B1.3 Connect, restarts and foreign peers](../communication/com-b1-rpmsg.md#com-b13-connect-restarts-and-foreign-peers).**
        [Done (2026-12-25)](../changelog/communication.md#dec-25-2026).
  - [x] **[COM-B1.4 Linux adapter](../communication/com-b1-rpmsg.md#com-b14-the-linux-half).**
        [Done (2026-12-25)](../changelog/communication.md#dec-25-2026).
  - ~~**COM-B1.5 Controller-core host.**~~
  - [x] **[COM-B1.6 Manifest and generated code](../communication/com-b1-rpmsg.md#com-b16-manifest-and-generated-code).**
        [Done (2026-12-26)](../changelog/communication.md#dec-26-2026).
  - [ ] **[COM-B1.7 Board runs](../communication/com-b1-rpmsg.md#com-b17-board-runs).**
        The [graded suites](../verification/index.md#rpmsg-board-runs) are available. Hardware evidence is pending.
  - [ ] **[COM-B1.8 Debug logging](../communication/com-b1-rpmsg.md#com-b18-debug-logging).**
        The [two backends](../../communication/index.md#debug-output) are implemented. Board congestion, reconnect and panic checks remain open on IPCC and MU. The MCU runtime owns logging and panic
        handling. The app runtime owns decoding and sessions. A slow or missing console must never
        block firmware or exhaust application IPC buffers.
- [ ] **`COM-B2` FFI: C interop and a Zenoh bridge.** `consortium-ffi` was a stub (removed in `CLN-B`) whose
      [design note](../stale/arch-ffi.md) describes Python and C++ worker pools, which is not AMP.
      It becomes two things: C headers for `IpcSafe` types and a C API over the transports,
      which is what `COM-B1`'s C peers need; and a Zenoh bridge that publishes channels off the
      board.
- [ ] **`COM-B3` Wired transports in the manifest.** `[[ipc.channel]]` describes shared memory
      only, so wired links are set up by hand. Add them to the manifest and generated
      `init()`, using the CAN filters and receive FIFO from `SUP-E1.5` and
      UART receive DMA and flow control from `SUP-E1.1`.
      Rename `consortium-ipc-fdcan` to `consortium-ipc-can` and `FdcanTransport` and its
      halves to `CanTransport`, `CanTransportTx` and `CanTransportRx`. Use the common CAN
      name in the manifest and generated code for both classic CAN and CAN FD. Keep
      peripheral names such as FDCAN and FlexCAN in the chip HALs.

## COM-C Prospective

- [ ] **`COM-C1` Zero-copy `-memory`.** A send that loans the slot (write in place, then
      commit) and a receive that borrows it until the guard drops, as `Receiver::recv`'s
      `Decoded<'_>` already borrows the scratch buffer. Depends on `COM-A1`: reading a peer's memory in place is only sound with
      validation, and the slot must stay the receiver's for the whole borrow.
      _Plan:_ [COM-C1](../communication/com-c1-zero-copy.md).
- [ ] **`COM-C2` Formal models of the IPC protocols.** TLA+ with TLC for the slot handshake,
      acknowledgement, `park_until`'s lost-wakeup ordering and peer restart, starting with the
      properties a functional-safety case would cite; Kani for the
      framing code (COBS, CRC, FDCAN segmentation never panic and round-trip); `loom` for the
      waker paths.
      _Plan:_ [COM-C2](../communication/com-c2-formal-models.md).
      [COM-C2.1](../communication/formal.md) covers the v2 handshake and slots.
      [COM-C2.2](../communication/formal.md#com-c22-waiting-and-acknowledgement)
      checks wait cancellation, IRQ service and acknowledgement.
      [COM-C2.3](../communication/formal.md#com-c23-aarch64-memory-ordering)
      checks AArch64 ordering.
      [COM-C2.4](../communication/formal.md#com-c24-wait-paths-with-loom)
      checks Rust wait paths with loom.
      [COM-C2.5](../communication/formal.md#com-c25-framing-and-slot-bounds)
      checks bounded framing and slot reads with Kani.
      [COM-C2.6](../communication/formal.md#com-c26-model-links-and-evidence)
      links actions to Rust functions and runs the formal workflow. The draft PR
      exercise and stability period are still pending.
      [COM-C2.7](../communication/formal.md#com-c27-production-handshake)
      checks production handshake decisions with Stateright. Review board costs
      before expanding to slots and acknowledgements.
- [ ] **`COM-C3` New protocols.** SPI is the natural next wired transport (target mode needs
      DMA). SDIO is rare between these cores. BLE and 802.15.4 are links to other devices and
      stay in IPC, which covers chip-to-chip links as well as core-to-core ones (an STM32MP257
      driving an STSPIN32G4 over UART or FDCAN); they become concrete with the i.MX 93W
      ([BRD-A5](boards.md#brd-a-hardware-evaluation)).
