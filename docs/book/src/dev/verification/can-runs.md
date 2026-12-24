# CAN hardware check

`HWCHK-E1.5` runs internal CAN loopback on FRDM-i.MX93 (CAN1) and
STM32MP257F-DK (FDCAN1). It sends 1000 classic frames at 500 kbit/s and another
1000 CAN FD frames with 64-byte payloads and a 2 Mbit/s data phase.

The firmware queues bursts of 16 frames on i.MX 93 and eight on STM32MP25
before reading the RX FIFO. It alternates the two accepted identifiers to
check submission order, transmits a third identifier to exercise hardware
filtering, and compares every byte of each received frame. A PASS requires
all frames to arrive in order without overrun. Internal loopback requires no
jumpers or CAN transceivers.

From the corresponding directory under `examples/melt-pot`, build the CAN
manifest against the board's Linux BSP checkout.

```sh
CONSORTIUM_CAN_CHECK=1 csti build --manifest Consortium.can.toml --linux /path/to/bsp-linux --dist dist-can
```

Boot with the generated device tree and platform ownership configuration.
Copy `dist-can` and `scripts/hil/run.sh` to the board and run the check as root.

```sh
sh run.sh imx93 dist-can
# On STM32MP257F-DK:
sh run.sh stm32mp25 dist-can
```

The run reports `HIL E15 PASS` after both frame formats pass.
