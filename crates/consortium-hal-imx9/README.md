# consortium-hal-imx9

`no_std` peripheral drivers for NXP i.MX 9 firmware.

Choose one chip feature, `mimx95` (default), `mimx93` or `mimx952`.
Set `default-features = false` when switching from the default. Enable `rt`
for the vector table and `defmt` for firmware diagnostics.

## Starting a driver

Use the resources returned by generated `init(Config::default())`. In standalone
firmware call the HAL's `init()` once and configure ownership, pins and clocks
before using a driver. On i.MX 93 install the CMSE or secure register backend before claiming peripherals. On i.MX 95/952 use SCMI and check IRQSTEER routing on the M7.

Async drivers require typed bindings. For example, bind the buffered receiver
to its UART line and pass `Irqs` to the constructor.

```rust,ignore
use consortium_hal_imx9::{bind_interrupts, peripherals, uart};

bind_interrupts!(struct Irqs {
    LPUART2 => uart::BufferedInterruptHandler<peripherals::LPUART2>;
});
```

For polling use the blocking constructor. Keep the peripheral and any DMA
buffers alive for the transfer. Raw constructors require the caller to verify
the hardware configuration.

[API reference](https://docs.rs/consortium-hal-imx9) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
