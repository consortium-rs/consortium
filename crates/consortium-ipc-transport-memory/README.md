# consortium-ipc-transport-memory

Shared-memory transport for Consortium IPC: the `CIPC` descriptor, its channel
table, the slot protocol, and `SharedMemoryTransport`.

This is the primary Consortium link — the one an A-core and an M-core on the same
SoC use. It implements [`consortium-core`](../consortium-core)'s `SendTransport`,
`RecvTransport`, and `Connect` over a window of memory both cores can address,
using a `Doorbell` for wakeups because shared memory on its own cannot notify
anybody.

The pieces it does **not** own:

| Concern                                        | Crate             |
| ---------------------------------------------- | ----------------- |
| Trait stack, typed channels (`ipc`)            | `consortium-core` |
| `Region`, cache semantics, header magic        | `consortium-core` |
| Doorbells: Type-A bells (IPCC, MU, HSEM), GPIO | `consortium-core` |
| Window addresses, validation, bring-up code    | `consortium-cfg`  |

## Place in the architecture

**Communication.** The CIPC protocol on the kernel's region-plus-doorbell mechanism. It
depends only on `consortium-core` and names no chip: the doorbell and region types are
parameters, chosen by generated code. Its `facts` module (the window geometry, pure
`const fn`s) is the one part `consortium-cfg` depends on; generated code also names its
API (`impl_channel!`, `install`, `ConnectError`), which makes those names part of the
toolchain's contract.

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.

## Layout

One window holds everything. A fixed-size descriptor at offset 0 describes a
channel table; each entry points at a slot elsewhere in the same window.

```text
0x00  ┌────────────────────────────────┐
      │ header: "CIPC", version        │  from consortium-core
      │ num_channels, updated ids      │
      │ tx/rx_transfer_size            │
      │ state (DescState)              │
0x20  ├────────────────────────────────┤
      │ channel table: N × 12 bytes    │  offset, size, direction
      ├────────────────────────────────┤
      │ sessions and fingerprints      │
      ├────────────────────────────────┤
      │ slot 0  [len|flags|crc32|data] │  ← one direction, aligned
      │ padding to cache-line boundary │
      │ slot 1  [len|flags|crc32|data] │  ← the other, aligned
      └────────────────────────────────┘
```

Channel directions in the table are **absolute** — `PrimaryToSecondary` and
`SecondaryToPrimary` — and each side resolves them to TX or RX through its own
`Side` type parameter. One descriptor therefore describes the link identically from
both ends, and neither end needs a runtime branch on "am I the primary". In this
workspace `Primary` is the Linux/A-core convention and `Secondary` the firmware
convention.

## Protocol

### Bring-up is `Connect`, once per `Side`

CIPC v2 keeps the first slot at 0x100. The primary clears stale slots,
publishes its session and schema, and waits for the secondary to echo the
session. The secondary validates the layout and echoes its own schema with
the acknowledgement. The primary confirms the secondary session. Each
wait checks shared state so an old doorbell edge cannot complete a new run.

Generated endpoints set `DescriptorLayout::with_fingerprint` from the
ordered message schemas, codec format and MTU. Raw byte links default to
zero. A different schema returns `DescriptorError::SchemaMismatch`.

After `Error::PeerRestarted`, reunite the halves with
`SharedMemoryTransport::unsplit` and reconnect before sending again.
`Transceiver::reconnect` handles this for a generated endpoint, reusing
the original scratch buffers.

### Steady state is the slot protocol

```text
send: pick a consumed TX slot → write payload → len → crc32 → FLAG_VALID
      → region.flush()  → doorbell.ring()

recv: doorbell.wait()   → region.invalidate()
      → check FLAG_VALID → read len → copy payload → verify crc32
      → FLAG_CONSUMED
```

Two things carry the correctness of this:

- **`FLAG_VALID` is written last and read first.** A peer sees either a complete
  frame or no frame, never a half-written one — with no lock and no atomic beyond
  the flag word itself.
- **`flush` precedes every `ring`, `invalidate` follows every wake.** That is what
  makes a `CachedRegion` link work at all; on an `UncachedRegion` both compile away
  through monomorphization, so a coherent link pays nothing for the discipline.
- **Every slot starts on a 64-byte boundary and occupies a cache-line-rounded
  stride.** Opposite directions never share a maintained line, so cleaning the
  CM7-owned slot cannot write stale bytes over the AP-owned slot.

A CRC32 over the payload catches what ordering cannot: a truncated DMA, a
misconfigured MPU window, a peer writing with the wrong cache attributes. A
mismatch sets `FLAG_INTEGRITY_ERROR` in the slot and reports no message rather
than handing up corrupt bytes.

## Usage

```rust,ignore
use consortium_core::ipc::{Connect, Secondary};
use consortium_ipc_transport_memory::{DescriptorLayout, SharedMemoryTransport};

// SAFETY: `base` covers the descriptor, channel table, and slots, and nothing
// else aliases the window.
let mut transport = unsafe {
    SharedMemoryTransport::<Secondary, _, _>::new(ch_tx, ch_rx, doorbell, region, base)
};

// Same call on both sides; Side selects the protocol role.
transport.connect(DescriptorLayout::new(2, 256)).await?;

let (tx, rx) = transport.split();
```

`split()` yields `SharedMemoryTransportTx` and `SharedMemoryTransportRx`, each
carrying one channel id and a clone of the doorbell and region handles, so a `Tx`
and an `Rx` `Channel` can be driven concurrently over one window. Split **after**
`connect` — the handshake is a property of the whole link.

In practice generated code does all of this: `csti build` emits an `init()` that
constructs the transport, connects it, splits it, and hands back connected
transceivers at `context.ipc_shm.<name>`.

## Considerations and limitations

- **Depth is one frame per direction.** A slot holds a single message, so a sender
  whose peer has not yet set `FLAG_CONSUMED` gets `Error::NoChannel` rather than
  queueing. Backpressure is the caller's to handle — this is a deliberate choice
  for a transport that must work with a fixed, statically described window.
- **At most `CHANNEL_NUM_MAX` (16) channels** per descriptor.
- **`new` is `unsafe`.** The caller guarantees the window covers the descriptor,
  channel table, and every slot, and that nothing else aliases it. On Linux the
  pointer comes from a `mmap` of `/dev/uioN`; on firmware from a linker-placed
  symbol. `consortium-cfg` validates bounds, overlap, and MPU alignment against
  `Consortium.toml` before generating either.
- **Not a security boundary.** CRC32 detects accident, not tampering. A malicious
  peer sharing the window is outside the threat model; use the TEE for that.
- **`connect` has no timeout**, per the `Connect` contract. Wrap it in
  `tokio::time::timeout` or `embassy_time::with_timeout` for bounded bring-up.
- **`Send` impls are hand-written.** The transport holds a raw base pointer, so
  `Send` is `unsafe impl`'d conditionally on the doorbell and region being `Send`;
  no shared reference to the window is ever handed out through the safe API.

## Features

Defaults to `std`. Firmware builds want `default-features = false`.

| Feature | Effect                                             |
| ------- | -------------------------------------------------- |
| `std`   | `alloc`, Tokio support, UIO errors, `tracing` logs |
| `alloc` | capability marker for allocating callers           |
| `defmt` | route protocol tracing to `defmt`; derive `Format` |

The transport accepts any `Doorbell` and has no chip features. The chip is selected
elsewhere: on `consortium-core`, whose chip features enable its Type-A bell models
(Linux drives them over UIO), and on the chip HAL, whose `bell` constructors build a
doorbell from a firmware singleton.

## Testing

Tests run the real protocol against heap-backed regions and fake doorbells, so they
need no hardware.

```bash
cargo test -p consortium-ipc-transport-memory
cargo test -p consortium-ipc-transport-memory --no-default-features \
    --test async_atomic_waker_test    # no_std-shaped future path
cargo test -p consortium-ipc-transport-memory -F stm32mp25x --lib  # bell + IPCC
cargo test -p consortium-ipc-transport-memory -F mimx95 --lib      # bell + MU
just test ipc host
```

Coverage spans sync descriptor layout, Tokio futures, split halves, codec-backed
channels, Embassy-style polling, and an end-to-end primary/secondary exchange.
Prefer extending these before requiring hardware.

## License

Apache-2.0. See [LICENSE](../../LICENSE).
