# Upstreaming Vendor Errata

How to report the problems in [Vendor Errata](vendor-errata.md), and where each fix goes.
Repository details were checked on 30 December 2026.

## Before reporting

1. **Check the newest version.** Vendors fix things without saying so. Record the commit or document
   revision you checked.
2. **Separate what was seen from what was read.** Say which claims come from a board, which from source,
   and which from a manual, with its revision and section.
3. **Search for an existing report** and add to it if there is one.
4. **Reproduce it without Consortium** if possible. A short test or a register dump is easier to act on
   than our build.
5. **Remove private data.** Take UIDs, serial numbers, MAC and IP addresses, hostnames and home paths out of logs.
   Link to vendor manuals and quote only the lines needed. Do not attach vendor files.
6. **Keep one problem per report.**

A report needs the affected version, the file and line, what it says, what it should say and why, the effect, and how it was tested.

A suspected security vulnerability does not go in a public issue. Use the project's or vendor's private security contact.

## Where each fix goes

| Entry                                                                                                                                  | Send to                                                                                               | As                       | State on 30 December 2026                                                           |
| -------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- | ------------------------ | ----------------------------------------------------------------------------------- |
| [i.MX 93 M33 stop](vendor-errata.md#imx-93-m33-stop-in-tf-a)                                                                           | [TF-A Gerrit](https://review.trustedfirmware.org), then [imx-atf](https://github.com/nxp-imx/imx-atf) | patch, then pull request | Present in both. [Measure it first](#the-tf-a-patch)                                |
| [i.MX 93 eDMA4 spacing](vendor-errata.md#imx-93-edma4-channel-spacing)                                                                 | [mcux-devices-imx](https://github.com/nxp-mcuxpresso/mcux-devices-imx/issues)                         | issue                    | Present in `52d0103f79`. Ready to report                                            |
| [i.MX 95/952 eDMA5 GPIO5](vendor-errata.md#imx-95952-edma5-gpio5-requests)                                                             | the same                                                                                              | issue                    | Open as [#5](https://github.com/nxp-mcuxpresso/mcux-devices-imx/issues/5), no reply |
| [STM32MP2 `HWCFGR` fields](vendor-errata.md#stm32mp2-rtc-and-tamp-hwcfgr-fields)                                                       | [STM32CubeMP2](https://github.com/STMicroelectronics/STM32CubeMP2/issues)                             | issue                    | Present in v1.4.0, the newest release. Ready to report                              |
| [STM32MP21 LPTIM2](vendor-errata.md#stm32mp21-lptim2-hpdma-requests)                                                                   | the same                                                                                              | issue                    | Open as [#9](https://github.com/STMicroelectronics/STM32CubeMP2/issues/9), no reply |
| [`imx-gpu-sdk`](vendor-errata.md#imx-gpu-sdk-recipe), `prepare.sh`                                                                     | [meta-imx](https://github.com/nxp-imx/meta-imx)                                                       | pull request             | Present in `wrynose-6.18.37-2.1.0`. Ready                                           |
| `imx-gpu-sdk`, Python `ast` names                                                                                                      | [gtec-demo-framework](https://github.com/nxp-imx/gtec-demo-framework)                                 | pull request             | Present in branch `6.5` (`fd8eedb8f5`). Ready                                       |
| [STM32MP21 MSI](vendor-errata.md#stm32mp21-msi-frequency)                                                                              | ST Community or ST Support                                                                            | post or ticket           | Check for a newer DS14556                                                           |
| [i.MX 95/952 FRO](vendor-errata.md#imx-95952-fro-accuracy) and [FRDM header pin 1](vendor-errata.md#frdm-imx93-expansion-header-pin-1) | NXP Community or NXP Support                                                                          | post or ticket           | Check for newer documents                                                           |

[Names across NXP repositories](vendor-errata.md#family-and-core-names-across-nxp-repositories) is not a bug and needs no report.

## What each project accepts

| Project               | Issues       | Pull requests                           | Notes                                                                                 |
| --------------------- | ------------ | --------------------------------------- | ------------------------------------------------------------------------------------- |
| TF-A                  | mailing list | no, Gerrit only                         | Needs `Signed-off-by` and review by a code owner and a maintainer                     |
| `imx-atf`             | off          | two open, none merged                   | Send upstream first and link that review                                              |
| `mcux-devices-imx`    | on           | two open, none merged                   | Headers look generated, so an issue is more useful than a patch                       |
| `STM32CubeMP2`        | on           | need a signed [CLA](https://cla.st.com) | ST puts fixes in its own release commits. `CONTRIBUTING.md` still says issues are off |
| `meta-imx`            | off          | ten merged                              | Target the newest release branch                                                      |
| `gtec-demo-framework` | off          | none merged                             | Its `CONTRIBUTING.md` asks for `FslBuildCheck.py` runs                                |

"None merged" does not mean ignored: vendors often apply a fix internally and publish it in the next release.

## Sending a TF-A patch

The rules are in TF-A's [contributor guide](https://trustedfirmware-a.readthedocs.io/en/latest/process/contributing.html).

1. Sign in to Gerrit with GitHub. Register a full name and the email address used in the commit.
2. Clone TF-A and make a branch from its current development head.
3. Make one commit per fix. The subject is `fix(<scope>): <description>` in lower case, for example `fix(imx93): …`. Say what
   was wrong, the effect, the fix and how it was tested.
4. Sign it off with `git commit -s`. The name and address become public and permanent, and the line certifies the
   [Developer Certificate of Origin](https://developercertificate.org). Follow your employer's or school's policy if it has rights over the work.
5. Send it with `git review`, which also adds the `Change-Id`.
6. Add a code owner and a maintainer as reviewers. TF-A's maintainers page lists them by directory.
7. Answer review comments by amending the same commit, keeping its `Change-Id`, and running `git review` again.

Add `LTS-candidate: yes` beside the other trailers if the fix should be considered for the long-term releases.

**If sign-in fails with 403,** GitHub accepted the login but Gerrit refused the account. An address already in use by another Gerrit account and a
disabled account both cause this. Try a private window, then ask on the TF-A mailing list, which is public.

### The TF-A patch

The board tests for the M33 stop have passed. What is left is to sign it and send it.

1. Run `scripts/hil/m33_stop` on the FRDM-i.MX93. **Done:** the M33 ran for 30.3 ms after Linux reported `offline`, in 5 of 5 stops
   ([30 December](log/dec-30-hardware-evaluation.md#steps-212-and-216-measurements-for-the-tf-a-patch)).
2. [Build a boot image with the patched TF-A](#building-the-patched-boot-image) and run the same test. **Done:** `STOPPED IN TIME` in 5 of 5 stops.
3. Check that stop, start and loading a different image still work, and that Linux boots normally. **Done.**
4. Put both results in the commit message. **Done.** Add your own `Signed-off-by` line.
5. Tell reviewers that the stop call now holds one A55 in EL3 for the whole watchdog timeout, about 31 ms. A shorter timeout may be better.

There are two versions of the patch, because NXP's `plat/imx/imx93/src.c` is older and the upstream patch does not apply to it:

| Version                | For                                                | Checked                                                                                                                                                                             |
| ---------------------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0001-fix-imx93-…`     | upstream TF-A, Gerrit                              | Applies to upstream and compiles                                                                                                                                                    |
| `nxp-lf_v2.14-imx93-…` | NXP `imx-atf`: the board test and the pull request | Applies to NXP's file in releases 6.18.20-2.0.0 and 6.18.37-2.1.0, which is the same. That file compiles in the upstream tree. NXP's full tree builds with it at `lf-6.18.20-2.0.0` |

The board test therefore used the NXP version, and the upstream commit message says so.

### Building the patched boot image

**Yocto is not required.** TF-A is one file, `bl31.bin`, inside the boot image. The second container of the image holds `bl31.bin`, U-Boot and OP-TEE. The
first holds the ELE firmware and SPL and does not change. Replacing only TF-A also keeps everything else the same, which makes the test a fair one.

_These steps come from NXP's recipes and `imx-mkimage` source. All five worked on an FRDM-i.MX93 on 30 December 2026._

The FRDM-i.MX93 used on 30 December boots release `lf-6.18.20-2.0.0` from the SD card. Use the TF-A and `imx-mkimage` versions of the release that the board
prints as `BL31: v2.14.1(release):…` at boot.

**1. Back up the current boot image**, on the board. It starts 32 KiB into the card, and U-Boot's saved environment starts at 7 MiB. Copy the
backup to another computer. That computer needs an SD card reader, which is the way back if the new image does not boot.

```sh
lsblk                                  # find the SD card, normally mmcblk1
dd if=/dev/mmcblk1 of=boot-old.bin bs=1k skip=32 count=7136
```

**2. Build TF-A**, on Linux with an AArch64 compiler. `SPD=opteed` matches NXP's recipe, because the image contains OP-TEE.

```sh
git clone --depth 1 --branch lf-6.18.20-2.0.0 https://github.com/nxp-imx/imx-atf
cd imx-atf
patch -p1 < nxp-lf_v2.14-imx93-wait-for-the-m33-to-be-reset-on-stop.patch
unset LDFLAGS
make PLAT=imx93 SPD=opteed BUILD_STRING=lf-6.18.20-2.0.0-m33stop \
  CROSS_COMPILE=aarch64-linux-gnu- bl31   # build/imx93/release/bl31.bin
```

**3. Take the old image apart and rebuild its second container**:

```sh
git clone --depth 1 --branch lf-6.18.20_2.0.0 https://github.com/nxp-imx/imx-mkimage
make -C imx-mkimage bin
imx-mkimage/mkimage_imx8 -soc IMX9 -extract boot-old.bin
ls -l extracted_imgs                   # app_container1_img1 is TF-A, img2 U-Boot, img3 OP-TEE
imx-mkimage/mkimage_imx8 -soc IMX9 -c \
  -ap imx-atf/build/imx93/release/bl31.bin a55 0x204E0000 \
  -ap extracted_imgs/app_container1_img2.bin a55 0x80200000 \
  -ap extracted_imgs/app_container1_img3.bin a55 0x96000000 \
  -out app-new.img
```

Compare the printed load addresses with those of the old image. Stop if they differ or if the old image does not have exactly these three parts.

**4. Put the new container in the same place.** The script finds it from the position of the old `bl31.bin`:

```sh
python3 - <<'EOF'
old = open("boot-old.bin", "rb").read()
new = open("app-new.img", "rb").read()
before = open("extracted_imgs/app_container1_img1.bin", "rb").read()
after = open("imx-atf/build/imx93/release/bl31.bin", "rb").read()
start = old.index(before) - new.index(after)
assert start % 1024 == 0 and old[start + 3] == new[3] == 0x87, "container not found"
image = old[:start] + new
assert len(image) < 7136 * 1024, "would overwrite the U-Boot environment"
open("boot-new.bin", "wb").write(image)
EOF
```

To check the method, repeat step 3 with the old `app_container1_img1.bin`. The result must match the old container byte for byte. The 40 bytes that follow the
image, `UUUBURN…END`, are a marker from NXP's `uuu` tool with the image length. They are not part of the image.

**5. Write it to the card and power-cycle.** Check the device name again first, because `dd` overwrites whatever it is given:

```sh
dd if=boot-new.bin of=/dev/mmcblk1 bs=1k seek=32 conv=fsync
```

At boot, the `BL31:` line must end in `m33stop`. To go back, write `boot-old.bin` the same way. If the board does not boot, do that from the other computer.

**With Yocto.** This suits a permanent fix or a pull request. Add the patch to a layer, such as `meta-consortium-imx9`:

```text
recipes-bsp/imx-atf/imx-atf_%.bbappend
recipes-bsp/imx-atf/files/nxp-lf_v2.14-imx93-wait-for-the-m33-to-be-reset-on-stop.patch
```

```bitbake
FILESEXTRAPATHS:prepend := "${THISDIR}/files:"
SRC_URI:append:mx93-generic-bsp = " file://nxp-lf_v2.14-imx93-wait-for-the-m33-to-be-reset-on-stop.patch"
```

Then build only the boot image, with the manifest of the board's own release (`imx-6.18.20-2.0.0.xml`):

```sh
MACHINE=imx93-11x11-lpddr4x-frdm bitbake imx-boot
```

The result is `imx-boot-imx93-11x11-lpddr4x-frdm-sd.bin-flash_singleboot` in `tmp/deploy/images/imx93-11x11-lpddr4x-frdm/`. Write it as in step 5. A newer
manifest also replaces U-Boot, OP-TEE and the ELE firmware, so do not use one to compare before and after. The `bl31-imx93.bin-optee` in the same directory can
be used in step 3 instead.

## Sending a pull request to NXP or ST

1. Fork the repository and branch from its newest release branch.
2. Change only the lines the problem needs. Our `.bbappend` files are workarounds, so turn them into edits of the original recipe or script.
3. Build or test the change against that branch, not only against Consortium.
4. In the description, link the evidence and say what was tested.

## After sending

- Put the link and date in the entry's **Status** in [Vendor Errata](vendor-errata.md) and update its table row.
- Keep our workaround until the pinned vendor version contains the fix. Then remove it and note the version that fixed it.
- If there is no reply after a month or so, add one polite comment with any new evidence.
- If the vendor disagrees, record their reason in the entry.

If AI tools helped with the analysis or patch, check the project's policy and tell the reviewers. Whoever signs off must understand the change and be able to defend it.
