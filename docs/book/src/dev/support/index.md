# Support Layer

The support layer is every implementation that names a chip: the generated PACs, the chip
HALs (`consortium-hal-imx9`, `consortium-hal-stm32mp2`) with their drivers and interrupt
controllers, and the platform-management backends (`consortium-pmi-scmi`,
`consortium-pmi-cmse`). The interfaces they implement (`consortium-hal`'s singletons,
interrupt bindings, bus seams, `claim` and `pmi`) are in the contract kernel, not here;
see [Architecture](../architecture.md).

## Implementation

- [HAL and PAC internals](hal/index.md) covers register layouts, typed bindings and pin routing.
- [Platform management](pmi/index.md) covers claim lifetimes, CMSE and SCMI.
- [Chip data](chip-database/index.md) describes the inputs used by both the HALs and the toolchain.

See [Support assistance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/support/assistance.md) for development checks and the
[Support changelog](../changelog/support.md) for implementation history.

## Active plans

The [Support roadmap](../roadmap/support.md) tracks individual items, including
board checks on [STM32MP2](hal/sup-c1-stm32mp2.md) and [i.MX 95/952](hal/sup-c3-imx95.md).

- [SUP-D4](cfg/sup-d4-complete-generated-trees.md) covers complete generated trees.
- [SUP-E1](hal/sup-e1-driver-parity.md) covers driver parity and hardware verification.
  [SUP-E2](hal/sup-e2-peripherals.md) covers missing peripherals.
- [SUP-F](cfg/sup-f-configurator.md) covers the configurator and
  [SUP-G](cfg/sup-g-kicad.md) covers KiCad integration.
