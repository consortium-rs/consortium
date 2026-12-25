# consortium-runtime-app

Linux runtime for Consortium applications using Tokio, remoteproc and UIO.

Build the application with `csti` so it receives `consortium.gen.rs` and the
firmware ELF paths. The `main` attribute supplies the Tokio entry point.
Call generated initialization explicitly.

```rust,ignore
use consortium_runtime_app::ipc_transport;

#[consortium_runtime_app::main]
async fn main() -> Result<(), ConsortiumError> {
    let (_peripherals, channels) = init(Config::default())?;
    let mut sensor = ipc_transport::Transceiver::connect(channels.SENSOR).await?;
    let message = sensor.recv().await?;
    Ok(())
}
```

Here `ipc_transport` is the runtime's shared-memory re-export. Replace
`SENSOR` and the error type with the names used by your project. Keep the
peripherals alive so debug tasks retain their UIO mappings.

Default features are `macros`, `ipc-shm` and `dbg`. Enable `tee` for an
OP-TEE client and select the chip feature matching the generated doorbells.

[API reference](https://docs.rs/consortium-runtime-app) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
