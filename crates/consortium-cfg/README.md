# consortium-cfg

Validate `Consortium.toml` and generate Rust and Linux configuration.

Start with `compile_with_diagnostics` for a complete system. It resolves the
chip, ownership, clocks, pin routes, shared windows and signaling lines.
The resulting `Frozen` system feeds the Rust, device tree and platform emitters.

For interactive tools use `pipeline::inspect`. Inspect diagnostics even when
the view contains data. For an exported KiCad netlist, pass the validated
system to `eda::check`.

The `csti` CLI exposes these operations directly.

```bash
csti check --emit clocks --format html > clocks.html
csti check --emit resources --format json
csti eda check --netlist board.net
```

[API reference](https://docs.rs/consortium-cfg) · [Guide](https://book.csti.dev/content/guide/manifest.html)

License: Apache-2.0
