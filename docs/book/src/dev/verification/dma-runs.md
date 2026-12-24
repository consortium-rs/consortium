# DMA hardware check

`HWCHK-E1.4` gathers three source ranges into one destination using a hardware
descriptor chain. FRDM-i.MX93 uses eDMA3 channel 23. STM32MP257F-DK runs the
same check with HPDMA3 channel 0 in SRAM2 and LPDMA channel 0 in LPSRAM3.
The firmware compares all nine destination words after each chain completes.

From the corresponding directory under `examples/melt-pot`, build against the
board's Linux BSP checkout.

```sh
CONSORTIUM_SCATTER_CHECK=1 csti build --manifest Consortium.scatter.toml --linux /path/to/bsp-linux --dist dist-scatter
```

Apply the generated platform ownership configuration and boot with the generated
device tree. On STM32MP25, merge the LPDMA channel and clock entries into the
OP-TEE tree and apply the LPSRAM3 RISAL grant. The staged
`stm32mp2-rif.dtsi.snippet` includes a device node for BSPs that omit LPDMA.
Copy `dist-scatter` and `scripts/hil/run.sh` to the board and run as root.

```sh
sh run.sh imx93 dist-scatter
# On STM32MP257F-DK:
sh run.sh stm32mp25 dist-scatter
```

The check logs `HIL E14 PASS` once all chains on the board pass.
