# consortium-macros

The `proc-macro = true` facade for every Consortium procedural macro.

Do not depend on this crate directly: each runtime crate enables the feature it
needs and re-exports the macros next to the traits they implement
(`consortium_core::ipc::IpcSafe`, `consortium_tee::TeeParam`, …).

| Feature   | Macros                                                  |
| --------- | ------------------------------------------------------- |
| `ipc`     | `#[derive(IpcSafe)]`, `#[derive(Schema)]`               |
| `log`     | `expand_captures!` (internal to the logging facade)     |
| `runtime` | `#[mcu_main]`, `#[app_main]`                            |
| `tee`     | `tee_service!`, `#[tee_command]`, `#[derive(TeeParam)]` |

A proc-macro crate can export only macros and its code runs inside the compiler,
so each entry point here is one line that forwards to
[`consortium-macros-impl`](../consortium-macros-impl), where the expansions are
ordinary functions with `insta` snapshot tests.

## Place in the architecture

**Contract kernel.** A proc-macro must be its own crate, so every family shares this one
facade, one feature per family. Each family is owned by the layer it serves (`ipc` and
`log` by the kernel, `runtime` by the composition roots, `tee` by Expansion), and is
enabled only by the crate that re-exports it.

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.

## License

Apache-2.0. See [LICENSE](../../LICENSE).
