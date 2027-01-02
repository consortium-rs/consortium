# consortium-pac-imx9

Generated register access and interrupt definitions for NXP i.MX 9.

Use [consortium-hal-imx9](https://docs.rs/consortium-hal-imx9) for drivers.
Use the PAC directly when implementing register-level support.

- Select exactly one chip, `mimx95` (default), `mimx93`, `mimx937` or `mimx952`.
  Disable default features to switch. i.MX 937 and 952 have their own interrupt maps and distinct register layouts for several blocks.
- `mimx937` is best effort. NXP has published no reference manual, and it has not run on
  hardware. `consortium-hal-imx9` does not support it yet.
- Enable `rt` in the application for Cortex-M vectors. `defmt` adds formatting
  for supported generated types.
- Verify access grants, clock state and exclusive ownership before touching
  registers. The PAC cannot establish those conditions.

The Consortium repository generates register blocks and interrupt maps from
vendor data. Change the parser or patches and run `just pac-regen` and
`just pac-test`. Regeneration replaces existing outputs.

[API reference](https://docs.rs/consortium-pac-imx9) · [Guide](https://book.csti.dev/content/guide/runtime.html)

License: Apache-2.0
