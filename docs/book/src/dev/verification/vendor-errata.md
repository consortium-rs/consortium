# Vendor Errata

Every hardware project collects these. Here are ours.

This page records each place where a vendor document, header, SDK, firmware or BSP recipe is
wrong, ambiguous or inconsistent, what Consortium uses instead, and where that decision lives. Each
entry names the revision it was found in, because vendors fix their material: check
whether a newer revision still has the problem before relying on the workaround.

To report an entry or send a fix, see [Upstreaming Vendor Errata](upstreaming.md).

Where a fix is a patch, the patch header says the same thing in brief. This page
collects the reasons in one place.

| Entry                                                                                       | Vendor | Kind         | Reported       |
| ------------------------------------------------------------------------------------------- | ------ | ------------ | -------------- |
| [CMSIS comment openers and masks](#stm32mp2-cmsis-comment-openers-and-masks)                | ST     | header       | fixed upstream |
| [RTC and TAMP `HWCFGR` fields](#stm32mp2-rtc-and-tamp-hwcfgr-fields)                        | ST     | header       | no             |
| [MP21 LPTIM2 HPDMA requests](#stm32mp21-lptim2-hpdma-requests)                              | ST     | header       | open           |
| [MP21 MSI frequency](#stm32mp21-msi-frequency)                                              | ST     | datasheet    | no             |
| [eDMA5 GPIO5 requests](#imx-95952-edma5-gpio5-requests)                                     | NXP    | header       | open           |
| [i.MX 91 device headers](#imx-91-device-headers)                                            | NXP    | header       | no             |
| [i.MX 93 eDMA4 channel spacing](#imx-93-edma4-channel-spacing)                              | NXP    | header       | no             |
| [FRO accuracy](#imx-95952-fro-accuracy)                                                     | NXP    | datasheet    | no             |
| [i.MX 93 M33 stop](#imx-93-m33-stop-in-tf-a)                                                | NXP    | firmware     | no             |
| [`imx-gpu-sdk` recipe](#imx-gpu-sdk-recipe)                                                 | NXP    | BSP recipe   | no             |
| [Family and core names across repositories](#family-and-core-names-across-nxp-repositories) | NXP    | naming       | no             |
| [FRDM-IMX93 header pin 1](#frdm-imx93-expansion-header-pin-1)                               | NXP    | board manual | no             |

## ST

### STM32MP2 CMSIS comment openers and masks

- **Found in:** STM32CubeMP2 before v1.3.1, every STM32MP2 CMSIS device header.
- **What it says:** inline comments open with `*!<` instead of `/*!<`, so the text after
  a macro is parsed as an expression. In the STM32MP21 headers, some `_Msk` macros lack
  their opening parenthesis:
  `#define USB_OTG_GCCFG_FSVMINUS_Msk 0x1UL << USB_OTG_GCCFG_FSVMINUS_Pos)`.
- **Status:** reported in
  [STM32CubeMP2#6](https://github.com/STMicroelectronics/STM32CubeMP2/pull/6). ST fixed
  it in its own release commit, v1.3.1 (`2f7258a`), and closed the pull request. The
  pinned v1.4.0 is clean, so no patch is carried.

### STM32MP2 RTC and TAMP `HWCFGR` fields

- **Found in:** STM32CubeMP2 v1.3.2, still in v1.4.0, all 96 device headers (CM33, CM0+ and CA35).
- **What it says:** `RTC_HWCFGR_RIF` sits at bit 24, on top of `TRUST_ZONE`, while its
  own mask comment says `0xF0000000`. `TAMP_HWCFGR1_INT_TAMPER` takes `TAMPER`'s
  position and `ACTIVE_TAMPER`'s mask, while its mask comment says `0xFFFF0000`.
- **What we use:** bits 31:28 and 31:16, as the mask comments say. ST's STM32MP1 headers
  define `INT_TAMPER` at 31:16 too. Without the fix, `chiptool check` rejects the overlapping
  fields.
- **Where:** `scripts/pac/patches/STM32CubeMP2/0001-rtc-tamp-hwcfgr-fields.diff`.
- **Status:** not reported.

### STM32MP21 LPTIM2 HPDMA requests

- **Found in:** STM32CubeMP2 v1.4.0, `stm32mp2xx_hal_dma.h`, the STM32MP21 branch.
  `stm32mp2xx_ll_dma.h` carries the same duplicate.
- **What it says:** `HPDMA_REQUEST_LPTIM2_IC1` and `HPDMA_REQUEST_LPTIM2_IC2` are both
  `115U`, and `114U` is unused.
- **What we use:** `LPTIM2_IC1 = 114`, from the numbering: LPTIM1 directly above is
  111/112/113 and `LPTIM2_UE` is 116. Not yet checked against RM0506's request table.
- **Where:** `scripts/pac/patches/STM32CubeMP2/0002-mp21-hpdma-lptim2-ic1-request.diff`.
- **Status:** open as
  [STM32CubeMP2#9](https://github.com/STMicroelectronics/STM32CubeMP2/issues/9), no
  reply since 2026-11-05.

### STM32MP21 MSI frequency

- **Found in:** DS14556 Rev 1 (STM32MP21).
- **What it says:** the overview (p. 19) lists MSI at about 16 MHz only. The electrical
  table (pp. 112–113) also lists `FREQSEL = 0` at 4 MHz, with the same rows and values
  as the MP25 (DS14284 Rev 5 pp. 142–143) and MP23 (DS14634 Rev 3 pp. 118–119)
  datasheets.
- **What we use:** 16 MHz only. The 4 MHz row looks copied from the MP25 datasheet.
- **Where:** the chip data leaves the row out; see
  [Clocks](../stale/pipeline.md#oscillators).
- **Status:** not reported.

## NXP

### i.MX 95/952 eDMA5 GPIO5 requests

- **Found in:** mcux-devices-imx `d0112c6`, still in `52d0103`, `fsl_edma_soc.h` for
  MIMX9596 and MIMX9529. MIMX9375 has the same rows.
- **What it says:** `Dma5RequestMuxGPIO5Request0`/`Request1` are `53U`/`54U`, the
  numbers of `FlexSPI1Tx`/`FlexSPI1Rx` directly above, and 55/56 are unused.
- **What we use:** 55/56. imx-sm's `MIMX95_COMMON.h` independently has
  `FlexSPI1Tx = 53` (it omits GPIO5). IMX952RM Rev. 2 (p. 150) also has 55/56. Not yet
  checked against the i.MX 95 reference manual. i.MX 937 has no public manual, so its
  numbers are inferred from the other two.
- **Where:** `scripts/pac/patches/mcux-devices-imx/0002-imx95-edma5-gpio5-requests.diff`,
  `0003-imx952-edma5-gpio5-requests.diff` and `0004-imx937-edma5-gpio5-requests.diff`.
- **Status:** open as
  [mcux-devices-imx#5](https://github.com/nxp-mcuxpresso/mcux-devices-imx/issues/5), no
  reply since 2026-11-05.

### i.MX 91 device headers

- **Found in:** mcux-devices-imx, `MIMX9131/drivers/fsl_iomuxc.h` and `MIMX9131_COMMON.h`.
- **What it says:**
  - `GPIO_IO02`, `I2C2_SCL` and `ENET1_TD3` name GPIO line 3, which the next pad already has.
  - `SD2_CLK` lists ALT3 twice, and `SD2_CD_B` ALT3 lacks its input register.
  - `DMA4_BASE` is 0.
  - FlexIO pin options, and FlexIO, MU and AXBS addresses, remain from i.MX 93.
- **What we use:** lines 2, 2 and 2, as IMX91CEC Rev. 5 and Linux's `imx91-pinfunc.h` say.
  `DMA4` is at `0x4200_0000` (IMX91RM Rev. 5 p. 52). FlexIO, MU and AXBS are left out: the manual
  never mentions FlexIO and marks the AXBS address Reserved. The manual's own `I2C2_SCL`
  row repeats the GPIO line 3 mistake.
- **Where:** `scripts/pac/patches/mcux-devices-imx/0005-imx91-iomuxc-rows.diff` and
  `0006-imx91-dma4-base.diff`, plus the exclusions in `gen_soc.py` and `parse_signals_nxp.py`.
- **Status:** not reported.

### i.MX 93 eDMA4 channel spacing

- **Found in:** MCUXpresso SDK 26.09.00 for MIMX9352, `periph/PERI_DMA4.h`. Still in
  mcux-devices-imx `52d0103f79` (17 December 2026), where i.MX 93W has the same step.
  `PERI_DMA5.h` for i.MX 95, 952, 943 and 937 uses 0x8000.
- **What it says:** the channel registers start at 0x10000 with an array step of 0x1000,
  which puts channel 18 at `0x4202_2000`.
- **What we use:** a step of 0x8000, which puts channel 18 at `0x420A_0000`. NXP's own
  driver does the same: `EDMA_CHANNEL_ARRAY_STEP` in the SDK's `fsl_edma_soc.h` is
  0x8000 for every i.MX 93 controller except DMA3. Linux uses 0x8000 too
  (`imx93_data4` in `fsl-edma-main.c`), and its 0x210000 register window for the
  controller is exactly 0x10000 plus 64 channels of 0x8000. eDMA3's step is 0x10000 in
  all of these sources.
- **Seen on hardware:** on 2026-12-30 an FRDM-IMX93 M33 took a precise bus fault at
  `0x4202_2000` ([log](log/dec-30-hardware-evaluation.md#step-25-second-run-bus-fault-on-edma4)).
  With the 0x8000 step, the same test received 1,000,000 bytes through channel 18.
- **Where:** `ChannelRegisters::claim` in `consortium-hal-imx9/src/dma.rs`, and the
  channel's TRDC grant in `consortium-cfg/src/emit/platform/imx93.rs`.
- **Status:** not reported.

### i.MX 95/952 FRO accuracy

- **Found in:** IMX95IEC Rev. 8 p. 30, IMX952IEC Rev. 4 p. 24.
- **What it says:** i.MX 95 gives ±4.0% maximum at F<sub>CLK</sub> = 400 MHz, with a
  footnote that accuracy at lower frequencies may be worse. i.MX 952 gives ±6.0% at
  F<sub>CLK</sub> ≈ 256 MHz. Both are open loop. Neither bounds the accuracy at any
  other trimmed rate, and the two figures are stated at different frequencies, so they
  cannot be compared.
- **What we use:** each figure at its stated frequency only. At any other trimmed rate
  the range is unknown, and an `expect` below the FRO is the `imprecise_clock` lint.
- **Where:** [Clocks](../stale/pipeline.md#oscillators).
- **Status:** not reported.

### FRDM-IMX93 expansion header pin 1

- **Found in:** the FRDM-IMX93 board user manual, Rev. 3.0 (23 January 2026).
- **What it says:** nothing. The manual gives the 40-pin expansion header's signals
  by pin number, but nowhere says which corner is pin 1.
- **What we use:** pin 1 is the **top-left** pin when the board is held with
  **EXPI on the right** of the header. This was checked against NXP's public PCB layout
  for the board, `LAY-94611_B2.brd`. Count from there before fitting a jumper or probe,
  such as the runtime run's GPIO_IO05-to-GPIO_IO06 jumper.
- **Where:** [Runtime runs, FRDM-IMX93](index.md#frdm-imx93) and
  [Platform runs, FRDM-IMX93](index.md#frdm-imx93-sup-c29).
- **Status:** not reported.

### i.MX 93 M33 stop in TF-A

- **Found in:** `plat/imx/imx93/src.c`, `IMX_SIP_SRC_M4_STOP`, in upstream TF-A and NXP's
  `lf_v2.14`, on 30 December 2026.
- **What it does:** it starts WDOG1 with a timeout of 1000 ticks at 32 kHz, then loops
  while `FUNC_STAT[RST_STAT]` is 0. The reference manual (IMX93RM Rev. 7, 32.5.3.29) defines
  0 as reset asserted and 1 as reset released, so the loop waits for the wrong state.
  The call returns about 30 ms before the M33 is reset, and Linux reports `offline`.
- **What we use:** the hardware runners wait one second after a stop. Loading another image
  sooner can overwrite code that is still running.
- **Where:** `scripts/hil/run.sh`, `scripts/hil/rpmsg/run.sh`, and the
  [30 December log](log/dec-30-hardware-evaluation.md#step-210-likely-cause-the-m33-still-runs-after-a-stop).
- **Symptom:** the new image loads over running code, the M33 faults, and the boot ROM can
  reset the whole board. U-Boot then prints `Reset Status: M33_REQ`.
- **Still present:** upstream master `1776a4e6c9` (29 December 2026). The file has not changed since
  the commit that added M33 support, `75c5ca2d5a` (2 July 2026), and TF-A's Gerrit shows no other
  change to it. `lf_v2.14` is NXP's newest branch.
- **Status:** not reported. Measured on FRDM-IMX93 on 30 December 2026: the M33 ran for 30.3 ms after
  Linux reported `offline`, in 5 of 5 stops. With a patched TF-A it had stopped before that in
  5 of 5, and restarts worked without the wait
  ([steps 2.12 and 2.16](log/dec-30-hardware-evaluation.md#steps-212-and-216-measurements-for-the-tf-a-patch)).
  That this caused the board resets is likely, not proven. The patches are
  [ready to send](upstreaming.md#the-tf-a-patch). Keep the wait until a fixed TF-A is common.

### `imx-gpu-sdk` recipe

- **Found in:** NXP's `imx-gpu-sdk` recipe (`fsl-sdk-release` layer), on an i.MX 95
  Yocto rebuild, before any Consortium change.
- **What it says:** `do_compile` sources `prepare.sh`, which uses bash's `[[`, from the
  task's `/bin/sh`, so it fails where `/bin/sh` is not bash. The SDK's Python build
  scripts use `ast.Num`, `ast.Str`, `ast.Bytes`, `ast.NameConstant` and `ast.Ellipsis`,
  which Python 3.14 removed.
- **What we use:** `do_compile` runs the same `FslBuild.py` invocation under
  `bash -c` with `set -e`. `do_configure:prepend` rewrites the removed names to
  `ast.Constant`.
- **Where:** meta-consortium,
  `meta-consortium-imx9/dynamic-layers/fsl-sdk-release/recipes-graphics/imx-gpu-sdk/imx-gpu-sdk_%.bbappend`.
- **Status:** not reported. The `[[` failure appeared with the stock recipe on a host
  whose `/bin/sh` is not bash; the `ast` failure appears wherever the build runs
  Python 3.14 or later.

### Family and core names across NXP repositories

- **Found in:** imx-sm and mcux-devices-imx `d0112c6`, which NXP publishes from
  different GitHub organizations.
- **What they say:** each repository is consistent within itself, and the two disagree
  with each other.
  - **Family names.** imx-sm's `devices/` has `MIMX9`, `MIMX937`, `MIMX94`, `MIMX95`
    and `MIMX952`, and its board configurations are `mx94evk`, `mx95frdm` and so on.
    mcux-devices-imx calls the i.MX 94 die `i.MX943`. Only 937, 95 and 952 match.
  - **Core names.** mcux-devices-imx ships `ca55`, `cm33_core0`, `cm33_core1`,
    `cm7_core0` and `cm7_core1` headers for `MIMX94398`, but only `cm33` for i.MX 93
    and only `cm7` for i.MX 95. The i.MX 95 M33 runs the System Manager, so its
    peripherals are described in imx-sm instead.
  - **A-core headers.** The A-core is usually left out of mcux-devices-imx, but
    `MIMX9352` ships `MIMX9352_ca55*.h` beside its `cm33` headers while the other
    i.MX 93 parts ship `cm33` only.
- **What we use:** vendor names stop at the parser boundary. Each script names the
  vendor directory and header it reads in an explicit table, and nothing is inferred
  from which files a repository happens to ship: `FAMILY_REPRESENTATIVES` in
  `parse_nxp.py` (`imx95_cm7` → `MIMX9596_cm7`), the DMA source table in
  `parse_signals_nxp.py` (`mimx95` → `i.MX95/MIMX9596`), and `prepare.sh`, which stages
  imx-sm's `devices/MIMX95` and `devices/MIMX952` clock headers under Consortium's
  `mimx95` and `mimx952`. A family or core missing from a table fails the run. The
  manifest's `owner` keeps Consortium's own core names, whichever repository a core's
  headers come from, and an `_ca55` header is not taken as a reason to give the AP a
  chip map.
- **Where:** `scripts/pac/parse_nxp.py`, `scripts/pac/parse_signals_nxp.py`,
  `scripts/pac/prepare.sh`. i.MX 943 is not supported yet; adding it means one alias
  (`mimx943` → mcux-devices-imx `i.MX943`, imx-sm `MIMX94`) and Consortium names for
  its numbered cores.
- **Status:** not reported. Neither repository is wrong on its own terms.
