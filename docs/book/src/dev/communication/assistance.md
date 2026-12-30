# Communication assistance

Start with the affected `consortium-ipc-*` crate or `consortium-dbg-memory`.
Read [kernel assistance](https://github.com/consortium-rs/consortium/blob/main/AGENTS.md#contract-kernel) for transport bounds, codec
lifetimes and waits. Keep drivers in [Support](../support/assistance.md).
The [communication notes](index.md) also include planned protocols.

## Shared memory

- Change `facts.rs`, `descriptor.rs` and `slot.rs` together when layout changes.
  Check the toolchain's window sizing. Keep slot starts and strides 64-byte
  aligned so opposite directions never share a maintained cache line.
- Resolve descriptor directions from the protocol role. An MU's register window
  comes from the chip database. Test swapped manifest roles without swapping windows.
- Keep `send` fire-and-forget. Negotiate `FLAG_CHAN_ACK_CAPABLE` at connect and
  set `FLAG_ACK_REQUESTED` only on messages sent with `send_acked`. Give each
  acknowledgement waiter its own line. Wake it on CRC rejection too.
- Test cancellation after publication, a plain send occupying the slot, and
  mismatched capabilities. Both peers must drain receives for acknowledgements
  to progress. Check the registration race in `tests/async_tokio/recv.rs`.

Check the observable result at each acknowledgement boundary in
`consortium-ipc-memory`:

| Condition                                                   | Expected behavior                                                                       |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| Peers disagree on acknowledgement support                   | Connection fails with `DescriptorError::AckMismatch`.                                   |
| A plain send still occupies the slot                        | `send_acked` returns `Error::NoChannel`. Slot release produces no acknowledgement edge. |
| The receiver consumes a requested frame but rejects its CRC | Wake the sender and report `Error::PeerIntegrityError`.                                 |
| The sender cancels after publishing                         | The frame remains available. Only confirmation is lost.                                 |

## Wired transports

For `[[ipc.wired]]` changes, run `consortium-cfg`'s `wired` and `ir` tests and
check both `ipc-wired/Consortium.toml` manifests through `csti check`.
Keep DMA memory in the platform access plans and out of Linux UIO.
See [the manifest guide](../../content/guide/manifest.md#wired-endpoints).

For both transports test staggered startup, a lost initial hello and control frames
arriving during data reception. A frame can exceed the FIFO, so preserve async
backpressure instead of promising an atomic nonblocking transfer.

- **UART**. Keep COBS framing, channel byte, little-endian CRC32 and delimiter
  consistent with `rx_buf_len` and `tx_buf_len`. Check resynchronization after
  corruption. Keep Tokio and embedded blankets in `io.rs` mutually exclusive.
  `tests/loopback_embedded.rs` checks the HAL halves.
- **CAN**. Use `consortium_hal::bus::can` for both feature sets. Reject equal
  TX and RX identifiers and retain software filtering with hardware filters.
  Test classic and FD frames, DLC padding, six-bit sequence wrap, missing
  continuations and recovery on the next Single or First. The explicit length
  excludes padding. `tests/chip_halves.rs` checks driver compatibility.

## Debug ring

**Keep CDBG on coherent mappings.** In `consortium-dbg-memory/src/ring.rs`, reject
non-coherent regions with `RingError::NonCoherentRegion`. Both ends write
fields on the same cache line. A cache clean can overwrite the peer's updates.
Supporting independent cache maintenance would require a layout change.

- Never log inside `RingWriter::try_send`. The logger calls it for every frame.
  A full ring latches `Overflow` and returns `WouldBlock`. A frame that could
  never fit returns `FrameTooLarge`.
- Recheck capacity and the read cursor against the mapping on every attempt.
  Leave an oversized frame unread on `BufferTooSmall`. Limit each drain to
  its initial write cursor so a busy producer cannot monopolize the reader.

Preserve descriptor discipline when changing debug transport behavior. Host-side tests
cover descriptor initialization, ring read/write behavior, decoding fixtures, and
overflow/error flags; `tests/ring.rs` covers the transport view.

Before the logger starts, the i.MX 93 secure stage reports through the ring's header.
`consortium_dbg_memory::breadcrumb` decodes that marker and any saved fault, and `HostRing`
returns it as `HostError::SecureStage`. Its layout is written by `consortium-pmi-cmse`'s
`reset.rs`; keep the two in step, and write nothing else there before the logger.

The optional panic handler emits an error packet, latches panic status in the debug
descriptor, then waits with the target architecture's WFI instruction.

## RPMsg debug logging

The MCU runtime owns the encoder, panic hook and global logger. Keep
`consortium-dbg-rpmsg` producers allocation-free and bounded. The drain
attempts one queued frame per poll. Check reservation and waiter priority
in `consortium-ipc-rpmsg/tests/remote.rs` when changing TX. Reset the
decoder on reconnect and use the ELF for the selected core. See the
[protocol and verification requirements](../stale/com-b1-rpmsg.md#com-b18-debug-logging).

## Validation

- Run [`just formal-drift`](formal.md#com-c26-model-links-and-evidence) after
  changing a mapped TLA+ action or Rust function. Review semantics even if
  the function keeps its name.
- For handshake changes run [`just formal-stateright`](formal.md#com-c27-production-handshake)
  and `just formal-memory`. Keep the production transitions allocation-free
  and TLC independent of the Rust checker.
- For changes to `park_until`, Type-A interrupt service or slot acknowledgements,
  review [the wait model](formal.md#com-c22-waiting-and-acknowledgement) and run
  `just formal-wait` on the host. Keep the IRQ status read and mask under one
  lock. Use `notify_peer` for acknowledgements that recheck slot state.
- Run [`just formal-loom`](formal.md#com-c24-wait-paths-with-loom) for
  changes to wait registration, cancellation, Type-A masking or GPIO signals.
- Run `just test communication host` for transports and debug logging.
- Use `cargo test -p consortium-ipc-memory --no-default-features --test async_atomic_waker_test`
  for the no-std-shaped shared-memory future path.
- For UART framing, CAN segmentation or shared slot read changes, run
  [`just formal-kani`](formal.md#com-c25-framing-and-slot-bounds) after `just setup-kani`.
  Keep the CRC and COBS boundary tests in the ordinary host suite.
- UART protocol changes should run `cargo test -p consortium-ipc-uart`,
  `cargo test -p consortium-ipc-uart --no-default-features`, and
  `cargo test -p consortium-ipc-uart --features unix` for pseudo-terminal
  integration (Linux only; the `pty_e2e` test is compiled out elsewhere).
- CAN protocol changes should run `cargo test -p consortium-ipc-can` and
  the same with `--no-default-features`. Both must pass: the second is what proves the
  one-impl-family claim, since it runs the identical `loopback` test as `no_std`.
