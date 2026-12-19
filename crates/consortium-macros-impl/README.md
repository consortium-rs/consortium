# consortium-macros-impl

Expansion logic behind [`consortium-macros`](../consortium-macros).

> **Implementation detail.** Depend on the crate that re-exports the macro
> (`consortium-core`, `consortium-tee`, the runtimes). This crate's API is not stable.

`consortium-macros` must be a `proc-macro = true` crate, which can export only
macros and runs inside the compiler. Keeping the logic in this plain library makes
every expansion an ordinary `proc_macro2::TokenStream` value, so it is tested with
`insta` snapshots instead of only through `trybuild` in the consumers.

| Module         | Macro                                        | Snapshots          |
| -------------- | -------------------------------------------- | ------------------ |
| `ipc_safe`     | `#[derive(IpcSafe)]`, `#[derive(Schema)]`    | `tests/ipc.rs`     |
| `log_captures` | `expand_captures!`                           | unit tests         |
| `entry`        | `#[mcu_main]`, `#[app_main]`                 | `tests/runtime.rs` |
| `tee_*`        | `tee_service!`, `#[tee_command]`, `TeeParam` | `tests/tee.rs`     |

Reusable `syn` predicates (walking a type's field tree, recognising `usize` or
`&mut [u8]`) live in the private `helpers` module; each macro's module keeps its
own policy.

## Place in the architecture

**Contract kernel**, the expansion half of the proc-macro exception: every family's
expansion lives here behind the facade's feature, but its meaning belongs to the layer
that re-exports it (`tee_service!`'s dispatch is a TEE protocol). It depends on no
workspace crate.

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.

## `derive_ipc_safe`

Rejects, recursively through generics, arrays, and tuples:

| Construct            | Why it cannot cross a core boundary                        |
| -------------------- | ---------------------------------------------------------- |
| `*const T`, `*mut T` | Addresses are meaningless in the peer's address space.     |
| `&T`, `&mut T`       | Same, plus no lifetime survives serialization.             |
| `fn(..)`             | Code addresses are not portable across cores.              |
| `usize`, `isize`     | Width differs between a 32-bit M-core and a 64-bit A-core. |

All errors are accumulated with spans on the offending type, and generic
parameters gain an `IpcSafe` bound so the check happens at instantiation.

## Testing

```bash
cargo test -p consortium-macros-impl   # unit tests + insta snapshots
```

## License

Apache-2.0. See [LICENSE](../../LICENSE).
