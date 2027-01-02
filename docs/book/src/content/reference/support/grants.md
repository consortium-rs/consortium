# Granting resources on the board

A manifest assigns a peripheral to a core. The board's security configuration
must also allow that core to access the peripheral, its pads, clocks, interrupts
and any DMA channels or shared memory it uses.

Run `csti build` after changing ownership. With the default [staging directory](../../guide/build-and-deploy.md#staging-tree),
look for the following outputs.

| Platform                           | Where to apply the grant                                                                                    | What to deploy                       |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| [STM32MP2](#stm32mp2)              | Merge `dist/platform/stm32mp2-rif.dtsi.snippet` into the board's security configuration                     | Updated firmware image package (FIP) |
| [i.MX 93](#imx-93)                 | Generated M33 secure startup and driver claims configure TRDC                                               | Rebuilt M33 firmware                 |
| [i.MX 95 and 952](#imx-95-and-952) | Merge `dist/platform/imx95-sm.cfg.snippet` or `imx952-sm.cfg.snippet` into the System Manager configuration | Updated `imx-boot`                   |

On STM32MP2 and i.MX 95/952, `dist/platform/README.md` identifies the manifest
keys behind the requested changes. The snippets are inputs to your board
support package (BSP). Copying a snippet to the Linux root filesystem leaves
the boot configuration unchanged.

On all three platforms, check the **Linux device tree that actually boots**.
Include the generated `consortium.dtsi` or apply its exclusions to the board
tree. Disable the Linux node for a transferred peripheral and remove pin
groups and GPIO hogs that still claim its pads. Keep a known-good boot image
available and power-cycle the board before verifying the new configuration.

## STM32MP2

The STM32MP2 resource isolation framework (RIF) uses compartment IDs.
Linux uses CID1, the M33 uses CID2 and the M0+ uses CID3. The following
example uses an STM32MP257F-DK with OpenSTLinux.

1. **Locate the trees used to build the running image.** In a CubeMX project,
   start under `CA35/DeviceTree/<board>/optee-os/`. The board DTS includes
   `…-mx-rif.dtsi` for resource isolation and `…-mx-rcc.dtsi` for clocks.
   The vendor example may assign different owners than the deployed image.
2. **Replace each matching RIF entry in place.** A second definition of a
   device-tree property replaces its entire list. Keep unrelated entries and
   avoid duplicate IDs. Check the peripheral under `&rifsc`, each pad under
   its GPIO bank and DMA channels under their controllers. For example, a
   non-secure M33 assignment for UART5 has this form in the RIFSC list.

   ```dts
   RIFPROT(STM32MP25_RIFSC_UART5_ID, RIF_UNUSED, RIF_UNLOCK, RIF_NSEC, RIF_NPRIV, RIF_CID2, RIF_SEM_DIS, RIF_CFEN)
   ```

   Use the generated entries for your board. For shared memory, check the
   `RISAFPROT` read and write lists for both participating compartments.

3. **Check the clock source and rate.** The M33 gates its peripheral clock.
   If the kernel clock rate must change, edit the corresponding `FLEXGEN_CFG`
   in the board RCC tree and check every consumer of that channel. USART3
   and UART5 share one on MP25. Record the expected rate in hertz with
   [`expect`](../../guide/manifest.md#clock-expectations-and-board-inputs).
4. **Build and deploy the FIP.** In OpenSTLinux, check `CUBEMX_PROJECT`,
   `CUBEMX_DTB` and `CUBEMX_PROJECT_NAME` against the selected project in
   `meta-st-stm32mp-addons`. Rebuild OP-TEE, TF-A and the FIP using the
   [ST distribution build procedure](https://wiki.st.com/stm32mpu/wiki/How_to_compile_the_device_tree_with_the_Distribution_Package).
   Verify the new artifact in `deploy/images/` and use the board's flash
   layout with STM32CubeProgrammer or boot an updated SD image.
5. **Verify the owner.** Check the effective CID from the M33 and open the
   driver. If the resource still shows CID1, check which FIP booted and
   whether a later property replaced your list.

## i.MX 93

For a non-secure M33 application, the generated secure stage programs the
Trusted Resource Domain Controller (TRDC). On the FRDM-IMX93 the normal
grant workflow uses the existing boot firmware.

1. Assign the peripheral to `owner = "cm33"` and select its pads in the
   manifest. Check the entire 64 KiB TRDC block. Peripherals in the same
   block must have a compatible owner. For MU1 the M33 uses side A and
   Linux uses side B, as in the board's own device tree. Memory and RPMsg
   channels are the same.
2. Rebuild and deploy the M33 firmware with its generated secure stage.
   Startup applies the reset grants. Opening a driver requests its clock
   and peripheral access through secure services. Leave clock gating and
   grant ordering to the generated code.
3. Boot from power-off and exercise the driver from the non-secure application.
   If it faults, compare the fault address with the selected peripheral
   window. A debugger uses a different domain and can see registers the
   application cannot access. Avoid probing an unclocked peripheral.

Grants can survive an M33 restart. Linux suspend and resume can also change them.

The secure stage also closes the first 4 KiB of system TCM and the M33's EdgeLock
Enclave mailbox to Linux, until the SoC resets. Linux can still read the secure
code, because it loads it.

**Power the board off before you load an all-secure image, or one built with
`csti` 0.9 or older.** Linux writes to the closed memory when it loads such an
image, which could crash Linux.

## i.MX 95 and 952

The System Manager reads a configuration compiled into `imx-boot`. The
example below uses the FRDM-IMX95 RPMsg configuration. Select the actual
configuration used by your BSP. For i.MX 952, check the BSP's
`mx952frdmrpmsg.cfg` or `mx952evkrpmsg.cfg` against your board.

1. **Merge the snippet by logical machine.** Start with a copy of
   `imx-sm/configs/other/mx95frdmrpmsg.cfg` under `configs/`, for example
   `mx95frdmconsortium.cfg`. The copy is one directory higher, so change its
   `include ../../devices/MIMX95/configtool/device.cfg` line to
   `include ../devices/MIMX95/configtool/device.cfg`.
   Match the machines by name, `M7` and `AP`.
   Move each `OWNER` line out of its previous machine. Each resource has
   exactly one owner. For example, an LPI2C2 assignment can require these
   entries in the M7 machine.

   ```text
   # Resources
   LPI2C2              OWNER
   # Pins
   PIN_I2C2_SCL        OWNER
   PIN_I2C2_SDA        OWNER
   ```

   Match `PIN_*` names to the selected pads. Check the `DATA` and `EXEC`
   memory ranges and the machine's default clock permissions. When a
   peripheral uses a steered interrupt, the M7 also needs
   `IRQSTEER_M7 OWNER`. The generated snippet lists it once even when
   several peripherals share it.

2. **Regenerate the headers and build.** Configure the Arm GNU toolchain
   through `TOOLS` as described in the BSP's `imx-sm` checkout. From that
   checkout, run the following for the example configuration.

   ```bash
   make config=mx95frdmconsortium cfg
   make config=mx95frdmconsortium info
   make config=mx95frdmconsortium all
   ```

   Check the machine assignments in the `info` output. The image is
   `build/mx95frdmconsortium/m33_image.bin`.

3. **Package the image.** In Yocto, use an `imx-system-manager_%.bbappend`
   to apply the configuration changes to the variant the machine builds.
   If the recipe consumes pre-generated headers, include the regenerated
   `configs/<name>/` headers as well. Rebuild with
   `bitbake imx-system-manager imx-boot`. Outside Yocto, package
   `m33_image.bin` with `imx-mkimage` using the BSP's `IMXBOOT_TARGETS`.
4. **Boot and verify.** Deploy the updated `imx-boot` with the board's
   `uuu` procedure or boot a rebuilt `.wic` image. Check the M33 debug UART
   for configuration errors. From the M7, verify SCMI clock permissions,
   request the pads and exercise an interrupt-driven transfer. A readable
   clock alone does not establish permission to enable it.
