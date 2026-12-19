# System Architecture

Consortium separates the system's **contracts** from its **mechanisms**. The manifest
and shared Rust types define what must agree across processors; generated code chooses
and initializes the mechanisms that satisfy those contracts on a particular chip.

## From description to running endpoints

```text
                         build time

  Consortium.toml ──> parse + validate ──> lowered system model
         +                                      |
  shared Rust types                             +── generated endpoint modules
         +                                      +── compile-time configuration
  endpoint crates                               +── DTS, UIO, Kconfig, boot files
                                                        |
                                                        v
                         run time

          Linux Channels + Peripherals <── typed IPC ──> firmware Channels + Peripherals
                     |                                            |
              UIO / remoteproc                              HAL / interrupts
```

Validation happens before compilation. A channel with an unavailable doorbell, an
out-of-range channel number, an overlapping memory region, or an invisible endpoint is
rejected at the system boundary rather than discovered during board bring-up.

## Layers

Consortium's crates sit in four layers above a shared contract kernel. The layers never
depend on one another; they meet only in generated code and the runtime crates.

| Part              | Crates                                                                                                             | Responsibility                                                                                                                           |
| ----------------- | ------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Contract kernel   | `consortium-core`, `consortium-hal`, `consortium-macros`                                                           | Regions, doorbells, transport traits, codecs, logging; peripheral singletons, interrupt bindings, bus and platform-management interfaces |
| Toolchain         | `consortium-data`, `consortium-cfg`, `consortium-builder`, `csti`                                                  | Schema, chip databases, validation, lowering, code generation, builds                                                                    |
| Support           | `consortium-pac-*`, `consortium-hal-imx9`, `consortium-hal-stm32mp2`, `consortium-pmi-scmi`, `consortium-pmi-cmse` | Chip-specific registers, drivers, interrupt controllers, platform-management backends                                                    |
| Communication     | `consortium-ipc-transport-*`, `consortium-dbg`                                                                     | Moving typed messages and debug logs between cores and chips                                                                             |
| Expansion         | `consortium-tee`, `consortium-hmi`, `consortium-hmi-webkit`, `consortium-hmi-pocket`                               | Application services: trusted execution and user interfaces                                                                              |
| Composition roots | generated `consortium.gen.rs`, `consortium-runtime-app`, `consortium-runtime-mcu`                                  | Wiring the layers together on Linux and on firmware                                                                                      |

A transport never names a chip: a UART or FDCAN link takes the chip HAL's driver
directly, because the interfaces it needs (`embedded-io-async`, the kernel's CAN frame
seam) are implemented by the chip HAL itself. The kernel crates and IPC transports are
`no_std` by default. Linux-only concerns such as UIO, remoteproc, and host-side debug
decoding stay in `consortium-runtime-app`; firmware keeps a small runtime surface
suitable for Embassy and bare-metal targets. The maintainers' description of the rules
is in the development notes' [Architecture](../../dev/architecture.md).

## The IPC composition model

Typed IPC is built from small independent pieces:

```text
Doorbell                      signal the peer; carries no payload
SendTransport / RecvTransport move bytes in one direction
Connect                       one-time peer readiness rendezvous
Split                         separate a full-duplex transport into its two halves
CodecFor<T>                   convert one message type to and from bytes
Protocol                      an endpoint's sent and received types and their codec
Sender / Receiver             typed, directed endpoints
Transceiver<P, Tr>            a Sender and a Receiver over a Protocol and a Split transport
```

For shared memory, the transport owns a `CIPC` descriptor and one slot per direction.
The primary publishes the descriptor; the secondary validates its version and layout,
then acknowledges it. Generated `init(config)` installs each unsplit transport; the
application later consumes one `c.NAME` token and calls `connect().await`, which completes
the handshake before splitting the transport into its Tx and Rx halves.

The UART transport uses the same byte-transport traits but needs no separate doorbell:
byte arrival is the notification. Its wire format is a COBS-delimited frame containing
a logical channel, payload, and little-endian CRC32. The FDCAN transport is likewise
doorbell-free: the controller already delimits and checksums frames, so it only segments
messages into CAN frames and reassembles them, filtering each direction by CAN identifier.

## Boundary safety

`#[derive(IpcSafe)]` rejects address-space-local values such as pointers, references,
function pointers, `usize`, and `isize`. Serialization requirements remain codec
specific: postcard messages derive serde traits, prost messages implement `Message`,
and rkyv messages use the archive traits generated for that family; rkyv archives are
validated on every decode, with or without `alloc`.

This check is structural, not a replacement for protocol design. Stable integer widths,
explicit units, bounded payloads, and versioning still belong in the shared message
crate.

## Ownership rules

Consortium makes ownership concrete at every layer:

- a manifest assigns each peripheral and IPC endpoint to a visible processor;
- a chip HAL's `init()` hands out each peripheral singleton once;
- generated `Peripherals` exposes only manifest-owned hardware singletons;
- generated `Channels` hands out each endpoint token once, while the endpoint state owns
  the unsplit transport and its scratch buffers; and
- channels own their fixed scratch buffers, so normal send and receive paths do not
  allocate.

Doorbell and HAL crates export wake functions but never install interrupt vectors
themselves. On firmware, `consortium-cfg` generates the doorbell and time-driver vectors
the manifest implies into `consortium.gen.rs`; vectors for peripherals the application
drives directly remain the application's to write.
