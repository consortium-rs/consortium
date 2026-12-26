# C Linux client and Rust controller

[main.c](main.c) sends three [counter requests](../rpmsg-common/) through
Linux rpmsg_char. The [Rust firmware](mcu/src/main.rs) receives the first
request on connection and replies through a typed transceiver.

Build for STM32MP257F-DK from the repository root. Set `KERNEL` to a BSP
Linux tree with the DK's M33 remoteproc and RPMsg reservations. Run Make
after staging the Rust firmware.

```sh
csti build --release --linux "$KERNEL" --manifest examples/rpmsg-c-linux/Consortium.toml --dist dist-c-linux
make -C examples/rpmsg-c-linux CC=aarch64-linux-gnu-gcc DIST="$PWD/dist-c-linux"
```

After [board preparation](../rpmsg-common/#board-profiles), run as root on the DK.

```sh
RPMSG_HIL=c-linux sh scripts/hil/run.sh stm32mp25 dist-c-linux
```

For a manual exchange on a freshly booted controller, run
`dist-c-linux/app/rpmsg-counter-c /dev/rpmsgN` with the node matching
`name=rpmsg-raw`, `dst=256` and the target remoteproc under
`/sys/class/rpmsg`. The device number can change on every boot.
