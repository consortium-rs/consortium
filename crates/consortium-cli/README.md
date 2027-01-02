# csti

Build, inspect and stage a Consortium project from `Consortium.toml`.

```bash
cargo install csti
csti new my-soc --chip stm32mp25
```

`--chip` takes a family and as many of its suffixes as you know: `stm32mp25`,
`stm32mp257`, or `stm32mp257fak`. `csti new` asks for the rest, up to the package letters.
Type to filter the choices, or use the arrow keys. A script has nobody to ask, so give it
the part up to its package letters.

Families: `stm32mp21`, `stm32mp23`, `stm32mp25`, `mimx91`, `mimx93`, `mimx95` and
`mimx952`. The templates for `stm32mp21`, `stm32mp23`, `mimx91` and `mimx952` have not run
on hardware yet. `mimx91` has no real-time core, so its project has no firmware. Run
`csti new --help` for the other options.

From the project directory, fetch dependencies, type-check the endpoints
and build a local deployment tree.

```bash
csti fetch
csti check
csti build --linux /path/to/linux --offline
```

`csti generate` writes endpoint modules and linker maps under the project's
`target/consortium/generated/` without running Cargo. `check` also type-checks them. `build` adds linked binaries,
firmware and deployment files under `dist/`. Deploy those files separately.

## Inspect without building

```bash
csti check --emit clocks --format html > clocks.html
csti check --emit resources --format json
csti check --emit pinout --format html > pinout.html
csti eda check --netlist board.net
```

Choose a package-specific chip for pinout and KiCad 10 netlist checks.
Use `--manifest PATH` to select another manifest. Run `csti build --help`
for staging, SDK and BitBake options.

[Guide](https://book.csti.dev/content/guide/build-and-deploy.html)

License: Apache-2.0
