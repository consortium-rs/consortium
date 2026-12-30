# COM-C1 Zero-copy `-memory`: Implementation Plan

_Written 2026-12-19, before implementation, against `518f423e`. Item COM-C1 continues as COM-E5 in the
[roadmap](../roadmap/communication.md#com-e-advanced-ipc), under the [advanced IPC plan](com-e-advanced-ipc.md). Depends on `COM-A1`, which is done:
every rkyv decode is validated._

A message over `-memory` is copied twice on top of its encoding: from the sender's scratch
buffer into the slot, and from the slot into the receiver's scratch buffer. This plan lets a
sender write into the slot directly, and a receiver read it there.

When COM-C1 is done:

- a sender can borrow the free slot, fill it, and commit it. Dropping the borrow instead
  sends nothing;
- a receiver can read a validated rkyv value, or raw bytes, in the slot. The slot is
  released when the guard drops;
- `send` and `recv` work as before, and are still the default;
- measurements on two controller cores show where the in-place form is faster.

**It is for controller cores first.** On Linux our windows are mapped as Device memory, where
ordinary Rust code may not read a structure in place. See
[Linux](#linux-stays-on-the-copying-path).

## Where things stand

Checked in `consortium-ipc-memory` and `consortium-core`.

**The copies.** With `RkyvCodec` there are more than two, because encoding first builds the
archive in a buffer of its own:

| Step                           | Copies today                            | In place           |
| ------------------------------ | --------------------------------------- | ------------------ |
| `Sender::send`, rkyv           | value → archive buffer → scratch → slot | value → slot       |
| `Sender::send`, postcard/prost | value → scratch → slot                  | value → slot       |
| `Receiver::recv`, rkyv         | slot → scratch, then borrowed           | borrowed from slot |
| `Receiver::recv`, the others   | slot → scratch → owned value            | slot → owned value |

**Depth is one.** Each direction has one slot. While a receiver holds it, the peer's next
send reports `WouldBlock`.

**What in-place access needs and does not have:**

1. **Alignment.** Slots start on a 64-byte boundary, but the payload starts 12 bytes in, so it
   is aligned to 4. An archive holding a `u64` needs 8. Today's generated scratch buffers are
   plain `[u8; mtu]` statics with no stated alignment either, so decoding such an archive
   depends on where the linker puts them. rkyv's validation should refuse a misaligned one,
   which makes it a failed receive, not undefined behaviour.
2. **Ordering.** `slot::write` copies the payload with an ordinary copy, then stores `len`,
   `crc32` and `flags` with volatile stores. No fence separates them. The only one is in the
   doorbell ring, after `flags`. `try_read` has the mirror-image gap after it loads `flags`.
   Neither the compiler nor Normal memory on Arm has to keep that order. A receiver that
   happens to scan at that moment can see `FLAG_VALID` before the payload. The CRC then
   fails and the message is lost. This comes from reading the code and has not been seen on
   a board. With in-place reads the CRC is no longer a full backstop, because the value is
   read after it is checked.
3. **A payload that stays put.** The primary's `Connect` clears only slot headers, and no new
   message can be written before both ends have connected again. But the Linux application
   zeroes the whole window when it opens it (`UioRegion::zeroed`). If it restarts while a
   controller core holds a borrowed value, that value changes under a live reference.
4. **Safe copies on Linux.** The application's window is Device-nGnRnE memory, where
   unaligned and some bulk accesses raise `SIGBUS`. `mmap_zeroed` and the debug ring avoid bulk
   operations for that reason. `slot::write` and `try_read` use `copy_nonoverlapping` at an
   address that is only 4-byte aligned. Board runs so far sent messages of a few bytes and
   passed. Longer ones have not been tried.

Points 1, 2 and 4 affect today's code. COM-C1.1 fixes them whether or not the rest goes
ahead.

## Decisions

Proposed here.

1. **Measure before building the API.** Shared windows are usually uncached on a controller
   core. Writing a message there byte by byte, or reading each field from there, can cost more
   than one block copy to cached memory. COM-C1.2 is a gate.
2. **In-place access is an extra, not a replacement.** It adds methods beside `send` and
   `recv`. A long-held slot blocks the peer, so it should be a deliberate choice.
3. **A slot release is the guard's `Drop`.** `mem::forget` on a guard then leaks the slot and
   stalls that direction, which is safe. It never gives the slot back early.
4. **Views are for formats that are read in place.** That is rkyv and raw bytes. Postcard and
   prost build owned values, so they gain only the skipped copy.
5. **One layout change.** The payload moves to offset 64 and the CIPC version becomes 3.
   Offset 16 would be enough for alignment. At 64, the header that the receiver writes and
   the payload that the sender writes are never on one cache line.
6. **The CRC stays.** It covers both paths. Making it optional is a separate question, and
   only worth asking if COM-C1.2 shows that it dominates.

## COM-C1.1 Make the slot ready

_Files:_ `slot.rs`, `descriptor.rs`, `endpoint.rs` in the transport; `uio.rs` in
`consortium-runtime-app`.

- **Order.** A release fence before the store that sets `FLAG_VALID`, and before the one that
  sets `FLAG_CONSUMED`. An acquire fence after a load that finds either. These are `dmb`
  instructions on Arm. `COM-C2` models this step.
- **Layout.** `SLOT_HEADER` stays the size of the three fields. A new `PAYLOAD_OFFSET` of 64
  replaces it in slot sizes, `required_region_len` and the manifest's window check. `VERSION`
  becomes 3, and a mismatched pair already fails at `Connect`.
- **Scratch buffers** are generated with `#[repr(align(16))]`.
- **Copies.** Replace `copy_nonoverlapping` with a copy that uses only naturally aligned
  volatile loads and stores on the shared side, as words with a byte tail. With an aligned
  payload that is also the fast case.
- **Opening a window on Linux** clears the descriptor's magic word instead of the whole
  window. `Connect` already clears the slot headers and tells old sessions from new ones.
  Debug rings keep their present behaviour.

_Evidence:_ layout tests for the new offsets. An rkyv message with a `u64` and one with a
`u128` round-trip on every host test path, from deliberately offset scratch buffers for the
failing case. A copy test runs over every length from 0 to 130 and every source alignment
against a checker that rejects an unaligned shared access. A restart test holds a slot's bytes
while the peer restarts and checks they do not change. On a board, messages of every length up
to the MTU echo unchanged from a Linux application.

## COM-C1.2 Measure, then decide

A benchmark firmware with the cycle counter, on the STM32MP25 CM33 and the i.MX 95 CM7,
the latter with an uncached and a cached window. For 16, 64, 256, 1,024 and 4,096 bytes, and
for rkyv, postcard and raw bytes, record cycles for:

- encode, copy in, CRC, and release, each on its own;
- the receive side: CRC, copy out, validation, and reading every field once;
- the same work with the value built and read in the slot, through a prototype that need not
  be safe or pretty.

Go on to COM-C1.3 if, at 256 bytes or more, the in-place form is clearly faster on at least one
core for rkyv or raw bytes, or if the scratch RAM it frees matters to a real user. Otherwise
record the numbers, keep COM-C1.1, and close the item.

_Evidence:_ the table of results, in the engineering log, with compiler version and
optimization level. If the item is closed here, the roadmap says so.

## COM-C1.3 Loans and borrows in the transport

_Files:_ `transport/loan.rs` in `consortium-core`; `transport.rs` in the memory transport.

Two optional traits beside `TrySendTransport` and `TryRecvTransport`. UART, FDCAN and RPMsg
on Linux do not implement them.

```rust
pub trait LoanTransport: TransportError {
    type Loan<'a>: SlotLoan<Error = Self::Error> where Self: 'a;
    /// Borrow the free slot, or `WouldBlock` while the peer has not read it.
    fn try_loan(&mut self) -> Result<Self::Loan<'_>, TryError<Self::Error>>;
}

pub trait BorrowTransport: TransportError {
    type Frame<'a>: Deref<Target = [u8]> where Self: 'a;
    /// Borrow the next message where it is. Dropping the frame releases the slot.
    fn try_borrow(&mut self) -> Result<Self::Frame<'_>, TryError<Self::Error>>;
}
```

- **`SlotLoan`** gives `&mut [MaybeUninit<u8>]` of the slot's capacity, and
  `unsafe fn commit(self, len)`, whose caller promises that `len` bytes were written. The
  typed layer calls it, so users do not. Commit computes the CRC, checks for a peer restart
  again, sets `FLAG_VALID` and rings. Drop does nothing, because the header still says the
  slot is free.
- **`Frame`** is created only after the CRC check passes. Drop sets `FLAG_CONSUMED`, flushes,
  and rings the acknowledgement line if the message asked for it. So `send_acked` now
  resolves when the receiver has finished with the value, which its documentation must say.
- **A failed ring in `Drop`** cannot be returned. It is logged, and the next call on the
  transport returns it.
- Both guards borrow the half mutably. The type system then rules out a second loan, a
  `recv` during a borrow, and a reconnect while any guard is alive.
- The async forms use `wait::park_until`, as `send_acked` and `recv` do now. Waiting for a free
  slot needs an acknowledgement line, so an async `loan` exists only where those are wired.
- **Cached windows.** The transport cleans and invalidates the whole window on each scan, not
  only a slot. That is correct during a loan, because an unfinished payload written back early
  is not marked valid. It is slow for large windows, so add ranged `flush` and
  `invalidate` to `Region` if COM-C1.2 shows a cost.

**Why a shared reference is sound.** Between `FLAG_VALID` and `FLAG_CONSUMED` no one writes
the payload, on either core, including through a restart (COM-C1.1). That rests on the peer
following the protocol, which `SharedMemoryTransport::new` already requires of its caller in
its safety contract. A peer that breaks it can corrupt memory, as it can today.

_Evidence:_ host tests for commit, drop without commit, a leaked guard, a corrupt message, a
restart during a loan and during a borrow, and an acknowledged send resolving only after the
guard drops. Trybuild tests for each misuse the borrow checker should reject. The
protocol tests also run under Miri with the two ends on separate threads, as far as volatile
access allows.

## COM-C1.4 The typed API

```rust
// Send: encode straight into the slot.
tx.send_in_place(&reading).await?;

// Send: raw bytes, for data that has no separate source value.
let mut loan = tx.loan().await?;
adc.read_into(loan.as_mut_slice()).await?;
loan.commit()?;

// Receive: the archived value, where it is.
let frame = rx.recv_ref().await?;
control.update(frame.set_point_mdc.into());
// The slot is released here, when `frame` drops.
```

- `send_in_place` works for every codec. `CodecFor::encode` already takes a `&mut [u8]`, so it
  gets the slot after the capacity is zeroed or, once measured, through a `MaybeUninit`
  variant. `RkyvCodec` needs a serializer that writes into the destination, in place of its
  own buffer.
- `loan` exists when `T` is a byte array. The slice it hands out is initialized.
- `recv_ref` needs a new trait, `ViewCodec<T>`, with `type View: ?Sized` and
  `fn view(&[u8]) -> Result<&Self::View, _>`. `RkyvCodec` implements it with the validating
  `access`.
- The guard gives out `&View` through `Deref` only. It must not expose the existing
  `Decoded<'a>`: for rkyv that is a `&'a T::Archived`, which is `Copy`, so a user could keep a
  copy that outlives the guard. A trybuild test covers exactly this.
- A message that fails validation releases its slot and returns the codec error, as `recv`
  does.
- `Receiver` still needs its scratch buffer for `recv`. An endpoint that only uses the
  in-place form could do without one. Leave that for a user who needs the RAM.

_Evidence:_ both ends in every combination of copying and in-place calls, for each codec.
Doc examples compile. Generated endpoints need no new manifest key, and their snapshots change
only by the layout.

## Linux stays on the copying path

UIO maps physical windows with `pgprot_noncached`, which on arm64 is Device-nGnRnE. An rkyv
view would be read with whatever instructions the compiler picks, and some of them fault
there. So `UioRegion` does not support the in-place traits, and using them on it is a compile
error.

This costs little in mixed links, because each end chooses for itself: a controller core can
read in place what Linux sent by copying.

Lifting the limit needs Normal non-cacheable memory in user space. UIO offers that only for
windows a kernel driver allocates, so it means a kernel change or another mapping interface.
It is out of scope here.

## COM-C1.5 Board runs

On the same two boards: an echo with the controller core in place in both directions at each
size, ten minutes of load with sequence numbers, and an application restart every few seconds
while the firmware holds a frame. The benchmark of COM-C1.2 is repeated with the real API.

## Order and size

| Item       | Needs        | Size   |
| ---------- | ------------ | ------ |
| `COM-C1.1` | —            | Medium |
| `COM-C1.2` | C1.1         | Medium |
| `COM-C1.3` | C1.2 says go | Medium |
| `COM-C1.4` | C1.3         | Medium |
| `COM-C1.5` | C1.4         | Small  |

`COM-C1.1` can be done on its own at any time, and should not wait for the rest. If the model
in [COM-C2](com-c2-formal-models.md) exists by then, change the two together.

## Risks

- **It may not pay off.** Small messages are the common case, and for them the copy is
  cheap. That is what the gate is for.
- **Holding a slot stalls the peer.** A user who keeps a frame across a slow `await` halts
  that direction. The documentation shows the pattern to avoid, and the trace log records a
  frame held when the peer next rings.
- **More unsafe code in the core path.** It is confined to the two guard types, and both have
  the same invariant, stated once.

## Open questions

- Should a channel have more than one slot per direction? Holding a frame would then not
  stop the peer. The [advanced IPC plan](com-e-advanced-ipc.md#e4-batching) proposes this as COM-E4.2.
- Are there users with messages of 1 KiB or more between these cores today? They decide how
  much COM-C1.3 onwards is worth.
