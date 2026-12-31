# consortium-tee

Typed OP-TEE commands shared by client and trusted applications.

A command has four GlobalPlatform parameter slots. Primitive values occupy
value slots. For structured data derive `TeeParam` and select a codec on
`#[tee_command]`. The decoder must produce an owned value.

```rust,ignore
use consortium_tee::TeeParam;

#[derive(TeeParam, serde::Serialize, serde::Deserialize)]
#[tee(max_size = 64)]
struct MotorCommand {
    motor_id: u8,
    target_rpm: i32,
}
```

Choose a bound that covers the largest encoding. The caller reserves this
space before invoking the TA. Serialized in/out values also carry a length
prefix. The dispatcher checks all slots before running the handler.

- **Client**. The default `ca` feature requires Linux, Tokio and the OP-TEE
  client development libraries.
- **Trusted application**. Disable defaults and enable `ta`. Use the typed
  `optee_utee` parameter API with `tee_service!`. Add `defmt` only when a
  global logger is available.

Build the portable API docs with `cargo doc -p consortium-tee --no-default-features --features ta --no-deps`.

[Guide](https://book.csti.dev/content/reference/expansion/index.html#trusted-commands)

License: Apache-2.0
