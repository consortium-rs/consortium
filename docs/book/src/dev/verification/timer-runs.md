# Timer hardware check

`HWCHK-E1.6` drives one quadrature cycle with two GPIO outputs and expects
four counts in either direction. The STM32MP25 run then measures the interval
between two driven rising edges with asynchronous input capture. The i.MX 93
run checks that a software-triggered one-shot raises the TPM overflow flag.

| Board          | Phase A jumper                    | Phase B jumper                    |
| -------------- | --------------------------------- | --------------------------------- |
| STM32MP257F-DK | PF13 to PI7 (TIM2_CH1)            | PF14 to PF15 (TIM2_CH2)           |
| FRDM-i.MX93    | GPIO_IO05 to GPIO_IO04 (TPM3_CH0) | GPIO_IO06 to GPIO_IO20 (TPM3_CH1) |

Use the board schematic to locate the pads and fit the jumpers with power off.
From the corresponding `examples` board directory, build the timer
manifest against the board's Linux BSP checkout.

```sh
csti build --manifest hil/timer/Consortium.toml --linux /path/to/bsp-linux --dist dist-timer
```

Boot with the generated device tree and apply the generated platform ownership
configuration. Copy `dist-timer` and `scripts/hil/run.sh` to the board, then
run the board check as root.

```sh
sh run.sh stm32mp25 timer dist-timer
# Or on FRDM-i.MX93:
sh run.sh imx93 timer dist-timer
```

The firmware logs `HIL E16 PASS` after both checks on its board. A failure
includes the measured quadrature delta, a capture timeout, a capture tick
count, or a missing overflow flag. Wire-level i.MX pulse timing can be checked
on a routed TPM output using a scope.
