# Support Layer

The support layer is every implementation that names a chip: the generated PACs, the chip
HALs (`consortium-hal-imx9`, `consortium-hal-stm32mp2`) with their drivers and interrupt
controllers, and the platform-management backends (`consortium-pmi-scmi`,
`consortium-pmi-cmse`). The interfaces they implement (`consortium-hal`'s singletons,
interrupt bindings, bus seams, `claim` and `pmi`) are in the contract kernel, not here;
see [Architecture](../architecture.md).

This section also holds the **toolchain** layer's notes: the chip data
(`consortium-data`) and the configuration pipeline that lowers a manifest into generated
`init()` code, device trees and boot-firmware snippets (`consortium-cfg`). Their work is
ordered by the Support track, because owning peripherals is its critical path.

Work is ordered in the [Support roadmap](../roadmap/support.md); what finished items
delivered is in the [Support changelog](../changelog/support.md).

## Decisions and analysis

- [HAL Decisions](hal/hal-decisions.md): the standing decisions behind the PACs and chip
  HALs.
- [HAL Gap Analysis](hal/embassy-gap.md): what the HALs lack against Embassy, each gap
  tied to the roadmap item that closes it.
- [Pin Assignment](hal/pin-assignment.md): how the manifest owns pins, and the
  access-control IR.

## Plans

- [SUP-A4 Typed Interrupts and `Peri`](hal/sup-a4-typed-interrupts.md)
- [SUP-B1 Configuration Pipeline](cfg/pipeline.md)
- [SUP-B2 i.MX 95 System Manager Binding](pmi/sup-b2-imx95-binding.md)
- [SUP-C1 STM32MP2](hal/sup-c1-stm32mp2.md)
- [SUP-C2 i.MX 93](hal/sup-c2-imx93.md), with
  [Secure Stage and CMSE](pmi/secure-stage.md)
- [SUP-C3 i.MX 95/952](hal/sup-c3-imx95.md)
- [SUP-F Configurator](cfg/sup-f-configurator.md)
- [SUP-G KiCad](cfg/sup-g-kicad.md)

## Subsystems

- [Platform Management](pmi/index.md): how a core obtains clocks, pins, power and resets
  it does not own.
- [Chip Database](chip-database/index.md): the proposed standalone catalog of chip
  descriptions.
