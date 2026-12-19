# consortium-pmi-cmse

Secure reset stage and CMSE services for the i.MX 93 Cortex-M33. The firmware
invokes `stage!` once with its reset operations and clock and pad grant tables;
the secure side depends on `core` alone. With the `mimx93` feature, `Cmse` is the
non-secure `consortium-hal` claim backend that calls the services. See the crate
API for the table and linker contracts.

## Place in the architecture

**Support**: the platform-management backend for an Armv8-M core whose controller
registers are secure. The secure stage depends on `core` alone; the non-secure `Cmse`
implements the kernel's `claim::ClaimBackend` and depends only on `consortium-hal`.
`consortium-cfg` depends only on its `facts` module (the table records and the version
hash, plain data and a `const fn`), and checks `encode_pad` in tests.

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.
