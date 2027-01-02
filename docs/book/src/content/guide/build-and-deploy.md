# Build and Deployment

`csti build` is the user-facing system build. It compiles every endpoint described by
the manifest and assembles deployable inputs, but deliberately stops at a local staging
directory.

## Command

```bash
csti build --linux ~/src/linux --manifest Consortium.toml --dist dist --release
```

Inside the Consortium workspace, the equivalent command is:

```bash
cargo run -p csti -- build --linux ~/src/linux --manifest Consortium.toml --dist dist --release
```

| Flag                        | Purpose                                                                     |
| --------------------------- | --------------------------------------------------------------------------- |
| `--manifest <PATH>`         | Manifest to build; defaults to `Consortium.toml`                            |
| `--dist <DIR>`              | Local staging root; defaults to `dist`                                      |
| `--linux <DIR>`             | Required Linux checkout supplying BSP DTS and dt-bindings                   |
| `--release`                 | Build endpoint artifacts in release mode                                    |
| `--offline`                 | Run every cargo invocation with `--offline`                                 |
| `--skip-tee-sign`           | Stage an unsigned TA ELF when signing material is unavailable               |
| `--skip-remoteproc-check`   | Warn instead of failing when the kernel tree lacks a core's remoteproc node |
| `--bitbake-files-dir <DIR>` | Copy the assembled tree into a recipe's `files/` directory                  |
| `--bitbake-recipe <PN>`     | Invoke a BitBake recipe; requires its build directory                       |
| `--bitbake-build-dir <DIR>` | Yocto build directory used for BitBake                                      |
| `--bitbake-dry-run`         | Resolve and report the BitBake command without running it                   |

## Pipeline

The builder keeps planning, compilation, staging, and external packaging as separate
boundaries:

1. parse, validate, and lower `Consortium.toml`;
2. generate endpoint modules and build-time configuration;
3. build controller firmware and post-process it for remoteproc;
4. build the optional HMI and trusted application;
5. build the Linux application;
6. render device-tree, kernel, boot, and systemd integration;
7. assemble `dist/`; and
8. optionally hand the tree to BitBake.

On STM32MP2, the generated `memory.x` starts `FLASH` at the
vector origin (`0x80100000` by default). The first page holds the vectors.
`_stext` keeps code at `0x80101000`. Keep the vector and code windows adjacent
when overriding their addresses. The builder checks the linked addresses
and renames `cortex-m-rt`'s `.vector_table` to `.isr_vectors` in the deployable
ELF. It retains the original ELF for debugging.

## Endpoint generation and editor setup

`csti new` sets this up for you. To migrate an existing app or firmware crate,
add the build dependency and call the harness from its `build.rs`. Keep any
existing linker arguments and remove the old source-relative include and
local `memory.x` search path. Remove obsolete generated files from the crate
after checking for local edits.

```toml
[build-dependencies]
consortium-builder = { version = "0.8", default-features = false, features = ["build-script"] }
```

```rust,ignore
fn main() {
    consortium_builder::build_script::configure();
}
```

At the crate root use `consortium_runtime_app::include_generated!();` on Linux
or `consortium_runtime_mcu::include_generated!();` in firmware. The harness
sets `CSTI_OUT_DIR` and adds the firmware linker search directory.

For rust-analyzer, enable Cargo build scripts and open the endpoint crate.
Select its target triple if the editor does not pick up its Cargo configuration.
The editor process needs `csti` on its PATH or `CSTI` set to the executable.
Cargo finds the nearest ancestor `Consortium.toml` starting at the crate
directory. Set `CSTI_MANIFEST` to select another file. Relative overrides are
resolved from the crate. After changing editor environment variables, reload
the workspace. For direct Cargo checks the harness stages the Rust module
in Cargo's `OUT_DIR`, which rust-analyzer indexes even when the project's
cache sits outside the endpoint crate. Generated paths need no editor configuration.

To inspect the files from the project root without compiling, run

```bash
csti generate
csti generate --manifest Consortium.toml --endpoint-path mcu --format json
```

Generation validates the system offline and writes each Rust endpoint under
`target/consortium/generated/<configuration-id>/<endpoint>/` beside the
manifest. Each directory has `consortium.gen.rs`. Firmware also has `memory.x`.
The JSON response gives the version, endpoint, paths, inputs, outputs,
environment and linker search directory. Omitting `--endpoint-path` returns
an array for the whole project. Diagnostics go to stderr.

Cargo and editors can use a placeholder for missing debug firmware.
Use `csti build` for deployment so the app embeds the real firmware ELF and
the pipeline supplies target settings to dependencies, post-processes the
firmware and stages the artifacts. Both `csti check` and `csti build` prepare
outputs before invoking Cargo, so their build scripts skip the CLI call.

## Type-checking without a build

`csti check` is the pipeline's `cargo check`. It validates the manifest, writes each
endpoint's `consortium.gen.rs` and `memory.x`, and runs `cargo check` per project with
the same targets and injected environment as a build — no link, objcopy, signing, HMI
build, `dist/`, or `dtc`:

```bash
csti check --manifest Consortium.toml
```

`--linux` is optional here; when given, the device tree is rendered and validated too.
The trusted application is skipped rather than failing when `TA_DEV_KIT_DIR` is unset.
An application that embeds a not-yet-built debug firmware ELF gets an empty stand-in
until the next `csti build`.

### Inspect resource ownership

Run `csti check --manifest Consortium.toml --emit resources` to inspect the
resolved manifest without generating code or type-checking endpoints. The report
groups resources by owner and shows pins, clocks, purpose and manifest entries
where available. Shared resources and the memory map follow.

Only the controller can name DMA channels in the manifest. Linux gets the
remaining channels implicitly. A clock rate can be unknown until the firmware
reads it at boot or the manifest describes the board clock. Use
`csti check --emit clocks` to trace the clock tree. Only the clock view supports
`--format dot`.

### Explore the clock tree, pinout and ownership grid

Run these commands in the directory containing `Consortium.toml`, or pass
`--manifest PATH` to select another manifest.

```bash
csti check --emit clocks --format html > clocks.html
csti check --emit pinout --format html > pinout.html
csti check --emit resources --format html > resources.html
```

Open the files directly in a browser. All data and scripts are embedded. Select a
clock to trace its parents, or search by name or owner and press Enter to move
between matches. The pinout needs the package letters in `profile.chip`. It shows
the package from above, with A1 marked. Power balls are red and grounds are dark
gray. Filter by owner or peripheral and select a ball to see its position, possible
functions and current assignment. The grid opens on claimed resources. Select
**All resources** to see unclaimed peripherals or **Errors** to isolate conflicts.
An unknown cell means the compiler lacks reachability information for that core.

Use `--format json` for the same data in a schema 1 report. If validation fails,
the command still writes the inspection report when available and exits with a
failure status. Check `diagnostics` even when `stage` is `frozen`, since the graph
can contain conflicting grants. A parse failure leaves `data` null.

### Check a KiCad schematic

Export the netlist with KiCad 10, then check it against the same manifest used for
the firmware. Run the export again after changing the schematic.

```bash
kicad-cli sch export netlist -o board.net board.kicad_sch
csti eda check --manifest Consortium.toml --netlist board.net
```

Use a full part number in `profile.chip`. The checker finds the component whose
pin numbers exactly match the package balls. Pass `--ref U1` if multiple parts
match or to diagnose a specific part's ball set. A populated `MPN` field takes
precedence over the symbol value.

The check covers peripheral pins and GPIOs on all cores. It flags unconnected
assignments, conflicting functions and assigned balls tied to the same net.
The final count shows how many assigned pads had a recognizable function.
A pad-only symbol still allows connectivity checks. Net names alone cannot
verify the selected function. Bus swaps are checked only on direct connections.

Add `--format json` for a report with `coverage` and `diagnostics`. Errors cause
a nonzero exit. See the [manifest lint settings](manifest.md#lints) for deliberate
ties and warning levels. This command runs separately from `csti check` and
does not modify the schematic.

## Offline builds

A build spans several independent Cargo projects plus a frontend package manager, so no
single `cargo fetch` covers the system. `csti fetch` resolves the same project set the
build plan does and downloads all of it in advance:

```bash
csti fetch
csti build --linux ~/src/linux --offline
```

`fetch` installs each cross target's Rust standard library with `rustup target add`,
runs `cargo fetch --target <triple>` per Cargo project, and installs the HMI frontend's
packages. `--skip-hmi` and `--skip-rust-targets` narrow it; a host without `rustup`
skips the target step with a note rather than failing.

`--offline` constrains cargo only. The frontend build command is the project's own and
runs unchanged, which is why its package install belongs to `fetch`.
`CONSORTIUM_HMI_FETCH_CMD` overrides that install the way `CONSORTIUM_HMI_BUILD_CMD`
overrides the build.

Host provisioning stays outside this: the OP-TEE dev kit, a Yocto sysroot, kernel sources
for `dtc`, and BitBake's own downloads each have their own acquisition path.

## Staging tree

Only configured subsystems appear:

```text
dist/
├── app/          Linux executable
├── firmware/     deployable and debug firmware ELFs
├── ta/           signed TA or unsigned development ELF
├── www/          Cog/WPE assets
├── hmi/          Pocket bundle and resource pack
├── dts/linux/    consortium.dtsi, board DTS, DTB and consortium-origins.json
├── kernel/       UIO config fragment and optional kernel bbappend
├── boot/         family-specific boot inputs and integration notes
├── systemd/      generated application unit
└── *.bb          generated BitBake recipe
```

`[profile].deploy_root` describes where downstream packaging will install the
application-facing files. It is used to generate paths in the systemd unit and runtime
configuration; `csti` never writes to that path on the build host or target.

See [Granting resources on the board](../reference/support/grants.md) for applying the staged platform files.

## Toolchain inputs

The Linux application sysroot is resolved in this order:

1. `[profile].sysroot`;
2. `SDKTARGETSYSROOT`; then
3. `OECORE_TARGET_SYSROOT`.

Pass a kernel source checkout to `csti build --linux <DIR>`. The build preprocesses
the selected BSP board source with that checkout's include paths, reads it to find the
remoteproc and mailbox nodes it edits, and compiles the edited tree into a DTB. Use the
kernel your board runs (for example OpenSTLinux or NXP `linux-imx`): mainline lacks some
of the nodes vendor board trees have. Consortium does not bundle Linux device-tree
sources.

To trace a Linux change, open `dist/dts/linux/consortium-origins.json`.
Look up the device path in `disabled` or the carveout in `reservations`. Follow
its resource names into `grants` for the owner, access mode, configuration path
and reason. The report lists the preset's boot defaults and the resolved
remoteproc target separately. Existing BSP reservations can have no Consortium
grants. The build leaves boot firmware compilation to the BSP.

Cog HMI builds use `vp build` when available, then `npm run build`. Pocket builds run the
`tools/build.ts` of the `@pocketjs/framework` npm package installed in `[hmi] source`
(`csti fetch` runs `bun install` there). `CONSORTIUM_HMI_BUILD_CMD` overrides either command for custom or
split-host workflows.

## BitBake hand-off

To stage the generated files into an existing layer without running BitBake:

```bash
csti build \
  --linux ~/src/linux \
  --bitbake-files-dir ../meta-product/recipes-apps/consortium/files
```

To stage and build in one flow, also provide the recipe and Yocto build directory:

```bash
csti build \
  --linux ~/src/linux \
  --bitbake-files-dir ../meta-product/recipes-apps/consortium/files \
  --bitbake-recipe consortium-app \
  --bitbake-build-dir ../build
```

Add `--bitbake-dry-run` when the Consortium build and Yocto build happen on different
machines. It records the resolved command without executing it.

Deployment remains an integration decision: the generated recipe, device tree, kernel
configuration, boot arguments, and systemd unit are inputs to the product image rather
than an imperative board updater.

## Known limits

- **A-core suspend on i.MX 93.** When Linux resumes from suspend, TF-A takes back the
  OCRAM and WAKEUPMIX grants the controller core runs with, so the CM33 firmware does not
  survive A-core suspend. Keep suspend disabled on i.MX 93 systems that run Consortium
  firmware.
- **Boot firmware.** Configuration that belongs to boot firmware (OP-TEE's RIF trees on
  STM32MP2, the System Manager configuration on i.MX 95/952) is staged in `dist/`.
  Rebuilding and flashing that firmware is the BSP's job.
