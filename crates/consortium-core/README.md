# consortium-core

Shared memory, signaling and typed IPC for Linux and firmware.

Use `ipc::Sender` and `ipc::Receiver` for typed messages. Give each half
a static scratch buffer sized for the transport MTU. A zero-copy decode can
borrow the receive buffer until the value is dropped.

## Choose features

- The default build uses `no_std` and enables no codec. Select `postcard`,
  `prost` or `rkyv`. Both rkyv paths validate the archive.
- `std` requires `Send` futures and enables tracing. `defmt` enables firmware
  logging. Keep log arguments free of side effects.
- Select a chip feature for IPCC, MU or HSEM register access, or `gpio` for
  external signaling.

## Shared memory

Use `UncachedRegion` for non-cacheable mappings. `CachedRegion` performs
cache maintenance on AArch64 and Cortex-M7. The caller must keep the entire
window valid without conflicting Rust aliases. Keep independently written
data on separate cache lines and select a transport that supports the mapping.

[API reference](https://docs.rs/consortium-core) · [Guide](https://book.csti.dev/content/reference/communication/index.html)

License: Apache-2.0
