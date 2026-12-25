# consortium-pac-stm32mp2

Generated register access and interrupt definitions for STM32MP2.

Use [consortium-hal-stm32mp2](https://docs.rs/consortium-hal-stm32mp2) for drivers.
Use the PAC directly when implementing register-level support.

- Select exactly one chip, `stm32mp257` (default) or `stm32mp21`.
  Disable default features to switch. MP23 and MP25 use `stm32mp257`. The PAC interrupt table covers the M33. Supply CM0+ vectors separately.
- Enable `rt` in the application for Cortex-M vectors. `defmt` adds formatting
  for supported generated types.
- Verify access grants, clock state and exclusive ownership before touching
  registers. The PAC cannot establish those conditions.

The Consortium repository generates register blocks and interrupt maps from
vendor data. Change the parser or patches and run `just pac-regen` and
`just pac-test`. Regeneration replaces existing outputs.

[API reference](https://docs.rs/consortium-pac-stm32mp2) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
