# Toolchain assistance

The [configuration pipeline](pipeline.md) describes the current implementation.
See [Project Manifest](../../content/guide/manifest.md) for user syntax.

## Example manifest snapshots

Whenever you add an example `Consortium.toml`, including a HIL suite, generate,
review and commit its IR snapshot in the same change. The test discovers
`examples/<family>/<project>/Consortium.toml` and
`examples/<family>/hil/<suite>/Consortium.toml` through
`crates/consortium-cfg/tests/example_projects/mod.rs`. Extend discovery for a
new family or layout.

Run from the repository root. On macOS wrap each command in `just linux-full '…'`.

```sh
UPDATE_SNAPSHOTS=1 cargo test -p consortium-cfg --test ir manifest_ir_matches_snapshots
UPDATE_SNAPSHOTS=0 cargo test -p consortium-cfg --test ir
```

The first command rewrites all IR snapshots. Check `git status --short` for new
files under `crates/consortium-cfg/tests/snapshots/ir/` and inspect their
resource grants, memory regions and functions against the manifest. Review
tracked changes too. Commit only intended output. CI fails on a missing file.

Chip database changes can also affect the rich examples' resource, clock and
pin views. Run `cargo test -p consortium-cfg --test views`. For intentional
changes, regenerate with `UPDATE_VIEWS=1 cargo test -p consortium-cfg --test views rich_views`,
then run `vp fmt crates/consortium-cfg/tests/snapshots/views/*.json` on the host.
Review the diff and rerun the tests with `UPDATE_VIEWS` unset.

## Schema, validation and diagnostics

Start with `crates/consortium-data/src/config/`, re-exported as
`consortium_cfg::config`. Use `crates/consortium-cfg/Consortium.example.*.toml`
for examples. For end-to-end cases, compare each `Consortium.toml` under
`crates/consortium-cfg/tests/configs/` with its sibling `artifacts.snap` (`tests/conf.rs`).

`consortium-cfg` compiles manifests to `Frozen`. Its shared analyses provide the UIO
layout, memory contracts, controller setup, and vectors for the Rust and Linux emitters.
The builder reads build settings through `Frozen::manifest()` and stages the artifacts.
Keep config changes centered on schema types first, then resolution and validation,
then analyses and emitters. Update snapshot tests under
`crates/consortium-cfg/tests/` when generated output intentionally changes.

Keep manifest paths and diagnostic codes stable through `src/pipeline.rs`,
`resolve`, `legalize` and `freeze`. Add invalid cases to `tests/diag/`.
Check the source location as well as the error.

Manifest `clock` rates, `expect`, `tolerance`, and peripheral or device
`frequency` are integer hertz. Reject strings with unit suffixes, percentage
strings, and fractional numbers. TOML digit separators such as `64_000_000`
are supported.

Preserve partial results in `csti check --emit`. The CLI uses
`pipeline::inspect_for_linux` to render a view even when validation fails. A report
on stdout can accompany diagnostics on stderr and a failing exit status.

`csti eda check` compiles to `Frozen` before checking a KiCad 10 exported netlist.
See [KiCad checks](../../content/guide/build-and-deploy.md#check-a-kicad-schematic)
for the exported netlist workflow.

## Chip data and address translation

Start with the [chip database](../support/chip-database/index.md) and
[package dimensions](../support/chip-database/package-dimensions.md).
Use the [PAC workflow](../support/assistance.md) for generated maps.

- Validate shared-window reachability for every party, including the AP reader
  of a debug ring. The database's `visible` list reflects grants on i.MX 95.
- Apply the core's security alias to canonical SRAM and peripheral offsets.
  DRAM uses physical addresses. For example, i.MX 95 MU5's SMT offset
  `0x04611000` becomes `0x44611000` for the non-secure M7. Test both worlds.
- Keep Linux DTS sources external. Preserve vendor notices when changing chip data.

## CLI and builder

See [Build and deploy](../../content/guide/build-and-deploy.md) and
[composition](../composition/assistance.md) for endpoint behavior.

- Keep `csti fetch` usable without code generation or the OP-TEE SDK. Forward
  offline and release flags consistently to firmware, TA and application builds.
- Keep `generate`, `check` and `build` on the same output publisher. Generation
  must work without Cargo, an SDK or a kernel. Exercise the build-script-only
  feature separately and check the CLI JSON contract with `cargo test -p csti --test generate`.
- Plain `csti check` writes generated files. It can substitute a check ELF for
  missing firmware and skip TA checks without `TA_DEV_KIT_DIR`. Verify packaging
  with `csti build` when changing linked or staged artifacts.
- Preserve the remoteproc section rename from `.vector_table` to `.isr_vectors`.
  Keep i.MX 93 secure-stage TCM, veneer and stack checks active even with
  `--skip-remoteproc-check`. Test planning, staging and BitBake hand-off separately.

### HMI artifacts

Check `consortium-builder/src/compile/{env,utils}.rs` against the
[staging tree](../../content/guide/build-and-deploy.md#staging-tree) and the
[backend loaders](../expansion/assistance.md#hmi). Keep install and build
overrides separate (`CONSORTIUM_HMI_FETCH_CMD` and `CONSORTIUM_HMI_BUILD_CMD`).

- Cog uses `CONSORTIUM_HMI_DIST` and optionally `CONSORTIUM_HMI_DEBUG_URL`
  for debug builds.
- Pocket expects both `<app>.js` and `<app>.pak` under `dist/hmi/`. Inject
  their deployed paths under `{deploy_root}/hmi/` via
  `CONSORTIUM_HMI_POCKET_BUNDLE` and `CONSORTIUM_HMI_POCKET_PAK`. Pass the
  logical dimensions via `CONSORTIUM_HMI_LOGICAL_WIDTH` and
  `CONSORTIUM_HMI_LOGICAL_HEIGHT`.

## Vendor Linux trees

Keep the kernels outside the repository. Run the Linux DTS tests with
`CONSORTIUM_TEST_IMX_KERNEL` pointing to NXP linux-imx and
`CONSORTIUM_TEST_STM32_KERNEL` pointing to ST Linux. With checkouts in the
same parent directory, the macOS runner can mount both in one invocation.

```sh
CONSORTIUM_LINUX_KERNEL="$HOME/Developer/consortium-ref" just linux-full 'CONSORTIUM_TEST_IMX_KERNEL=/root/linux/linux-imx CONSORTIUM_TEST_STM32_KERNEL=/root/linux/linux-stm32mp cargo test -p consortium-cfg --test linux_dts -- --nocapture'
```

The [A1 verification notes](tch-a-yocto-integration.md#a1-linux-tree) record the
revisions. The vendor snapshots contain a SHA-256 checksum of the complete source
and the generated changes. They require `sha256sum`, `gcc` and `dtc`. Set
`UPDATE_SNAPSHOTS=1` only for an intentional update. Review the generated edits
and compare the board paths and cell widths before accepting new checksums.
`CONSORTIUM_SNAPSHOT_KERNEL` separately checks the mainline fragment fixtures.

## Validation

- `just test toolchain host` covers `consortium-data`, `consortium-cfg`,
  `consortium-builder` and `csti`. CI runs its two halves in parallel, as
  `just test toolchain cfg` and `just test toolchain build`. For CLI views and KiCad checks alone use
  `cargo test -p csti --test views --test eda`.
- Snapshot changes are accepted automatically outside CI and reviewed in git:
  `.cargo/config.toml` sets `INSTA_UPDATE=always`, and `consortium-cfg`'s
  `tests/conf.rs` rewrites `artifacts.snap` whenever `CI` is unset
  (`UPDATE_SNAPSHOTS=0` forces it to fail instead). CI sets `INSTA_UPDATE=no` and
  `CI`, so a mismatch fails there.
