# Generated Runtime

Every endpoint includes a generated `consortium.gen.rs`. It defines `Config`,
`Peripherals`, `Channels`, endpoint error types, and a synchronous `init(config)`
specialized from the manifest. Initialization is explicit at the application call site;
the entry macro only installs the executor and handles the entry function's outcome.

## Define shared messages

With the default postcard codec, a shared message derives serde traits and `IpcSafe`:

```rust,ignore
use consortium_ipc::IpcSafe;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, IpcSafe, Serialize)]
pub struct SensorReading {
    pub temperature_mdc: i32,
    pub sequence: u32,
}
```

Fixed-width integers are intentional. References, pointers, function pointers,
`usize`, and `isize` are rejected because they are not portable across address spaces.

## Linux application entry

```rust,ignore
use consortium_ipc_memory::Transceiver;

consortium_runtime_app::include_generated!();

#[consortium_runtime_app::main]
async fn main() -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default())?;
    let mut sensor = Transceiver::connect(c.SENSOR).await?;

    loop {
        let message = sensor.recv().await?;
        tracing::info!(sequence = message.sequence, "sensor update");
    }
}
```

The application still needs `tokio` with its `macros` feature. `p` owns platform
resources such as UIO mappings and the optional debug console. Each connected transport
also retains the mapping owners it uses, so moving or dropping unrelated `p` fields does
not dangle an endpoint.

## Firmware entry

```rust,ignore
#![no_std]
#![no_main]

use consortium_ipc_memory::Transceiver;
use embassy_executor::Spawner;

consortium_runtime_mcu::include_generated!();

#[consortium_runtime_mcu::main]
async fn main(_spawner: Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    let mut sensor = Transceiver::connect(c.SENSOR).await?;
    let mut heartbeat = Gpio::new(p.GPIO2).pin(0).into_output(Level::Low);

    // Use `sensor` and `heartbeat`.
    Ok(())
}
```

The firmware crate needs `embassy-executor` with the target executor features. The entry
macro accepts `()` or `Result<(), E>` where `E: core::fmt::Debug`; an error is logged and
parks firmware with `wfi`, while the Linux runtime logs and exits non-zero.

## What `init(config)` owns

Generated initialization performs synchronous, local bring-up:

- takes the chip HAL and generated channel singleton bundles once, panicking on a
  second call;
- opens UIO devices or constructs physical shared-memory regions;
- binds Linux interrupt fan-out services;
- installs each unsplit IPC transport and its two take-once scratch buffers behind the
  matching `c.NAME` token;
- installs the selected [debug backend](../reference/communication/index.md#debug-output) and starts enabled host readers. RPMsg logging adds an Embassy spawner argument to firmware `init`;
- starts the generated Embassy time driver on supported controller cores; and
- returns only the peripheral singletons allowed by `[peripheral.*]`.

The MCU `Config` controls the logger, MPU and NVIC, with `clock_check` on
configurations that check rates. The AP `Config` controls tracing, UIO IRQ
listeners and the debug console. Boolean options default to `true`. Cache enablement is intentionally not optional when the manifest declares a
cached shared window.

For shared-memory IPC, select the chip on the firmware's HAL dependency. The HAL
forwards that selection to `consortium-core`. Generated firmware initialization passes
the doorbell singleton to `consortium_hal_imx9::bell::mu` or
`consortium_hal_stm32mp2::bell::{ipcc, hsem}`. On Linux, select the chip on
`consortium-runtime-app` or directly on `consortium-core`. Generated Linux
initialization passes the UIO mapping to `BellA::new_mapped`.

## Per-channel connection

`Transceiver::connect(c.SENSOR).await?` is the concise path. To retain an unconnected
endpoint for later or move it into another task, use:

```rust,ignore
let endpoint = Endpoint::new(c.SENSOR);
let sensor = endpoint.connect().await?;
```

Both spellings run descriptor negotiation before `SharedMemoryTransport::split()`, then
construct the typed Tx and Rx channels. A missing peer therefore blocks only the channel
being connected. Timeout policy belongs to the caller.

## Interrupt vectors

Hardware crates never install interrupt vectors themselves. Instead, generated firmware
code emits a private `__consortium_vectors` module holding every vector the manifest
implies, each forwarding to the owning crate's service entry point:

- IPCC RX, MU, and HSEM: `consortium_core::bell::service_interrupt::<H>()`,
  where `H` is the block's register model (`bell::ipcc::Ipcc<S, N>`, `bell::mu::Mu<S, N>`,
  `bell::hsem::Hsem<S, 1>`); and
- the time driver: the chip HAL's `timer_driver::on_timer_interrupt()` (TIM2 on
  STM32MP2, LPIT1 on i.MX9).

Firmware enables the chip HAL's `rt` feature so the `#[interrupt]` macro and PAC vector
table are available to that generated code, and writes no doorbell vectors in `main.rs`.
A manifest-owned I2C instance is bound in the generated `Irqs` struct, which its async
constructor takes (`I2c::new(p.LPI2C1, Irqs, …)`); the constructor enables the line and
generated `init` only sets its priority. For [wired endpoints](manifest.md#wired-endpoints), generated `init()`
also constructs the driver and installs the transport before returning the
channel token. A core the chip PAC's interrupt table does not describe
(STM32MP2's CM0+) keeps writing its doorbell vectors by hand.

## Receiving and codecs

`recv()` returns the codec's `Decoded<'_>`, not necessarily an owned message. Postcard
and prost decode to owned values, while rkyv borrows an archived value from the receive
buffer; that borrow holds the receiver until it is dropped, so copy out what you need
before the next `recv()`.
