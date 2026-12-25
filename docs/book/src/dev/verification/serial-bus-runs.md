# SPI and I²C hardware checks

The STM32MP257F-DK firmware runs both checks from `Consortium.serial_buses.toml`.
Use a fixture with access to the assigned pads and disconnect any other drivers
before attaching the jumpers.

| Check         | Connection                                                          |
| ------------- | ------------------------------------------------------------------- |
| SPI1 loopback | PD9 (MOSI) to PD1 (MISO). Observe PD11 for SCK.                     |
| I²C clock     | PA3 (I2C1 SCL) to PG1 (I2C3 SCL). Pull up to the shared I/O supply. |
| I²C data      | PA2 (I2C1 SDA) to PG2 (I2C3 SDA). Pull up to the shared I/O supply. |

Build from `examples/melt-pot/stm32mp25` against the board BSP, boot with the
generated device tree and ownership configuration, then copy the dist directory
and `scripts/hil/run.sh` to the board.

```sh
CONSORTIUM_SERIAL_BUS_CHECK=1 csti build --manifest Consortium.serial_buses.toml \
  --linux /path/to/bsp-linux --dist dist-serial-buses
sh run.sh stm32mp25 dist-serial-buses
```

- **HWCHK-E1.2** sends and compares 8-, 16-, and 32-bit SPI1 frames over HPDMA.
  The runner grades `HIL E12`. A two-instance SPI target run still needs a
  fixture with chip select wired to the target.
- **HWCHK-E1.3** connects the I2C1 controller to the I2C3 target. It runs a
  seven-bit DMA write and repeated-start read, then reads the same payload
  from a ten-bit target. The runner grades `HIL E13`. To measure another mode
  on the scope, change I2C1's `frequency` to 100,000 or 1,000,000 Hz and rebuild.
  Check the SCL rise and fall times before using 1 MHz.

Board runs are pending. The first i.MX run needs a separate fixture and manifest.
