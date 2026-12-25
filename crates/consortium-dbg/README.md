# consortium-dbg

Stream firmware `defmt` frames to a host through a shared-memory ring.

## Firmware

Disable default features and select `logger`. Generated startup initializes
the ring before logging. Earlier messages are dropped. The optional
`panic-handler` records a panic and parks the core. Select the matching
`arch-cortex-m` or `arch-riscv` feature and install only one panic handler.

## Host

Defaults include `host` and `logger`. Add `decode` and supply the ELF from
the same firmware build. Detect a restarted writer before reusing reader state.

The descriptor and packet metadata share cache lines across cores. Use
a coherent mapping. A full ring records overflow without blocking firmware.
The reader polls for frames and leaves a frame unread if its buffer is too small.

[API reference](https://docs.rs/consortium-dbg) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
