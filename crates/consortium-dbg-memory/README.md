# consortium-dbg-memory

Use the CDBG v1 shared-memory ring for early firmware logs, retained panic
markers and reset breadcrumbs. Both peers must use a coherent mapping.
CDBG uses the region and descriptor primitives in `consortium-core` directly.
It works independently of `consortium-ipc-memory` and its CIPC channels.

Firmware disables default features. Generated startup uses the MCU runtime's
`dbg` feature to install a `ring::RingWriter` before logging. The optional
runtime `panic-handler` latches the panic flag and parks the core. A full
ring latches overflow and drops the incoming frame.

The default `host` feature provides `host::HostRing`. A short receive buffer
leaves the packet unread. Reset the decoder when the writer epoch changes.
Use `consortium-runtime-app` with `decode` and the matching firmware ELF.

[Guide](https://book.csti.dev/content/reference/communication/index.html#debug-output)

License: Apache-2.0
