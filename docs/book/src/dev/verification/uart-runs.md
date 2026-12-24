# UART hardware check

HWCHK-E1.1 builds firmware for FRDM-i.MX93 and STM32MP257F-DK. The MCU
first sends a 7E1 byte with hardware flow control and waits for the idle flag.
It then sends four 9N1 words, including words that differ only in bit 8.
The last stage sends 10,000 numbered 100-byte IPC payloads at 115200 baud
and receives them through the circular DMA ring. A CRC drop, wrong payload,
missing frame, or receive timeout fails the run.

Fit a local loopback before powering the board. Use pads or board test points
at the board's I/O voltage and disconnect any other driver on those signals.

| Board          | UART    | Jumper TX to RX        | Jumper RTS to CTS     |
| -------------- | ------- | ---------------------- | --------------------- |
| FRDM-i.MX93    | LPUART2 | UART2_TXD to UART2_RXD | SAI1_TXD0 to SAI1_TXC |
| STM32MP257F-DK | USART6  | PF13 to PF14           | PG5 to PF15           |

From the board's directory under `examples/melt-pot`, build the UART manifest
against the board's Linux BSP checkout.

```sh
CONSORTIUM_UART_CHECK=1 csti build --manifest Consortium.uart.toml --linux /path/to/bsp-linux --dist dist-uart
```

Boot with the generated device tree and ownership configuration. Copy
`dist-uart` and `scripts/hil/run.sh` to the board and run as root.

```sh
sh run.sh imx93 dist-uart
# On STM32MP257F-DK
sh run.sh stm32mp25 dist-uart
```

The runner allows 150 seconds for the million-byte transfer and grades the
firmware's `HIL E11 PASS` or `HIL E11 FAIL` line. Board runs are pending.
