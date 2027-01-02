# Header Test Board

_Draft requirements, 2027-01-02. Tracked as [MNT-B4](../roadmap/maintenance.md#mnt-b-hardware-automation). Nothing is drawn or ordered._

The board replaces hand-placed jumper wires on a kit's 40-pin header with connections set over USB, so function demos can run
from a script. One identical board serves each of three kits: STM32MP257F-DK, FRDM-IMX93 and FRDM-IMX95.

Version 1 uses three CH446Q analog switch chips, a USB microcontroller and a USB-UART. It has no FPGA. CAN FD runs on a shared
CANH/CANL bus with one external USB adapter.

It supersedes the [loopback board](loopback-board.md) specified on 30 December, which was never drawn.

**The [review](#review) found problems to solve before a schematic.**

## Goals

Show that each header function works. Measuring its performance is not a goal.

- Connect signal pins of one kit to each other, or to a test device on the board, with no manual wiring.
- Demonstrate GPIO, UART, I²C, SPI, SAI and CAN FD.
- Run every test from a script on the test PC.
- Use the same board design for all three kits.

**Not covered:** high-speed signals, timing or signal-quality measurement, error injection, connecting the headers of two kits
except over CAN, switching or supplying power to a kit, and a USB-CAN interface on the board.

## Kits

The three headers share one layout: 28 signal pins and 12 power or ground pins. See the [board pin reference](board-pins.md).

| Kit            | Header | I/O voltage                       | CANH/CANL on the kit | Setup                                                                                                                             |
| -------------- | ------ | --------------------------------- | -------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| STM32MP257F-DK | CN5    | 3.3 V                             | No                   | Fit this board's CAN transceiver. Avoid pins 27 and 28, which the touch panel, camera and HDMI share.                             |
| FRDM-IMX93     | P11    | 3.3 V                             | P12 pins 8 and 10    | Keep SW3[1] and SW3[2] on for CAN. SW4 switches the kit's own termination.                                                        |
| FRDM-IMX95     | J19    | 3.3 V by design, not yet measured | J2 pins 8 and 10     | Set the [select lines](index.md#frdm-10-pin-headers) for SPI, UART and CAN. Low selects the peripheral and high selects the GPIO. |

## Requirements

| ID  | Requirement                                                                                      | Priority |
| --- | ------------------------------------------------------------------------------------------------ | -------- |
| F1  | Connect any of the 28 signal pins to any other, with up to eight separate nets at once           | Must     |
| F2  | Connect to the test PC through one USB cable, apart from the CAN adapter and a 5 V power adapter | Must     |
| F3  | Provide a USB-UART with TX, RX, RTS and CTS, routed through the matrix                           | Must     |
| F4  | Provide CANH/CANL for the STM32MP257F-DK through a CAN FD transceiver routed through the matrix  | Must     |
| F5  | Sense pin voltage and verify each connection with two microcontroller pins                       | Must     |
| F6  | Reset the kit from the test PC                                                                   | Should   |
| F7  | Provide an I²C EEPROM and an SPI flash as real test devices                                      | Should   |
| P1  | Open all switches at power-up, on reset and when contact with the test PC is lost                | Must     |
| P2  | Keep the header's 3.3 V and 5 V pins out of the matrix, and only sense them                      | Must     |
| P3  | Power the board on before the kit, and off after it                                              | Must     |
| P4  | Support 1.8 V and 3.3 V logic on the UART, CAN, EEPROM and flash until FRDM-IMX95 is measured    | Must     |
| S1  | Load, verify and clear named topologies from the command line                                    | Must     |
| S2  | Reject any topology that joins two outputs, using a pin map for each kit                         | Must     |
| S3  | Open every switch before applying a new topology                                                 | Must     |

## Design

The matrix joins header pins by connecting them to the same one of eight shared nets. It uses 42 of its 48 connections:

| Use                         | Connections |
| --------------------------- | ----------- |
| Kit header signals          | 28          |
| USB-UART                    | 4           |
| SPI flash                   | 4           |
| CAN transceiver TXD and RXD | 2           |
| Microcontroller sense pins  | 2           |
| I²C EEPROM                  | 2           |
| Spare                       | 6           |

- **Switch supply:** +5 V only, with unfitted space for a −5 V charge pump. See [power](#power).
- **Path resistance:** each connection crosses two switches, typically 240 Ω and at most 370 Ω at 25 °C, or 450 Ω at 85 °C. Series resistors add to this.
- **Series resistors:** about 50 Ω on every header pin except the I²C pins, and on the UART, CAN logic and sense lines. A path between two of these has about 100 Ω.
- **CAN:** a TJA1051T/3 transceiver with switchable termination. The bus needs 120 Ω at its two ends only.
- **PCB:** four layers, about 100 × 120 mm, parts on one side.

### Power

```text
USB 5 V ------+
              +--> power mux --> +5 V rail --+--> 3x CH446Q VDD
5 V adapter --+                              +--> CAN transceiver
                                             +--> 3.3 V regulator --> MCU, USB-UART, EEPROM, flash
                                             +..> charge pump (not fitted) ..> VEE

CH446Q VEE -- 0 ohm link -- ground -- kit ground
```

The PRD asked for +5 V and −7 V. **Version 1 uses +5 V only**, which the data sheet lists as a recommended supply. The cost is a higher path resistance.

- **Two sources:** the board runs from USB or the adapter, so unplugging the PC does not remove its power. The mux keeps the sources from feeding each other.
- **The kit:** it keeps its own supply and shares only ground. Its 3.3 V and 5 V header pins are measured through large resistors.
- **Start-up:** `RST` is pulled up to +5 V, which holds every switch open. The microcontroller releases it through a transistor once it has checked the rail. A
  watchdog or a reset lets `RST` rise again.
- **Signals below ground:** with `VEE` at ground, a signal may go only 0.5 V below it.

#### Signals at +5 V

| Function           | Effect of the higher resistance                                                                                                   |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| GPIO and UART      | None expected                                                                                                                     |
| SPI and SAI        | Edges of up to about 180 ns, against half a clock period of 500 ns for SPI at 1 MHz and 325 ns for SAI at 48 kHz. Check SAI first |
| I²C                | Each line needs two nets, as below                                                                                                |
| CAN FD at 2 Mbit/s | The main risk: the same edges fill a good part of a 500 ns bit                                                                    |

The edge time is an estimate for 470 Ω and 170 pF.

**I²C uses two nets per line.** The DK pulls its I²C lines up with 1.5 kΩ, and a low level should stay under 0.99 V. Closing two nets in parallel halves the
resistance. The estimates assume the sending chip pulls down to 0.4 V:

| Connection        | Low level at 25 °C | Low level at 85 °C |
| ----------------- | ------------------ | ------------------ |
| One net per line  | 0.97 V             | 1.07 V             |
| Two nets per line | 0.72 V             | 0.78 V             |

An I²C topology then takes four of the eight nets. The PC tool does this by itself and refuses an I²C line on one net.

#### Adding −5 V later

Leave space for an inverting charge pump, its capacitors and a Schottky diode from `VEE` (anode) to ground (cathode). The TPS60403 and LM2776 are candidates;
check their data sheets before drawing the footprint. Route a divider from `VEE` to a microcontroller input, referred to 3.3 V so that the input stays positive.

Fit them if the prototype shows that CAN FD needs a lower resistance. **Remove the 0 Ω link first**, because it shorts the pump's output to ground. Hold `RST` high until
both rails are up. A lower resistance also raises the current between two opposing outputs, so check the series resistors again.

## Acceptance

Version 1 is accepted when every test below passes from a script on each kit that supports it, with no wires moved by hand.

| Test   | Connection                          | Setting                                     | Passes when                                             |
| ------ | ----------------------------------- | ------------------------------------------- | ------------------------------------------------------- |
| GPIO   | Any free pair of pins               | High and low, both directions               | Each level reads back correctly                         |
| UART   | 8 to 10, or to the USB-UART         | 115200 baud                                 | Received data matches                                   |
| I²C    | Kit I²C pins to the EEPROM          | 100 kHz                                     | Written data reads back                                 |
| SPI    | 19 to 21, or to the flash           | 1 MHz                                       | Received data matches                                   |
| SAI    | 38 to 40                            | 48 kHz stereo, 16-bit                       | Received samples match                                  |
| CAN FD | Kit to the CAN adapter over the bus | 500 kbit/s arbitration, 2 Mbit/s data phase | 64-byte frames pass both ways, with error counters at 0 |
| Safety | Any topology, then remove the PC    | —                                           | All switches are open                                   |

Each kit's device tree must assign the function under test to its pins.

## Budget

Planning estimates in US dollars, to be replaced by quotes:

| Item                               | Estimate    |
| ---------------------------------- | ----------- |
| Bare boards, minimum order of five | 20–40       |
| CH446Q, nine plus spares           | about 20    |
| Other parts, three boards          | 75–120      |
| Assembly                           | 70–130      |
| Shipping and duty                  | 30–80       |
| **Three boards, rounded**          | **220–390** |
| CAN FD USB adapter, one shared     | about 370   |

Engineering time and a second revision are not included. A second revision could cost about as much as the first.

## Review

Checked on 2 January 2027 against the CH446 data sheet (version 1D), the kit manuals and schematics, and this book. Nothing was measured.

### Solve before the schematic

1. **The kit can drive switches that have no power (P1, P3).** The data sheet limits a signal to 0.5 V above the chip's supply and promises no protection without
   one. The [second source](#power) covers an unplugged PC, which is what the safety test does. Losing both sources while the kit runs is **still open**: power the board on first and off last,
   or choose switches that isolate without power.
2. **Two opposing outputs can exceed the switch rating (S2).** A switch carries at most 15 mA. Two 3.3 V outputs drive about 14 mA through typical switches, and more
   through better ones. The data sheet gives no minimum resistance. The series resistors lower this to about 10 mA. The I²C pins have none, so probe them before connecting them.
3. **The switches need a hardware default (P1).** The data sheet does not say how the latches power up, only that they clear while `RST` is high. The start-up circuit
   [above](#power) covers this.
4. **The power parts are missing from the block diagram and the budget.** The mux, the regulator, the adapter and the `RST` circuit need part numbers and prices.

### Smaller points

- **P4 can probably go.** NXP's power table puts J19's supply, `NVCC_GPIO`, at 3.3 V. Measure it once, then design for 3.3 V only.
- **The CAN adapter is the largest single cost.** The loopback board puts a CAN peer on the microcontroller instead, for the price of a second transceiver.
  That would also let CAN run without the shared adapter.
- **CAN FD needs a prototype.** The data sheet gives up to 30 ns per switch with 12 V across the chip, so up to 120 ns for both directions. It gives no figure for 5 V, which
  will be slower. Measure it, and add it to the transceiver's own delay when setting transmitter delay compensation.
- **CAN and SAI share pins 12 and 38 on the DK.** Run them as separate topologies.
- **Pin 28 is shorted to ground on the DK we tested.** F5 should catch this before a topology closes.

### The PRD's open questions

| Question                                          | Answer                                                                                                                                                                                                       |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Can FDCAN reach the DK's header?                  | Yes. FDCAN3 uses pin 12 (PD2) for TX and pin 38 (PD1) for RX.                                                                                                                                                |
| Does the FRDM-IMX95 header run at 1.8 V or 3.3 V? | 3.3 V in UM12472 and the schematic. Measure it to confirm.                                                                                                                                                   |
| Which level of the select lines routes what?      | Low selects LPSPI, LPUART3 or CAN. High selects the GPIO. They are lines 2, 3 and 4 of the I/O expander.                                                                                                     |
| Do pins 13–40 of J19 match the other kits?        | Yes. Table 21 of UM12472 gives the same pads as P11, and the same power and ground pins as all three.                                                                                                        |
| Does CH446Q accept 3.3 V control?                 | Yes. A high level needs 2.0 V when VDD is 5 V, with or without a negative supply.                                                                                                                            |
| How is each kit's reset reached?                  | **Open.** It is not on the 40-pin header. The DK has an active-low `NRST` at button B1. On FRDM-IMX95, button SW3 pulls the PMIC's reset low. Both need a wire to the button. FRDM-IMX93 is not checked yet. |

### Compared with the loopback board

|                    | This board                       | [Loopback board](loopback-board.md)      |
| ------------------ | -------------------------------- | ---------------------------------------- |
| Routing            | Any pin to any pin, eight nets   | 13 fixed links                           |
| Kits               | All three                        | STM32MP257F-DK and FRDM-IMX93            |
| Test devices       | I²C EEPROM and SPI flash         | None                                     |
| SAI                | Yes                              | No                                       |
| Without power      | No protection, so two sources    | Switches isolate up to 3.6 V             |
| Two outputs joined | About 10 mA of 15 mA, except I²C | Limited to 10–22 mA of 25 mA, except I²C |
| Path resistance    | Up to 370 Ω plus resistors       | 4.5 Ω plus a chosen resistor             |
| CAN peer           | External adapter                 | On the board                             |
| Supplies           | +5 V, with space for −5 V        | 3.3 V, and USB 5 V for CAN               |

This board covers FRDM-IMX95, [SAI](../roadmap/support.md) in v0.13 and wiring that is not known yet, which the fixed links cannot. Take these from the loopback board:

- its CAN peer on the microcontroller, if the external adapter is dropped
- its probes before closing I²C links
- its firmware rules for combinations that must be refused
- its [mechanics](loopback-board.md#mechanics), which apply to any board on these headers

## Milestones

1. Solve the four problems above.
2. Prototype one CH446Q with a microcontroller board and a USB-UART on one kit. Run it from +5 V, and measure the path resistance, CAN FD, SAI and I²C on two nets. Then decide whether to fit the charge pump.
3. Complete the schematic, parts list and pin map in `hardware/`.
4. Lay out the PCB and order five bare boards, with two assembled.
5. Bring up the boards and run the acceptance tests on one kit.
6. Assemble the third board and run the tests on all three kits.

The PC tool and the firmware are the first user of [TCH-J](../roadmap/toolchain.md#tch-j-multi-chip-projects).

## Sources

- STM32MP257F-DK: UM3385, and ST's MB1605C design files for the I²C pull-ups.
- FRDM-IMX93: UM12181.
- FRDM-IMX95: UM12472 rev. 1.0 (tables 5 and 21, power table), the board schematic, and NXP's `linux-imx` board file for the select lines.
- Switches: WCH's CH446 data sheet, version 1D.
