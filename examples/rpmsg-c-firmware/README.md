# Rust Linux client and C controller

The [Rust client](app/src/main.rs) discovers the controller by remoteproc
index, service and destination. The [OpenAMP callback](counter_service.h)
validates each [counter request](../rpmsg-common/) and replies to its source.

Build from the repository root for STM32MP257F-DK. Use a BSP kernel tree
with the non-secure M33 remoteproc ELF loader. Install CMake 3.x and Arm GNU
Toolchain with newlib nano. The Makefile uses the platform files from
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

For i.MX, the Linux profile and counter logic are shared. The C board port
still needs startup, MU interrupts, cache and memory setup, a resource table
and RPMsg name service. Register `rpmsg-raw` at 256 and use `counter_reply`
from `counter.h` with the SDK's receive callback. Stage the result as
`firmware/cm33.elf` on i.MX 93 or `firmware/cm7.elf` on i.MX 95. On i.MX 93
preserve the secure resource table and grant the non-secure controller access
to the MU, rings and buffers. Never install the DK ELF on an i.MX board.
