# Toolchain Changelog (`TCH`)

## Jan 2, 2027

### TCH-A1 Linux board trees

- Use a registered `[board] devkit` or a custom `[board] dts` with optional include
  directories. See the [manifest migration](../../content/guide/manifest.md#board).
- The builder compiles a resolved board DTS directly, retains the optional BSP
  fragment and stages `consortium-origins.json` beside the DTB.
- [Vendor verification](../toolchain/tch-a-yocto-integration.md#a1-linux-tree)
  covers 78 examples on the host. Board boot tests remain part of TCH-A4.

### TCH-I1.1 i.MX 91

- **Data.** Memory, pins, DMA requests and both packages, checked against IMX91RM Rev. 5
  and IMX91CEC Rev. 5. Every ball matches NXP's BSDL files. There is no PAC, HAL or
  per-core chip map, because the chip has no real-time core.
- **Chip-wide peripheral list.** `database/soc/<family>.json` names every peripheral of a
  chip once, with its address and block. `database/chip/` keeps what one real-time core
  sees: its interrupts and clock handles. `gen_soc.py` merges the cores' dumps and fails
  if two disagree. i.MX 91's list comes from NXP's device header. Linux device-tree
  output and the resource view now read this list instead of searching each core's map.
- **Cores the chip lacks.** `[endpoints]` was the one table that accepted any core name.
  It now reports `CFG0114`, on every chip, and says which controller cores the chip has.
  Channels, debug rings, `[remoteproc]`, peripherals and GPIOs already had such a check,
  so i.MX 91 needs no rule of its own.
- **Linux pins.** The pin output recognizes `fsl,imx91-iomuxc`, which takes i.MX 93's format.
- **Template.** `csti new --chip mimx91` makes a Linux-only project for the FRDM-IMX91:
  an application, a shared crate, and the trusted application and HMI if asked for.
  There is no `mcu/` and no channel. The board's BOM names the 11x11 part,
  `MIMX9131CVVXJAA`. A new project builds and its application runs in an aarch64
  container. With the board's red LED declared, the tree compiles against mainline's
  `imx91-11x11-frdm.dts`.
- **Not done.** Nothing ran on a board. The views, the EDA checks and the full Linux tree
  remain in [TCH-I1.2](../roadmap/toolchain.md#tch-i-chip-support).

### TCH-I2.1 i.MX 937

Started, best effort. NXP has published no data sheet or reference manual.

- **Sources.** MCUX device headers, imx-sm `devices/MIMX937`, NXP's Linux tree for the
  FRDM-IMX937 and BSDL files. Both ball maps match the BSDL files on every ball. Doorbell
  windows and interrupts match the MCUX and imx-sm headers.
- **Inferred.** These follow i.MX 952 or 95, and no i.MX 937 source confirms them:
  - the IRQSTEER numbering base (234)
  - the GPIO5 requests of eDMA5 (55 and 56)
  - the clock-bus names
  - how the Cortex-M7 TCM is split
  - the firmware flash and RAM window lengths
- **Unknown.** The FRO's accuracy is left out, so clock checks cannot use it.
- **System Manager.** `csti` writes `imx937-sm.cfg.snippet`. Its names are compared with
  imx-sm's `mx937frdmrpmsg.cfg` in the tests.
- **Firmware does not build yet.** The HAL has no `mimx937` feature
  ([SUP-C3.2.2](../roadmap/support.md#targets)).
