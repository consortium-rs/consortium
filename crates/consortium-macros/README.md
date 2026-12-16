# consortium-macros

The `proc-macro = true` facade for every Consortium procedural macro.

Do not depend on this crate directly: each runtime crate enables the feature it
needs and re-exports the macros next to the traits they implement
(`consortium_core::ipc::IpcSafe`, `consortium_tee::TeeParam`, …).

| Feature   | Macros                                                  |
| --------- | ------------------------------------------------------- |
| `codec`   | `#[derive(TrustedArchive)]`                             |
| `ipc`     | `#[derive(IpcSafe)]`                                    |
| `log`     | `expand_captures!` (internal to the logging facade)     |
| `runtime` | `#[mcu_main]`, `#[app_main]`                            |
| `tee`     | `tee_service!`, `#[tee_command]`, `#[derive(TeeParam)]` |

A proc-macro crate can export only macros and its code runs inside the compiler,
so each entry point here is one line that forwards to
[`consortium-macros-impl`](../consortium-macros-impl), where the expansions are
ordinary functions with `insta` snapshot tests.

## License

Apache-2.0. See [LICENSE](../../LICENSE).
