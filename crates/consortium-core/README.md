# consortium-core

The cross-core primitives every Consortium subsystem builds on: memory regions with
explicit cache semantics, the descriptor header every Consortium shared-memory
structure begins with, doorbells, the transport traits, and — above those — the
vocabulary every layer shares: codec families, the logging facade, and the typed
IPC channels.

`no_std`, no allocation, no wire protocol.

## Place in the architecture

**Contract kernel**, with `consortium-hal` and `consortium-macros`. This crate holds the
mechanisms every layer shares (regions, doorbells, transport traits, `wait`) and the
vocabulary they all speak (`codec`, `log`, `ipc`). It depends on no workspace crate but
`consortium-macros`, every layer depends on it, and it never names a protocol: CIPC,
SCMI and CDBG are built on its pieces by the layers that own them.

Two kinds of target-specific code live here by exception: the Type-A bell register
models (behind chip features, because the Linux runtime drives them over UIO without a
chip HAL) and `CachedRegion`'s cache maintenance (gated on the target architecture).

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.

## Scope

This crate answers three narrow questions that several subsystems need answered
the same way:

1. **How is this window mapped, and what does it cost to make a write visible to
   another core?** — the `Region` trait and its implementations.
2. **Whose structure is this, and what version?** — the `descriptor` header.
3. **How does one core wake another?** — the `Doorbell` trait with its `Chan` and
   `Side` vocabulary, the Type-A hardware bells in `bell` (IPCC, MU, HSEM), and the
   GPIO doorbell in `gpio`.

Protocol lives one level up, in the layer that owns it.
`consortium-ipc-transport-memory` owns the `CIPC` descriptor, channel table, and slot
protocol (region + doorbell); `consortium-pmi-scmi` the SCMI shared-memory channel
(region + doorbell); `consortium-dbg` `CDBG` and its log rings (region only). CIPC and
SCMI use the same mechanism and do not depend on each other.

Three modules sit beside those, because every layer above needs them and none may
depend on anything above core:

| Module  | Contents                                                                                  |
| ------- | ----------------------------------------------------------------------------------------- |
| `codec` | `Codec`/`CodecFor<T>` and the feature-gated `PostcardCodec`, `ProstCodec`, `RkyvCodec`    |
| `log`   | `trace!` … `error!`, forwarding to `defmt`, `tracing`, both, or neither                   |
| `ipc`   | `Sender`, `Receiver`, `Transceiver`, `IpcSafe`, and the doorbell and transport vocabulary |

`CodecFor<T>::Decoded<'buf>` is a type constructor, not `T`, so a zero-copy codec can
borrow the receive buffer; `ipc::Receiver::recv` returns `Decoded<'_>` as it is.
The log macros accept a format string with positional arguments or implicit captures;
arguments must be side-effect free, because a build with no backend never evaluates
them. `IpcSafe` rejects pointers, references, function pointers, `usize` and `isize`,
which differ between a 32-bit M-core and a 64-bit A-core.

## Regions and coherency

On a heterogeneous SoC, cache behavior follows the mapping attributes, not the
kind of RAM backing the window. A non-cacheable mapping cannot retain dirty or
stale lines. A cacheable mapping needs the writer to clean dirty lines and the
reader to clean-invalidate stale lines. Getting this wrong silently produces stale
or lost data.

`Region` makes the difference explicit rather than assumed:

| Type             | Mapping       | `flush` / `invalidate`        | `is_coherent` |
| ---------------- | ------------- | ----------------------------- | ------------- |
| `UncachedRegion` | non-cacheable | no-ops                        | `true`        |
| `CachedRegion`   | cacheable     | AArch64 / ARMv7-M maintenance | `false`       |

Transports are generic over the region, so `is_coherent` and the no-op cache
methods resolve at monomorphization: an uncached link compiles to code with no
cache maintenance in it at all, rather than branching per operation at runtime.

### Adaptations and limitations

- **AArch64** uses `dc cvac` for `flush` and EL0-legal `dc civac` for
  `invalidate`, sweeping each 64-byte line and ending with `dsb sy`. Plain `dc
  ivac` is EL1-only and would trap from an AP userspace mapping.
- **ARMv7-M** uses the Cortex-M `SCB` clean and clean-invalidate-by-address
  helpers, which derive the Cortex-M7 line size from `CTR.DminLine`.
- **ARMv8-M is intentionally a no-op.** Although the API compiles there,
  `CTR.DminLine` is architecturally meaningless on cacheless Cortex-M33/M23
  parts. No supported Cortex-M33 has a data cache. Host, RISC-V, and ARM Linux
  builds are also no-ops.
- **The 64-byte line size is a constant,** correct for the Cortex-A35/A55 parts in
  the supported families, not queried from `CTR_EL0`.
- **Cache maintenance is whole-region.** There is no partial flush; a transport
  that wants finer granularity has to construct narrower regions.

## Safety model

Every region constructor is `unsafe` and takes a raw pointer and a length. This is
the one place the obligation is stated:

> The caller guarantees the window is valid for reads and writes for `len` bytes
> for as long as the region lives, and that no conflicting Rust alias to it exists.

In exchange, `UncachedRegion` and `CachedRegion` are `Send + Sync` — two processors
genuinely do touch these bytes, so there is no single-owner story to tell — and
everything built on top of them can be safe.

In practice the pointer comes from a `mmap` of `/dev/uioN` on Linux or from a
linker-placed symbol on firmware, and `consortium-cfg` has already validated the
window's bounds, overlap, and either MPU or cache-line alignment against
`Consortium.toml`.

## Descriptor header

Two cores agree on a memory window but not on when either of them boots. A
secondary that maps its window and finds arbitrary bytes must distinguish several
situations that all look like "not what I expected": the primary has not published
yet; this is a `CDBG` ring where a `CIPC` transport was expected (a plausible
outcome of a wrong base address); this is the right structure but a version this
build cannot parse; this is not Consortium memory at all.

`DescriptorHeader` makes that cheap — a 4-byte `DescriptorMagic` plus a version
byte at a fixed offset, readable before anything else about the layout is assumed.
`DescriptorMagic::check` returns `BadMagic` for a recognized-but-wrong structure
and `UnknownMagic` for unrecognized bytes, so a bring-up failure points at the
actual mistake.

| Magic  | Structure                        | Owner                             |
| ------ | -------------------------------- | --------------------------------- |
| `CIPC` | descriptor, channel table, slots | `consortium-ipc-transport-memory` |
| `CDBG` | defmt log ring descriptor        | `consortium-dbg`                  |

The header is `#[repr(C, packed)]` and the magic is stored big-endian so the bytes
read as ASCII in a memory dump (`43 49 50 43` = `CIPC`). Field access goes through
`from_raw_ptr` / `write_to_raw_ptr` because a packed struct's fields cannot be
borrowed.

## Example

```rust,ignore
use consortium_core::{CachedRegion, Region};

// SAFETY: `base` is a 64 KiB controller-side window mapped cacheably, aligned
// to cache lines, and nothing else aliases it for the lifetime of this region.
let region = unsafe { CachedRegion::new(base, 64 * 1024) };

// Writer side: publish, then make the bytes visible to the peer.
write_payload(&region);
region.flush();

// Reader side: drop stale lines before reading what the peer published.
region.invalidate();
read_payload(&region);
```

## Doorbells

`Doorbell` is the signaling primitive: a synchronous `ring` and an async `wait`, each
on a `Chan`. `Side` names which window or bank of a block this core drives, which is
not necessarily the role the transport above it plays. No doorbell installs
`#[interrupt]` handlers.

### Type-A doorbells (`bell`)

IPCC, MU, and HSEM differ in which registers they poke, not in how a wait must be
driven, and that protocol is easy to get subtly wrong. `bell` writes it once:

```text
BellA<H>      Doorbell impl: fence + ring, raw-status pending, LineWait
LineWait<H>   the one wait future, with its Drop-time disarm
service       ISR core: read asserted lines, mask them, then wake
H: BellHw     per block: ring, raw status, ack, arm/disarm, waker table
```

A block implements only the `unsafe trait BellHw` register model — its channel count,
the id-to-line mapping, and the register operations. Bounds
checks, channel validation (`Chan::new::<IpccDoorbell<S, N>>(id)`), fences, critical
sections, and waker registration belong to the
generic. The blocks are `bell::ipcc` (`IpccDoorbell<S, N> = BellA<Ipcc<S, N>>`),
`bell::mu` (`MuDoorbell<S, N> = BellA<Mu<S, N>>`, GI and RF lines), and the frozen
`bell::hsem` (`HsemDoorbell<S, 1> = BellA<Hsem<S, 1>>`, prefer IPCC). Firmware vectors
forward to `bell::service_interrupt::<H>()` with the block's register model,
which `consortium-cfg` generates; on Linux, bind `BellA::service_interrupt` with
`UioDevice::bind_service`.

Firmware selects the chip on its HAL and constructs doorbells from peripheral
singletons through `consortium_hal_imx9::bell::mu` or
`consortium_hal_stm32mp2::bell::{ipcc, hsem}`. Linux selects the chip on core
and passes the UIO mapping to `BellA::new_mapped`.

## Features

| Feature                                    | Effect                                                                                                             |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| `std`                                      | `MaybeSend` requires `Send`; bells take the `std` interrupt path; implies `log-tracing`.                           |
| `defmt`                                    | Derive `defmt::Format` on descriptor, bell, and GPIO errors; require it of `Doorbell::Error`; implies `log-defmt`. |
| `log-defmt` / `log-tracing`                | The `log` backends alone, without `defmt`'s derives or `std`'s paths.                                              |
| `postcard` / `prost` / `rkyv`              | The `codec` families. None is on by default.                                                                       |
| `alloc`                                    | Heap-backed codec paths: rkyv validates archives instead of trusting them.                                         |
| `bell`                                     | The generic Type-A bell protocol. Implied by every chip feature; off by default (no CAS needed).                   |
| `gpio`                                     | The single-channel GPIO doorbell, generic over any `embedded-hal` output pin.                                      |
| `mimx93` / `mimx95` / `mimx952`            | The i.MX 9 MU bell (`bell::mu`). Mutually exclusive.                                                               |
| `stm32mp21x` / `stm32mp23x` / `stm32mp25x` | The STM32MP2 IPCC bell (`bell::ipcc`), plus HSEM (`bell::hsem`) on MP23/MP25.                                      |

## License

Apache-2.0. See [LICENSE](../../LICENSE).
