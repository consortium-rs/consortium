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

The [Support roadmap](../roadmap/support.md) tracks implementation.
[SUP-C](../roadmap/support.md#sup-c-in-family-additions) tracks hardware evaluations.

- [SUP-A](hal/sup-a-new-drivers.md) covers new drivers.
- The [data roadmap](chip-database/data-roadmap.md) lists gaps in the chip data.

Configuration and KiCad plans are in the [Toolchain chapter](../toolchain/index.md#active-plans).
