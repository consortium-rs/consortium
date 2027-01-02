# TCH-A Yocto integration

_Tracked in the [roadmap](../roadmap/toolchain.md#tch-a-yocto-integration). Continues `2026/SUP-D4`. The [current pipeline](pipeline.md)
produces fragments. The [2026 design](../stale/pipeline.md#emission) records the decision on 2026-12-06 to ship those first._

The builder compiles the resolved Linux board DTS and also emits `consortium.dtsi`. Board integrators apply the boot-firmware
snippets themselves. TCH-A applies the same resource assignments to the board's own inputs, emits complete files, and builds them
with the vendor's Yocto release. Reuse the existing analyses. The BSP still compiles the boot firmware.

## A1 Linux tree

- **One resolved Linux tree.** The board tree is resolved, Consortium's edits are
  applied to it in place, and one `/ { }` is printed: no `&label { }` blocks, no second
  root, no `/delete-*/` (properties are simply left out). The fragment remains available for integration into a BSP.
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
- **Snapshots against vendor kernels.** OpenSTLinux and NXP `linux-imx`, the kernels
  the boards run. Mainline lacks STM32MP25's IPCC and `m33` nodes and FRDM-IMX95's CM7
  node, and places i.MX 93's `mu1` elsewhere.

The emitter translates every window into the candidate child's address space.
All windows of a UIO device must fit on the same bus. At equal depth the tightest
matching range wins, with the path breaking a remaining tie. The reserved-memory container keeps physical addresses.
A clock-gated UIO device retains its power-management bus.

[Board configuration](../../content/guide/manifest.md#board) selects the presets
in `consortium-data/src/config/board.rs`. The boot defaults identify the
STM32MP2 OP-TEE file prefix, i.MX 95/952 System Manager configuration or
i.MX 93 secure stage. Explicit remoteproc overrides still win. Firmware
configuration generation belongs to A2.

The Linux host tests resolved the nine registered presets, checked their
remoteproc labels where applicable and compiled all 78 example trees with `dtc` using
NXP linux-imx `95410b04686fe850013838671606751bf66370a4` and
OpenSTLinux `3056405e0479330b0889c2a971452bfd10014b70`.
The three melt-pot examples and i.MX 95 RPMsg have resolved-source checksums
and generated fragment snapshots. The example sweep also checks the provenance links for generated reservations and disabled
nodes. This verification covers host compilation only.

## A2 Boot configuration

- **Complete boot-firmware files, as base plus edits.** The board's own file (or the
  preset's) is the base, Consortium rewrites the entries the manifest owns, and prints
  the whole file. This replaces the snippets:
  - STM32MP2: OP-TEE's `-rif.dtsi` (RIFSC, GPIO pins, IPCC channels, RISAF/RISAB
    regions), its `-resmem.dtsi` (the regions RISAF entries hang off) and its
    `-rcc.dtsi` (flexgen channels for owned peripherals, PLLs left as they are);
  - i.MX 95: the System Manager configuration (grants and clock defaults).
- **Names from the vendor release.** ST's OP-TEE `4.8.0-stm32mp-r1` accepts `st,stm32mp25-dma3` with three DMA cells. We print
  `st,stm32-dma3` with four, which only upstream OP-TEE accepts.

## A3 Layers

Ship the generated files through `meta-consortium`, with appends for OP-TEE, ST's external device trees, `imx-system-manager` and the
kernel. State the ST and NXP releases it supports and build each one.

## A4 Conflicts and boot

- **Conflicts against the base become errors.** An entry the base locks (`RIF_LOCK`),
  keeps secure (`RIF_SEC`: `I2C7` for the STPMIC2, `IWDG1`), or gives to another core,
  and that the manifest assigns differently, is reported with the owner it already has.
  This adds the A-core's secure world as an owner the IR can name.
- **A clean build boots.** Each reference board boots from a clean `bitbake` without manual edits, then passes
  [SUP-F1 and SUP-F3](../roadmap/support.md#sup-f-remaining-driver-checks), which fail if a grant is missing.
