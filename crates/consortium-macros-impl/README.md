# consortium-macros-impl

Token expansion functions behind `consortium-macros`.

The procedural macro facade delegates to ordinary Rust functions here.
Application authors should use the re-exports from core, the runtime crates
or `consortium-tee`.

For a macro change, run `cargo test -p consortium-macros-impl` and review
the IPC, runtime and TEE expansion snapshots. Test rejection cases with
the consuming crate's trybuild fixtures.

[API reference](https://docs.rs/consortium-macros-impl) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
