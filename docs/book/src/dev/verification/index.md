# Hardware runbook

Start with the [board procedure](#procedure) and [header wiring](#header-wiring).
Choose one suite at a time. Power off before moving jumpers or changing peers.
Record the firmware revision, boot image, wiring, checksums and stage results
in the [engineering log](log/index.md). See [vendor errata](vendor-errata.md),
[restart limits](rerun-state.md), the [INT-A plan](int-a-warm-resets.md) and
[board history](../changelog/boards.md) before comparing results.

## Project map

Paths are relative to `examples/<family>/`. Each project has a
`Consortium.toml`. For foreign peers, build only the Rust side with `csti`.

| Procedure                                                                                           | Project                                                | Families              |
| --------------------------------------------------------------------------------------------------- | ------------------------------------------------------ | --------------------- |
| [Bring-up](#procedure) and [ownership](#inspect-resource-ownership)                                 | `hil/bringup`, `rich`                                  | All three             |
| [Platform](#platform-runs-sup-c)                                                                    | `hil/platform`, plus `hil/refusal` on imx95            | All three             |
| [Runtime](#runtime-runs-sup-d)                                                                      | `hil/runtime`                                          | imx93, stm32mp25      |
| [DMA](#dma-check-sup-a1), [IRQ](#irq-check-sup-a3), [I2C](#i2c-check-sup-a4)                        | `hil/dma`                                              | See individual checks |
| [SCMI](#scmi-check-sup-b2-sup-b24)                                                                  | `hil/scmi`, also `hil/tee` and `hil/hmi` for expansion | imx95                 |
| [UART](#uart-loopback), [CAN](#can-loopback), [timer](#timer-loopback), [DMA scatter](#dma-scatter) | `hil/uart`, `hil/can`, `hil/timer`, `hil/scatter`      | imx93, stm32mp25      |
| [SPI and I²C](#serial-buses)                                                                        | `hil/serial-buses`                                     | stm32mp25             |
| [Wired IPC](#wired-ipc-com-a3)                                                                      | `hil/ipc-uart`, `hil/ipc-can`, `hil/ipc-can-fd`        | imx93, stm32mp25      |
| [RPMsg and memory](#rpmsg-board-runs)                                                               | `hil/ipc-rpmsg`, `hil/ipc-memory`, `ipc-rpmsg-*`       | All three             |

Run `sh scripts/hil/run.sh imx93 platform --stages` on the host to list
the grading contract. Replace `--stages` with the staged directory on the
board. The suite name selects the expected application and stages. For
`ipc-memory` and `ipc-rpmsg`, copy the entire `scripts/hil/` directory.
These projects use the memory and pair checks in the RPMsg runner below.
See the [wired IPC section](#wired-ipc-com-a3) for `ipc-uart`, `ipc-can` and
`ipc-can-fd` on imx93 and stm32mp25. These suites require a physical peer.

## Boards

| Board                                                                                            | Controller core | First full HIL pass | Bring-up log                                                                           |
| ------------------------------------------------------------------------------------------------ | --------------- | ------------------- | -------------------------------------------------------------------------------------- |
| [STM32MP257F-DK](https://www.st.com/en/evaluation-tools/stm32mp257f-dk.html)                     | Cortex-M33      | 2026-07-23          | [UIO](log/jul-6-uio.md), [remoteproc](log/jul-10-rproc.md), [NVIC](log/jul-11-nvic.md) |
| [FRDM-IMX93](https://www.nxp.com/design/design-center/development-boards-and-designs/FRDM-IMX93) | Cortex-M33      | 2026-10-31          | [Bring up the CM33](log/oct-1-imx93.md)                                                |
| [FRDM-IMX95](https://www.nxp.com/design/design-center/development-boards-and-designs/FRDM-IMX95) | Cortex-M7       | 2026-11-07          | [Bring up the CM7](log/nov-7-imx95.md)                                                 |

Later investigations on the same boards are in the
[engineering logs](log/index.md), such as the
[Phase 2 hardware checks](log/dec-2-hw-checks.md) and the
[i.MX 93 secure stage](log/dec-2-imx93-trustzone.md).

## Header wiring

Use the [board pin reference](board-pins.md) to identify every position on CN5, P11, J19, P12 and J2.
Use the board identifiers printed on the PCB. Keep power connected to P1
on FRDM-IMX93 even when debugging through P16.

| Board          | Power | Debug       | Ethernet | 40-pin expansion | Other connectors                                                                           |
| -------------- | ----- | ----------- | -------- | ---------------- | ------------------------------------------------------------------------------------------ |
| STM32MP257F-DK | CN21  | CN21 STLINK | CN16     | CN5              | CN15 USB DRP, CN19 USB host, CN1 HDMI, CN2 LVDS, CN8 CSI                                   |
| FRDM-IMX93     | P1    | P16         | P4, P3   | P11 EXPI         | P12 custom, P14 SWD, P17 USB host, P2 USB-C, P5 HDMI, P6 CSI, P7 DSI                       |
| FRDM-IMX95     | J25   | J1          | J5, J6   | J19 EXPI         | J2 custom, J20 CAN2, J21 CAN5, J4 USB host, J3 USB-C, J17 HDMI, J14 LVDS, J11 CSI, J10 DSI |

### FRDM 10-pin headers

See the [P12 and J2 pinout](board-pins.md#frdm-custom-headers) for power, ADC, interrupt, serial bus and CAN connections.

**Never fit the UART jumper on P12 or J2.** Pins 8 and 10 on these
connectors are the transceiver's differential bus pair. Fit UART jumpers
only on the 40-pin header.

The [FRDM-IMX95 BSP](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/arch/arm64/boot/dts/freescale/imx95-15x15-frdm.dts)
selects UART3/GPIO on expander line 3 and CAN2+5/GPIO on line 4.
Low selects the peripheral and high selects GPIO. Check the GPIO hogs
before using J19 for blink. Select GPIO for blink and UART3 for the platform test. CAN2 uses GPIO_IO25/27 and CAN5 uses
GPIO_IO22/23. Both routes share the CAN selector. Verify the transceiver
silent control and Linux ownership before using J20 or J21. The current
M7 platform test checks the CAN1 clock only.

### Expansion header jumpers

Numbers below are **physical positions on CN5, P11 or J19** unless a different connector is named.
Match pin 1 to the board marking. The FRDM-IMX95 header uses the
`XPI_GPIO_IOxx` net names for `GPIO_IOxx`. Pin 6 is ground on all three.
Leave supply pins 1, 2, 4 and 17 disconnected for signal loopbacks.
Confirm the I/O voltage, isolate conflicting Linux drivers and external
outputs, and apply the staged pin and peripheral grants before running.
Check alternate functions against `crates/consortium-data/database/signal/`
for the specific chip. Header labels show only some of the available functions.

| Suite        | STM32MP257F-DK                | FRDM-IMX93                                       | FRDM-IMX95                              |
| ------------ | ----------------------------- | ------------------------------------------------ | --------------------------------------- |
| Blink        | LD9 (PH6)                     | GPIO_IO05 at 29                                  | GPIO_IO14 at 8                          |
| Platform     | Optional USART6 loopback 8–10 | Optional GPIO 29–31, UART uses internal loopback | LPUART3 on 8/10, internal loopback only |
| Runtime GPIO | 8–10                          | 29–31                                            | No suite                                |
| UART driver  | 8–10 and 11–36                | 8–10 and 11–36                                   | No suite                                |
| UART peer    | TX 8, RX 10                   | TX 8, RX 10                                      | No suite                                |
| CAN peer     | TX 12, RX 38                  | P12 CAN_H 8, CAN_L 10                            | No suite                                |
| Timer        | 8–15 and 10–16                | 31–29 and 26–40                                  | No suite                                |
| SPI and I²C  | 19–21, 40–5 and 27–3          | No suite                                         | No suite                                |

Remove the loopbacks before attaching a peer. The CAN driver suite uses
internal loopback without a cable. For external CAN the DK needs a transceiver. FRDM-IMX93 uses P12 as described in [wired IPC](#wired-ipc-com-a3). On i.MX95 the platform and refusal suites use SCMI to route
GPIO_IO14/15. Disconnect the blink LED before running them. A mux route
alone does not establish a System Manager grant or a passing hardware run.

## Procedure

For a physical run, use the board BSP and a cold boot. Copy the staged
directory and `scripts/hil/` together. In the examples below, `sh run.sh`
assumes the runner is beside the staged directory. Keep its `rpmsg/`
subdirectory for all RPMsg and memory comparison runs. If you preserve the
repository layout, use `sh scripts/hil/run.sh` instead.

1. **Build the bring-up tree.** Each family has a `hil/bringup/Consortium.toml`
   (`examples/<board>/`) with only IPC, the debug ring and the time driver, so a
   run exercises exactly those. Build it in the Linux container with
   `csti build --linux <kernel> --manifest hil/bringup/Consortium.toml --dist dist-bringup`
   with the matching BSP. Use `--skip-remoteproc-check` only for a compile check when the kernel tree lacks the board remoteproc node. For DK deployment use the OpenSTLinux BSP.
2. **Copy it to the board and check it landed.** Run `sync` before power-cycling, and
   compare the board's `md5sum` of `firmware/<core>.elf` with the build's: an unsynced
   copy reverts on reboot and silently reruns the old firmware.
3. **Run it** on the board as root: `sh scripts/hil/run.sh <imx93|imx95|stm32mp25> bringup <dist>`.
   It stops the previous run, loads the firmware through remoteproc, runs the application
   for `DURATION` seconds (default 15), and writes `/tmp/hil-<board>-<timestamp>.log`.
4. **Read the stage table.** The application and the firmware print `HIL A<n>` and
   `HIL M<n>` stages, from the application starting and the firmware's ring coming up
   through the handshake to steady message flow. A stage that stalls prints a trace of
   the doorbell, descriptor, slot and ring state. Lines tagged `core="…"` are stamped when
   the AP drains the ring, not when the core wrote them.

**Facts about what a core can reach** are read from that core's own firmware and logged
over the ring, never from a debugger. A debugger accesses memory as the debug domain,
which RIF and TRDC let through, so it says nothing about what the core itself can do.

## Inspect resource ownership

The STM32MP25, i.MX 93 and i.MX 95 family directories each include a
`rich/Consortium.toml`. From a board directory, inspect the ownership report
and then type-check the firmware and Linux application:

```bash
csti check --manifest rich/Consortium.toml --emit resources
csti check --manifest rich/Consortium.toml
```

For the [offline views](../../content/guide/build-and-deploy.md#explore-the-clock-tree-pinout-and-ownership-grid),
add `--format html` to the first command and redirect stdout to a file.
The [KiCad check](../../content/guide/build-and-deploy.md#check-a-kicad-schematic)
also has a fixture. From the repository root, the following should report seven
of seven assigned pads with a stated function and no errors.

```bash
csti eda check --manifest examples/stm32mp25/rich/Consortium.toml \
  --netlist crates/consortium-cfg/tests/eda/rich.net
```

The rich examples declare resources for inspection and run no HIL checks.
Use them for host verification only. The i.MX 95 example also needs grants
that the FRDM board's stock System Manager configuration does not provide.

## DMA Check (SUP-A1)

Each board also has a `hil/dma/Consortium.toml`: the bring-up manifest plus one device in
`[peripheral.*]` (TPM1 on i.MX 93, LPUART3 on i.MX 95, TIM3 on STM32MP25). Build it with
`--manifest hil/dma/Consortium.toml --dist dist-dma`, and run it with `run.sh <board> dma dist-dma`.
The suite firmware runs `mcu/src/dma_check.rs` once after `init()`, before the IPC stages.
The runner requires a passing transfer and negative control for `HWCHK-DMA`.
On i.MX 93 and STM32MP25 the timer checks print:

- **typed:** eight PWM duty values streamed into the timer's compare register through
  the generated request impl (eDMA3 request 23 on i.MX 93; HPDMA3 request
  96 on the STM32MP25). Passes if it completes in roughly eight 1 kHz periods and the
  register holds the last value.
- **control:** the same transfer on a second channel with the neighbouring request, which
  nothing raises. Passes if it times out.

On i.MX 95, LPUART3 TX request 17 is routed to `EDMA5_2_CH2`. The firmware polls DMA
completion and compares every byte received through internal UART loopback. The control
leaves `TDMAE` clear and checks that no bytes arrive. Look for `HWCHK-DMA control PASS`
and `HWCHK-DMA loopback PASS` in the decoded ring.

The timer checks also report `HWCHK-DMA` lines. Common failures and what they mean:

- **i.MX: the transfer only works with `chie=true`.** The TPM driver doesn't set `CHIE`.
- **`timeout`.** The request is wrong, or the transfer was never armed.
- **A DMA error.** The engine can't reach the source or the register.
- **A `HardFault`.** The core was denied the timer or the channel.

The source values live at the tail of the `sensor` window, since the DMA engines can't
read the cores' TCM. Each board also needs some setup:

- **i.MX 93:** the secure stage adds TRDC grants for eDMA3 and TPM1.
- **i.MX 95:** NXP's FRDM RPMsg System Manager configuration grants LPUART3 and eDMA2
  channel 2 to the M7, and (shown on 2026-12-03) IRQSTEER and MSGINTR1. The check logs
  LPUART3's `VERID` before configuring the UART.
- **STM32MP25:** RIF must assign TIM3 and HPDMA3 channels 0/1 to the M33. A cut 1 chip
  stops in `init()` before the check runs.

## IRQ Check (SUP-A3)

The same `dist-dma` build checks the generated interrupt lines (`Instance::LINES`) and
logs `HWCHK-IRQ` lines:

- **dma (all three boards):** the typed transfer's channel vector counts its entries. The
  line is the generated `LINES.ch`: eDMA3 CH23 on i.MX 93, `EDMA5_2_CH2` (line 129) on
  i.MX 95, HPDMA3 channel 0 on STM32MP25. The transfer must pass and the vector must
  run at least once on i.MX or exactly once on STM32MP25.
- **probe (i.MX 95):** a line before the first access to IRQSTEER and to MSGINTR1. A
  hardfault right after one means the System Manager does not grant the M7 that block.
- **steer (i.MX 95):** `mcu/src/irq_check.rs` forces inputs 3 and 60 of each output's
  group through `CHn_SET`. Passes per step if only that output's vector (lines 224–233)
  ran, once, and `irqsteer::pending` named only the forced input. Expect
  `steer done 20/20`.
- **msgintr (i.MX 95):** writes MSGINTR1's `MSIIR` and expects it on input 12 of output 0
  (source 246 under the measured `source - 234` numbering). `left` is `MSIR0` after the
  step: non-zero means the message landed but no handler read it.
- **scan (i.MX 95):** with every input unmasked and the output lines off, writes each MSI
  channel of MSGINTR1 and MSGINTR2 and logs `rose input=… source=…` for every input whose
  status rose. If nothing rises and offset 0 (Linux's `CHANCTRL`) reads 0, it sets bit 0
  and scans MSGINTR1 once more. `source=` is `input + 234`.
- **ring (i.MX 95):** the masks stay open, and after each of the first five sensor sends
  the check logs every asserted input. The send rings MU7 side A (source 244), so expect
  `asserted input=10`; a send may also see nothing if Linux masked MU7_A first.

After uploading `dist-dma`, run `ssh <board> 'sync && md5sum
<deploy_root>/firmware/*.elf'` and compare with the build: a board powered off without
`sync` keeps the old firmware.

## I2C Check (SUP-A4)

### Onboard I²C ownership

These are **7-bit addresses** from UM12181 table 11 and UM12472 table 9.
Keep the bus number with each address. The header labels alone do not
identify a free controller. Check the running device tree, firmware grants
and board revision before assigning any instance.

| Bus     | FRDM-IMX93                                                              | FRDM-IMX95                                                                          |
| ------- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| MX-I2C1 | U748 expander `0x20`, U719 HDMI bridge `0x4C`                           | U4 PMIC `0x08`, U6/U7 regulators `0x29`/`0x2A`, U14 expander `0x20`, U42 RTC `0x53` |
| MX-I2C2 | U725 expander `0x22`, U701 PMIC `0x25`, U10 EEPROM `0x50`               | U13 expander `0x22`, U43 EEPROM `0x50`                                              |
| MX-I2C3 | U712/U705 USB PD `0x50`/`0x52`, U740 RTC `0x53`, U710 USB switch `0x71` | U22/U51 USB PD `0x50`/`0x52`                                                        |
| MX-I2C4 | No device listed. Confirm the BSP leaves it unused.                     | U33 HDMI bridge `0x4C`, U17 backlight `0x62`                                        |

On i.MX93 leave LPI2C2 with Linux. Both the DMA and platform checks
now use **unmuxed LPI2C4**. Before boot, confirm the staged device
tree retains the PMIC and U725 and that no Linux client needs LPI2C4.
The earlier LPI2C2 results apply only to their original images.
On i.MX95 keep the refusal test. No external bus scan is required.

### Interrupt probe

On MP25 and i.MX 93 the same `dist-dma` build also runs `shared/i2c_check.rs`. It
builds an async I2C driver from the `Irqs` struct the generated module binds and logs
`HWCHK-I2C` lines. The manifest selects I2C1 on STM32MP25 and LPI2C4 on i.MX 93. Its pads are not muxed and no
device is wired, so a write to `0x3F` ends in an error the driver sees only through its
interrupt, normally `Err(Nack)`.

- **first:** the line is masked before construction, `I2c::new(p.X, Irqs, …)` enables
  it, the probe resolves within 50 ms, and the drop masks it again.
- **reborrow:** the same singleton builds a second driver, `set_config` moves it to
  400 kHz, its probe resolves, and the drop masks the line. Expect `done pass=true`.

Each board needs some setup:

- **i.MX 93:** the secure stage adds a TRDC grant for LPI2C4, and the manifest selects
  OSC24M with divider 1 for CCM root 36. Keep Linux awake during the run.
- **STM32MP25:** the driver's claim checks I2C1's RIF grant and opens its RCC gate
  (SUP-C1.3a); the check writes no RCC register.
- **i.MX 95:** not run. The RPMsg System Manager configuration does not grant the M7
  LPI2C1 (a BusFault on its first register access, 2026-12-05), or any other LPI2C. The
  platform refusal run grades the driver's `NotGranted` there instead
  ([P5](#frdm-imx95-sup-c36), passed 2026-12-21).

A `FAIL no result` line logs the controller's status register (`MSR` on i.MX, `ISR` on
STM32MP25), which tells a stalled bus apart from a missing interrupt.

## SCMI Check (SUP-B2, SUP-B2.4)

i.MX 95 only. Build `--manifest hil/scmi/Consortium.toml --dist dist-scmi` in
`examples/imx95` and run it with `run.sh imx95 scmi dist-scmi`. The manifest is the
bring-up profile with SCMI. The runner grades S1 and S2 alongside the usual IPC stages. Before the
IPC bring-up, the firmware calls BASE `PROTOCOL_VERSION`, `DISCOVER_VENDOR` and
`DISCOVER_AGENT` over MU5 window A, GI0, with the SMT buffer at `0x44611000`
(CRC32-checked). It does this once polled and once completed by the doorbell, then
sends one request with a corrupted CRC. Expect:

```text
HWCHK-SCMI poll BASE v2.1 vendor "NXP" agent 1 "M7"
HWCHK-SCMI doorbell BASE v2.1 vendor "NXP" agent 1 "M7"
HWCHK-SCMI crc: corrupted request rejected with CrcError
HIL S1 PASS SCMI BASE over MU5: …
```

A bus fault with `bfar` in `0x4461_0000..0x4462_0000` means the board's System Manager
configuration does not grant the M7 MU5. Passed on 2026-12-07
([log](log/dec-7-imx95-scmi.md)).

The same firmware then grades `HIL S2`: what the System Manager lets agent `M7` do,
compared with the permission tables imx-sm's `configtool.pl` generates from
`configs/other/mx95frdmrpmsg.cfg`. Every probe leaves the platform as it found it.

- **Clocks.** `CLOCK_GET_PERMISSIONS` should report all rights on LPUART3 and CAN1, and
  none on LPI2C1 or LPUART1. The check then enables LPUART3's root, reads its rate,
  and disables it again. Enabling LPI2C1's root must come back `Denied`.
- **Pins.** `PINCTRL_REQUEST`, which the System Manager answers from its permission
  table alone. `GPIO_IO14` should be granted (and is released again); `UART1_RXD` should
  be `Denied`.
- **Peripherals.** One read of each block's `VERID`, with precise data bus faults
  ignored (`CCR.BFHFNMIGN` under `FAULTMASK`), so a denied block is logged as a bus
  error instead of faulting the core. LPUART3 should read back while its root is on.
  LPUART1 and LPI2C1 should bus-fault. The firmware logs `probing <block>` before each
  read, so a hang points at the block.

Each result is a `HWCHK-SCMI rights` line. A mismatch fails the stage and names the
expected value. A different System Manager configuration changes the expectations,
not the probes. Passed on 2026-12-07, all 13 graded results as configured
([log](log/dec-7-imx95-scmi.md#run-4-the-agents-rights-hil-s2)).

## Platform runs (SUP-C)

The platform suite covers
[SUP-C1.8](../stale/sup-c1-stm32mp2.md#sup-c18-the-board-run) (STM32MP257F-DK),
[SUP-C2.9](../stale/sup-c2-imx93.md#sup-c29-the-board-run) (FRDM-IMX93) and
[SUP-C3.6](../stale/sup-c3-imx95.md#sup-c36-the-board-run) (FRDM-IMX95).
[2027/SUP-C](../roadmap/support.md#sup-c-in-family-additions) tracks additional parts.

Each board has a `hil/platform/Consortium.toml` beside its bring-up manifest: the bring-up
body (IPC, the debug ring, the time driver) plus resources the controller core owns.
The suite firmware runs `shared/platform_check.rs` once after
`init()`, before the IPC stages. It prints graded `HIL P<n> PASS`/`FAIL` lines into the
debug ring, so `run.sh` grades them with the usual `HIL A<n>`/`HIL M<n>` stages. The
application adds one measurement, `HIL R1`: the firmware's 1 s send period on Linux's
clock, which `run.sh` grades at 1 s ± 2%.

The [December 21 results](log/dec-21-platform-runs.md) cover the previous
images. Repeat P5 on the DK with the active-high LD9 setting from
[UM3385](https://community.st.com/ysqtg83639/attachments/ysqtg83639/stm32-mpu-products-forum/14555/1/um3385-discovery-kit-with-stm32mp257f-mpu-stmicroelectronics%201.pdf)
and the CubeMP2 BSP. Release Linux's orange LED node before claiming PH6.
Repeat the i.MX93 checks including P7 after moving the probe to LPI2C4.
Build i.MX95 in release mode to fit M7 code TCM.

### Platform procedure

Follow the [bring-up procedure](#procedure), with a different manifest
and tree. On the build host, in the Linux container (`just linux-full`), from the
board's example directory:

```bash
csti build --release --linux /root/linux --manifest hil/platform/Consortium.toml --dist dist-platform
```

Then:

1. **Copy `dist-platform/` to the board, `sync`, and compare `md5sum` of
   `firmware/<core>.elf`** with the build's. An unsynced copy reverts on power-off.
2. **Run it** as root: `sh run.sh <board> platform dist-platform`. The platform suite runs for 25 s (R1 needs ten send periods after the handshake).
3. **Keep the log** (`/tmp/hil-<board>-<timestamp>.log`) for the dated log entry each
   item closes with. Copy the stage table and every `HIL P` line into it.

Run from a power-on reset: earlier runs leave state behind
([Re-runs Without a Cold Reset](rerun-state.md)). The one exception is the i.MX 93
restart stage below, which is what it tests.

### STM32MP257F-DK (SUP-C1.8)

Resources, chosen from what the DK's reference configuration gives the M33
(`CortexM33NS` in `references/stm32mp257f-dk/stm32mp257f-dk.ioc`): USART6 on PF13/PF14
(pins 8 and 10 of the 40-pin expansion header; Linux's DK device tree leaves `usart6`
disabled), I2C1 on PG13/PI1 (the carried SUP-A4 check), the orange LED (LD9, BSP LED3, PH6, active high) and
the USER2 button (B4, PC11, pulled up on the board).

| Stage | Passes when                                                                                                                                                       |
| ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1    | TIM2, USART6 and I2C1 have a static CID2 (or disabled) RIFSC filter, and LPTIM1 (secure, CID1 on the board's OP-TEE) is refused by `claim::check` as `NotGranted` |
| P2    | HSE reads 40 MHz live, and the USART6, I2C1 and TIM2 snapshot rates equal the live tree; TIM2's measured rate is logged                                           |
| P3    | 200 ms of Embassy time, spun on so the core stays awake, takes 200 ms ± 2% in core cycles                                                                         |
| P4    | PF13/PF14 read back alternate function 3, 64 bytes leave USART6 and `TC` sets; with a jumper across header pins 8 and 10 all 64 also come back                    |
| P5    | LD9 driven active reads `ODR` bit 6 high (and the LED stays lit), inactive reads it low; USER2 reads high while not pressed                                       |
| R1    | the sensor period is 1 s ± 2% on Linux's clock                                                                                                                    |

Optional: a jumper across pins 8 and 10 of the expansion header (PF13 to PF14) turns
P4's send into a loopback. Without it, P4 says `loopback skipped`.

What to look for:

- **P3 and R1 settle the 3× question** from the [Dec 5 log](log/dec-5-typed-interrupts.md#stm32mp25-the-time-base-runs-about-3-fast).
  P2's `TIM2 measured_hz` is the number. P2 and P3 measure against the M33's cycle
  counter and take the core clock to be flexgen channel 0 (`ck_icn_hs_mcu`). If P2's
  measurement and P3 fail while R1 passes, that assumption is wrong, not the time base:
  the logged `flexgen0_hz` and `ls_mcu_hz` say which node the core runs from.
- **P1 LPTIM1.** The board's OP-TEE leaves CID filtering off for most peripherals,
  TIM4 included, which ST's CubeMX configuration gives CID1
  ([Dec 21 log](log/dec-21-platform-runs.md#p1-every-rifsc-filter-reads-disabled)).
  If the line warns that LPTIM1 is not another compartment's either, run
  `cat /sys/kernel/debug/stm32_firewall/rifsc` on the board, pick an entry with
  filtering enabled and a CID other than 2, and change the check.
- **A board reset right after `echo start`** is OP-TEE's answer to an access RIF does
  not allow: the console shows `stm32_iac_itr` with an `IAC exception ID`, then
  `Forced system reset: Panic` (`CFG_STM32_PANIC_ON_IAC_EVENT`). Nothing reaches the
  ring, so read the ID on the serial console. ID 157 is the CA35 subsystem (CA35SS,
  RCC ID 106): the first attempt (2026-12-21) read `CA35SYSCFG`'s `M33_INITSVTOR_CR`
  from the M33, and the probe has been removed.
- **`HWCHK-I2C`** lines follow the P stages: the SUP-A4 check, now with its pads muxed
  and no hand-written RCC write. Expect `done pass=true`.

Repeating P3 with a 16-bit `time_driver` timer is a second build and waits until P1
shows one owned (`CFG0901` gates the others until then).

### FRDM-IMX93 (SUP-C2.9)

Resources Linux's FRDM device tree leaves alone: LPUART2 (disabled there) on
UART2_TXD/RXD, LPI2C4 (the carried SUP-A4 check, pads unmuxed), GPIO_IO05 as a releasable
output and GPIO_IO06 as a pulled-up input (no pinctrl group uses either pad; both are on
the expansion header). The secure stage's generated grant table gives each to the
CM33. Pin 1 of that header is top-left with EXPI on its right, which the
manual doesn't say ([vendor errata](vendor-errata.md#frdm-imx93-expansion-header-pin-1)).

| Stage | Passes when                                                                                                                                                                                            |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| P1    | `CPUID` reads non-zero and its `SCB_NS` alias zero (the core is non-secure), and `__pmi_cmse_version()` answers ABI 2 (1 before SUP-D1.6); the table hash is logged                                    |
| P2    | LPUART2 and LPI2C4 read back `VERID` under a claim; LPI2C1 bus-faults; `I2c::new_blocking_raw` on LPI2C1 is `NotGranted`; a change to LPUART2's CCM root divider does not take; an IOMUXC write faults |
| P3    | `r1`–`r3` and `r12` are zero after a CMSE entry returns; with no claim held LPUART2's `VERID` bus-faults, and reads again under a new claim; `set_rate` is `Unsupported`                               |
| P4    | LPIT1 reads 400/3 MHz, and LPUART2's snapshot rate equals what the CMSE provider reads live                                                                                                            |
| P5    | the UART2 pads read back mux mode 0 (or IOMUXC is not readable, logged), and 64 bytes round-trip through LPUART2's internal loopback                                                                   |
| P6    | GPIO_IO05 follows high and low in `PDOR`. GPIO_IO06 reads high while driven high and after release                                                                                                     |
| P7    | with `RESTART=1`: after a `remoteproc` stop/start without a reset, P1–P6 all pass again                                                                                                                |
| L1    | Linux's read of the M33's secure RAM and of its ELE mailbox ends in a bus error, while it can read the M33's open memory                                                                               |
| L2    | with `RESTART=1`: the same after the restart                                                                                                                                                           |
| R1    | the sensor period is 1 s ± 2% on Linux's clock                                                                                                                                                         |

P6 accepts either wiring. With the runtime jumper fitted, expect GPIO_IO06
to read `true/false/true` as GPIO_IO05 drives high, drives low and then switches
to input. Without it, expect `true/true/true`. The middle sample reports whether
the input followed the low drive. Only the released sample tests the pull-up.
A high middle sample with a jumper fitted calls for a wiring check even if P6 passes.

Run P7 as `RESTART=1 sh run.sh imx93 platform dist-platform`. With remoteproc offline,
the script clears the 256-byte CIPC descriptor and 16-byte CDBG header before
both starts. P7 requires fresh P1–P6 passes in
`/tmp/hil-imx93-<timestamp>-restart.log`. It prints the kernel messages from
stop through start and saves them beside the log as `*-restart-dmesg.log`.
IPC is graded on the first run only.

The suite needs `memdump` beside `run.sh` for L1 and L2 ([build it](#secure-fault-record)). The secure stage closes the secure RAM and
the mailbox to Linux until the SoC resets (EXP-C4.5). `run.sh` therefore refuses an image that loads into that RAM, as images
built by older versions of `csti` do. **Power the board off before loading such an image any other way.** The kernel would write to the closed block,
which could crash Linux.

If P1 is missing, inspect A4 and the debug header. Step 0 (`0x5ec00000`)
means the stage reclaimed OCRAM and started the full revoke. Step 1 means it
also finished initializing secure state, before reading the non-secure TCM
vectors ([Dec 2 failure](log/dec-2-imx93-trustzone.md)). A fault marker
`0x5ec0f0nn` retains the last step, or reads
`0x5ec0f047` once the debug ring was up. A zero word leaves both a failed start and
a failure before the first OCRAM write possible. Check the kernel messages,
TCM reload and reset vector before attributing it to either.

What to look for:

- **Probes that fault** go through `CCR.BFHFNMIGN` under `FAULTMASK`, as the i.MX 95
  `HIL S2` does. That needs the secure stage's `AIRCR.BFHFNMINS`, set at handover. A
  `hardfault:` line in place of a P2 or P3 result means a fault reached the core anyway:
  its `bfar` names the block.
- **P2's CCM write** flips the low bit of LPUART2's own root divider and reads it back.
  If the value changed, the grant is read-write: the check puts the old value back, logs
  `TOOK (restored)`, and fails. A bus fault or an unchanged value both pass. The IOMUXC
  write writes back the value it read, so it changes nothing even when accepted; it
  passes only if it faults.
- **P5's mux readback** is weak evidence on its own (mode 0 is also the reset value);
  the loopback is the stage's real check.
- Not automated, from the plan: decision 3's measurement (start the CM33 from U-Boot
  before Linux's late cleanup, and record whether LPUART2's gate survives). Do it once
  by hand and note it in the log entry.

### Secure fault record

`hil/fault` checks the i.MX 93 secure stage's fault handler. The firmware reads the
Secure alias `0x30000000` from Non-secure code. The handler records the fault at the
second 4 KiB block of system TCM (Linux address `0x20201000`), which stays open to Linux, and stops the M33. The suite needs
`memdump` beside `run.sh`, so build it once for the board:

```sh
aarch64-linux-gnu-gcc -O2 -static -o memdump scripts/hil/memdump.c
```

Run `sh run.sh imx93 fault dist-fault`. It doesn't start the application, and it needs
no jumpers. F1 and F2 show that this start faulted and Linux stayed up. F3 checks that
SFSR and SFAR name the Secure read. F4 checks that EXC_RETURN is `0xffffffb9`, or
`0xffffffa9` with a live FPU context. F5 checks that Linux still cannot read the
secure RAM. The M33 stays stopped, so power-cycle the board
before the next suite.

### FRDM-IMX95 (SUP-C3.6)

The board image must carry the System Manager's `mx95frdmrpmsg` configuration. The
host test `crates/consortium-cfg/tests/sm.rs` checks that it grants every line the
melt-pot manifests' `dist/platform/imx95-sm.cfg.snippet` asks for, so the snippet
needs no installing for this run.

Resources: LPUART3 on GPIO_IO14/15 with `clock = { expect = 24_000_000 }`, and CAN1.

| Stage | Passes when                                                                                                                                         |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1    | generated `init()` handed the SCMI agent over, and an async, doorbell-completed `CLOCK_RATE_GET` matches the snapshot                               |
| P2    | LPUART3 is at its 24 MHz `expect`, LPIT1's root (BUSAON) at 400/3 MHz, and CAN1's rate is non-zero and agrees async                                 |
| P3    | 64 bytes round-trip through LPUART3's internal loopback, its pads routed over SCMI                                                                  |
| P4    | an async LPUART3 built from the generated `Irqs` enables its line, round-trips at 115200 and 230400 through `SetConfig`, and masks the line on drop |
| R1    | the sensor period is 1 s ± 2% on Linux's clock                                                                                                      |

Then the refusal build, as a second run:

```bash
csti build --linux /root/linux --manifest hil/refusal/Consortium.toml --dist dist-refusal
```

`sh run.sh imx95 refusal dist-refusal` grades P1–P4 again plus **P5**: LPI2C1, which the FRDM's
System Manager keeps for itself, is refused at its clock claim as
`NotGranted(Denied(_))` rather than faulting.

The roadmap names SUP-C3.6 "with SUP-A4's I2C check". On this board that check needs an
LPI2C the System Manager grants the M7, and `mx95frdmrpmsg` grants none; P5 is the part
of it that can run here.

### Platform gaps

- **BRD-A1 (STM32MP235).** The same firmware cannot simply be rebuilt for the MP235
  image: the MCU crate selects the HAL's `stm32mp25x` feature in its `Cargo.toml`, and a
  `stm32mp235…` manifest needs `stm32mp23x`. Writing that run needs a way for the
  example to select the chip feature first.

### Platform after a run

Record the board, image, manifest and stage results in a dated engineering log.
When all required stages pass, update the [Support roadmap](../roadmap/support.md#sup-g-board-qualification),
the [board changelog](../changelog/boards.md) and the [project timeline](../changelog/index.md).

## Runtime runs (SUP-D)

The [December runtime runs](log/dec-21-platform-runs.md) passed on the DK
and FRDM-IMX93. The suite covers the following checks.

- [SUP-D1.8](../stale/sup-d1-gpio-edges.md): GPIO edge interrupts, on the DK and
  the FRDM-IMX93;
- SUP-D2: the interrupt executor on both boards (the STM32MP2 unique ID is left out on
  the DK: its OP-TEE denies the M33 BSEC);
- [SUP-D5](../stale/pipeline.md#systick-sup-d5): the SysTick time driver on both
  boards.

**Not covered:** the FRDM-IMX95 (see [Gaps](#runtime-gaps)). CLN-B, CLN-C and CLN-F1/F2 moved
code without changing what runs on a board; the bring-up and platform runs on current
firmware are their check.

Each of the two boards has a `hil/runtime/Consortium.toml` beside its bring-up manifest: the
bring-up body (IPC and the debug ring) with `time_driver = "systick"`, an
`[executor.fast]` on an interrupt line nothing else raises, and two `[gpio]` pads, an
output (`edge_drive`) and an input taking both edges (`edge_sense`), joined by a jumper.
The suite firmware runs `mcu/src/runtime_check.rs` once after
`init()`, before the IPC stages. It prints graded `HIL D<n> PASS`/`FAIL` lines into the
debug ring. `run.sh` grades them with the usual `HIL A<n>`/`HIL M<n>` stages and the
application's `HIL R1`, which here measures the SysTick rate.

Use `opt-level = 2` in the MCU's `[profile.dev]` even for debug builds when
the image fits. SysTick reload and wake latency depend on compiler optimization.
Record the MCU profile with the hardware log. The DK's December 21 traces used
a 500 µs D2 period, 90% of periods and a 150 µs D4 limit. Keep those verdicts with
the limits they ran under. The current limits are a 2 ms period, half of the periods
and 1 ms lateness. Both boards passed under them.

The STM32MP25 runtime firmware also prints ungraded `HIL DWT` measurements.
At 400 MHz, divide cycles by 400 for µs. The trace records alarm programming,
SysTick entry, task enqueue and task poll. `split` separates queue processing,
rearming, the handler tail and executor dispatch. SPI8 can preempt SysTick,
so `tail_to_poll` can be negative. DWT may pause in sleep. Use the SysTick
entry lag and the graded elapsed time alongside it. After D4, `pair` repeats
5 ms waits with different preceding delays and `DDR` compares arithmetic and
loads. Neither probe contributes to the verdict.

### Runtime procedure

Follow the [platform-run procedure](#platform-procedure), with a different
manifest and tree. On the build host, in the Linux container (`just linux-full`), from
the board's example directory:

```bash
csti build --linux /root/linux --manifest hil/runtime/Consortium.toml --dist dist-runtime
```

Then:

1. **Fit the jumper** (below), with the board powered off.
2. **Copy `dist-runtime/` to the board, `sync`, and compare `md5sum` of
   `firmware/<core>.elf`** with the build's.
3. **Run it** as root, from a power-on reset: `sh run.sh <board> runtime dist-runtime`.
   The runtime suite runs for 25 s, as R1 needs.
4. **Keep the log** (`/tmp/hil-<board>-<timestamp>.log`) for the dated log entry. Copy
   the stage table and every `HIL D` line into it, including the measurements the
   verdict lines do not show (`max_latency_us`, the alarm table, the core clock).

### The stages

| Stage | Passes when                                                                                                                                                                                                                                                                                                                                                                                               |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1    | The input follows the output both ways (else `FAIL` naming the jumper). 100 toggles each complete an armed `wait_for_any_edge` within 1 ms, alternating rising and falling. An armed wait with no edge times out (20 ms). After a wait is dropped by its timeout, an edge with nothing armed does not complete the next wait, and the edge after it does. `wait_for_low` on a low input completes at once |
| D2    | The fast executor sleeps 2 ms per period while thread mode spins for 100 ms. It completes at least half of 50 periods and at most one extra (25–51 inclusive).                                                                                                                                                                                                                                            |
| D3    | Left out on the DK: its OP-TEE denies the M33 BSEC, and `uid::uid()`'s read made OP-TEE reset the board (IAC ID 177). Neither current runtime suite emits D3.                                                                                                                                                                                                                                             |
| D4    | 200 ms of Embassy time, spun on so the core stays awake, equals the DWT cycle count within 0.5%. Six `Timer::after_micros` alarms, from 60 µs to past a full SysTick lap, wake no earlier than asked and at most 1 ms late                                                                                                                                                                                |
| R1    | The firmware's 1 s send period, timed with SysTick, is 1 s ± 2% on Linux's clock                                                                                                                                                                                                                                                                                                                          |

What each stage tells apart:

- **D1** is the SUP-D1 pattern on silicon: the handler records the edge and the wait
  completes only on a record made after it armed. The cancel step fails if a dropped
  wait leaves its slot armed (the unarmed edge would complete the next wait) or if
  re-arming loses an edge. On i.MX 93 it also shows that `ISFR[1]` flags the pin whose
  `IRQS` is set, and that the secure stage's `ICNS.NSE1` lets the non-secure CM33 take
  it. Both were open facts in the plan, and both held on 2026-12-22.
- **D2** fails, with about zero periods, if the executor does not preempt thread mode:
  the interrupt was never pended, its priority is not above thread mode's, or the
  vector is missing. A count above 51 exceeds the one-period allowance.
- **SysTick is not a deadline timer, so D2 and D4 do not grade latency** (decided
  2026-12-21). Its wakes cost a lap reload and the executor's dispatch, 170–300 µs on
  the DK at `opt-level = 2` and about 1 ms unoptimized. D2's floor and D4's 1 ms bound
  catch only a wrong driver: an executor that never preempts, an early wake, or an
  alarm a lap (42 ms or more) late. Firmware that needs tight wake timing should use a
  dedicated timer.
- **D4 and R1 split the time base.** D4 compares SysTick with the cycle counter, and
  both count the core clock, so D4 checks the driver's lap arithmetic (time extended
  across reloads, an alarm moved into a later lap) regardless of the clock rate. R1
  compares the same time base with Linux's clock, so it checks the rate that
  `systick::core_frequency()` read. D4 passing while R1 fails points at the rate
  (STM32MP2 `Flexgen(0)`, i.MX 93 the `M33` CCM root); the reverse points at the
  driver.

### STM32MP257F-DK

The M33 counts on its SysTick (TIM2 stays free). The executor is on `SPI8` (vector 156),
which nothing in the manifest raises. The pads are PF13 (`edge_drive`) and PF14
(`edge_sense`, pulled down, both edges on `EXTI1_14`): the SUP-C1.8 USART6 pads, which
Linux's DK device tree leaves alone. **Jumper pins 8 and 10** of the 40-pin expansion
header (PF13 to PF14), as for the SUP-C1.8 UART loopback. The RIF snippet staged in
`dist-runtime/platform/` gives the M33 both pads and EXTI1 line 14; apply it to the
boot firmware as for the platform run.

### FRDM-IMX93

The CM33 counts on its SysTick (LPIT1 stays free). The executor is on `LPSPI8`
(vector 194). The pads are GPIO_IO05 (`edge_drive`) and GPIO_IO06 (`edge_sense`, pulled
down, both edges on `GPIO2_1`): the SUP-C2.9 GPIO pads, which Linux's FRDM device tree
leaves alone. **Jumper GPIO_IO05 to GPIO_IO06 (29–31)** on the expansion header. Pin 1 is top-left with EXPI on the header's right; the manual
doesn't say ([vendor errata](vendor-errata.md#frdm-imx93-expansion-header-pin-1)). The secure
stage claims both pads, and its pad claim sets `ICNS.NSE1` (stage ABI 2). There is no
D3 on this board until `uid::Reader` goes through the secure side (EXP-C4.3). See [ELE UID](#ele-uid-sup-d21).

### Runtime gaps

- **FRDM-IMX95.** SysTick now backs the M7 (`SUP-D5.1`), but the run is not written
  yet: the M7's GPIO grants under `mx95frdmrpmsg.cfg` have not been checked against a
  pair of free pads. Its D1.8 facts (the reset value of `ICNS`, whether the M7 reaches
  `ICR`/`ISFR[1]` as reset leaves them) stay open.
- **`ICR.LK` against a Linux probe.** Linux probes the GPIO port at boot, before
  remoteproc loads the firmware, so these runs never show that `LK` keeps an armed pin
  through a probe. Checking it means rebinding `gpio-vf610` while a pin is armed, which
  needs the check to run past the IPC stages.
- **SysTick across sleep.** On the FRDM-IMX93 SysTick stops, or its exception comes late,
  while the core sleeps
  ([Run 14](log/dec-21-platform-runs.md#run-14-the-trace-shows-systick-time-losing-to-the-cycle-counter-in-sleep)).
  Since `SUP-D5.2` a SysTick core never sleeps on any family, so these runs exercise
  SysTick awake. D4 times its alarms on SysTick and cannot see it stop; R1 can.
  **Power-cycle before every runtime run.**
- **The DK's never-sleep image** has not run. Its passing run slept between wakes.

### Runtime after a run

`SUP-D1.8` is done. For a later run (a new board, or changed firmware), describe the run in the [Support changelog](../changelog/support.md) under that date,
add one line to the [project changelog](../changelog/index.md), and write the dated log
entry under [Engineering Logs](log/index.md) with the stage table and the `HIL D` lines.
A failing stage goes into the log with its trace, and the item stays open.

## ELE UID (SUP-D2.1)

The separate FRDM-IMX95 suite needs no jumpers. It passed on
[30 December 2026](log/dec-30-hardware-evaluation.md#step-31-ele-uid).
Use the `mx95frdmrpmsg` System Manager configuration, with MU_ELE5 exclusive
to M7 and the DDR page at `0x88306000` writable by both M7 and ELE.
The SCMI mailbox MU5_A and the ELE mailbox MU_ELE5 are different resources.
Use the [NXP RPMsg board source](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/arch/arm64/boot/dts/freescale/imx95-15x15-frdm-rpmsg.dts)
and matching BSP. Build from the repository root in the Linux environment.

```sh
csti build --release --linux /root/linux --manifest examples/imx95/hil/uid/Consortium.toml --dist dist-uid
sh scripts/hil/run.sh imx95 uid --stages
```

Boot the staged `imx95-15x15-frdm-rpmsg-consortium.dtb` from a power cycle
with M7 offline. Check the reference UID with the SM monitor's `ele info`
or U-Boot's `ele_info` if available. Copy the staging tree and runner to
the board. Run as root.

```sh
sh scripts/hil/run.sh imx95 uid dist-uid
```

The runner checks the live no-map reservation and disabled Linux mailbox
before loading the firmware. It cannot check the running SM grants.
The firmware requires D-cache off and IRQ 26 masked at entry.

1. `D3` polls GET_INFO, checks the returned record and cached ID, and prints
   the four UID words, eight hex digits per word. Compare all 32 digits
   against the reference and redact them from published logs. On the
   board, `sh scripts/hil/check-uid.sh` compares them with Linux's own copy
   without printing either.
2. Only after D3 succeeds, `D3I` clears the buffer and submits a second
   request with RX0 enabled. Require one IRQ 26 entry with RX0 full, the
   same UID and a masked vector afterwards. There is no polling fallback.
   A timeout with bit 0 of `rx_status` set means a reply arrived without
   timely interrupt delivery. Check the AON interrupt mask and NVIC routing.
3. Retain the normal IPC grades and firmware checksum. Power-cycle before
   repeating the suite. After a timeout ELE may still write to the page.

### Other i.MX 9 targets

i.MX 952 has the same M7 IRQ number and mailbox address. Verify its own
board configuration and image before running. The FRDM-IMX95 ELF is specific
to that board.

On i.MX 93 the M33 RT mailbox is `MU_RT__S3MUA` at `0x47540000` in the
non-secure view. Bind `EDGELOCK_RT_MUA_RX` (32) for replies. TX empty is
33 and the reset events are 161–163. The [TF-A table](https://github.com/nxp-imx/imx-atf/blob/lf_v2.12/plat/imx/imx93/trdc_config.h)
calls TRDC_A MBC0 memory 1 `Sentinel_SOC_In`. It is eight blocks of 64 KiB from
`0x47500000`, and the mailbox is block 4. On the FRDM-IMX93 that block is closed
to non-secure code, and ELE answers a ping from secure state
([run](log/jan-2-secure-link.md#mailbox-run)). ELE also writes to the
stage's secure RAM, and IRQ 32 reaches non-secure code when the secure side
routes it ([run](log/jan-2-secure-link.md#chip-id-run)). `uid::Reader` uses the non-secure
view, so it does not work here until EXP-C4.3. The 512 KiB aperture
also covers other resources. Do not grant the entire aperture to the M33.

## UART loopback

HWCHK-E1.1 builds firmware for FRDM-IMX93 and STM32MP257F-DK. The MCU
first sends a 7E1 byte with hardware flow control and waits for the idle flag.
It then sends four 9N1 words, including words that differ only in bit 8.
The last stage sends 10,000 numbered 100-byte IPC payloads at 115200 baud
and receives them through the circular DMA ring. A CRC drop, wrong payload,
missing frame, or receive timeout fails the run.

Fit a local loopback before powering the board. Use pads or board test points
at the board's I/O voltage and disconnect any other driver on those signals.

| Board          | UART    | Jumper TX to RX               | Jumper RTS to CTS              |
| -------------- | ------- | ----------------------------- | ------------------------------ |
| FRDM-IMX93     | LPUART3 | GPIO_IO14 to GPIO_IO15 (8–10) | GPIO_IO17 to GPIO_IO16 (11–36) |
| STM32MP257F-DK | USART6  | PF13 to PF14 (8–10)           | PG5 to PF15 (11–36)            |

From the board's directory under `examples`, build the UART manifest
against the board's Linux BSP checkout. Use a release build on FRDM-IMX93,
where the debug image overflows the M33 code TCM.

```sh
csti build --release --manifest hil/uart/Consortium.toml --linux /path/to/bsp-linux --dist dist-uart
```

Boot with the generated device tree and ownership configuration. Copy
`dist-uart` and `scripts/hil/run.sh` to the board and run as root.

```sh
sh run.sh imx93 uart dist-uart
# On STM32MP257F-DK
sh run.sh stm32mp25 uart dist-uart
```

The runner allows 150 seconds for the million-byte transfer and grades the
firmware's `HIL E11 PASS` or `HIL E11 FAIL` line. Both boards passed on
[30 December](log/dec-30-hardware-evaluation.md).

## Serial buses

The STM32MP257F-DK firmware runs both checks from `hil/serial-buses/Consortium.toml`.
Run this suite on a dedicated image. On the DK, Linux can use I2C2 for
the IMX335 camera at `0x1A` and the ILI2511 touch controller at `0x41`.
The generated tree disables that Linux controller for this test. Disconnect
the camera and touch accessories before bridging the two buses, and restore
the normal image afterward. Confirm GPIOZ and I2C8 access in secure firmware,
a common I/O voltage and suitable pull-ups before attaching the jumpers.

| Check         | Connection                                                                 |
| ------------- | -------------------------------------------------------------------------- |
| SPI6 loopback | PC7 (19, MOSI) to PC4 (21, MISO). Observe PF7 (23, SCK).                   |
| I²C clock     | PB5 (40, I2C2 SCL) to PZ4 (5, I2C8 SCL). Pull up to the shared I/O supply. |
| I²C data      | PF0 (27, I2C2 SDA) to PZ3 (3, I2C8 SDA). Pull up to the shared I/O supply. |

Build from `examples/stm32mp25` against the board BSP, boot with the
generated device tree and ownership configuration, then copy the dist directory
and `scripts/hil/run.sh` to the board.

```sh
csti build --manifest hil/serial-buses/Consortium.toml \
  --linux /path/to/bsp-linux --dist dist-serial-buses
sh run.sh stm32mp25 serial-buses dist-serial-buses
```

- **HWCHK-E1.2** checks the MOSI to MISO link by hand, then sends and compares 8- and 16-bit SPI6 frames, first without DMA and then over HPDMA.
  The runner grades `HIL E12`. SPI6 is limited to 16 bits on MP257. A 32-bit test needs SPI1, SPI2 or SPI3 and a separate fixture with all three signals routed. A two-instance SPI target run still needs a
  fixture with chip select wired to the target.
- **HWCHK-E1.3** connects the I2C2 controller to the I2C8 target. It checks both links by hand, then runs a
  seven-bit DMA write and repeated-start read, then reads the same payload
  from a ten-bit target. The runner grades `HIL E13`. To measure another mode
  on the scope, change I2C2's `frequency` to 100,000 or 1,000,000 Hz and rebuild.
  Check the SCL rise and fall times before using 1 MHz.

I2C2's clock uses pin 40, not its default pin 28, because pin 28 is shorted on the board under test. The two checks need three
links but run separately, so two wires are enough: fit 19–21 for one run, then 40–5 and 27–3 for another.
The check without its links fails in each run.

Both checks passed on the DK on [30 December](log/dec-30-hardware-evaluation.md#step-17-i²c-on-pin-40). The first i.MX run needs a separate fixture and manifest.

## DMA scatter

`HWCHK-E1.4` gathers three source ranges into one destination using a hardware
descriptor chain. FRDM-IMX93 uses eDMA3 channel 23. STM32MP257F-DK runs the
same check with HPDMA3 channel 0 in SRAM2 and LPDMA channel 0 in LPSRAM3.
The firmware compares all nine destination words after each chain completes.

From the corresponding directory under `examples`, build against the
board's Linux BSP checkout.

```sh
csti build --manifest hil/scatter/Consortium.toml --linux /path/to/bsp-linux --dist dist-scatter
```

Apply the generated platform ownership configuration and boot with the generated
device tree. On STM32MP25, merge the LPDMA channel and clock entries into the
OP-TEE tree and apply the LPSRAM3 RISAL grant. The staged
`stm32mp2-rif.dtsi.snippet` includes a device node for BSPs that omit LPDMA.
Copy `dist-scatter`, `scripts/hil/run.sh` and `scripts/hil/secure-ram.sh` to the board and run as root.

```sh
sh run.sh imx93 scatter dist-scatter
# On STM32MP257F-DK:
sh run.sh stm32mp25 scatter dist-scatter
```

The check logs `HIL E14 PASS` once all chains on the board pass.

## CAN loopback

`HWCHK-E1.5` runs internal CAN loopback on FRDM-IMX93 (CAN1) and
STM32MP257F-DK (FDCAN1). It sends 1000 classic frames at 500 kbit/s and another
1000 CAN FD frames with 64-byte payloads and a 2 Mbit/s data phase.

The firmware queues bursts of 16 frames on i.MX 93 and eight on STM32MP25
before reading the RX FIFO. It alternates the two accepted identifiers to
check submission order, transmits a third identifier to exercise hardware
filtering, and compares every byte of each received frame. A PASS requires
all frames to arrive in order without overrun. Internal loopback requires no
jumpers or CAN transceivers.

From the corresponding directory under `examples`, build the CAN
manifest against the board's Linux BSP checkout.

```sh
csti build --manifest hil/can/Consortium.toml --linux /path/to/bsp-linux --dist dist-can
```

Boot with the generated device tree and platform ownership configuration.
Copy `dist-can`, `scripts/hil/run.sh` and `scripts/hil/secure-ram.sh` to the board and run the check as root.

```sh
sh run.sh imx93 can dist-can
# On STM32MP257F-DK:
sh run.sh stm32mp25 can dist-can
```

The run reports `HIL E15 PASS` after both frame formats pass.

## Timer loopback

`HWCHK-E1.6` drives one quadrature cycle with two GPIO outputs and expects
four counts in either direction. The STM32MP25 run then measures the interval
between two driven rising edges with asynchronous input capture. The i.MX 93
run checks that a software-triggered one-shot raises the TPM overflow flag.

| Board          | Phase A jumper                           | Phase B jumper                           |
| -------------- | ---------------------------------------- | ---------------------------------------- |
| STM32MP257F-DK | PF13 to PZ0 (TIM8_CH1, 8–15)             | PF14 to PZ1 (TIM8_CH2, 10–16)            |
| FRDM-IMX93     | GPIO_IO06 to GPIO_IO05 (TPM4_CH0, 31–29) | GPIO_IO07 to GPIO_IO21 (TPM4_CH1, 26–40) |

On FRDM-IMX93 the TPM4 pair avoids GPIO_IO04, shared with the green LED. Remove any runtime jumper before fitting the timer jumpers. On the DK, grant GPIOZ and TIM8 to the M33. TIM8 uses the capture/compare interrupt and a prescaler to fit the 20 ms interval in 16 bits.

Use the board schematic to locate the pads and fit the jumpers with power off.
From the corresponding `examples` board directory, build the timer
manifest against the board's Linux BSP checkout.

```sh
csti build --manifest hil/timer/Consortium.toml --linux /path/to/bsp-linux --dist dist-timer
```

Boot with the generated device tree and apply the generated platform ownership
configuration. Copy `dist-timer`, `scripts/hil/run.sh` and `scripts/hil/secure-ram.sh` to the board, then
run the board check as root.

```sh
sh run.sh stm32mp25 timer dist-timer
# Or on FRDM-IMX93:
sh run.sh imx93 timer dist-timer
```

The firmware logs `HIL E16 PASS` after both checks on its board. A failure
includes the measured quadrature delta, a capture timeout, a capture tick
count, or a missing overflow flag. Wire-level i.MX pulse timing can be checked
on a routed TPM output using a scope.

## Wired IPC (COM-A3)

Run one suite at a time between an M33 and an external Linux peer. The
board's Linux application drains the debug ring and exercises shared memory
throughout. The external peer exercises the generated wired endpoint. E11
and E15 remain separate [UART](#uart-loopback) and [CAN](#can-loopback) driver
checks.

### Setup

| Board          | Family      | UART TX / RX                              | CAN connection                   |
| -------------- | ----------- | ----------------------------------------- | -------------------------------- |
| FRDM-IMX93     | `imx93`     | LPUART3 on GPIO_IO14 / GPIO_IO15 (8 / 10) | CAN2 via P12, CAN_H 8 / CAN_L 10 |
| STM32MP257F-DK | `stm32mp25` | USART6 on PF13 / PF14 (8 / 10)            | FDCAN3 on PD2 / PD1 (12 / 38)    |

On the **DK**, use an external CAN transceiver with CN5 pin 12 (TX)
and pin 38 (RX). On **FRDM-IMX93**, use the onboard TJA1051T/3 and
P12 pins 8 (CAN_H), 10 (CAN_L) and 6 (GND). Set both SW3 switches ON.
GPIO_IO25 and GPIO_IO27 are the controller TX and RX nets shared with
P11 positions 22 and 13. Leave those positions open. Verify the staged tree disables
Linux `flexcan2` and ensure the board keeps U725 P2_7 (CAN_STBY) low for
normal operation when the Linux driver is disabled. Verify the routing
against [UM12181, sections 1.7 and 2, P12 and CAN](https://community.nxp.com/pwmxy87654/attachments/pwmxy87654/imx-processors/240994/1/UM12181.pdf)
and the [FRDM-IMX93 BSP](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/arch/arm64/boot/dts/freescale/imx93-11x11-frdm.dts).

Check the schematic and pad routing for the board revision. Remove loopback
jumpers and isolate any other driver, including a debug console on the same
pins. With power off, wire the selected link.

- **UART** uses a voltage-compatible logic-level adapter. Cross TX to RX,
  connect ground, and leave RTS and CTS disconnected. The peer sets
  115200 baud, 8N1 and no flow control. Both boards use circular RX DMA. Reserve DMA4 channel 18 on i.MX93 for LPUART3 RX and HPDMA3 channel 0 on the DK for USART6 RX.
- **CAN** needs a transceiver between controller TX/RX and CANH/CANL.
  Connect CANH to CANH and CANL to CANL, use a common reference and check
  for one 120 Ω termination at each end. Enable the transceiver. Use an
  isolated test bus with an active SocketCAN adapter. For FD, both ends
  and the transceivers must support bit-rate switching at 2 Mbit/s.
  The M33 transmits standard ID `0x220` and accepts `0x221`.

### Build and stage

From the repository root in the Linux build environment, set `board` and
`suite` to one of the six combinations. On macOS use `just linux-full` and
the matching BSP mounted at `/root/linux`. The i.MX 93 wired MCU projects
enable size optimization and LTO even for debug builds to fit code TCM.

```sh
board=imx93                  # or stm32mp25
suite=ipc-uart               # or ipc-can or ipc-can-fd
project=examples/$board/hil/$suite
dist=dist-$board-$suite
csti build --linux /root/linux --manifest "$project/Consortium.toml" --dist "$dist"
cp "$project/Consortium.toml" "$dist/"
```

Record `git rev-parse HEAD` on the host. Use OpenSTLinux with the M33
remoteproc node for the DK. A build made with `--skip-remoteproc-check`
against a kernel missing that node cannot boot this firmware. Apply the
generated ownership grants and device tree, including DMA access for UART.
Follow the [board procedure](#procedure) and start from a cold boot.
Keep Linux awake on i.MX 93. Suspend loses the shared memory windows.
Copy the staged directory, `scripts/hil/run.sh` and `scripts/hil/secure-ram.sh` to the board.

### Start the peer first

Copy `scripts/hil/wired.py` to the peer. Use Python 3 on Linux. For CAN,
configure a dedicated, idle interface before starting the peer. Choose one
of these commands with the interface down, then bring it up.

```sh
# Classic CAN
sudo ip link set can0 type can bitrate 500000 fd off
# OR CAN FD
sudo ip link set can0 type can bitrate 500000 dbitrate 2000000 fd on
sudo ip link set can0 up
```

Run the matching command and wait for `READY`. The peer waits up to 120 s
for the first hello and allows 15 s between checkpoints thereafter.

```sh
python3 wired.py ipc-uart /dev/ttyUSB0 >peer.log 2>&1
# OR
python3 wired.py ipc-can can0 >peer.log 2>&1
# OR
python3 wired.py ipc-can-fd can0 >peer.log 2>&1
```

Watch `tail -f peer.log` in another terminal. On the board as root, use the
matching family, suite and directory. Replace the revision with the recorded
commit. The default run lasts 40 s. The wired task starts after 3 s and
has a 30 s deadline. Restart the peer for every board run.

```sh
REVISION=your-commit-hash sh run.sh imx93 ipc-uart dist-imx93-ipc-uart
```

### Grading and evidence

Require both `RESULT: PASS` on the board and `PEER RESULT PASS` on the
peer, with zero exit codes. Missing required stages, a timeout or any
failure invalidates the run. The identifiers group checks by purpose.
The on-wire order is W5, W2, W1, W6, W3, W4, W7, W8, W9.

| Stage | Required observation                                                                                                                                                      |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| W1    | Connect accepts the expected schema. A subsequent ACK with one fingerprint bit flipped produces the exact schema mismatch.                                                |
| W2    | All 16 signed postcard commands return the matching temperature and sequence. The peer records mean round-trip time in microseconds.                                      |
| W3    | Echo 0, 1, 7, 8, 9, 63, 64, 127 and 128 bytes exactly. A 129-byte MCU send returns the MTU error.                                                                         |
| W4    | The MCU sends 256 consecutive 128-byte messages without pacing. The peer checks every byte and sequence before confirming the burst and records payload bytes per second. |
| W5    | The peer delays its first ACK by 500 ms. The MCU measures at least 400 ms before connecting.                                                                              |
| W6    | The peer discards the MCU hello and starts its own exchange. The MCU returns the peer nonce in an ACK.                                                                    |
| W7    | A UART frame with a bad CRC or a CAN transfer missing continuation 1 is discarded. The next valid marker is echoed.                                                       |
| W8    | A valid packet on UART channel 8 instead of 7, or CAN ID `0x222` instead of `0x221`, is ignored before a good marker.                                                     |
| W9    | The same transport reconnects with a fresh nonce, ignores a stale wrong-schema ACK and exchanges a final marker with peer confirmation.                                   |

Archive the staged manifest, Git revision, board and BSP revisions, wiring,
peer model and interface settings, `peer.log`, runner summary and the
`/tmp/hil-<board>-<timestamp>-<suite>.log` file containing artifact hashes.
Record results separately for each combination in the
[engineering log](log/index.md). Keep failed logs with the failed stage.
The Linux host test `cargo test -p melt-pot-shared --test wired` substitutes
pipes for the adapter and controller. Its timings describe local software only.

## RPMsg board runs

COM-B1.7 starts on STM32MP257F-DK, followed by i.MX 93 and i.MX 95.
Agree on the test image before switching a board. Use the BSP's Linux
mailbox driver, remoteproc, virtio RPMsg, name service and rpmsg_char.
Enable rpmsg_tty for R6. Check the [device selection rules](../../content/reference/communication/index.md#rpmsg).
The UIO baseline requires a separate boot image. On i.MX 95 also select
the System Manager configuration that permits Linux to boot the M7.

Use `pair` for `hil/ipc-rpmsg` and `memory` for `hil/ipc-memory`.
The other modes select `ipc-rpmsg-<mode>`. From the repository root on the
build host, set `KERNEL` to the matching BSP kernel checkout.

```sh
board=imx93
mode=pair
manifest=$(python3 scripts/hil/rpmsg/prepare.py "$board" "$mode" --index 0)
csti build --release --linux "$KERNEL" --manifest "$manifest" --dist "dist-$mode"
```

The selector prints the family manifest by default. A different remoteproc
index or `--devkit` stages a manifest under `target/rpmsg-hil/<board>/<mode>/`
that references the same endpoints. Run both commands in the same build
environment. On macOS the Linux container mounts a separate target volume.

For **FRDM-IMX95**, `imx95` defaults to NXP's
[RPMsg DTS](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/arch/arm64/boot/dts/freescale/imx95-15x15-frdm-rpmsg.dts).
Use the matching `mx95frdmrpmsg` boot image. The DTS includes the
[FRDM base](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/arch/arm64/boot/dts/freescale/imx95-15x15-frdm.dts)
with the M7 remoteproc and MU7 mailboxes and adjusts DMA access for this
image. The [bring-up log](log/nov-7-imx95.md) documents the boot failure
with a mismatched tree. The saved UIO tree under `references/dts` lacks
the mailbox bindings needed for RPMsg.

All FRDM-IMX95 modes use the same M7 TCM layout. Linux can load the vector
page at 0, code at `0x1000` and data at `0x20000000` in the M7 address space.
The resource table remains at `0x88220000` in DDR. The 19x19 EVK selection
keeps the chip's DDR defaults. An EVK build cannot verify FRDM placement.

### Building the C peers

For R7 and R8 select `c-linux` or `c-firmware` above. Stage the C peer in
the same dist directory after building the Rust endpoint. R8 uses CMake 3.x,
Arm GNU Toolchain with GCC 12 or later and newlib nano. Initialize
`submodules/STM32CubeMP2` recursively for all R8 builds and
`submodules/mcux-devices-imx` for FRDM.

```sh
peers=examples/shared/rpmsg
dist="$PWD/dist-$mode"
case "$mode" in
  c-linux) make -C "$peers/c-linux" CC=aarch64-linux-gnu-gcc DIST="$dist" ;;
  c-firmware)
    case "$board" in
      stm32mp25) make -C "$peers/c-firmware/stm32mp25" DIST="$dist" ;;
      imx93|imx95) make -C "$peers/c-firmware/imx9" BOARD="$board" DIST="$dist" ;;
    esac ;;
esac
```

Use the DK's non-secure M33 ELF loader. Check for `firmware/cm33.elf`
on the DK and i.MX93, or `firmware/cm7.elf` on i.MX95. For FRDM R8,
append `test` to the Make command with `uv` installed to run the ELF
against simulated MU registers and rings. Record emulation separately.
See the [counter protocol and expected replies](https://github.com/consortium-rs/consortium/tree/main/examples/shared/rpmsg/common).

### Running and grading RPMsg

Copy the matching dist tree and the whole `scripts/hil` directory to the
board. Boot the matching device tree. Run as root, for example

```sh
board=imx93
mode=pair
RPMSG_HIL="$mode" sh scripts/hil/run.sh "$board" "dist-$mode"
```

The runner stops the existing application and controller, installs the
firmware and prints the log path under `/tmp`. Use the **same mode** for
generation and execution. A timeout, mismatch or failed restart fails the run.

| Mode            | Evidence                                                                                                                                                                                                                                                                                                                                                     |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `pair`          | R1 connects both endpoints, checks 1, 255 and 495 bytes and averages 100 round trips. R3 pauses the probe receiver for two seconds and checks all 64 replies while echo traffic runs. R2 checks every sequence and payload in both directions for 600 seconds. R4 reruns the application ten times, then restarts remoteproc ten times and probes each boot. |
| `memory`        | Boot the UIO image. Collect the same 495-byte round-trip and throughput figures on the same board with the same build options.                                                                                                                                                                                                                               |
| `openamp`       | R5 uses the generated Linux binary. Supply `OPENAMP_ELF` pointing to the board-specific ST echo firmware rebuilt to announce `rpmsg-raw`. Its service must be unique. It must echo raw bytes up to 496.                                                                                                                                                      |
| `tty`           | R6 uses only generated firmware. The shell sets `RPMSG_TTY` (default `/dev/ttyRPMSG0`) to raw mode and checks the returned token.                                                                                                                                                                                                                            |
| `c-linux`       | R7 runs the C client against Rust firmware. Select the rpmsg_char device by remoteproc, service and destination.                                                                                                                                                                                                                                             |
| `c-firmware`    | R8 runs the Rust client against C firmware. Both R7 and R8 require all three counter results, including wraparound, and a successful exit. On i.MX 93 it also grades L1, and with `RESTART=1` it repeats R8 after a restart and grades L2. That needs `memdump` beside `run.sh`.                                                                             |
| `debug`         | Repeat the pair test with an eight-record queue. Check IPC with the console disabled, then require decoded echo logs and repeat both restart sequences. Set `PANIC_TEST=1` for a final intentional halt. Inspect the last log and controller state before resetting. The request alone cannot prove panic delivery.                                          |
| `timing`        | STM32MP25 only, a measurement. `T1` splits the echo round trip into M33 receive, M33 send and the rest. `T2` times copies, the CRC and a delay loop on the M33. It fails on a wrong echo or a stopped cycle counter, not on speed.                                                                                                                           |
| `memory-timing` | STM32MP25 only. The same measurement over the memory transport. It needs the UIO nodes of the bench tree.                                                                                                                                                                                                                                                    |

Shorten smoke tests with `DURATION` and `RESTARTS`. Keep both defaults for
acceptance. For COM-B1.8 repeat on IPCC and MU after the paired runs.
Record firmware and BSP revisions, device tree, checksums, duration, sequence
counts, throughput, latency, debug buffer returns, reported losses and
observed panic behavior in the [engineering logs](log/index.md). Compare
against the memory run before publishing performance guidance.

## Board setup notes

- **i.MX 95** needs the System Manager's `rpmsg` configuration in the boot image
  (`IMXBOOT_VARIANT = "rpmsg"`; `configs/other/mx95frdmrpmsg.cfg` on the FRDM). The
  stock one gives Linux no right to boot the M7.
- **No `devmem` on the board images.** `run.sh` cannot clear the shared windows between
  runs, and `/dev/mem` is refused for remoteproc's TCM on the i.MX 93. A probe has to
  report through the debug ring's header, which the HIL trace prints.
- **Giving a controller core another resource** means RIF (OP-TEE's device tree) on
  STM32MP2, the System Manager configuration in `imx-boot` on i.MX 95/952, and TRDC
  ops in the firmware's secure stage on i.MX 93. See [Granting resources on the board](../../content/reference/support/grants.md).
- **The board device trees are tailored by hand** for now (UIO nodes, remoteproc
  fixups); see each board's bring-up log.

## Known Limits

HIL results are only valid from a power-on reset. Later runs (application restarts,
controller-core restarts, warm reboots, A-core suspend) hit the failures recorded in
[Re-runs Without a Cold Reset](rerun-state.md).

On the STM32MP257F-DK, firmware built before SUP-C ran its time base about 3× fast: the
TIM2 time driver assumed a 64 MHz kernel clock
([Dec 5 log](log/dec-5-typed-interrupts.md#stm32mp25-the-time-base-runs-about-3-fast)),
so MP25 durations in earlier logs are in that time base. Current firmware reads TIM2's
200 MHz from the clock tree, and the 1 s period measured 1.006 s on Linux's clock
([Dec 21 log](log/dec-21-platform-runs.md#the-time-base-is-right)).
