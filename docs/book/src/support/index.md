# Support

A chip's peripheral access crate (PAC) describes registers and interrupts.
Its hardware abstraction layer (HAL) provides drivers that own peripheral
handles. A generated application normally receives the handles selected
by its manifest, with platform settings already attached.

## Which hardware is available?

| Family          | HAL chip feature                           | Firmware access                                             |
| --------------- | ------------------------------------------ | ----------------------------------------------------------- |
| STM32MP2        | `stm32mp21x`, `stm32mp23x` or `stm32mp25x` | RCC gates and resource isolation on supported cut 2 silicon |
| i.MX 93         | `mimx93`                                   | M33 secure services or an all-secure configuration          |
| i.MX 95 and 952 | `mimx95` or `mimx952`                      | M7 requests services over SCMI                              |

A HAL build selects one chip feature. The defaults are `stm32mp25x` and
`mimx95`. Selecting another chip requires disabling the default. Package,
core, board wiring and security policy further restrict the available
instances. A register in the PAC alone does not imply access from a given core.

## Driver coverage

| Function      | Available interfaces                                        | Board-dependent differences                                                                   |
| ------------- | ----------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| Serial buses  | UART, SPI, I²C and I³C                                      | UART can receive through an interrupt buffer. STM32 SPI also exposes I²S.                     |
| CAN           | Classic and FD frames, separate transmit and receive halves | STM32 FDCAN uses shared message RAM. i.MX uses FlexCAN.                                       |
| Timing        | PWM, one-pulse output and quadrature decoding               | STM32 also exposes complementary PWM and Hall input. Low-power timers use `lptim` or `lptmr`. |
| Data transfer | Typed DMA requests and circular buffers                     | Channel routing and error vectors depend on the controller.                                   |
| Other I/O     | GPIO, ADC and watchdogs                                     | Edge routing and pin ownership differ by family.                                              |

These are driver capabilities. A particular pad, request or interrupt may
still be unavailable. The selected HAL's API lists the methods and type
bounds for each instance.

## Ownership during a transfer

For a manifest-assigned i.MX I²C controller, a polling driver consumes the
assigned handle and receives the configured bus frequency.

```rust,ignore
use consortium_hal_imx9::i2c::{Config, I2c};

let bus = I2c::new_blocking(p.LPI2C1, Config::default())?;
```

An async constructor also takes an interrupt binding. Rust checks that the
handler matches the instance. The driver retains its peripheral borrow, so
the handle cannot simultaneously create a second driver. A DMA transfer
also borrows its channel and buffer until completion or cancellation.

[Pin assignment](pins.md) explains which signals can be routed.
[Platform management](platform.md) explains why a valid route may still be denied.
