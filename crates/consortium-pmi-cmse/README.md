# consortium-pmi-cmse

Secure reset stage and CMSE services for the i.MX 93 Cortex-M33. The firmware
invokes `stage!` once with its reset operations and clock and pad grant tables;
the secure side depends on `core` alone. With the `mimx93` feature, `Cmse` is the
non-secure `consortium-hal` claim backend that calls the services. See the crate
API for the table and linker contracts.
