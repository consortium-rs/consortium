# consortium-data

The `Consortium.toml` schema and embedded hardware databases.

Use `config` to read the manifest structure. Use `consortium-cfg` when
you also need cross-core validation, diagnostics or generated files.

The embedded tables cover each chip's peripherals, what each real-time core sees of them, memory visibility, interrupt
lines, clocks, pin routing, DMA requests and package geometry. Rates are
integer hertz. A package-specific chip selection is required for ball maps.

For database changes, update the inputs or generators in the Consortium
repository. `just pac-regen` rewrites generated data in place. Check the
result with `just pac-test`.

[API reference](https://docs.rs/consortium-data) · [Guide](https://book.csti.dev/content/guide/manifest.html)

License: Apache-2.0 AND BSD-3-Clause. See `NOTICE` for vendor attribution.
