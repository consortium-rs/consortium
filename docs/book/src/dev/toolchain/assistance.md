# Toolchain assistance

The [configuration pipeline](pipeline.md) describes the current implementation.
See [Project Manifest](../../content/guide/manifest.md) for user syntax.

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

## Validation

- `just test toolchain host` covers `consortium-data`, `consortium-cfg`,
  `consortium-builder` and `csti`. For CLI views and KiCad checks alone use
  `cargo test -p csti --test views --test eda`.
- Snapshot changes are accepted automatically outside CI and reviewed in git:
  `.cargo/config.toml` sets `INSTA_UPDATE=always`, and `consortium-cfg`'s
  `tests/conf.rs` rewrites `artifacts.snap` whenever `CI` is unset
  (`UPDATE_SNAPSHOTS=0` forces it to fail instead). CI sets `INSTA_UPDATE=no` and
  `CI`, so a mismatch fails there.
