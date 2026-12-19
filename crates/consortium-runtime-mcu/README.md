# consortium-runtime-mcu

The `no_std` controller-core runtime: Embassy entry glue, remoteproc resource tables,
MPU helpers, and feature-gated IPC/debug re-exports.

```rust,ignore
#[consortium_runtime_mcu::main]
async fn main(_spawner: Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    let mut sensor =
        consortium_ipc_transport_memory::Transceiver::connect(c.SENSOR).await?;
    let hw = i2c::HwConfig { clock_hz: LPI2C1_CLOCK_HZ, frequency: LPI2C1_FREQUENCY };
    // SAFETY: Both constants come from the instance's manifest entry.
    let bus = unsafe { I2c::new_raw(p.LPI2C1, Irqs, hw, i2c::Config::default()).expect("LPI2C1 rate") };
    Ok(())
}
```

Generated `init` performs synchronous local bring-up and installs each unsplit
transport. Connecting one channel performs its descriptor handshake before splitting,
so an absent peer does not stall unrelated endpoints. An entry `Err(E: Debug)` is logged
and parks the core with `wfi`.

No layer crate installs an interrupt vector, and neither does this runtime. Generated
`consortium.gen.rs` defines the doorbell and time-driver vectors and binds the
manifest-owned async drivers; any other peripheral vector is the firmware's, declared
with its chip HAL's `bind_interrupts!`.

## Place in the architecture

**Composition root.** One of the places where layers meet: it re-exports the
communication crates (`consortium-ipc-transport-memory`, `-uart`, `-fdcan`,
`consortium-dbg`) behind features and supplies the entry macro, beside the generated
`consortium.gen.rs` that wires a chip HAL's drivers into them. It may depend on any
layer; no layer crate may depend on it.

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.
