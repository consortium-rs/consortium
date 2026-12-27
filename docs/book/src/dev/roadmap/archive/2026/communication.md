# Communication (`COM`)

> **2026 archive · 26 December.** Status and IDs below belong to the original plan.
> See the [2027 roadmap](../../index.md) for current priorities and the
> [board checklist](../../board-runs.md) for outstanding evidence.

## COM-A Horizon 1

- [x] **`COM-A1` Validated rkyv decode without `alloc`.** [Done (2026-12-18)](../../../changelog/communication.md#dec-18-2026).
      The low-level validator checks the archive before borrowing it.
- [x] **`COM-A2` Schema fingerprint at `Connect`.** [Done (2026-12-18)](../../../changelog/communication.md#dec-18-2026).
      Shared memory exchanges fingerprints in CIPC v2. UART and CAN
      exchange hello frames. Applications still own schema migration.
- [ ] **`COM-A3` Wired transports on hardware.** Use the generated `COM-B3`
      endpoints and [CLN-D1 hardware harness](simplify.md#cln-d1-separate-examples-and-hardware-tests).
  - [x] Add `ipc-uart`, `ipc-can` and, where supported, `ipc-can-fd` projects
        with shared peer logic, wiring instructions, timeouts and explicit
        pass/fail criteria. Keep HAL loopback stages E11 and E15 separate.
  - [x] Grade W1–W9 for handshake and schema mismatch, typed round trips,
        MTU boundaries, saturation, staggered startup, lost hello recovery,
        corruption handling, CAN filtering and reconnect. Record latency
        and throughput alongside the results.
  - [ ] Follow the [wired runbook](../../../verification/index.md#wired-ipc-com-a3).
        Run UART and classic CAN end to end on STM32MP25 and i.MX 93
        with a physical peer. Run CAN FD with a capable peer. Archive
        board, peer, manifest, firmware revision and logs for each run.
        Keep hardware verification open until the graded runs pass.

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
  - The [crate split](../../../communication/com-b1-rpmsg.md#decisions) retires `consortium-dbg`
    and adds `consortium-ipc-rpmsg`, `consortium-dbg-memory` and `consortium-dbg-rpmsg`.
  - [x] **[COM-B1.1 Wire format and rings](../../../communication/com-b1-rpmsg.md#com-b11-wire-format-and-rings).**
        [Done (2026-12-25)](../../../changelog/communication.md#dec-25-2026).
  - [x] **[COM-B1.2 Controller-core remote](../../../communication/com-b1-rpmsg.md#com-b12-the-controller-core-remote).**
        [Done (2026-12-25)](../../../changelog/communication.md#dec-25-2026).
  - [x] **[COM-B1.3 Connect, restarts and foreign peers](../../../communication/com-b1-rpmsg.md#com-b13-connect-restarts-and-foreign-peers).**
        [Done (2026-12-25)](../../../changelog/communication.md#dec-25-2026).
  - [x] **[COM-B1.4 Linux adapter](../../../communication/com-b1-rpmsg.md#com-b14-the-linux-half).**
        [Done (2026-12-25)](../../../changelog/communication.md#dec-25-2026).
  - ~~**COM-B1.5 Controller-core host.**~~
  - [x] **[COM-B1.6 Manifest and generated code](../../../communication/com-b1-rpmsg.md#com-b16-manifest-and-generated-code).**
        [Done (2026-12-26)](../../../changelog/communication.md#dec-26-2026).
  - [ ] **[COM-B1.7 Board runs](../../../communication/com-b1-rpmsg.md#com-b17-board-runs).**
        The [graded suites](../../../verification/index.md#rpmsg-board-runs) are available. Hardware evidence is pending.
  - [ ] **[COM-B1.8 Debug logging](../../../communication/com-b1-rpmsg.md#com-b18-debug-logging).**
        The [two backends](../../../../communication/index.md#debug-output) are implemented. Board congestion, reconnect and panic checks remain open on IPCC and MU. The MCU runtime owns logging and panic
        handling. The app runtime owns decoding and sessions. A slow or missing console must never
        block firmware or exhaust application IPC buffers.
- [ ] **`COM-B2` FFI: C interop and a Zenoh bridge.** `consortium-ffi` was a stub (removed in `CLN-B`) whose
      [design note](../../../stale/arch-ffi.md) describes Python and C++ worker pools, which is not AMP.
      It becomes two things: C headers for `IpcSafe` types and a C API over the transports,
      which is what `COM-B1`'s C peers need; and a Zenoh bridge that publishes channels off the
      board.
- [x] **`COM-B3` Wired transports in the manifest.** [Generated MCU endpoints](../../../../content/guide/manifest.md#wired-endpoints)
      support UART with optional receive DMA and RTS/CTS, classic CAN and CAN FD.
      See [verification](../../../changelog/communication.md#dec-26-2026). Board traffic
      remains under `COM-A3`.

## COM-C Prospective

- [ ] **`COM-C1` Zero-copy `-memory`.** A send that loans the slot (write in place, then
      commit) and a receive that borrows it until the guard drops, as `Receiver::recv`'s
      `Decoded<'_>` already borrows the scratch buffer. Depends on `COM-A1`: reading a peer's memory in place is only sound with
      validation, and the slot must stay the receiver's for the whole borrow.
      _Plan:_ [COM-C1](../../../communication/com-c1-zero-copy.md).
- [x] **`COM-C2` Formal models of the IPC protocols.** [PR #132](https://github.com/consortium-rs/consortium/pull/132)
      delivered COM-C2.1–7. [Verification evidence](../../../communication/formal.md#com-c26-model-links-and-evidence)
      covers TLC, herd7, loom, Kani, drift checks and Stateright. Keep CI advisory
      for its first stable month. Measure board costs before extending Stateright
      to slots and acknowledgements.
- [ ] **`COM-C3` New protocols.** SPI is the natural next wired transport (target mode needs
      DMA). SDIO is rare between these cores. BLE and 802.15.4 are links to other devices and
      stay in IPC, which covers chip-to-chip links as well as core-to-core ones (an STM32MP257
      driving an STSPIN32G4 over UART or CAN); they become concrete with the i.MX 93W
      ([BRD-A5](boards.md#brd-a-hardware-evaluation)).
