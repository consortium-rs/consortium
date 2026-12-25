# consortium-macros

Procedural macros for Consortium messages, logging, runtime entry and TEE commands.

Use the re-export next to the API it implements. This lets the consuming
crate select the macro features it needs.

| Feature   | Public entry point                                                |
| --------- | ----------------------------------------------------------------- |
| `ipc`     | `consortium_core::ipc::{IpcSafe, Schema}`                         |
| `runtime` | `consortium_runtime_app::main` and `consortium_runtime_mcu::main` |
| `tee`     | `consortium_tee::{TeeParam, tee_command, tee_service}`            |
| `log`     | Internal capture expansion for `consortium_core::log`             |

All features are off by default. Expansion code lives in `consortium-macros-impl`.

[API reference](https://docs.rs/consortium-macros) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
