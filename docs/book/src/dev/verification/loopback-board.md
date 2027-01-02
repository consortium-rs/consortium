# Loopback Board Specification

_Superseded on 2027-01-02 by the [header test board](header-test-board.md). Nothing was drawn or ordered. Its pin data, CAN and mechanics sections still apply._

A small board that plugs onto the 40-pin header and replaces the loose
[suite jumpers](index.md#expansion-header-jumpers). A microcontroller closes the links for each suite over USB.
The board also carries a USB-UART bridge, a CAN peer, and the CAN transceiver that the STM32MP257F-DK lacks.
One design serves two boards:

| Board          | Header | Used for                                          |
| -------------- | ------ | ------------------------------------------------- |
| STM32MP257F-DK | CN5    | UART, timer, SPI and I²C loopbacks, CAN, UART IPC |
| FRDM-IMX93     | P11    | UART and timer loopbacks, UART IPC                |

The FRDM-IMX95 has no suite that needs it. Its CAN and the i.MX93's use their own transceivers.

## Rules

1. Every signal passes through its own analog switch, except the four 10 kΩ probes. With the board unpowered, in reset or unprogrammed, all switches are open.
2. The board runs from its own USB connector. From the header it takes only signals and ground: pins 1, 2, 4 and 17
   (3.3 V and 5 V) stay unconnected.
3. Unused header pins stay unconnected.
4. Plug or unplug the board only with the devkit's power off. Links may change while the devkit is on, but only between suites.
5. Program the microcontroller **before** plugging the board onto a devkit. The ROM bootloader may drive pins that control switches.

## Links

| Link          | Pins     | DK signals         | i.MX93 signals | In series | Control |
| ------------- | -------- | ------------------ | -------------- | --------- | ------- |
| `uart-data`   | 8–10     | PF13 TX, PF14 RX   | IO14, IO15     | 330 Ω     | PB0     |
| `uart-flow`   | 11–36    | PG5 RTS, PF15 CTS  | IO17, IO16     | 330 Ω     | PB1     |
| `spi`         | 19–21    | PC7 MOSI, PC4 MISO | No suite       | 150 Ω     | PB2     |
| `timer-dk-a`  | 8–15     | PF13 to PZ0        | No suite       | 330 Ω     | PB3     |
| `timer-dk-b`  | 10–16    | PF14 to PZ1        | No suite       | 330 Ω     | PB4     |
| `timer-imx-a` | 31–29    | No suite           | IO06 to IO05   | 330 Ω     | PB5     |
| `timer-imx-b` | 26–40    | No suite           | IO07 to IO21   | 330 Ω     | PB6     |
| `i2c-clock`   | 40–5     | PB5, PZ4           | No suite       | 0 Ω       | PB7     |
| `i2c-data`    | 27–3     | PF0, PZ3           | No suite       | 0 Ω       | PB10    |
| `can-tx`      | 12 to U7 | PD2                | Not used       | 0 Ω       | PB11    |
| `can-rx`      | 38 to U7 | PD1                | Not used       | 330 Ω     | PB12    |
| `bridge-rx`   | 8 to U1  | PF13 TX            | IO14 TX        | 330 Ω     | PB13    |
| `bridge-tx`   | 10 to U1 | PF14 RX            | IO15 RX        | 330 Ω     | PB14    |

The DK and i.MX93 columns name the devkit's signals. The Control column names pins of U1, this board's microcontroller.

The switches carry at most 25 mA. If two 3.3 V outputs oppose each other, 330 Ω limits the current to 10 mA and
150 Ω to 22 mA. The I²C links have no such limit, so the firmware probes them first (see below).
Check the SPI value against the clock rate measured in step 1.8.

| Suite                      | Links                          |
| -------------------------- | ------------------------------ |
| UART driver, platform      | `uart-data`, `uart-flow`       |
| Runtime GPIO on the DK     | `uart-data`                    |
| Timer on the DK            | `timer-dk-a`, `timer-dk-b`     |
| Timer on the i.MX93        | `timer-imx-a`, `timer-imx-b`   |
| Runtime GPIO on the i.MX93 | `timer-imx-a`                  |
| SPI and I²C                | `spi`, `i2c-clock`, `i2c-data` |
| Wired UART                 | `bridge-rx`, `bridge-tx`       |
| Wired CAN on the DK        | `can-tx`, `can-rx`             |

**The firmware must refuse these combinations:**

- On pins 8 and 10, only one group at a time: `uart-data`, the two `timer-dk` links, or the two `bridge` links.
- On pin 40, `timer-imx-b` or `i2c-clock`, not both.

## Switches

U2 to U5 are **TMUX1511** quad switches in TSSOP-14 (PW). That makes 16 channels: 13 for the links and 3 spare.

| Property       | Data sheet                                      | Meaning here                                    |
| -------------- | ----------------------------------------------- | ----------------------------------------------- |
| Supply         | 1.5–5.5 V                                       | Board 3.3 V                                     |
| On-resistance  | 2 Ω typical, 4.5 Ω maximum                      | Negligible beside the series resistors          |
| Control        | High closes the switch; 6 MΩ internal pull-down | Add 100 kΩ to ground on every control line      |
| Without supply | Isolates up to 3.6 V, at most 2 µA leakage      | A running devkit cannot feed an unpowered board |
| Current        | 25 mA continuous                                | Sets the smallest series resistor               |

Each needs 100 nF at its supply pin. Tie the spare control pins to ground.

The ADG2128 crosspoint was considered and rejected. At ±5 V its signal range ends below 3.3 V, so it needs 12 V. It has no specified
protection without power, and its eight Y lines cannot hold the loopbacks, the UART bridge and CAN together.

## Microcontroller

U1 is an **STM32G0B1CBT6** (LQFP48). It has USB, two FDCAN controllers and six USARTs.

| Function                 | Pins               |
| ------------------------ | ------------------ |
| Switch controls          | PB0–PB7, PB10–PB14 |
| USB                      | PA11, PA12         |
| UART bridge, USART2      | PA2 TX, PA3 RX     |
| CAN peer, FDCAN1         | PB9 TX, PB8 RX     |
| Voltage probes           | PA0, PA1, PA6, PA7 |
| 8 MHz crystal            | PF0, PF1           |
| Programming (SWD), BOOT0 | PA13, PA14         |
| Status LED               | PA5                |

- The crystal gives CAN FD an accurate clock. USB alone would not need it.
- J5 is the programming header: 3.3 V, SWDIO, SWCLK, NRST, GND.
- **Probes:** pins 40, 5, 27 and 3 each reach an ADC input through 10 kΩ. Before closing an I²C link the
  firmware checks that both ends read high, and refuses otherwise. This would have caught the short on pin 28.
  Pin 40 has no pull-up of its own, so check it with U1's internal pull-up enabled.

### Firmware

One USB device with two serial ports, one for commands and one for the UART bridge, and a CAN interface that Linux sees as
SocketCAN (the `gs_usb` protocol). [`wired.py`](https://github.com/consortium-rs/consortium/blob/main/scripts/hil/wired.py) can then use the bridge and
the CAN peer unchanged.

Commands are lines of text:

| Command                   | Effect                                                   |
| ------------------------- | -------------------------------------------------------- |
| `suite <name>`            | Opens everything, probes, then closes that suite's links |
| `on <link>`, `off <link>` | Changes one link, within the refused combinations        |
| `off`                     | Opens everything                                         |
| `status`                  | Lists the closed links and the probe voltages            |

Each command answers `OK` or `ERR <reason>`. The firmware opens everything when USB disconnects, and a watchdog resets it if it
hangs. The pull-downs then open the switches.

- **Open:** let `run.sh` send `suite <name>` before each run. It needs the devkit's kernel to have the USB serial driver
  (`cdc_acm`) if the board plugs into the devkit, and `gs_usb` for the CAN peer. macOS has no SocketCAN, so the CAN
  peer needs a Linux host.
- **Open:** where the firmware lives in the repository, and whether it starts from existing `gs_usb` firmware. Check its license first.

## Power

USB-C, device only: 5.1 kΩ from each CC pin to ground, and ESD protection on the data lines. A 3.3 V regulator of at least 300 mA
supplies U1, the switches and both transceivers' logic. The transceivers' 5 V comes straight from USB.

- **Open:** the transceivers need a minimum of 4.5 V. Measure the USB voltage at the board with both of them sending.

## I²C

Read from ST's MB1605C design files and UM3385:

- Pins 27 and 28 (R31, R32) and pins 3 and 5 (R246, R245) each have a **1.5 kΩ pull-up to `VDDIO`** on the DK.
- `VDDIO` is BUCK4, 3.3 V. Both buses therefore share one level.

So the board needs **no level shifter and no pull-ups** on these links. The clock link uses pin 40, which has no pull-up of its own, so it relies on
the 1.5 kΩ on pin 5. The data link puts two 1.5 kΩ in parallel, 750 Ω. A low output then sinks about 4 mA, above the 3 mA that I²C
specifies for 400 kHz. **Do not add more pull-ups.** Check that a low stays under 0.4 V.

**Why pin 40 and not 28:** pin 28 is I2C2's usual clock pin, but it is shorted to ground (2–5 Ω) on the board tested, a
fault of that board. Pins 3, 5 and 27 read 3.3 V there (30 December).

I2C2 also reaches the HDMI bridge, the camera and the display connector. Unplug the camera and touch
accessories, as for the [serial bus suite](index.md#serial-buses).

## CAN

U6 and U7 are **TJA1051T/3** transceivers, the same type as on the FRDM-IMX93. They take 3.3 V logic from a separate
supply pin. KiCad has the symbol, in SOIC-8. U7 serves the devkit. U6 belongs to U1, the peer. Both sit on one bus, so the
DK's wired CAN suite needs no cable.

| Pin | Name | U7, devkit                           | U6, peer                    |
| --- | ---- | ------------------------------------ | --------------------------- |
| 1   | TXD  | Header 12 through `can-tx`           | PB9                         |
| 2   | GND  | Ground                               | Ground                      |
| 3   | VCC  | USB 5 V, with 100 nF and 10 µF       | Same                        |
| 4   | RXD  | Header 38 through 330 Ω and `can-rx` | PB8                         |
| 5   | VIO  | Board 3.3 V, with 100 nF             | Same                        |
| 6   | CANL | Bus                                  | Bus                         |
| 7   | CANH | Bus                                  | Bus                         |
| 8   | S    | 10 kΩ to ground, test point          | 10 kΩ to ground, test point |

- J2 is a 3-pin screw terminal, 5.08 mm: CANH, GND, CANL, with ESD protection (NUP2105L). It connects the i.MX boards, which
  use their own transceivers.
- **Termination:** two 120 Ω resistors, each with its own 2-pin jumper, J3 and J4. Fit both when the DK is tested alone. Fit one when
  a terminated board is connected at J2.
- Add a 10 kΩ pull-up from each TXD to VIO, so the bus stays idle while `can-tx` is open or U1 is in reset.
- The suites run at 500 kbit/s, and 2 Mbit/s in the FD data phase.
- **Open:** confirm the FD data rate and pin limits in NXP's current data sheet for the exact part ordered.

**A second possible peer.** Linux on the FRDM-IMX93 can run `wired.py` on its own CAN2, which P12
exposes on a 2.54 mm header: 8 CAN_H, 10 CAN_L, 6 GND, as its layout confirms. Its device tree must leave `flexcan2` enabled, as
`references/dts` does. Not tried yet.

## Other parts

- J1: 2 × 20 socket, 2.54 mm, on the **bottom**. Prefer a type with 8.5 mm or more of body height.
- A power LED with 1 kΩ on 3.3 V, and the status LED on PA5.
- Labelled test points on 3, 5, 8, 10, 12, 15, 16, 19, 21, 27, 38, 40, CANH, CANL, 3.3 V, 5 V, and two on GND.

## Mechanics

Both headers sit at a board edge, but on opposite sides of their pins (MB1605C and LAY-94611 layouts):

| Board      | Column at the edge         | Beyond the odd pins  | Beyond the even pins |
| ---------- | -------------------------- | -------------------- | -------------------- |
| DK         | Odd, 2.8 mm from the edge  | Free space           | The DK's own parts   |
| FRDM-IMX93 | Even, 2.2 mm from the edge | The FRDM's own parts | Free space           |

**Extend the board beyond the odd pins.** It then hangs outside the DK, and lies over the FRDM like a Raspberry Pi HAT.
On the FRDM it covers USB-C P2, P15, the Wi-Fi module and part of HDMI P5. Keep it within 35 mm of the header, put
nothing tall on its bottom side, and measure the height of those parts against the socket.

- Two layers, 1.6 mm, ground on the bottom. **Open:** about 70 × 35 mm, to be confirmed by a trial placement.
- Put the USB connector and J2 on the edge away from the devkit.
- Keep CANH and CANL together, with U6 and U7 close to J2. Route the USB data lines as a pair.
- **Check the socket's mirroring.** It sits on the bottom, so seen from above its pin 1 must land on the
  devkit's pin 1, with pin 2 beside it. Print the layout at 1:1 and lay it on both headers before ordering.
- Mark pin 1 on both sides.
- **Open:** check both devkit headers for solder. A socket will not fit over tinned pins.

## Bring-up

1. No USB, not on a devkit: no short between 3.3 V, 5 V and ground, and no link between any two header signals.
2. USB connected: check 3.3 V, then program U1. After reset, all links must still be open.
3. Send `on` for one link at a time. Check that only that link closes, at the resistance above plus a few ohms. Check that every refused
   combination is refused.
4. Hold U1 in reset, then unplug USB. All links must open both times.
5. With J3 and J4 fitted, measure CANH to CANL without power: 60 Ω.
6. On the devkit, all links open: it boots, with this board's USB connected and without it.
7. Run the UART driver suite first, because it has already passed with loose jumpers on the DK.

## Sources

- STM32MP257F-DK: UM3385 rev 2 (table 24, power supplies) and ST's MB1605C design files of 2024-06-03, read with KiCad 10.
- FRDM-IMX93: UM12181 rev 3 and NXP's LAY-94611 rev B2 layout. All eight P11 signals used here run straight to the processor.
- Header signals: [Board pin reference](board-pins.md).
- Transceiver: NXP's [TJA1051 data sheet](https://mouser.com/datasheet/2/302/TJA1051-119511.pdf) for pins 5 and 8 and the 5 V supply.
- Switches: TI's [TMUX1511 data sheet](https://www.ti.com/lit/ds/symlink/tmux1511.pdf), SCDS390B.
- Microcontroller: ST's [STM32G0B1 data sheet](https://www.st.com/resource/en/datasheet/stm32g0b1cb.pdf), DS13560 rev 6.
- Rejected crosspoint: Analog Devices' ADG2128 data sheet, rev E.
