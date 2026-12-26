# Rust Linux client and C controller

The [Rust client](app/src/main.rs) discovers the controller by remoteproc
index, service and destination. The [OpenAMP callback](counter_service.h)
validates each [counter request](../rpmsg-common/) and replies to its source.

Run the commands from the repository root. Set `KERNEL` to the matching
BSP kernel tree. Use CMake 3.x and Arm GNU Toolchain with GCC 12 or later
and newlib nano. The [common build rules](openamp.mk) compile OpenAMP and
generic libmetal from the pinned CubeMP2 tree for all three controllers.

## STM32MP257F-DK

Use the non-secure M33 remoteproc ELF loader. The Makefile uses the platform files from
CubeMP2's OpenAMP TTY project with [our own M33 application](stm32mp25/main.c).
It configures a private copy of libmetal and adapts the linker script under
`build/` to match the DK memory reservations.

```sh
git submodule update --init --recursive submodules/STM32CubeMP2
csti build --release --linux "$KERNEL" --manifest examples/rpmsg-c-firmware/Consortium.toml --dist dist-c-firmware
make -C examples/rpmsg-c-firmware/stm32mp25 DIST="$PWD/dist-c-firmware"
```

After [board preparation](../rpmsg-common/#board-profiles), run as root on the DK.

```sh
RPMSG_HIL=c-firmware sh scripts/hil/run.sh stm32mp25 dist-c-firmware
```

## FRDM-i.MX93 and FRDM-i.MX95

Set `board=imx93` for the M33 or `board=imx95` for the M7. Replace the
remoteproc index if necessary. The Linux device tree must give the mailbox
to remoteproc. On FRDM-i.MX95 use the
[RPMsg boot image and matching NXP DTS](../rpmsg-common/#frdm-imx95).

```sh
git submodule update --init --recursive submodules/mcux-devices-imx submodules/STM32CubeMP2
board=imx95
dist="$PWD/examples/rpmsg-c-firmware/dist-$board"
python3 scripts/hil/rpmsg/prepare.py "$board" c-firmware --index 0
csti build --release --linux "$KERNEL" \
  --manifest "examples/rpmsg-hil/$board/c-firmware/Consortium.toml" --dist "$dist"
make -C examples/rpmsg-c-firmware/imx9 BOARD="$board" DIST="$dist"
```

The last step stages `firmware/cm33.elf` or `firmware/cm7.elf` alongside
`app/rpmsg-counter-app`. Keep a separate dist directory for each board.
Copy it and `scripts/hil` to the target. Boot its generated DTB, then run
the matching command as root on that board.

```sh
RPMSG_HIL=c-firmware sh scripts/hil/run.sh imx93 dist-imx93
RPMSG_HIL=c-firmware sh scripts/hil/run.sh imx95 dist-imx95
```

The [bare-metal loop](imx9/main.c) polls MU1_B or MU7_B, drains RR1 and
services both virtqueues. It uses TR1 for notifications. Polling keeps this
small example busy while idle. It assumes Linux boots a fresh controller
through remoteproc. Restart firmware to renegotiate the transport.

| Board       | Vector address                               | Linux resource table | Vring pair                 | Buffer pool  |
| ----------- | -------------------------------------------- | -------------------- | -------------------------- | ------------ |
| FRDM-i.MX93 | `0x0ffe0000` secure, `0x0ffe2000` non-secure | `0x2001e000`         | `0xa4000000`, `0xa4008000` | `0xa4020000` |
| FRDM-i.MX95 | `0x00000000`                                 | `0x88220000`         | `0x88000000`, `0x88008000` | `0x88020000` |

On i.MX 93, [secure startup](imx9/secure.c) opens the MU clock and waits
for Linux to set DRIVER_OK. It copies status, negotiated features and the
two ring addresses to the non-secure image before handoff. The live table
stays in secure TCM block 30. On i.MX 95 the M7 reads the live table in DDR.
Both ports check the ring addresses and map the shared regions as non-cacheable.

### Test the linked ELFs

With `uv` installed, run these tests on the build host.

```sh
make -C examples/rpmsg-c-firmware/imx9 BOARD=imx93 test
make -C examples/rpmsg-c-firmware/imx9 BOARD=imx95 test
```

[The smoke test](imx9/smoke.py) executes the Arm images with Unicorn.
It checks the boot vectors and resource table, supplies Linux-style rings,
checks the name service announcement and sends a bad version followed by
the three counter requests. The test models MU registers and starts the
non-secure M33 vector explicitly at the TrustZone transition. Only the
hardware run can verify real access grants, cache behavior and mailbox timing.
