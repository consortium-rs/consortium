# Pin assignment

A **signal** is a peripheral function, a **pad** is a connection on the die,
and a **ball** is a connection on the package. The manifest maps signals to
pads. A package-specific part number supplies the final mapping to balls.

## A two-wire bus

```toml
[peripheral.lpi2c1]
owner = "cm7"
secure = false
frequency = 100_000
pin.sda = { pad = "I2C1_SDA", bias = "pull-up" }
pin.scl = "I2C1_SCL"
```

This example assigns the bus to the M7. The pin table sets an internal
pull-up for SDA. SCL uses the pad defaults. Both lines default to open-drain
drive, and each needs a pull-up somewhere on the board. The bus frequency
is distinct from the peripheral's input clock.

Signal names follow the vendor mux table. For example, i.MX LPSPI uses
`sin` and `sout`. A mismatch diagnostic lists alternatives for the signal.
A full package name also detects a legal route to an unbonded pad. When a
Linux tree is provided, active pinctrl consumers contribute reservations.

## GPIO ownership and edges

```toml
[gpio]
PG7 = { owner = "cm33", name = "wake_button", interrupt = "both" }
```

On STM32MP2 different owners can share a GPIO bank, but only one pad can
use a given EXTI line for interrupts. For example, PA7 and PG7 share EXTI7.
On i.MX, GPIO pins on a port share one owner. The firmware uses port
interrupt 1 and leaves interrupt 0 to Linux.

The manifest selects physical edges. Active-low polarity changes which level
means active. A wait for an unconfigured edge returns `EdgeNotEnabled`.
An edge wait observes a new event after it arms, so an already-active input
and a new transition are different observations.

See the [peripheral](../content/guide/manifest.md#peripheralname) and
[GPIO](../content/guide/manifest.md#gpio) fields for device and Linux consumer options.
