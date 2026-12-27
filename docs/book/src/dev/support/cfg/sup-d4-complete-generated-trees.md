# SUP-D4: Complete generated trees

**Status** Proposed under [TCH-A](../../roadmap/toolchain.md#tch-a-complete-platform-generation). The [current pipeline](../../toolchain/pipeline.md) produces
fragments. The [SUP-B1 design](../../stale/pipeline.md#emission) records the decision
on 2026-12-06 to ship Linux fragments and boot-firmware snippets first.

## Scope

Today the builder compiles a wrapper around the board DTS and `consortium.dtsi`.
Board integrators apply boot-firmware snippets themselves. SUP-D4 will apply the
same resource assignments to board inputs and emit complete files. Reuse the
existing analyses and extend board selection and ownership checks as described
below. SysTick belongs to [SUP-D5](../../stale/pipeline.md#systick-sup-d5).

## Planned outputs and checks

- **One resolved Linux tree.** The board tree is resolved, Consortium's edits are
  applied to it in place, and one `/ { }` is printed: no `&label { }` blocks, no second
  root, no `/delete-*/` (properties are simply left out). This replaces the wrapper.
  The printer keeps references as `&label` and prints cells in hex.
- **Placement by address.** A new node goes under the deepest node whose `ranges` map
  its window, with `reg` in that parent's `#address-cells`/`#size-cells` and address
  space. `/reserved-memory` stays where it is.
- **A `[board]` section and devkit presets.** A custom board names its own file
  (`[board] dts`, a path beside `Consortium.toml`, plus include directories); a devkit
  is a `consortium-data` preset naming the vendor kernel's board file, the remoteproc
  target and the board's secure-world defaults. Exactly one of the two is given, which
  replaces `[dts] base`. With fragments, a custom board needs none of this: the user
  includes `consortium.dtsi` in their own build.
- **Complete boot-firmware files, as base plus edits.** The board's own file (or the
  preset's) is the base, Consortium rewrites the entries the manifest owns, and prints
  the whole file. This replaces the snippets:
  - STM32MP2: OP-TEE's `-rif.dtsi` (RIFSC, GPIO pins, IPCC channels, RISAF/RISAB
    regions), its `-resmem.dtsi` (the regions RISAF entries hang off) and its
    `-rcc.dtsi` (flexgen channels for owned peripherals, PLLs left as they are);
  - i.MX 95: the System Manager configuration (grants and clock defaults).
- **Conflicts against the base become errors.** An entry the base locks (`RIF_LOCK`),
  keeps secure (`RIF_SEC`: `I2C7` for the STPMIC2, `IWDG1`), or gives to another core,
  and that the manifest assigns differently, is reported with the owner it already has.
  This adds the A-core's secure world as an owner the IR can name.
- **Snapshots against vendor kernels.** OpenSTLinux and NXP `linux-imx`, the kernels
  the boards run. Mainline lacks STM32MP25's IPCC and `m33` nodes and FRDM-i.MX95's CM7
  node, and places i.MX 93's `mu1` elsewhere.
