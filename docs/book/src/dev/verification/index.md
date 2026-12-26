# Board Verification

This section holds how Consortium is checked on hardware: the hardware-in-the-loop
procedure below and its plans ([Stage-C Platform Runs](platform-runs.md),
[SUP-D Runtime Runs](runtime-runs.md),
[Re-runs Without a Cold Reset](rerun-state.md) and its [SUP-R plan](sup-r-rerun-plan.md)),
the dated [engineering logs](log/index.md), and the [vendor errata](vendor-errata.md)
found along the way. The [board history](../changelog/boards.md) records previous runs.

For Consortium, the ground truth is the code running on real hardware. Host tests, fake
MMIO and mock doorbells cover the protocol logic; the HIL run is what proves a chip's
doorbell, shared memory, remoteproc load and debug ring work together on a board.

## Project map

From `examples/<family>/`, use the following paths for imx93, imx95 and stm32mp25.
Each directory has a `Consortium.toml`, an application and firmware.

| Former melt-pot manifest       | Project                                                               | Availability                                       |
| ------------------------------ | --------------------------------------------------------------------- | -------------------------------------------------- |
| `Consortium.toml`              | `melt-pot/`                                                           | All three                                          |
| `Consortium.rich.toml`         | `rich/`                                                               | All three, resource inspection                     |
| `Consortium.<suite>.toml`      | `hil/bringup/`, `hil/platform/`, `hil/dma/`                           | All three                                          |
| `Consortium.<suite>.toml`      | `hil/runtime/`, `hil/uart/`, `hil/can/`, `hil/scatter/`, `hil/timer/` | imx93 and stm32mp25                                |
| `Consortium.serial_buses.toml` | `hil/serial-buses/`                                                   | stm32mp25                                          |
| `Consortium.<suite>.toml`      | `hil/scmi/`, `hil/refusal/`, `hil/tee/`, `hil/hmi/`                   | imx95                                              |
| `Consortium.wired.toml`        | `ipc-wired/`                                                          | imx93 and stm32mp25, compile-only combined fixture |

Run `sh scripts/hil/run.sh imx93 platform --stages` on the host to list
the grading contract. Replace `--stages` with the staged directory on the
board. The suite name selects the expected application and stages. For
`ipc-memory` and `ipc-rpmsg`, copy the entire `scripts/hil/` directory.
These projects use the memory and pair checks in the RPMsg runner below.
Use the [wired IPC runbook](wired-runs.md) for `ipc-uart`, `ipc-can` and
`ipc-can-fd` on imx93 and stm32mp25. These suites require a physical peer.

## Boards

| Board                                                                                             | Controller core | First full HIL pass | Bring-up log                                                                           |
| ------------------------------------------------------------------------------------------------- | --------------- | ------------------- | -------------------------------------------------------------------------------------- |
| [STM32MP257F-DK](https://www.st.com/en/evaluation-tools/stm32mp257f-dk.html)                      | Cortex-M33      | 2026-07-23          | [UIO](log/jul-6-uio.md), [remoteproc](log/jul-10-rproc.md), [NVIC](log/jul-11-nvic.md) |
| [FRDM-i.MX93](https://www.nxp.com/design/design-center/development-boards-and-designs/FRDM-IMX93) | Cortex-M33      | 2026-10-31          | [Bring up the CM33](log/oct-1-imx93.md)                                                |
| [FRDM-i.MX95](https://www.nxp.com/design/design-center/development-boards-and-designs/FRDM-IMX95) | Cortex-M7       | 2026-11-07          | [Bring up the CM7](log/nov-7-imx95.md)                                                 |

Later investigations on the same boards are in the
[engineering logs](log/index.md), such as the
[Phase 2 hardware checks](log/dec-2-hw-checks.md) and the
[i.MX 93 secure stage](log/dec-2-imx93-trustzone.md).

## Procedure

1. **Build the bring-up tree.** Each family has a `hil/bringup/Consortium.toml`
   (`examples/<board>/`) with only IPC, the debug ring and the time driver, so a
   run exercises exactly those. Build it in the Linux container with
   `csti build --linux <kernel> --manifest hil/bringup/Consortium.toml --dist dist-bringup`
   (add `--skip-remoteproc-check` against a mainline checkout).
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

On MP25 and i.MX 93 the same `dist-dma` build also runs `shared/i2c_check.rs`. It
builds an async I2C driver from the `Irqs` struct the generated module binds and logs
`HWCHK-I2C` lines. The instance is one Linux's device tree leaves alone, declared in the
DMA manifest: I2C1 on STM32MP25 and LPI2C2 on i.MX 93. Its pads are not muxed and no
device is wired, so a write to `0x3F` ends in an error the driver sees only through its
interrupt, normally `Err(Nack)`.

- **first:** the line is masked before construction, `I2c::new(p.X, Irqs, …)` enables
  it, the probe resolves within 50 ms, and the drop masks it again.
- **reborrow:** the same singleton builds a second driver, `set_config` moves it to
  400 kHz, its probe resolves, and the drop masks the line. Expect `done pass=true`.

Each board needs some setup:

- **i.MX 93:** the secure stage adds a TRDC grant for LPI2C2, and the check sets its CCM
  root to the 24 MHz oscillator, because Linux turns off unclaimed roots (`root=` shows
  the before and after values).
- **STM32MP25:** the driver's claim checks I2C1's RIF grant and opens its RCC gate
  (SUP-C1.3a); the check writes no RCC register.
- **i.MX 95:** not run. The RPMsg System Manager configuration does not grant the M7
  LPI2C1 (a BusFault on its first register access, 2026-12-05), or any other LPI2C. The
  platform refusal run grades the driver's `NotGranted` there instead
  ([P5](platform-runs.md#frdm-imx95-sup-c36), passed 2026-12-21).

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

## Platform Runs (SUP-C)

Each board's `hil/platform/Consortium.toml` closes SUP-C for its family: graded `HIL P<n>`
stages for ownership, clocks, pins and GPIO, plus the application's `HIL R1` time-base
measurement. All three passed on 2026-12-21. Build it to `dist-platform` and follow
[Stage-C Platform Runs](platform-runs.md).

## Runtime Runs (SUP-D)

Each of the DK's and the FRDM-i.MX93's `hil/runtime/Consortium.toml` puts the controller
core's time driver on SysTick and adds an interrupt executor and a jumpered pair of
GPIO pads: graded `HIL D<n>` stages for GPIO edges, the executor and the SysTick time
base, plus `HIL R1`. Both passed by 2026-12-22. Build it to `dist-runtime` and follow
[SUP-D Runtime Runs](runtime-runs.md).

## RPMsg board runs

COM-B1.7 starts on STM32MP257F-DK, followed by i.MX 93 and i.MX 95.
Agree on the test image before switching a board. Use the BSP's Linux
mailbox driver, remoteproc, virtio RPMsg, name service and rpmsg_char.
Enable rpmsg_tty for R6. Check the [device selection rules](../../communication/index.md#rpmsg).
The normal UIO image cannot share that mailbox. On i.MX 95 also select
the System Manager configuration that permits Linux to boot the M7.

Generate a separate project for each mode. For example, on a Linux build
host with the FRDM-i.MX93 kernel tree at `/root/linux`, run

```sh
python3 scripts/hil/rpmsg/prepare.py imx93 pair --index 0
csti build --release --linux /root/linux \
  --manifest examples/rpmsg-hil/imx93/pair/Consortium.toml --dist dist-pair
```

Use `stm32mp25`, `imx93` or `imx95` and the board's actual remoteproc
index. Override the board DTS stem with `--devkit` if necessary. Generation
overwrites the selected project under the ignored `examples/rpmsg-hil`.

For **FRDM-i.MX95**, `imx95` defaults to NXP's
[RPMsg DTS](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/arch/arm64/boot/dts/freescale/imx95-15x15-frdm-rpmsg.dts).
Use the matching `mx95frdmrpmsg` boot image. The DTS includes the
[FRDM base](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/arch/arm64/boot/dts/freescale/imx95-15x15-frdm.dts)
with the M7 remoteproc and MU7 mailboxes and adjusts DMA access for this
image. The [bring-up log](log/nov-7-imx95.md) documents the boot failure
with a mismatched tree. The saved UIO tree under `references/dts` lacks
the mailbox bindings needed for RPMsg.

All FRDM modes inherit the melt-pot M7 TCM layout. Linux can load the vector
page at 0, code at `0x1000` and data at `0x20000000` in the M7 address space.
The resource table remains at `0x88220000` in DDR. The 19x19 EVK selection
keeps the chip's DDR defaults. An EVK build cannot verify FRDM placement.

For R7 and R8 use the [counter build instructions](https://github.com/consortium-rs/consortium/tree/main/examples/rpmsg-common).
Run `csti build` for the selected profile first, then stage the C peer in
the same dist directory. For example, after generating and building both
STM32MP257F-DK profiles into `dist-c-linux` and `dist-c-firmware`, run

```sh
make -C examples/rpmsg-c-linux CC=aarch64-linux-gnu-gcc DIST="$PWD/dist-c-linux"
make -C examples/rpmsg-c-firmware/stm32mp25 DIST="$PWD/dist-c-firmware"
```

R7 uses the same C application across the three families. For R8 on
FRDM-i.MX93 or FRDM-i.MX95, set `board` to `imx93` or `imx95`. Build the
`c-firmware` Linux profile to `dist-$board` and add the matching C ELF.
The optional `test` target runs the actual ELF against simulated MU registers
and split rings. It needs `uv` on the build host.

```sh
make -C examples/rpmsg-c-firmware/imx9 BOARD="$board" DIST="$PWD/dist-$board" test
```

Check that the dist tree contains `firmware/cm33.elf` for i.MX 93 or
`firmware/cm7.elf` for i.MX 95. On the board use
`RPMSG_HIL=c-firmware sh scripts/hil/run.sh "$board" "dist-$board"`.
Record the R8 result separately from emulation. The emulator does not enforce
the M33 security partition or model real cache and mailbox behavior.

Copy the matching dist tree and the whole `scripts/hil` directory to the
board. Boot the matching device tree. Run as root, for example

```sh
RPMSG_HIL=pair sh scripts/hil/run.sh imx93 dist-pair
```

The runner stops the existing application and controller, installs the
firmware and prints the log path under `/tmp`. Use the **same mode** for
generation and execution. A timeout, mismatch or failed restart fails the run.

| Mode         | Evidence                                                                                                                                                                                                                                                                                                                                                     |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `pair`       | R1 connects both endpoints, checks 1, 255 and 495 bytes and averages 100 round trips. R3 pauses the probe receiver for two seconds and checks all 64 replies while echo traffic runs. R2 checks every sequence and payload in both directions for 600 seconds. R4 reruns the application ten times, then restarts remoteproc ten times and probes each boot. |
| `memory`     | Boot the UIO image. Collect the same 495-byte round-trip and throughput figures on the same board with the same build options.                                                                                                                                                                                                                               |
| `openamp`    | R5 uses the generated Linux binary. Supply `OPENAMP_ELF` pointing to the board-specific ST echo firmware rebuilt to announce `rpmsg-raw`. Its service must be unique. It must echo raw bytes up to 496.                                                                                                                                                      |
| `tty`        | R6 uses only generated firmware. The shell sets `RPMSG_TTY` (default `/dev/ttyRPMSG0`) to raw mode and checks the returned token.                                                                                                                                                                                                                            |
| `c-linux`    | R7 runs the C client against Rust firmware. Select the rpmsg_char device by remoteproc, service and destination.                                                                                                                                                                                                                                             |
| `c-firmware` | R8 runs the Rust client against C firmware. Both R7 and R8 require all three counter results, including wraparound, and a successful exit.                                                                                                                                                                                                                   |
| `debug`      | Repeat the pair test with an eight-record queue. Check IPC with the console disabled, then require decoded echo logs and repeat both restart sequences. Set `PANIC_TEST=1` for a final intentional halt. Inspect the last log and controller state before resetting. The request alone cannot prove panic delivery.                                          |

Shorten smoke tests with `DURATION` and `RESTARTS`. Keep both defaults for
acceptance. For COM-B1.8 repeat on IPCC and MU after the paired runs.
Record firmware and BSP revisions, device tree, checksums, duration, sequence
counts, throughput, latency, debug buffer returns, reported losses and
observed panic behavior in the [engineering logs](log/index.md). Compare
against the memory run before publishing performance guidance.

## Board Setup Notes

- **i.MX 95** needs the System Manager's `rpmsg` configuration in the boot image
  (`IMXBOOT_VARIANT = "rpmsg"`; `configs/other/mx95frdmrpmsg.cfg` on the FRDM). The
  stock one gives Linux no right to boot the M7.
- **No `devmem` on the board images.** `run.sh` cannot clear the shared windows between
  runs, and `/dev/mem` is refused for remoteproc's TCM on the i.MX 93. A probe has to
  report through the debug ring's header, which the HIL trace prints.
- **Giving a controller core another resource** means RIF (OP-TEE's device tree) on
  STM32MP2, the System Manager configuration in `imx-boot` on i.MX 95/952, and TRDC
  ops in the firmware's secure stage on i.MX 93. See [Granting resources on the board](../../support/grants.md).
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
