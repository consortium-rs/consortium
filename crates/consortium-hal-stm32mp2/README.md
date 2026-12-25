# consortium-hal-stm32mp2

`no_std` peripheral drivers for STM32MP2 firmware.

Choose one chip feature, `stm32mp25x` (default), `stm32mp23x` or `stm32mp21x`.
Set `default-features = false` when switching from the default. Enable `rt`
for the vector table and `defmt` for firmware diagnostics.

## Starting a driver

Use the resources returned by generated `init(Config::default())`. In standalone
firmware call the HAL's `init()` once and configure ownership, pins and clocks
before using a driver. Use cut 2 silicon. Verify RIF grants for peripherals, pins and DMA before access. A denied access can reset the board.

Async drivers require typed bindings. For example, bind the buffered receiver
to its UART line and pass `Irqs` to the constructor.

```rust,ignore
use consortium_hal_stm32mp2::{bind_interrupts, peripherals, uart};

bind_interrupts!(struct Irqs {
    USART2 => uart::BufferedInterruptHandler<peripherals::USART2>;
});
```

For polling use the blocking constructor. Keep the peripheral and any DMA
buffers alive for the transfer. Raw constructors require the caller to verify
the hardware configuration.

[API reference](https://docs.rs/consortium-hal-stm32mp2) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
