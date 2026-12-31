# consortium-pmi-cmse

Secure startup and clock and pad services for the i.MX 93 Cortex-M33.

Generated firmware uses `stage!` once to apply reset operations and transfer
control to non-secure code. The secure stage requires only `core`.
Enable `mimx93` to use the non-secure `Cmse` backend for subsequent claims.

Keep the grant tables, veneers, memory partition and linker script in sync.
Verify a cold boot and a remoteproc restart when changing the secure policy.
See the [platform management reference](https://book.csti.dev/content/reference/support/platform.html).

[API reference](https://docs.rs/consortium-pmi-cmse) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
