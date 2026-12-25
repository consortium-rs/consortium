# consortium-runtime-mcu

Controller firmware runtime for Embassy and Linux remoteproc.

Build firmware through `csti`. The generated module owns local bring-up,
manifest-selected drivers and the doorbell and time-driver vectors.
Use the chip HAL's `bind_interrupts!` for additional application interrupts.

```rust,ignore
#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) {
    let (_peripherals, channels) = init(Config::default());
    // Connect the endpoints needed by this task or pass them to other tasks.
}
```

`init` returns immediately after local setup. A missing peer can stall its
own connection, so apply a deadline where needed. Keep static buffers alive
for the full connection.

The default `no_std` build enables `macros` and `ipc-shm`. Add `ipc-uart`,
`ipc-fdcan` or `dbg` as needed. Match the chip feature to the firmware target.

[API reference](https://docs.rs/consortium-runtime-mcu) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
