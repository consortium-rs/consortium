# Board pin reference

Use the **physical pin number** printed in the first column. Find pin 1 on
the PCB before counting. On each two-row header, pins 1 and 2 face each
other, followed by 3 and 4. For example, pin 8 is PF13 on the DK and
GPIO_IO14 on both FRDM boards. The number in a GPIO name is a pad index.

See the [connector map](index.md#header-wiring) to locate the headers and
the [suite jumpers](index.md#expansion-header-jumpers) for suite-specific wiring. Power down before changing jumpers. Check the I/O
voltage, board switches, Linux pinctrl and firmware grants before driving
a signal. A routed pad can already have an owner.

## 40-pin expansion headers

CN5 is on the STM32MP257F-DK. P11 and J19 are the EXPI headers on
FRDM-IMX93 and FRDM-IMX95. The DK column gives one function per pad.
The two FRDM columns give the schematic net names. Strip `XPI_` from a
J19 signal to get the pad name used in `Consortium.toml`.

**Leave pins 1, 2, 4 and 17 open for signal loopbacks.** All three headers
have ground on pins 6, 9, 14, 20, 25, 30, 34 and 39.

| Pin | DK CN5 | DK function | IMX93 P11 | IMX95 J19     |
| --: | ------ | ----------- | --------- | ------------- |
|   1 | 3.3 V  | —           | 3.3 V     | 3.3 V         |
|   2 | 5 V    | —           | 5 V       | 5 V           |
|   3 | PZ3    | I2C8_SDA    | GPIO_IO02 | XPI_GPIO_IO02 |
|   4 | 5 V    | —           | 5 V       | 5 V           |
|   5 | PZ4    | I2C8_SCL    | GPIO_IO03 | XPI_GPIO_IO03 |
|   6 | GND    | —           | GND       | GND           |
|   7 | PF11   | RCC_MCO_1   | GPIO_IO04 | XPI_GPIO_IO04 |
|   8 | PF13   | USART6_TX   | GPIO_IO14 | XPI_GPIO_IO14 |
|   9 | GND    | —           | GND       | GND           |
|  10 | PF14   | USART6_RX   | GPIO_IO15 | XPI_GPIO_IO15 |
|  11 | PG5    | USART6_RTS  | GPIO_IO17 | XPI_GPIO_IO17 |
|  12 | PD2    | SAI4_SCK_A  | GPIO_IO18 | XPI_GPIO_IO18 |
|  13 | PZ9    | GPIO        | GPIO_IO27 | XPI_GPIO_IO27 |
|  14 | GND    | —           | GND       | GND           |
|  15 | PZ0    | TIM8_CH1    | GPIO_IO22 | XPI_GPIO_IO22 |
|  16 | PZ1    | TIM8_CH2    | GPIO_IO23 | XPI_GPIO_IO23 |
|  17 | 3.3 V  | —           | 3.3 V     | 3.3 V         |
|  18 | PZ6    | TIM8_CH3    | GPIO_IO24 | XPI_GPIO_IO24 |
|  19 | PC7    | SPI6_MOSI   | GPIO_IO10 | XPI_GPIO_IO10 |
|  20 | GND    | —           | GND       | GND           |
|  21 | PC4    | SPI6_MISO   | GPIO_IO09 | XPI_GPIO_IO09 |
|  22 | PZ7    | GPIO        | GPIO_IO25 | XPI_GPIO_IO25 |
|  23 | PF7    | SPI6_SCK    | GPIO_IO11 | XPI_GPIO_IO11 |
|  24 | PF4    | SPI6_NSS    | GPIO_IO08 | XPI_GPIO_IO08 |
|  25 | GND    | —           | GND       | GND           |
|  26 | PZ5    | SPI8_SCK    | GPIO_IO07 | XPI_GPIO_IO07 |
|  27 | PF0    | I2C2_SDA    | GPIO_IO00 | XPI_GPIO_IO00 |
|  28 | PF2    | I2C2_SCL    | GPIO_IO01 | XPI_GPIO_IO01 |
|  29 | PC10   | TIM8_CH4    | GPIO_IO05 | XPI_GPIO_IO05 |
|  30 | GND    | —           | GND       | GND           |
|  31 | PH8    | TIM5_CH1    | GPIO_IO06 | XPI_GPIO_IO06 |
|  32 | PA5    | TIM2_CH4    | GPIO_IO12 | XPI_GPIO_IO12 |
|  33 | PA1    | TIM4_CH2    | GPIO_IO13 | XPI_GPIO_IO13 |
|  34 | GND    | —           | GND       | GND           |
|  35 | PD0    | SAI4_FS_A   | GPIO_IO19 | XPI_GPIO_IO19 |
|  36 | PF15   | USART6_CTS  | GPIO_IO16 | XPI_GPIO_IO16 |
|  37 | PZ8    | GPIO        | GPIO_IO26 | XPI_GPIO_IO26 |
|  38 | PD1    | SAI4_SD_A   | GPIO_IO20 | XPI_GPIO_IO20 |
|  39 | GND    | —           | GND       | GND           |
|  40 | PB5    | SAI4_SD_B   | GPIO_IO21 | XPI_GPIO_IO21 |

## Selecting alternate functions

Functions below are mux options. Choose one function per pad. The
[onboard I²C inventory](index.md#onboard-i²c-ownership) lists devices
that can prevent a controller from being reassigned.

### STM32MP257F-DK

- **FDCAN3** uses PD2 TX (12) and PD1 RX (38) in the wired suite. This
  replaces the SAI4 functions on those pins. Use an external CAN transceiver.
- **TIM8** captures CH1 on PZ0 (15) and CH2 on PZ1 (16). The timer suite
  drives PF13 (8) and PF14 (10) as GPIO, so remove the USART6 loopback.
- **SPI6** uses MOSI (19), MISO (21), SCK (23) and NSS (24). The serial
  bus suite also connects I²C2 SDA (27) to I²C8 SDA (3) and SCL (28) to
  SCL (5). See [serial bus wiring](index.md#serial-buses) before connecting.

### FRDM-IMX93 and FRDM-IMX95

The numbers in each row follow the signal order shown. These options are
common to both SoCs unless the board column limits them.

| Board | Peripheral | Signals in order     | Physical pins  |
| ----- | ---------- | -------------------- | -------------- |
| Both  | LPUART3    | TX, RX, RTS_B, CTS_B | 8, 10, 11, 36  |
| Both  | LPI2C4     | SDA, SCL             | 3, 5           |
| Both  | LPI2C5     | SDA, SCL             | 27, 28         |
| Both  | LPSPI3     | SOUT, SIN, SCK, PCS0 | 19, 21, 23, 24 |
| Both  | TPM4       | CH0, CH1             | 29, 40         |
| Both  | CAN2       | TX, RX               | 22, 13         |
| IMX95 | CAN4       | TX, RX               | 7, 29          |
| IMX95 | CAN5       | TX, RX               | 15, 16         |

On IMX93, pin 7 shares GPIO_IO04 with the green LED. The DMA and platform
probes keep LPI2C4 unmuxed. They do not exercise pins 3 and 5.
On IMX95, [expander selectors](index.md#frdm-10-pin-headers) switch the
UART3 and CAN2/CAN5 routes between onboard peripherals and GPIO. Check
their state before using J19. CAN TX/RX are logic signals. Connect a CAN
peer at the transceiver as described in [wired IPC](index.md#wired-ipc-com-a3).

## FRDM custom headers

**Pins 8 and 10 carry CAN_H and CAN_L on P12 and J2. Never short them
with a UART loopback jumper.** The UART pair is on P11 or J19.

| Pin | FRDM-IMX93 P12 | FRDM-IMX95 J2 |
| --: | -------------- | ------------- |
|   1 | VDD_3V3        | VCC_EXT_3V3   |
|   2 | VDD_5V         | VCC_EXT_5V0   |
|   3 | ADC_IN0        | ADC_IN0       |
|   4 | ADC_IN1        | ADC_IN1       |
|   5 | I3C_INT        | I2C_INT       |
|   6 | GND            | GND           |
|   7 | I3C_SCL        | I2C_SCL       |
|   8 | CAN_H          | CAN_H         |
|   9 | I3C_SDA        | I2C_SDA       |
|  10 | CAN_L          | CAN_L         |

P12 labels the shared I²C/I3C signals with the I3C prefix.
Check the schematic and BSP for the controller behind each net before assigning it.

## Sources

Board routing follows the STM32MP257F-DK manual UM3385 (CN5), FRDM-IMX93
manual UM12181 (P11 and table 10 for P12) and FRDM-IMX95 manual UM12472
(J19 and table 22 for J2). The alternate functions use the repository's
`stm32mp25.json`, `mimx93.json` and `mimx95.json` under
`crates/consortium-data/database/signal/`. Check the exact package and
board revision before applying these mappings to another design.
