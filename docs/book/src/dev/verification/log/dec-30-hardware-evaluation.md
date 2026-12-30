# December 30, 2026 (Hardware Evaluation on the STM32MP257F-DK, FRDM-i.MX93 and FRDM-i.MX95)

This session runs the board work that has been waiting since the
[Dec 21 log](dec-21-platform-runs.md): the SUP-E1 drivers, COM-A3 wired IPC, COM-B1 RPMsg,
the ELE UID on i.MX 95 and the platform regressions after the CIPC changes in
[#132](https://github.com/consortium-rs/consortium/pull/132). The builds are from
`8d0ea7db` unless a run says otherwise. Step 1.1's first run used a debug build; the suites were
then all rebuilt in release.

Statements in a run describe that run. Where a later run settles one, a note says so.
**Pending** means not run, or no result recorded yet.

## Status

### STM32MP257F-DK

| Step  | Check                                  | Item        | Result                                                                                                                                                                                                                                                                       |
| ----- | -------------------------------------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1.1   | Internal CAN loopback                  | SUP-E1.5    | **PASS** on the rerun. First run [panicked on the clock](#step-11-the-fdcan-clock-is-100-mhz-not-64)                                                                                                                                                                         |
| 1.2   | Memory transport baseline              | COM-B1.7    | [**PASS**](#step-12-fourth-run-the-baseline) on the fourth run. Earlier failures: [M33 clock missing](#step-12-the-memory-baseline-never-connected), [SIGBUS](#step-12-rerun-sigbus-in-the-linux-application), [load test](#step-12-third-run-the-load-test-assumed-a-queue) |
| 1.3   | Platform, P5 with active-high LD9      | SUP-C1.8    | [**PASS**](#step-13-platform-with-the-active-high-ld9)                                                                                                                                                                                                                       |
| 1.4   | UART driver                            | SUP-E1.1    | **PASS** on rerun, after [an erased test buffer and SIGBUS](#step-14-uart-the-test-buffer-was-erased)                                                                                                                                                                        |
| 1.5   | Wired UART IPC                         | COM-A3      | Postponed: no USB-UART adapter                                                                                                                                                                                                                                               |
| 1.6   | Timers                                 | SUP-E1.6    | **PASS**, [timer modes](#step-16-timers)                                                                                                                                                                                                                                     |
| 1.7   | SPI and I²C                            | SUP-E1.2/.3 | SPI [**PASS**](#step-17-spi-readback) on the second run. I²C [**PASS**](#step-17-i²c-on-pin-40) over pin 40, because pin 28 is shorted on this board                                                                                                                         |
| 1.8   | Clock readings                         | B1          | [Taken](#step-18-clock-readings), not on the bench tree                                                                                                                                                                                                                      |
| 1.9   | RPMsg smoke test                       | COM-B1.7    | **PASS** on rerun, after a [hang on firmware restart](#step-19-rpmsg-hangs-after-a-firmware-restart)                                                                                                                                                                         |
| 1.10  | RPMsg `pair`                           | COM-B1.7    | [**PASS**](#step-110-rpmsg-pair-full-run), 10 minutes and 20 restarts                                                                                                                                                                                                        |
| 1.11  | RPMsg OpenAMP, TTY and C peers         | COM-B1.7    | **PASS**: [R6 to R8](#step-111-r6-r7-and-r8), and R5 [on its rerun](#step-111-r5-rerun) after an [unexplained timeout](#step-111-r5-openamp-timed-out)                                                                                                                       |
| 1.12  | RPMsg `debug` with a panic             | COM-B1.8    | [**PASS**](#step-112-full-run-with-the-panic) after [a fix](#step-112-the-console-could-not-read-its-elf), and the panic text arrived                                                                                                                                        |
| 1.12a | RPMsg timing                           | None        | [Measured](#step-112a-where-the-round-trip-goes), three runs                                                                                                                                                                                                                 |
| 1.12c | RPMsg timing and `pair`, word copies   | COM-B1.7    | [**PASS**](#word-copies-in-the-rpmsg-transport), round trip 34% shorter at 495 bytes                                                                                                                                                                                         |
| 1.12d | RPMsg timing, M33 in SRAM2             | None        | [**11 times faster**](#sram2-on-the-board) than DDR at 495 bytes, three short runs                                                                                                                                                                                           |
| 1.12e | RPMsg `pair`, M33 in SRAM2             | COM-B1.7    | [**PASS**](#sram2-on-the-board), 10 minutes and 20 restarts                                                                                                                                                                                                                  |
| 1.14  | Memory transport timing, DDR and SRAM2 | None        | [**14 times faster**](#step-114-memory-transport-timing) from SRAM2 at 495 bytes, three short runs each                                                                                                                                                                      |
| —     | Wired CAN and CAN FD                   | COM-A3      | Postponed: CN5 has no CAN transceiver                                                                                                                                                                                                                                        |
| —     | DMA scatter                            | SUP-E1.4    | Postponed: needs OP-TEE rebuilt with the LPDMA grants                                                                                                                                                                                                                        |

### FRDM-i.MX93

| Step | Check                                | Item       | Result                                                                                                                                                                                                                                                        |
| ---- | ------------------------------------ | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2.1  | Internal CAN loopback                | SUP-E1.5   | [**PASS**](#step-21-internal-can-loopback), `hil-imx93-20261230-090548.log`                                                                                                                                                                                   |
| 2.2  | DMA scatter                          | SUP-E1.4   | [**PASS**](#step-22-dma-scatter), `hil-imx93-20261230-090745.log`                                                                                                                                                                                             |
| 2.3  | Platform with restart (P1–P7)        | SUP-C2.9   | [**PASS**](#step-23-platform-with-a-restart), P7 included, `hil-imx93-20261230-090908.log`                                                                                                                                                                    |
| 2.4  | Memory transport baseline            | COM-B1.7   | [**PASS**](#step-24-memory-baseline), 119 µs mean round trip, 5.87 MB/s each way, `hil-imx93-20261230-091045.log`                                                                                                                                             |
| 2.5  | UART driver                          | SUP-E1.1   | **PASS** on the third run, `hil-imx93-20261230-094029.log`. Earlier: [wrong wiring](#step-25-uart-7e1-receive), then a [bus fault on eDMA4](#step-25-second-run-bus-fault-on-edma4)                                                                           |
| 2.6  | Wired UART IPC                       | COM-A3     | Postponed: no USB-UART adapter                                                                                                                                                                                                                                |
| 2.7  | Timers                               | SUP-E1.6   | `E16` **PASS** on the third run, 09:52:35. Earlier `quadrature delta=0`: [wrong wiring](#step-27-timers-wrong-wiring), then a [driver bug](#step-27-second-run-the-counter-was-disabled)                                                                      |
| 2.8  | RPMsg smoke test                     | COM-B1.7   | [**PASS**](#step-28-rerun-pass) on the rerun, `hil-imx93-20261230-103203.log`. Three earlier runs failed because [the boot ROM overwrote the resource table](#step-28-root-cause-the-boot-rom-overwrites-the-resource-table)                                  |
| 2.9  | RPMsg `pair`                         | COM-B1.7   | [**PASS**](#step-29-pair-passes)                                                                                                                                                                                                                              |
| 2.10 | RPMsg OpenAMP, TTY and C peers       | COM-B1.7   | R5 and R7 [**PASS**](#step-210-r5-and-r7-pass-r6-and-r8-reset-the-board). R6 and R8 reset the board, then [**PASS**](#step-210-rerun-r6-and-r8-pass). [Likely cause](#step-210-likely-cause-the-m33-still-runs-after-a-stop): the M33 still runs after a stop |
| 2.11 | RPMsg `debug` with a panic           | COM-B1.8   | [**PASS**](#step-211-debug-with-a-panic-passes), and the panic text arrived                                                                                                                                                                                   |
| 2.12 | How long the M33 runs after a stop   | TF-A patch | [**Bug confirmed**](#steps-212-and-216-measurements-for-the-tf-a-patch), 30.3 ms in 5 of 5 stops                                                                                                                                                              |
| 2.13 | Memory transport, M33 on MU1 side A  | COM-I      | [PASS](#steps-213-and-214-memory-channels-with-the-m33-on-side-a) after a device-tree fix, 5,856,606 B/s, 119 µs                                                                                                                                              |
| 2.14 | Platform with restart, M33 on side A | COM-I      | [PASS](#steps-213-and-214-memory-channels-with-the-m33-on-side-a), P1 to P7 and R1                                                                                                                                                                            |
| 2.16 | The same with the patched TF-A       | TF-A patch | [**PASS**](#steps-212-and-216-measurements-for-the-tf-a-patch), stopped in time in 5 of 5 stops, restarts pass without a wait                                                                                                                                 |
| 2.17 | UART driver, M33 on side A           | COM-I      | **Pending**                                                                                                                                                                                                                                                   |
| 2.18 | Timers, M33 on side A                | COM-I      | **Pending**                                                                                                                                                                                                                                                   |
| 2.19 | Secure fault record                  | SUP-C2     | [**PASS**](#step-219-secure-fault-record), EXC_RETURN is saved correctly                                                                                                                                                                                      |
| 4.1  | Wired CAN                            | COM-A3     | Postponed: no cable for the i.MX 95 peer                                                                                                                                                                                                                      |
| 4.2  | Wired CAN FD                         | COM-A3     | Postponed: no cable for the i.MX 95 peer                                                                                                                                                                                                                      |

### FRDM-i.MX95

| Step | Check                                      | Item     | Result                                                                                                                  |
| ---- | ------------------------------------------ | -------- | ----------------------------------------------------------------------------------------------------------------------- |
| 3.1  | ELE UID, polled and by interrupt           | SUP-D2.1 | [**PASS**](#step-31-ele-uid). The UID matches Linux and U-Boot. The runner said FAIL because A8 was graded too strictly |
| 3.2  | Platform                                   | SUP-C3.6 | [**PASS**](#step-32-platform-passes)                                                                                    |
| 3.3  | Memory transport baseline                  | COM-B1.7 | [**PASS**](#step-33-memory-baseline)                                                                                    |
| 3.4  | RPMsg smoke test                           | COM-B1.7 | [**PASS**](#step-34-rpmsg-smoke-test)                                                                                   |
| 3.5  | RPMsg `pair`                               | COM-B1.7 | [**PASS**](#step-35-pair-passes), 10 minutes and 20 restarts                                                            |
| 3.6  | RPMsg OpenAMP, TTY and C peers             | COM-B1.7 | [**PASS**](#step-36-all-four-interop-runs-pass)                                                                         |
| 3.7  | RPMsg `debug` with a panic                 | COM-B1.8 | [**PASS**](#step-37-debug-with-a-panic-passes), and the panic text arrived                                              |
| 3.8  | Linux access to the M7's TCM               | None     | [**PASS**](#step-38-linux-can-use-the-m7s-tcm)                                                                          |
| 3.9  | Memory transport without logging, DDR      | COM-B1.7 | [**PASS**](#step-39-logging-does-not-explain-the-gap), no faster than with logging                                      |
| 3.10 | The same with the window in TCM            | COM-B1.7 | [**PASS**](#step-310-tcm-makes-the-memory-transport-faster-than-rpmsg), 72% faster than in DDR                          |
| 3.11 | RPMsg `pair` with rings and buffers in TCM | None     | [**PASS**](#step-311-rpmsg-in-tcm), 75% faster than in DDR, all 20 restarts                                             |

## Setup

Each board uses two device trees: a **bench** tree with the UIO nodes for the driver, platform
and memory suites, and the unmodified vendor tree for RPMsg.

| Board          | Bench tree changes against `references/dts`                         |
| -------------- | ------------------------------------------------------------------- |
| STM32MP257F-DK | Orange LED node removed, `i2c2` disabled (no HDMI, touch or camera) |
| FRDM-i.MX93    | `tpm4` and `flexcan2` disabled, CAN2's standby regulator always on  |
| FRDM-i.MX95    | 4 KiB reserved at `0x88306000` for the ELE response buffer          |

Three findings from preparing the runs:

- **The DK's OP-TEE is open for `timer` and `serial-buses`.** ST's `4.8.0-stm32mp-r1` device
  tree leaves CID filtering off for TIM8, SPI6, I2C2, I2C8 and their pads, and gives HPDMA3
  channels 0 to 2 to CID2. The RIFSC dump from Dec 21 agrees on the peripherals. Only
  `scatter` still needs a rebuilt OP-TEE.
- **The DK's M33 is not always `remoteproc0`.** Dec 21's logs have it at both 0 and 1. The RPMsg
  applications name an index, so the DK has a build for each.
- **The i.MX 95's J2 header carries CAN1**, which `mx95frdmrpmsg` gives to the M7. A Linux CAN
  peer has to use J20 (CAN2) or J21 (CAN5).

## STM32MP257F-DK

### Step 1.1: the FDCAN clock is 100 MHz, not 64

The `can` suite (firmware `d4acb73d205ea753d1190e3e37ead3c7`, a debug build) logged this from
generated `init()`, and the M33 got no further:

```text
2026-12-30T03:32:07.392827Z ERROR consortium::dbg: clock ck_flexgen_26: expected 63680000..=64320000 Hz, measured 100000000 Hz core="cm33"
```

Stages: A1 to A6 passed on the Linux side. A9 failed, and every M stage, A7, A8,
A10 to A12 and E15 were missing. M1 is logged right after `init()`, so the CAN check never started.

**Why it stopped.** `ClockCheck::default()` is `Panic` in debug builds and `Log` in release. The
staged image was the debug one, so the mismatch panicked before M1. A release build would have
logged the same line and carried on with the wrong bit rate.

**Cause.** The manifest declared flexgen 26, the FDCAN kernel clock, as HSI divided by one.
That was the channel's reset value, on the assumption that no boot firmware programs it. ST's
OP-TEE does. `stm32mp257f-dk-ca35tdcid-rcc.dtsi` in `4.8.0-stm32mp-r1` has:

```text
FLEXGEN_CFG(18, XBAR_SRC_PLL5, 0, 3)     SPI6:  532 MHz / 4  = 133 MHz
FLEXGEN_CFG(20, XBAR_SRC_HSI_KER, 0, 0)  USART6: 64 MHz
FLEXGEN_CFG(26, XBAR_SRC_PLL4, 0, 11)    FDCAN: 1200 MHz / 12 = 100 MHz
FLEXGEN_CFG(37, XBAR_SRC_PLL5, 0, 3)     SPI8:  532 MHz / 4  = 133 MHz
```

The measured 100 MHz matches it. The same file shows `serial-buses` had SPI6's clock wrong too
(declared 64 MHz, 133 MHz by the source; not measured yet). USART6 was right, as P2 measured on
Dec 21.

**Effect.** Drivers take their rate from the declared snapshot. With dividers computed for
64 MHz and a 100 MHz clock, the nominal bit rate would be 781.25 kbit/s instead of 500, and the CAN
FD data phase 3.125 Mbit/s instead of 2. Internal loopback cannot show this, because the
transmitter and receiver share the clock. A release image would therefore have passed E15 at the
wrong rate, and the panic is what exposed it. The wired CAN suites had the same
declaration and would have failed against any real peer.

**A second bug behind it.** Declaring 100 MHz would not have been enough. The driver's nominal
timing used a fixed 16-quantum bit and rounded the divider down: 100 MHz / (16 × 500 kbit/s) is
12.5, truncated to 12, for 520.8 kbit/s and no error.

**Fix.**

- The driver now searches 8 to 25 quanta for an exact divider and returns `BitrateOutOfRange`
  when there is none. At 100 MHz and 500 kbit/s it picks 20 quanta with a divider of 10,
  sampling at 80%. Rates that divide by 16 keep their old timing.
- Every DK manifest that uses FDCAN declares PLL4 / 12, `serial-buses` declares SPI6's PLL5 / 4,
  and the rich manifest corrects flexgen 26 and 37.

**Rerun: PASS.** With the rebuilt release image (`8405956a54d45e5476b25d6154f8f61d` as staged),
every stage from A1 to A12 and M1 to M8 passed, and so did `HIL E15` (CAN FIFO and FD loopback).
The rerun log
has no `clock` or `PLL` error (checked by the operator). From here on, such a line in any release run counts as
a failure, even if the stages pass.

### Step 1.2: the memory baseline never connected

The `memory` suite (firmware SHA-256 `1e610fc9…72c44ec`, release) wrote its header and firmware
hashes and nothing else. Linux reported `remote processor m33 is now up`, and `uio0` to `uio2` were
the expected debug ring, IPC window and IPCC1. The IPCC1 interrupt count stayed at 0, so the M33
never rang the doorbell.

**Likely cause, from the source.** The manifest has no `[clock.hse]`, so the generated clock inputs
hold HSE as 0 Hz. The suite uses the default time driver, TIM2, whose clock comes from PLL4 and so
from HSE. `TIM2::frequency()` then returns 0 and `compute_psc` asserts `time-driver timer kernel
clock is unknown or stopped` in `init()`. This suite has no debug ring and its panic handler only
sleeps, so nothing was printed. The panic itself was not observed. TIM2 access is not the problem:
OP-TEE leaves its CID filter off, and `platform` uses TIM2 with HSE declared.

**Affected.** Every STM32MP25 manifest with Rust M33 firmware and no `[clock.hse]`:
`hil/ipc-memory`, `hil/ipc-rpmsg`, `ipc-rpmsg`, `ipc-rpmsg-tty`, `ipc-rpmsg-c-linux` and
`ipc-rpmsg-debug`. They now declare the 40 MHz crystal. The OpenAMP and C-firmware suites are not
affected, because their M33 image is C.

**Result:** the rebuilt image (`cm33.elf` MD5 `6a6e3a8cf42a4f879353e56df4d50a59` as staged) failed
differently, as described next.

### Step 1.2 rerun: SIGBUS in the Linux application

The rerun (`hil-stm32mp25-20261230-040638.log`) ended with `exit=135`, which is 128 + 7: SIGBUS in
the Linux application. The log's contents and the IPCC1 count were not reported, so it is not
confirmed that the M33 connected this time.

**Likely cause, from the source.** `slot::write` and `slot::try_read` copied payloads with
`copy_nonoverlapping`, which becomes `memcpy`. UIO maps the window as Device-nGnRnE memory, where
an unaligned access raises SIGBUS. The payload starts at offset 12 of the slot, and `memcpy` uses
unaligned accesses for most lengths. This suite sends 1, 255 and 495 bytes, while earlier board
runs sent only a few. The [COM-C1 plan](../../communication/com-e5-zero-copy.md) already listed
this as untested, and `mmap_zeroed` and the debug ring already avoid bulk copies.

**Fix.** Both copies now make only naturally aligned volatile accesses on the shared side: words,
with single bytes at either end. This is the "Copies" part of COM-C1.1. The slot layout and the
rest of COM-C1.1 are unchanged. A host test covers every length from 0 to 130 at every alignment.
Host memory cannot reproduce the fault, so the board rerun is the proof.

**Affected.** The Linux side of every memory-transport application on all three boards, once a
message is not a size `memcpy` copies with aligned loads (five bytes is enough). RPMsg on Linux goes through the kernel and is not affected.

### Step 1.2 third run: the load test assumed a queue

The next run (`hil-stm32mp25-20261230-042025.log`) ended with `exit=134`, which is 128 + 6: the
Linux application aborted, as it does on a Rust panic. There was no SIGBUS. The log's contents were
not reported yet.

**Likely cause, from the source.** The fault is in the test program. The memory transport holds one
frame per direction, and `send` returns `NoChannel` while the peer has not read the last one. The
R2 load sends back to back and treated that as fatal (`load send`). The M33's echo had the same
flaw. RPMsg queues frames, so the shared test code was only right for RPMsg. If this is right, the
log holds `R1 PASS` followed by the panic.

**Fix.** In the memory suite, both sides now use `try_send` and yield while the slot is occupied.
`R2` therefore measures one frame in flight per direction, with both cores polling, which matters
when comparing it with RPMsg. Two host tests cover this: 20,000 echoes of 495 bytes between two
transport ends, and the `NoChannel` result itself.

**Next:** rerun 1.2 with the rebuilt suite (application MD5 `bb5881f79e514cf7b097cccd06d865b0`,
`cm33.elf` `1e2e679a79e230a7fa1149732534045a`), and run 2.4 and 3.3 only from the rebuilt suites.

### Step 1.2 fourth run: the baseline

`hil-stm32mp25-20261230-051957.log`: PASS, exit 0, on Linux 6.18.37. The `cm33.elf` on the board has
SHA-256 `d07ee4a73e337d30fca1e28b1f7a28c5518c8ccf3fa2f6fdb87ce1563c096c57`, the same as the staged
release image.

| Line | Measurement                                                                         | Value                         |
| ---- | ----------------------------------------------------------------------------------- | ----------------------------- |
| `R1` | Mean of 100 round trips with 495-byte frames, after a check of 1, 255 and 495 bytes | 1706 µs                       |
| `R2` | 495-byte frames sent and echoed in 600 s                                            | 438,492, about 731 per second |
| `R2` | Payload rate, each direction                                                        | 361,753 bytes/s               |

This is the CIPC baseline to compare with RPMsg in step 1.10. The transport holds one frame per
direction. The memory suite prints no `R3` or `R4`, so this run does not cover restarts, although the
log header says `restarts=10`.

### Step 1.3: platform, with the active-high LD9

**Result: PASS.** All required stages passed, as did P1 to P5 and R1 (the firmware's 1 s period is
within 2% on Linux's clock). The operator reports LD9 lit after the run. That agrees with the
active-high polarity on PH6, which this rerun was for. A6 shows `-`: it samples the doorbell and is
not required, and M5 and A7 show that the ring arrived.

The operator found no `clock` or `PLL` error. The run's log name and the image's MD5 were not reported.

### Step 1.4: UART, the test buffer was erased

`hil-stm32mp25-20261230-043256.log`: every IPC stage passed, then `HIL E11 FAIL IPC receive timeout`
about 3 seconds into the run. The Linux application received 120 sensor messages without a gap and
then died with a bus error, before the 150 s limit. These look like two separate faults, both
explained from the source and the timestamps.

**E11: a fault in the test.** The 7E1 and 9N1 stages come first and did not fail, so the jumpers and
RTS/CTS work. The DMA stage keeps its ring and HPDMA link node at `0x20067800`, in the tail of the
sensor window. Linux zeroes that whole window when it opens it, about a second after the firmware
starts, while the DMA is running from it. The one-second receive deadline then expired at 04:32:59.
The test now starts the DMA stage only after the IPC link is up. The scatter and SPI/I²C tests use
the same tail but finish before the application starts.

**The bus error: the step 1.2 fault again.** A sensor reading takes four bytes in postcard until
`seq` reaches 128, and five from then on. `memcpy` copies four bytes with one aligned load, but five
with an unaligned one. The application died between messages 120 and 130, which fits. The image
predates the aligned copies. Every earlier 15 to 40 s run ended before message 128, so those
results stand.

**Rerun: PASS.** `hil-stm32mp25-20261230-044608.log`, with the rebuilt suite staged as application MD5
`c9129c0af87887aff63745bcf25c1f76` and `cm33.elf` `c88d56fce06c1c8cb3fcc1c143927e8e`. Every graded
stage passed, including `E11`; `A6` is sampled and was not seen. The operator reported no errors. The
stage table was reported, not the final message count or the MD5s on the board. Step 2.5 needs the
rebuilt i.MX93 suite too.

### Step 1.6: timers

`hil-stm32mp25-20261230-050010.log`: PASS. Every graded stage passed, including `E16`; `A6` is
sampled and was not seen. The operator reported no errors. The staged suite is application MD5
`192ebdcd825e5b0502a4c92954f2b18b` and `cm33.elf` `a348ea15d8b0f71ebf4219860aa7c144`; the MD5s on the board were not
reported.

### Step 1.7: I²C on pin 40

Checked on CN5 before wiring: the operator found that pins 27 and 28 (I2C2) need pull-ups, without
giving a voltage, and that pins 3 and 5 (I2C8) read 0.7 V. There are not enough jumper wires or
through-hole resistors on hand, so the I²C half (`E13`) is postponed.

**The supply is settled.** ST's MB1605C design files show a 1.5 kΩ pull-up to `VDDIO` on all four pins: R31 and R32 on
27 and 28, R246 and R245 on 3 and 5. UM3385 gives `VDDIO` as 3.3 V. The two buses can be joined without a level
shifter or added resistors.

**Second reading:** pins 3 and 5 are at 3.3 V, so I2C8 idles as it should. The 0.3 V reported for pins 27 and 28 came from the wrong pins.
The operator later found that the probe had been on 37, 38 and 40, five rows too low. Those are plain signals beside the ground
at 39, which fits every reading. The theory that the bridge loses its 1.8 V supply is withdrawn, and `bench-stm32mp25-1v8.dtb` is not needed.

**Third reading:** row 14, column 1 (pin 27, SDA) is at 3.3 V, as it should be. Column 2 (pin 28, SCL) reads as ground, where 3.3 V is
expected. Either the row is miscounted again, since rows 3, 7, 10, 15 and 17 have a ground in column 2, or SCL is held low or shorted.
**Next:** with the power off, check pin 28 and the pin below it (30, GND) for continuity to pin 6. No two neighbouring rows
have a ground in column 2, so if both beep, pin 28 is shorted.

**Resistance, power off:** pin 28 to ground is 2–5 Ω, and pin 27 to ground about 3 kΩ. The two lines have the same kinds of parts on them, so
they should read alike. **SCL of I2C2 is shorted to ground on this board**, and no device tree or firmware change can fix that.
The location is not known. In ST's layout the likely places are pins 28 and 30 of CN5, pins 19 and 20 of the camera connector CN8 (0.5 mm
apart), the display connector CN2, the ESD diodes U13 and U19, the HDMI bridge U9 and the SoC. `E13` cannot pass on this
board through pin 28.

**Way around it:** the suite now takes I2C2's clock from PB5 on pin 40, which no device tree in use claims. The links are 40-5 and
27-3. The pull-up on pin 5 serves the clock. SDA stays on pin 27, which the HDMI bridge also shares. The test first pulls each line low by hand and checks that the other end
follows. SPI and I²C need three links in all, so with two wires they take two runs.

**First run over pin 40, 08:54:47 UTC: `HIL E13 FAIL timeout`.** Both link checks passed, so the wires are good. The clock readings taken
right after ([step 1.8](#step-18-clock-readings)) show Linux's driver for I2C2 (`40130000.i2c`) holding `ck_ker_i2c2`. The bench trees
disable that controller, so the board was running another tree, probably the operator's own, which the HDMI check had asked for.
That run is not valid: Linux and the M33 shared I2C2, and Linux's pin setup puts the clock on PF2, the shorted pin 28.
Two pads then feed the same clock input, and the grounded one can hold it low. This fits the timeout but is not proven.

The boot loader may leave PF2 on I2C2 as well, so the suite now sets PF2 to analog first and logs how it was set. It also prints both
controllers' registers if a transfer stalls. Rebuilt `cm33.elf`: SHA-256 `e5fb7d26973018c63843b5b7dbfd3c4fb5ccb50dc3ef0b0bda39b9080c0155e7`. It needs the bench tree.

**Second run over pin 40, 08:59:01 UTC: `HIL E13 PASS I2C DMA and ten-bit target read`.** This is the first pass of the I²C target, of I²C DMA
and of ten-bit addressing on hardware. The suite logged `PF2 was in mode 2 with AF9, level 0`: the shorted pad was still on the I2C2 clock
function and read low. That supports the explanation for the timeout. The driver did not change between the runs, but the
device tree was to be switched as well, so the two effects are not separated. `E12` failed only because 19-21 was not fitted.

The operator also reports that HDMI does not work on this board. The shorted SCL is enough to explain that. The bench trees disable I2C2, which configures the bridge, so
HDMI cannot work on those. It has not been checked on the operator's own tree.

The SPI half (`E12`) needs only the 19-21 jumper. It runs first and under its own timeout, and the
I²C check gives up after 100 ms, so it can be run alone. `E13` then fails and the suite reports
`RESULT: FAIL`, which is expected.

### Step 1.7: SPI readback

First run of this driver on hardware, about 08:21 UTC, bench tree. `HIL E12 FAIL SPI DMA readback`, then `HIL E13 FAIL timeout`. `E13`
is expected: the I²C buses are not linked.

For `E12`, both DMA channels finished and the SPI reported the end of the transfer, but the received words differ from
the sent ones. The message does not say how, nor whether it was the 8-bit or the 16-bit pass.

Checked in the sources, without finding a fault: PC4, PC7 and PF7 use AF3, as in ST's device tree. The HPDMA requests are 59 and 60. Linux
leaves SPI6 disabled. The board's `rifsc` dump of 21 December shows SPI6 open to every core. The erased buffer of step 1.4 does not
apply, because this test ends before the Linux application starts.

**Still possible:** the 19-21 jumper makes no contact, the pads are not configured, or the driver is wrong. The test now separates them.
It first drives pin 19 by hand and reads pin 21, then runs the SPI without DMA, then with DMA, and prints the words on a mismatch.
Rebuilt `cm33.elf`: SHA-256 `2d9811a5a2bbdd97141741cc552d74dffdd03cfe20571f08b67b0fb25626230c`.

**Second run, 08:52:13 UTC, rebuilt suite: `HIL E12 PASS SPI 8/16-bit DMA loopback`.** The link check, the transfers without DMA and the DMA
transfers passed at both widths. This is the first pass of the SPI driver on hardware. The driver was not changed between the runs, only the test,
so the first failure was most likely the jumper. The operator had miscounted rows elsewhere on CN5, but the jumper's position in the first run was
not recorded. `E13` failed with `no link from CN5 pin 40 to pin 5`, as expected without the I²C wires.

### Step 1.8: Clock readings

Linux's `clk_summary`, taken after the I²C run:

| Clock                  | Rate    | Used by    |
| ---------------------- | ------- | ---------- |
| flexgen 12             | 100 MHz | I2C1, I2C2 |
| flexgen 18             | 133 MHz | SPI6       |
| flexgen 20             | 64 MHz  | USART6     |
| flexgen 26             | 100 MHz | FDCAN      |
| flexgen 37             | 133 MHz | SPI8       |
| flexgen 38             | 133 MHz | I2C8       |
| flexgen 47             | 133 MHz | ADC3       |
| `timg1_ck`, `timg2_ck` | 200 MHz | Timers     |
| `ck_icn_ls_mcu`        | 200 MHz | Bus clock  |

All match ST's OP-TEE clock tree and the corrected manifests. The `rifsc` dump still leaves SPI6, I2C2, I2C8, TIM8, USART6 and FDCAN open to every core.

### Step 1.9: RPMsg hangs after a firmware restart

`hil-stm32mp25-20261230-055203.log`, factory device tree, `DURATION=30 RESTARTS=2`, M33 on
`remoteproc0` with its `mboxes` node present. The `cm33.elf` on the board matches the staged image
(SHA-256 `15b92e73…`). Exit 124.

| Line          | Result                                                                             |
| ------------- | ---------------------------------------------------------------------------------- |
| `R1`          | PASS on both endpoints: 1428 and 2158 µs mean round trip, 495-byte frames          |
| `R3`          | PASS, resumed after the pause                                                      |
| `R2`          | PASS, 23,773 frames in 30 s, 392,005 bytes/s each direction                        |
| `R4 app`      | Two application restarts passed                                                    |
| `R4 firmware` | **The first restart hung.** The application reached its time limit without an echo |

The load figure is close to the step 1.2 baseline of 361,753 bytes/s. The second `R1` line runs
beside the paused probe, so it is not a clean latency figure.

**Likely cause, from the source.** Stopping the M33 resets the core, not the IPCC, so the receive
interrupts that the previous firmware armed stay unmasked. Linux kicks the mailbox once it has set up
the link. Until the firmware attached to the link, `Bus::service_interrupt` returned without masking or
clearing the line. The interrupt is level-sensitive, so the handler would repeat forever and the M33
never reach the attach step. After a cold boot the IPCC starts masked, which is why the first start works.
No register or kernel log was captured from the hung board.

**Fix.** Before attachment the handler now masks the asserted lines and leaves the signal pending.
Attachment arms the lines again, which delivers it.
`bus_masks_lines_left_armed_by_a_previous_run` fails on the old code. The memory transport is not
affected, because its handler already masks.

**Rerun: PASS.** `hil-stm32mp25-20261230-060054.log`, exit 0, same settings, power-cycled first. The M33
was `remoteproc1` on this boot, so this was the `-rproc1` suite. Its `cm33.elf` on the board has SHA-256
`86094796c34f5b0001f119f5354355894bf9c7ba1abdb5585b9e4a5d182f2064`, the rebuilt image.

| Line | Result                                                                          |
| ---- | ------------------------------------------------------------------------------- |
| `R1` | PASS on both endpoints: 1400 and 2018 µs                                        |
| `R3` | PASS                                                                            |
| `R2` | PASS, 23,672 frames in 30 s, 390,317 bytes/s each direction                     |
| `R4` | PASS: two application and two firmware restarts, all echoing at 1360 to 1649 µs |

Both restarts recovered, which fits the cause above. Step 1.10 repeats this with 10 of each. The i.MX
suites carry the same fix and have not run yet.

### Step 1.10: RPMsg `pair`, full run

`hil-stm32mp25-20261230-060326.log`: PASS, exit 0, defaults (600 s, 10 restarts of each kind). The M33 was
`remoteproc0`. The `cm33.elf` on the board has SHA-256
`86094796c34f5b0001f119f5354355894bf9c7ba1abdb5585b9e4a5d182f2064`, the image that passed step 1.9.

| Line | Result                                                                    |
| ---- | ------------------------------------------------------------------------- |
| `R1` | PASS on both endpoints: 1399 µs, and 2072 µs beside the paused probe      |
| `R3` | PASS                                                                      |
| `R2` | PASS, 471,556 frames in 600 s, 389,020 bytes/s each direction             |
| `R4` | PASS: 10 application and 10 firmware restarts, echoing at 1318 to 1770 µs |

Against the memory transport in step 1.2, on the same board with the same 495-byte frames:

|                                 | Memory (1.2)    | RPMsg (1.10)    |
| ------------------------------- | --------------- | --------------- |
| Mean round trip, first endpoint | 1706 µs         | 1399 µs         |
| Load, each direction            | 361,753 bytes/s | 389,020 bytes/s |

These are single runs on different device trees. Two unrelated transports land within 8% under load,
which suggests that the time goes to something they share, such as M33 execution speed or Linux wakeups.

### Step 1.11: R5 (OpenAMP) timed out

`hil-stm32mp25-20261230-061759.log`: exit 124. The board was power-cycled before the
log was read, so the last step reached is unknown. In this mode the only 60-second limit is on the Linux
application, which waits for an `rpmsg-raw` channel and then for three echoes and 100 round trips.
The table is the state before the [rerun](#step-111-r5-rerun).

**Checked without the board.** The staged `cm33.elf` ran in the Unicorn emulator against Linux-style rings,
with modeled mailbox and clock registers. It announced `rpmsg-raw` at address 256 and returned 1, 255 and
496 bytes unchanged. Emulation does not cover access rights, interrupt delivery or timing.

| Candidate                                   | Status                                                                                                                                                |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Suite built for the other remoteproc number | Open. The application polls forever for a channel on the number it was built with                                                                     |
| Firmware stops in `Error_Handler`           | Unlikely since R8 passed: it has the same `main` and platform code, and differs only in the reply                                                     |
| Clock registers hidden from the M33         | Unlikely. Zeros there do stop the firmware in emulation, but the M33 [read them on 2 December](dec-2-hw-checks.md) and step 1.1 measured a PLL4 clock |
| `rpmsg_char` not loaded after the boot      | Open. No device node appears, and the application polls forever                                                                                       |
| Channel announced, echo lost                | Open                                                                                                                                                  |

### Step 1.11: R6, R7 and R8

All PASS with exit 0, after a power cycle. R8 used the index-0 suite, so the M33 was `remoteproc0`. Each
`cm33.elf` on the board matches the staged image.

| Run | Peer                    | Log                                 | SHA-256     | Result                                         |
| --- | ----------------------- | ----------------------------------- | ----------- | ---------------------------------------------- |
| R6  | Linux `rpmsg_tty`       | `hil-stm32mp25-20261230-064638.log` | `c2474c59…` | Token echoed                                   |
| R7  | C client, Rust firmware | `hil-stm32mp25-20261230-064651.log` | `68f50a55…` | All three counter replies, wraparound included |
| R8  | Rust client, C firmware | `hil-stm32mp25-20261230-064755.log` | `ecba84c7…` | The same three replies                         |

R8 shows that the OpenAMP port starts, announces its channel and replies on the DK. It exchanges only three
8-byte messages, so it does not cover R5's 496-byte frames or its longer sequence.

### Step 1.11: R5 rerun

`hil-stm32mp25-20261230-064958.log`: PASS, on `remoteproc0`, in the same boot as R6 to R8. The `cm33.elf` has SHA-256
`2148de5e48b3b7099e47cf0364f19ef5dd797c6b055dcb925353a8ae75b84b29`, the staged image, unchanged since
the timeout. The kernel log shows `rpmsg-raw` created at address 0x100.

    R1 PASS lengths=1,255,496 mean_rtt_us=332
    R5 PASS OpenAMP

The printed `R5 exit=127` came from the pasted command: the shell had already collected the finished background
job when `wait` asked for it. The script reached its last line, which it only does on success.

**The first timeout stays unexplained.** One pass does not rule out an intermittent fault. The failing run
was the first firmware start after a power cycle, and this one followed other firmware, so five more runs
were made from a cold boot.

**Five runs from a cold boot: all PASS.** `hil-stm32mp25-20261230-065425.log` and `…-065427` to `…-065430`, on
`remoteproc0`, after a power cycle. Mean round trips were 314, 341, 387, 369 and 310 µs. The timeout did not
return, in six runs. A wrong remoteproc number or a missing `rpmsg_char` would give the same symptom, but
nothing recorded from the failed run can confirm either.

**OpenAMP answers four times faster than our firmware.** The same Linux loop with 495-byte frames took 332 µs
here and 1399 µs in step 1.10. Both firmwares run from DDR and neither turns the M33 caches on, so uncached
DDR and Linux wakeups cannot alone explain 1.4 ms. One visible difference is that our remote reads and writes the shared buffer one
byte at a time (`Bus::send` and `Bus::receive` in `consortium-ipc-rpmsg/src/remote.rs`), while OpenAMP hands the callback the
frame in place and copies it once. OpenAMP also polls instead of sleeping, and `pair` serves two endpoints. The share of each
is not measured.

### Step 1.12: the console could not read its ELF

`stm32mp25-rpmsg-debug`, M33 on `remoteproc0`, `cm33.elf` SHA-256
`7bb776a2c34524d920cbfb36ffda2ea73f211c6af49be566c0fcf76defc6d243`. IPC worked with the console off and on:
`R1` at 1568 to 1718 µs, and `R3` passed. The log ended there when it was pasted, during the load. The console
had already stopped:

    defmt table parse failed: Invalid ELF header size or alignment
    debug decoder failed core="cm33" error=ELF parsing failed or missing defmt table

The script needs a decoded `HIL RPMsg echo` line after the load, so this run cannot pass.

**Cause.** The application embeds the firmware ELF to decode its log strings, and the parser needs that image
aligned. `include_bytes!` gives no alignment. In the staged application the image starts at an offset of 3 modulo 4. The
generated code for the memory debug ring already copies it into an aligned static; the code for RPMsg did not. All
four staged RPMsg `debug` suites were misaligned, including both i.MX ones.

**Fix.** Both consoles now share one aligned embedding in `consortium-cfg` (`emit/rust/debug.rs`), checked by
`both_consoles_embed_an_aligned_elf`.

**Rebuilt.** In all four rebuilt applications the image starts at a multiple of 16 and
matches the staged `*_original.elf`. The new `cm33.elf` SHA-256 is
`0437ed54a2bcb1069bf647afcd96ac59ceac9c2ae3a5300dce3a1e8831d1e2dd`, or
`b45346769dc428ea3ae5c5fd4573306aa8f1dae82a0f888d7bb3df72b9a5fc8f` for `-rproc1`.

**Short rerun on the board: PASS.** `DURATION=20 RESTARTS=1`, M33 on `remoteproc1`, log
`hil-stm32mp25-20261230-070527.log`, `exit=0`. The script exits 0 only after finding a decoded `HIL RPMsg echo` line, so
decoding works. The i.MX builds have the fix but have not run.

### Step 1.12: full run with the panic

`stm32mp25-rpmsg-debug-rproc1`, same boot, M33 on `remoteproc1`, log `hil-stm32mp25-20261230-070603.log`, `exit=0`.

| Check                                                         | Result                                                                                                |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| Ten-minute load, then 10 application and 10 firmware restarts | `R4 PASS`                                                                                             |
| Mean round trip with a log record per echo                    | 1562 µs near the start, 1524 µs after the last restart                                                |
| Decoded logs                                                  | `HIL RPMsg echo 495` during the load and after the last restart                                       |
| Dropped log records                                           | Reported, 1 or 2 at a time in the lines seen. Debug records give way to application traffic by design |
| Panic                                                         | `firmware panic`, then `panicked at ... shared/rpmsg/mcu.rs:116:16: HIL RPMsg panic`                  |
| State after the panic                                         | `remoteproc1` still `running`                                                                         |

The panic record is best effort, but it arrived complete. The M33 halts in its panic handler, and Linux keeps
reporting `running` because nothing tells it otherwise. An application must not take that state as proof that the
firmware is alive.

This run used the byte copies. The [word copies](#word-copies-in-the-rpmsg-transport) came later.

### Step 1.12a: where the round trip goes

`stm32mp25-rpmsg-timing-rproc1`, a fresh boot with the M33 on `remoteproc1`, three runs with `exit=0`
(`hil-stm32mp25-20261230-070512.log`, `-070515.log`, `-070519.log`). Mean of the three runs, 500 echoes per size
and run, in µs. The M33 columns count only cycles spent inside a poll at 400 MHz.

| Payload | Round trip | M33 receive | M33 send | Everything else |
| ------- | ---------- | ----------- | -------- | --------------- |
| 1 B     | 459        | 123         | 118      | 219             |
| 64 B    | 600        | 203         | 190      | 207             |
| 255 B   | 932        | 351         | 380      | 201             |
| 495 B   | 1397       | 551         | 620      | 226             |

The same firmware timed the building blocks on private buffers in the same DDR. Fastest of 16, first run:

| Operation                       | Cycles  | µs   |
| ------------------------------- | ------- | ---- |
| Write header and 495 B as bytes | 340,564 | 851  |
| Read 495 B as bytes             | 97,918  | 245  |
| Write 512 B as words            | 24,148  | 60   |
| Read 496 B as words             | 23,807  | 60   |
| CRC-32 of 495 B                 | 133,758 | 334  |
| Compiler's copy of 495 B        | 31,713  | 79   |
| `asm::delay(10_000)`            | 973,405 | 2434 |

- **The M33 takes 84% of a 495-byte round trip.** Linux, the mailbox and the wakeups are about 0.2 ms at every size.
- **Copying is most of that.** From 1 to 495 bytes, receive grows by 428 µs and send by 502 µs, about 0.9 and
  1.0 µs per byte. That is 930 µs of the 1397 µs.
- **Word copies should save about 0.8 ms**, for a round trip near 0.6 ms. This is an estimate from the 60 µs word
  loops, not a measurement of the transport.
- **Fetching instructions is slow.** `asm::delay` is a two-instruction loop that touches no data, yet it runs about
  97 times slower than asked. So the byte loops pay mostly for their instructions, and the
  241 µs of fixed M33 work should also shrink with an instruction cache or code in SRAM. Not tested.
- The byte loops here are not the transport's exact machine code. The write loop is slower than the real send and
  the compiler unrolled the read loop, so use the first table for the transport itself.
- RPMsg has no CRC. The CRC row concerns the memory transport, where 334 µs is spent per 495 bytes checked.

### Word copies in the RPMsg transport

`Bus::send`, `Bus::receive` and the header read now copy 4-byte words, with single bytes only at an unaligned end.
They share `copy_to_shared` and `copy_from_shared` with the memory transport; both moved to
`consortium_core::region`. In the timing firmware the compiler moves four words per loop pass.

Host tests pass, including one that sends and receives every payload length from 0 to 496 bytes.
The Rust RPMsg firmware suites for all three boards were rebuilt. `cm33.elf` SHA-256, the same for both remoteproc
numbers:

- timing: `0f5bf9516bc0b01e039d01c164d4f232501775d811151230d730708eb6c0c7c3`
- pair: `bf8a79b4a788472d01e44cfa703f04882fc2b4e6475a7d25beaadbeb50f628e0`

Steps 1.9 to 1.12 above all used the byte copies.

**Timing on the board: 34% faster, less than estimated.** `stm32mp25-rpmsg-timing`, fresh boot, M33 on `remoteproc0`,
three runs with `exit=0` (`hil-stm32mp25-20261230-073149.log`, `-073152.log`, `-073155.log`). Means in µs:

| Payload | Round trip, bytes | Round trip, words | M33 receive, words | M33 send, words | Everything else |
| ------- | ----------------- | ----------------- | ------------------ | --------------- | --------------- |
| 1 B     | 459               | 446               | 126                | 117             | 203             |
| 64 B    | 600               | 556               | 181                | 155             | 220             |
| 255 B   | 932               | 697               | 261                | 239             | 197             |
| 495 B   | 1397              | 926               | 363                | 347             | 216             |

- From 1 to 495 bytes the M33 now spends 467 µs, down from 930 µs. The estimate was about 120 µs.
- **Why it fell short.** The estimate came from the `T2` word loops, which the compiler unrolled to about 32 words
  per pass. In the transport it chose four words per pass: 31 passes at roughly 7.5 µs each. The words
  themselves account for about 1.9 µs of a pass at the `T2` rate. The rest fits the slow instruction fetch
  that `asm::delay` shows, though nothing here measures the fetches directly.
- The ST firmware does not appear to turn its caches on either: its image has no cache symbols and no ICACHE or
  DCACHE address. Its lead comes from doing less work per frame.
- `T2` matches the first timing run, as it should.

**Full `pair` run: PASS.** Same boot, `hil-stm32mp25-20261230-073211.log`, `exit=0`: the ten-minute load on two
endpoints, then 10 application and 10 firmware restarts. The last 12 `R1` means, from the firmware restarts, are 781 to
1101 µs, on average 884 µs. Step 1.10 measured 1399 µs with the byte copies.

### Can the STM32MP25 M33 run from SRAM?

Yes. The access rules allow it, and it [ran on the board](#sram2-on-the-board).

| Memory                 | Size    | Usable for M33 code under Linux?                                                                |
| ---------------------- | ------- | ----------------------------------------------------------------------------------------------- |
| SRAM2, `0x0A060000`    | 128 KiB | **Yes.** Reserved as `cm33-sram2` and listed in the M33's `memory-region`, so Linux can load it |
| SRAM1, `0x0A043000`    | 116 KiB | Reserved as `cm33-sram1`, but not in `memory-region`. Needs a device tree change                |
| RETRAM, `0x0A080000`   | 124 KiB | No. OP-TEE marks it secure, and our firmware is non-secure                                      |
| SYSRAM, VDERAM, LPSRAM |         | No. Used by TF-A and DMA lists, the video codec, and the M0+                                    |

- **Access rules.** Upstream OP-TEE's tree for this board leaves SRAM2 non-secure with core filtering off. Our
  own suites agree: Linux and the M33 both use SRAM2 for the IPC window and debug ring. The CubeMX tree in
  `references/` differs: it gives SRAM2 to the M33 only, and Linux could not load firmware there.
- **Address.** `0x0A060000` and `0x20060000` are the same RAM. ST's SRAM examples (EV1 board) link code and data at
  `0x0A06xxxx`, the instruction-fetch alias.
- **Limits.** 128 KiB holds code, data and stack. SRAM2 also holds the memory-transport windows and debug rings of other
  suites, so this layout suits RPMsg firmware only, unless those move.

**The instruction cache is the harder route.** ST describes it as sitting on the M33's code bus, with a remap for
external memory. Our code runs at `0x80100000`, outside the code region, so enabling the cache alone should not help:
the firmware would have to be linked at a remapped alias, and Linux would have to load it at the DDR address. ST's
examples also set up the MPU and the data cache, which must leave the RPMsg buffers uncached. ST's release notes
mention turning the caches off at shutdown to protect the next start.

**Test build.** `prepare.py stm32mp25 timing --sram` puts vectors, code, data and stack in SRAM2. The resource
table and the RPMsg buffers stay in DDR. Staged as `stm32mp25-rpmsg-timing-sram{,-rproc1}`.

### SRAM2 on the board

`stm32mp25-rpmsg-timing-sram`, factory tree, M33 on `remoteproc0`, straight after the `pair` run. Three runs with
`exit=0` (`hil-stm32mp25-20261230-074453.log`, `-074455.log`, `-074457.log`). Linux loaded the image into SRAM2
without complaint. Same sources and copies as the DDR run; only the memory differs. Means in µs:

| Payload | Round trip, DDR | Round trip, SRAM2 | M33 receive | M33 send | Everything else |
| ------- | --------------- | ----------------- | ----------- | -------- | --------------- |
| 64 B    | 556             | 50                | 9           | 6        | 35              |
| 255 B   | 697             | 71                | 17          | 11       | 44              |
| 495 B   | 926             | 84                | 26          | 17       | 41              |

Isolated maxima of 2.7 and 3.8 ms raise two of these means. The minimum at 495 bytes is 78 µs in every run. The 1-byte
row was cut from the paste and is in the logs.

| Operation            | DDR cycles | SRAM2 cycles | Ratio |
| -------------------- | ---------- | ------------ | ----- |
| Write 512 B as words | 24,206     | 570          | 42    |
| Read 496 B as words  | 23,806     | 559          | 43    |
| CRC-32 of 495 B      | 134,163    | 2,751        | 49    |
| `asm::delay(10_000)` | 973,237    | 30,003       | 32    |

- **Running from uncached DDR was the main cost.** The M33's own work at 495 bytes falls from 710 to 43 µs.
- **Correction to step 1.12a.** "Everything else" is not only Linux. It fell from 216 to 41 µs without
  a Linux change, so most of it was M33 work outside the timed polls, such as the interrupt handler and the executor.
- `asm::delay` takes three cycles per pass here, against about 97 from DDR.
- The RPMsg buffers are still in uncached DDR, and that is fine at these speeds.

**Full `pair` run from SRAM2: PASS.** `stm32mp25-rpmsg-pair-sram`, `cm33.elf` SHA-256
`4b49121b793c5777830d30a6af67d280ada9fb4fd1bf18728afe3ffcfc0d5baf`, `hil-stm32mp25-20261230-075435.log`, `exit=0`:
ten minutes on two endpoints, then 10 application and 10 firmware restarts. The last 18 `R1` means are 82 to 187 µs,
on average 107 µs. The same test took about 884 µs from DDR and 1399 µs with the byte copies in step 1.10.

### Step 1.14: memory transport timing

Step 1.2 gave one number for the memory transport: 1706 µs per 495-byte round trip, from DDR, with no split. The
`memory-timing` suite runs the same `T1` and `T2` measurements as the RPMsg timing suite. `stm32mp25-memory-timing` runs from
DDR and `stm32mp25-memory-timing-sram` from the last 96 KiB of SRAM2, above the debug ring and the transport's window.

Bench tree, three runs each, all `exit=0` (`hil-stm32mp25-20261230-081829.log`, `-081831`, `-081833` from DDR,
`-081835`, `-081836`, `-081838` from SRAM2). Mean round trips in µs, with the RPMsg results for comparison:

| Payload | Memory, DDR | Memory, SRAM2 | RPMsg, DDR | RPMsg, SRAM2 |
| ------- | ----------- | ------------- | ---------- | ------------ |
| 64 B    | 272         | 30            | 556        | 50           |
| 255 B   | 610         | 55            | 697        | 71           |
| 495 B   | 944         | 68            | 926        | 84           |

- From SRAM2 the 495-byte round trip is 14 times shorter. The M33's receive falls from 449 to 11 µs.
- The memory transport is the faster one at every size from SRAM2. From DDR it loses that lead at 495 bytes, where hashing
  the payload costs about 344 µs each time, against 7 µs from SRAM2. RPMsg has no such check.
- The DDR result is 45% below the 1706 µs of step 1.2. That build compiles in trace logs for every message and polls
  with `try_send`. Which of the two costs the time was not measured.
- **The send time in these runs is wrong.** `m33_send_us` read 0.0 to 1.5 because this transport sends when `send` is called, before
  the timer started. That work was counted under `other_us`. The round trips and the receive times are not affected. The
  suite now times the call too. The RPMsg results are not affected, because its `send` works when polled.

## FRDM-i.MX93

The bench tree was used for steps 2.1 to 2.7 and the factory tree from step 2.8 on.

### Step 2.1: internal CAN loopback

`hil-imx93-20261230-090548.log`: PASS on the first run. Every link stage from `A1` to `M8` passed, `A6` included, then
`E15 PASS HWCHK-E1.5 CAN FIFO and FD loopback`. The loopback is inside the controller, so no transceiver or wiring was tested.

### Step 2.2: DMA scatter

`hil-imx93-20261230-090745.log`: PASS on the first run. It runs on eDMA3, so it did not exercise the eDMA4 channel spacing that
[step 2.5](#step-25-second-run-bus-fault-on-edma4) later found wrong.

### Step 2.3: platform with a restart

`hil-imx93-20261230-090908.log`: PASS on the first run. `A6` was not sampled, which is harmless.

| Stage | Passed                                                              |
| ----- | ------------------------------------------------------------------- |
| `P1`  | Handover to non-secure code, and the CMSE table version             |
| `P2`  | Claimed blocks read back. LPI2C1 is refused and faults when touched |
| `P3`  | Secure registers scrubbed, and releasing a claim closes the block   |
| `P4`  | Runtime clock check, with LPIT1 at 400/3 MHz                        |
| `P5`  | LPUART pads claimed, and a loopback round trip                      |
| `P6`  | Named GPIO output and input through the claimed port                |
| `R1`  | The firmware's 1 s period is within 2% on Linux's clock             |
| `P7`  | `P1` to `P6` pass again after a firmware restart without a reset    |

### Step 2.4: memory baseline

`hil-imx93-20261230-091045.log`: PASS, `exit=0`, on Linux 6.18.20. The `cm33.elf` on the board has SHA-256
`9a3661522bcc8d8fb6020e62165ce45518edcf9d046025666cae43f1bd00bad4`, the same as the staged image. This is the suite of step 1.2:

| Line | Measurement                                  | i.MX93                             | STM32MP25, step 1.2           |
| ---- | -------------------------------------------- | ---------------------------------- | ----------------------------- |
| `R1` | Mean of 100 round trips with 495-byte frames | 119 µs                             | 1706 µs                       |
| `R2` | Frames sent and echoed in 600 s              | 7,109,899, about 11,850 per second | 438,492, about 731 per second |
| `R2` | Payload rate, each direction                 | 5,865,665 bytes/s                  | 361,753 bytes/s               |

The likely reason is memory placement. On the i.MX93 the M33 runs from TCM and the frames are in OCRAM (`0x20480000`). In step
1.2 the STM32MP25's M33 ran from DDR, and moving it to SRAM2 later gave a similar gain. The two boards also
differ in clocks and mailbox, so this does not compare the chips. The run covers no restarts.

### Step 2.5: UART, 7E1 receive

First run: `HIL E11 FAIL 7E1 receive` at 09:27:46 UTC. This is the first stage, one byte over the 8–10 jumper with RTS/CTS on 11–36. The
log name and stage table were not reported.

**What the message means.** The driver returned a line error: overrun, framing, parity, noise or break. The test discarded which one. It was
not a timeout, so the receiver saw something.

**Not the cause:** the pad and input-select values, which match NXP's `imx93-pinfunc.h` for all four signals. The STM32MP25 passed the same
test code, so that is not a likely cause either.

**Cause:** the jumpers were on the wrong pins. With the wiring corrected, the next run got past this stage. The suite also declared no bias
for its pads, so RX and CTS had whatever pull was set before.

**Changes:** RX and CTS now have pull-ups, so a missing jumper gives a timeout. The test listens for 2 ms before it sends, fails if anything
arrives, and logs the exact error. The driver is unchanged. The rebuilt `cm33.elf` has MD5 `bffab980fb4fe4e1e54969d2cdf1f785`.
The STM32MP25 suite also builds with the new test. Its image on the board was not replaced.

### Step 2.5 second run: bus fault on eDMA4

With the wiring corrected, the M33 linked (`HIL M3 PASS` at 09:34:42.802 UTC) and then hard-faulted in the same second:

```text
pc=0x0fff19b0 lr=0x0ffe72e8 cfsr=0x00008200 hfsr=0x40000000 bfar=0x42022000
```

**What it means.** `cfsr` is a precise bus error with a valid address. `pc` is in `DmaChannel::new` for `DMA4_CH18`, on its first register
access after the clock was enabled. The 7E1 and 9N1 checks come before this point in the test, so both had passed.

**Cause.** The HAL placed eDMA4's channels 0x1000 apart, as NXP's `PERI_DMA4.h` says. NXP's own driver and Linux use 0x8000, so channel 18 is
at `0x420A_0000`, not `0x4202_2000` ([vendor errata](../vendor-errata.md#imx-93-edma4-channel-spacing)). The generator used the same wrong step for
the channel's TRDC grant, so it also opened the wrong block to the non-secure M33. The HAL's host test had the same number in it and passed.
Step 2.2 did not catch this because it runs on eDMA3, whose step is right.

**Fix:** 0x8000 in the HAL and in the generator, with a new generator test for channel 18's grant. The generated grants are now
`0x5247_0440` bit 3 for the management page and `0x5247_0444` bit 11 for the channel. The rebuilt `cm33.elf` has MD5
`a217838ef0b0bc81d74f13ba92c3e080`. The wired IPC suite for step 2.6 uses the same channel and was rebuilt too, but has not run.

**Rerun: PASS.** `hil-imx93-20261230-094029.log` has every stage passing, including E11 at 09:42:44 UTC: 7E1 with RTS/CTS, 9N1, and 1,000,000 bytes of UART
IPC frames received through eDMA4 channel 18. `A6` was not sampled, which is harmless. This confirms the 0x8000 step on the board.

### Step 2.7: timers, wrong wiring

`HIL E16 FAIL quadrature delta=0` at 09:44:21 UTC. The decoder saw no edges, and the jumpers turned out to be on the wrong pins. The log name
and stage table were not reported. Rerun with 31–29 and 26–40.

The pad routing matches NXP's `imx93-pinfunc.h`. The driver leaves `SC[CMOD]` at 0 while decoding. IMX93RM Rev. 7, 67.3.4.7 says that the two
inputs clock the counter in this mode and does not ask for a `CMOD` value. If the rerun with correct wiring still gives `delta=0`, check that first.

### Step 2.7 second run: the counter was disabled

`HIL E16 FAIL quadrature delta=0` again at 09:49:36 UTC, with the wiring checked and correct.

**Cause.** `Qei` never set `SC[CMOD]`, and IMX93RM Rev. 7 defines `CMOD = 0` as "TPM counter is disabled". The quadrature section does not
say that the mode overrides this, only that it takes precedence over the other modes. The rerun confirmed it.

**Changes.** `Qei::new` now sets `CMOD = 1` after enabling the decoder, and `free` stops the counter before it leaves quadrature mode. If
the count is still wrong, the test logs `SC`, `QDCTRL` and `CNT`, then toggles each output with TPM4 in plain input capture and logs
which channel saw it. That separates a decoder fault from a jumper, pad or GPIO fault. The rebuilt `cm33.elf` has MD5 `2336b57400c6268a3188caec6d0542c9`.

**Rerun:** `HIL E16 PASS quadrature and one-pulse overflow` at 09:52:35 UTC, with the same wiring. The log name and the rest of the stage
table were not reported.

### Step 2.8: RPMsg smoke test

`hil-imx93-20261230-095350.log`, factory device tree, `DURATION=30 RESTARTS=2`: **exit 124**, a time limit in the runner. This is the first
RPMsg run on the i.MX93. The setup check was fine: one remote processor, and `remoteproc-cm33` has its `mboxes`. The firmware
on the board matched the staged image (SHA-256 `edc5456c…`).

```text
[   32.390782] rproc-virtio rproc-virtio.1.auto: assigned reserved memory node vdevbuffer@a4020000
[   32.494656] imx-rproc remoteproc-cm33: imx_rproc_kick: failed (0, err:-62)
[   32.494681] virtio_rpmsg_bus virtio0: rpmsg host is online
[   32.494794] remoteproc remoteproc0: remote processor imx-rproc is now up
```

No `creating channel` line followed, so the M33 never announced its endpoint. The failed kick (`ETIME`) means that it did not take
Linux's first mailbox message either. `remoteproc0` still reported `running`, which says nothing about the firmware.

**First suspect: DDR is closed to our firmware.** (The [second run](#step-28-second-run-both-cores-on-one-mailbox-side) showed that this was not the whole cause.) The rings and buffers are in DDR at `0xA400_0000` and `0xA402_0000`, and our firmware runs non-secure.
TF-A's `trdc_n_mrc` gives the M33 (DID 2) all of DRAM as one region with `secure = true`. IMX93RM 22.7.1.45 says that non-secure
accesses to such a region are not allowed, so the first ring access faults. Our secure stage opened OCRAM and peripherals but left DDR
to the platform. Steps 2.1 to 2.7 kept their shared memory in OCRAM and could not show this. This run has no debug ring, so the fault itself was not
captured.

**Fix.** IMX93RM 22.3.6.2 refuses an access if any overlapping region denies it, so a window cannot be opened inside TF-A's region.
The generated secure stage now replaces that region with two non-secure ones, for the rings and for the buffer pool. The firmware gets those 1088 KiB and
no other DDR. The generator refuses windows that are not 16 KiB aligned, which is the TRDC's granularity. The `pair`, `tty`, `debug` and `c-linux` suites are rebuilt. The new `pair` image has SHA-256
`05cbbd9e2e88debcf09fe94b0f2ca56112578dc3df8c90908e2d338bf2b7b617`.

### Step 2.8 second run: both cores on one mailbox side

The rebuilt image (SHA-256 `05cbbd9e…`, confirmed on the board) failed in the same way: `exit 124`, `imx_rproc_kick: failed (0, err:-62)`,
no `creating channel` and `remoteproc0` at `running`. Opening DDR was not enough.

This section found a real fault, but [a third one](#step-28-root-cause-the-boot-rom-overwrites-the-resource-table) explains these failures by itself.

**Cause.** MU1 has two register windows, and a message written on one side arrives on the other. IMX93RM puts side A at `0x4422_0000` and side B at
`0x4423_0000`. In the factory tree, as in mainline, Linux's `mu1` is `mailbox@44230000` with SPI 22, which is side B. Our RPMsg firmware
was generated for side B too. Each core then waits on the side that only it writes to, so Linux's kick is never read (`ETIME`) and
the M33 can never announce its endpoint.

Our own device tree gives Linux side A, through UIO at `0x4422_0000`, and leaves side B to the M33. That is why steps 2.1 to 2.7 passed. The chip
database only described that arrangement, and the RPMsg generator reused it for a tree where Linux has the other side. The host
tests checked the generated code against the database, so they agreed with the mistake. On i.MX95 the factory tree's MU7 is at
`0x4243_0000`, side A, and the M7 uses side B, so that board is not affected.

**Fix.** The database entry for the i.MX93 RPMsg link now names the side left for the M33, side A. The register block, interrupt (MU1_A, 21),
clock gate and TRDC grant all follow from it. Memory channels are unchanged. The DDR windows from the first fix stay: TF-A's
configuration still closes that memory to non-secure code, although no run has shown the fault itself.

**The C firmwares had both faults.** R5 and R8 also used side B and did not open DDR. An earlier version of this page said that they run in secure mode.
That was wrong: only their first stage does, and it hands over to non-secure OpenAMP code. Both are fixed and rebuilt, and step 2.10 no longer needs a
special order. The R8 image passes its emulator check, which models neither the TRDC nor the other side of the mailbox.

**Debug build.** `hil/ipc-rpmsg-trace` runs the `pair` exchange with the M33's console in the OCRAM debug ring at `0x2048_4000`, which works
before the link does. It reports panics, hard faults, the negotiated ring addresses and the MU1 side A registers. It
boots `imx93-rpmsg-trace.dtb`, the factory tree plus the ring's reservation and UIO node.

The rebuilt `pair` image has SHA-256
`de125e7a8f155f498e43ca26f56edf466e289234c5e747e980195ce628c60fe8`, the trace image
`879d5974480b268a91c5e4390458435208a919d283cf9907fc1d1f3d419d408f`.

### Step 2.8 trace run: no name service in the negotiated features

The trace build ran at 10:20:10 UTC. The log name, exit code and a rerun of the plain `pair` suite were not reported.

```text
HIL vdev waiting for DRIVER_OK
HIL MU1_A tcr=0x0 tsr=0xf rcr=0x0 rsr=0x0
panic: panicked at hil/ipc-rpmsg-trace/mcu/../../../../shared/rpmsg/mcu.rs:156:39:
called `Result::unwrap()` on an `Err` value: NameServiceUnavailable
```

**What it shows.** The firmware boots, its console works and side A of MU1 is clocked and idle. It then saw `DRIVER_OK` and two
different ring addresses in the resource table, and stopped because bit 0 (`VIRTIO_RPMSG_F_NS`) of the negotiated features was zero.
It stops before it touches a ring or the mailbox, so this run confirms neither the side A fix nor the DDR windows.

**What is ruled out, from the sources and the built image:**

- The image offers the feature: `dfeatures` is 1 in its resource table at `0x2001_e000`, where the factory tree puts it.
- The secure entry functions read the right offsets (40, 48, 52 and 72), and the compiled check tests the right bit.
- The secure stage and the startup code do not write to the table, and no linker region overlaps it.
- Linux's `rpmsg` bus driver supports the name service in both NXP's 6.18 tree and mainline.

**Next:** Linux's own feature bits and a dump of the table at `0x2021_e000` show which side has the zero, without a new build.

### Step 2.8 root cause: the boot ROM overwrites the resource table

Read on the board after the trace run. Linux negotiated no features at all (`features` all zero, `status` 0x7), and the table held:

```text
000000 c0ffee00 c0ffee00 c0ffee00 c0ffee00
*
000020 c0ffee00 c0ffee00 00000000 c0ffee00
000030 c0ffee07 a4000000 c0ffee00 c0ffee00
000040 c0ffee00 c0ffee00 a4008000 c0ffee00
```

The whole table had been filled with `0xc0ffee00`. Only what Linux wrote afterwards is real: the features (0), the status (7) and the two ring
addresses. Linux took `dfeatures` from the filled table, and bit 0 of `0xc0ffee00` is zero.

**Cause.** On the i.MX93, TF-A starts the M33 in its boot ROM: it sets `M33_INITSVTOR` to 0 and passes our entry address in
`GPR9`. IMX93RM Rev. 7, 9.7.1.1 reserves system TCM from `0x2000_F000` to `0x2001_FFFF` for that ROM, and 9.6.2.1 makes it responsible for
initializing TCM for ECC. The resource table is at `0x2001_E000`, inside that range. Linux loads the table, starts the M33, and the ROM
destroys the table before our code runs. The manual does not give the fill value, so that the ROM writes this exact number is inferred. It is in none of
our images, and not in NXP's `imx_rpmsg.c`, mailbox and remoteproc drivers or any `rpmsg_platform.c` in RPMsg-Lite, so it is not a mailbox handshake value.

NXP's own i.MX93 examples handle this: `copyResourceTable()` in `rsc_table.c` rewrites the table when the firmware starts, and
`fsl,startup-delay-ms = <500>` in the device tree makes Linux wait for it. We had copied the address but not the step.

**Fix.** The secure stage now copies the table back from the code image before it hands over, on every start. R5 and R8, the two C firmwares, had
the same fault and the same fix. A boot check now fills the ROM's memory with this pattern first. The old images fail it with `dfeatures = 0xc0ffee00`,
as on the board, and the new ones pass.

**What this says about the two earlier failures.** This fault alone explains both, because the firmware stops before it uses the
rings or the mailbox. The closed DDR and the shared mailbox side are real faults in the configuration according to the manual and the device tree, and stay fixed,
but no run has shown either one.

The rebuilt `pair` image has SHA-256
`67bb82d99f18545eede108e6a660f73b7c22e72865233150c217da3f3190be8d`, the trace image
`b65568d3d2bce1c55d7fc1131ef677639acf4c4132ce8c4f01059f19e7f3d326`.

### Step 2.8 rerun: PASS

`hil-imx93-20261230-103203.log`, factory device tree, `DURATION=30 RESTARTS=2`: **`exit=0`**. The board ran the fixed image (SHA-256
`67bb82d9…`). This is the first RPMsg exchange on the i.MX93, and it confirms the resource table fix on the board.

| Line          | Result                                                                                                    |
| ------------- | --------------------------------------------------------------------------------------------------------- |
| `R1`          | PASS on both channels, 1, 255 and 495 bytes, mean round trip 113 and 107 µs                               |
| `R3`          | PASS, the paused channel resumed while the other carried the load                                         |
| `R2`          | PASS, 252,458 packets in 30 s, about 8,400 per second and 4,165,407 bytes/s each way                      |
| `R4 app`      | PASS, two application restarts, round trips 105 to 109 µs                                                 |
| `R4 firmware` | PASS, two firmware restarts, round trips 161 to 176 µs after the first and 139 to 140 µs after the second |

The round trip is longer after a firmware restart than before it (at most 113 µs). The cause is not known, and two restarts are too few to
call it a pattern. Step 2.9 has ten.

The run also shows that MU1 side A and the two DDR windows work. It does not show whether the old settings would have failed.

### Step 2.9: `pair` passes

`hil-imx93-20261230-103916.log`, 600 seconds and ten restarts of each kind, with the `pair` image `67bb82d9…` from before the fault record was added.

| Check                       | Result                                             |
| --------------------------- | -------------------------------------------------- |
| R1 at the start             | 139 µs, then 134 µs after R3                       |
| R2, 600 s                   | 5,038,468 packets, 4,156,731 B/s in each direction |
| R3                          | PASS                                               |
| R4, 10 application restarts | PASS, round trip 105–108 µs                        |
| R4, 10 firmware restarts    | PASS, round trip 106–225 µs, mean 160 µs           |

Throughput matches step 2.8 (4,165,407 B/s). Round trips after a firmware restart are slower and vary more than after an application restart. The two
measurements after one restart can differ by almost a factor of two (189 then 106 µs), so the slowdown is not fixed at each start. Its cause is not known.

### Step 2.10: R5 and R7 pass, R6 and R8 reset the board

Run before step 2.9, on the factory tree.

- **R5** (`hil-imx93-20261230-103601.log`): `exit=0`. OpenAMP on the M33 echoes to our Linux application.
- **R8** (`hil-imx93-20261230-103605.log`), started four seconds later: the board reset before the run returned. U-Boot printed
  `Reset Status: M33_REQ`, a reset requested by the M33. Both logs were in `/tmp` and are lost.

R5 and R8 are the same C firmware with a different reply. R5 started normally, and R8 was the first start after a C firmware had been stopped. It is not known
whether the reset came from the stop, the start or R8's own exchange.

**A gap that fits.** The C secure stage did not set `AIRCR.BFHFNMINS`, so a bus or hard fault in the non-secure code went to the secure
side. It did not set the secure `VTOR` either, which may still be the boot ROM's. The [1 October log](oct-1-imx93.md) traced the same `M33_REQ` to a ROM
handler that requests a system reset. Our Rust stage sends these faults to the non-secure vectors. The C stage now does both, so a fault parks the
M33 and leaves Linux running. This does not say what faulted, and a fault inside the ROM itself would still reset the board.

**Later the same day: R6 resets the board too, and R7 passes.** U-Boot printed `M33_REQ` again. R6 runs our Rust firmware, so the C firmware's missing
`BFHFNMINS` cannot be the whole explanation. The run order, and which C images were on the board, are not recorded yet.

| Run | M33 firmware | Linux side  | Result      |
| --- | ------------ | ----------- | ----------- |
| R5  | C, echo      | Rust        | PASS        |
| R6  | Rust         | `rpmsg_tty` | Board reset |
| R7  | Rust         | C           | PASS        |
| R8  | C, counter   | Rust        | Board reset |

Neither the firmware's language nor the Linux client separates the passes from the resets. **The cause is not known.**

**A second gap.** The Rust secure stage did not set the secure `VTOR` either. A fault that targets the secure state, such as a SecureFault, could
therefore still reach the boot ROM's handler. Both stages now set `VTOR` first. On a secure fault they also write a record to the start of system
TCM (Linux address `0x20200000`): `0x5ec0fa17`, CFSR, HFSR, SFSR, SFAR, BFAR, MSP_NS and EXC_RETURN.

The next run separates two cases:

- **The run fails but Linux stays up.** The fault came after our secure stage started, and the record says what it was.
- **The board still resets with `M33_REQ`.** The likely place is the boot ROM, before our first instruction.

Checked without the board: all five Rust suites build and pass the boot emulator, the C firmware passes `smoke.py`, and the `consortium-pmi-cmse`
tests pass. The emulator does not model the ROM, the TRDC or a restart, so it cannot reproduce the reset.

| Rebuilt image   | SHA-256     |
| --------------- | ----------- |
| R5 `openamp`    | `b683f8cb…` |
| R6 `tty`        | `42c32d9b…` |
| R7 `c-linux`    | `7ca724f2…` |
| R8 `c-firmware` | `87c571e6…` |
| `pair`          | `a91e5e29…` |
| `debug`         | `6e2dc7b3…` |

None of these had run on the board when this was written. The 2.9 run in progress uses the earlier `pair` image (`67bb82d9…`).

### Step 2.10 rerun: R6 and R8 pass

| Run | Log                             | Result   |
| --- | ------------------------------- | -------- |
| R6  | `hil-imx93-20261230-105339.log` | `exit=0` |
| R8  | `hil-imx93-20261230-105340.log` | `exit=0` |

The board did not reset. Both logs are copied to `~/logs`. Their checksums match the staged images.
The log names are one second apart, so it is not certain that the board was power-cycled between the runs.

**This does not explain the resets.** The rebuilt images change where a secure fault goes, not whether one happens. A fault after the last
exchange would now park the M33 and still let the run pass. The fault record at `0x20200000` has not been read. One pass each also cannot rule out
an intermittent reset.

### Step 2.10: all four pass in sequence

Same boot, images rebuilt with the fault record, old runner. No reset in any run, and every checksum matches the staged image.

| Run | Log                             | Result                                              |
| --- | ------------------------------- | --------------------------------------------------- |
| R8  | `hil-imx93-20261230-105340.log` | PASS                                                |
| R6  | `hil-imx93-20261230-105555.log` | PASS                                                |
| R8  | `hil-imx93-20261230-105559.log` | PASS                                                |
| R5  | `hil-imx93-20261230-105611.log` | PASS, lengths 1, 255 and 496, mean round trip 89 µs |
| R7  | `hil-imx93-20261230-105615.log` | PASS                                                |
| R8  | `hil-imx93-20261230-105651.log` | PASS, fault record then all zero                    |
| R5  | `hil-imx93-20261230-105704.log` | PASS                                                |
| R8  | `hil-imx93-20261230-105707.log` | PASS, fault record below                            |

```text
00000000 00000000 40000000 00000001
e000ed0c e000ed38 2000ef18 ffffffb9
```

R8 clears only the first word when it starts, so R8 itself recorded no fault. The other words were written after the all-zero dump and before the last R8
started: while R5 ran or was stopped, or at the stop of the R8 before it.

| Field      | Value        | Meaning                                                                                  |
| ---------- | ------------ | ---------------------------------------------------------------------------------------- |
| HFSR       | `0x40000000` | Escalated to HardFault                                                                   |
| SFSR       | `0x00000001` | `INVEP`: non-secure code branched to a secure address that is not an entry point         |
| SFAR, BFAR | not valid    | Neither valid bit is set                                                                 |
| MSP_NS     | `0x2000ef18` | Above the main loop's stack pointer (`0x2000ef10`), which intact code cannot reach there |
| EXC_RETURN | `0xffffffb9` | Taken from non-secure thread mode                                                        |

With the first images this fault would have gone to the boot ROM's vectors, and so to the `M33_REQ` reset.

### Step 2.10 likely cause: the M33 still runs after a stop

TF-A stops the M33 by starting WDOG1 and then waiting for the reset state. Its wait is inverted. The reference manual (32.5.3.29) defines
`FUNC_STAT[RST_STAT]` as 0 for reset asserted and 1 for reset released. TF-A (`plat/imx/imx93/src.c`, upstream and NXP `lf_v2.14`) loops while the bit is 0. Before
the watchdog fires the bit is 1, so the call returns at once and Linux reports `offline`. The timeout is 1000 ticks of the 32 kHz clock, so the M33 can run for about
30 ms more.

Our runner copied, hashed and loaded the next image straight away. Loading writes over TCM that the M33 is still executing. This accounts for:

- the corrupt stack pointer and the branch to a secure address;
- the C firmware faulting, because it polls and never sleeps;
- `pair` surviving its firmware restarts, because it reloads the same image over itself;
- the first reset, which came after the runner's header. The runner prints that before it stops the old firmware.

**Not proven on the board.** For the R6 reset, the firmware that ran before it is not recorded.

**Fix in the runner:** `scripts/hil/run.sh` and `scripts/hil/rpmsg/run.sh` wait one second after stopping an i.MX93 M33. The cause belongs to TF-A, so any other program
that stops the M33 and loads a different image needs the same wait. `RemoteProc::stop` in `consortium-runtime-app` does not wait yet.

**Check:** run R5, stop it, wait one second and read the record before anything is loaded. A zero first word means that neither R5 nor the stop faults by itself.

**Result:** as expected. R5 passed (`hil-imx93-20261230-110058.log`). After the stop the first word was `00000000` and the other seven were unchanged from the
earlier dump, so no new fault was recorded. R8 then passed (`hil-imx93-20261230-110108.log`). This supports the explanation above. It is one trial, and the
30 ms window itself has not been measured.

### Step 2.11: `debug` with a panic passes

`hil-imx93-20261230-110341.log`, factory tree, new runner with the one-second wait, `exit=0`.

| Check                                 | Result                                                                              |
| ------------------------------------- | ----------------------------------------------------------------------------------- |
| IPC with no debug console attached    | PASS, round trip 126 and 112 µs                                                     |
| R2, 600 s                             | 5,809,324 packets, 4,792,685 B/s in each direction                                  |
| R3                                    | PASS                                                                                |
| Decoded debug text                    | PASS                                                                                |
| R4, application and firmware restarts | PASS, last round trip 174 µs                                                        |
| Panic text on Linux                   | `HIL RPMsg panic`, with its file and line (`mcu.rs:154:16`)                         |
| Debug records dropped under load      | Yes, 1 to 4 at a time in the lines seen. Application traffic has priority by design |
| Chip temperature during the traffic   | 48 °C, stable                                                                       |

- **After the panic** `remoteproc` still says `running`. Nothing tells it that the firmware panicked.
- **`imx_rproc_kick: failed (0, err:-62)`** appears once, 2.2 s after the last start. It is a mailbox timeout (`ETIME`). The likely reason is that the panicked M33 no
  longer reads its mailbox.
- **The restart wait works.** The kernel log shows the last stop at 665.04 s and the next start at 666.05 s.
- **Traffic was 15% faster than in step 2.9** (4,156,731 B/s), although the M33 also logged every message. The cause is not known. The two runs used
  different firmware images, so this does not show that logging speeds up the link. It does show that logging did not reduce throughput here.

**Log size.** The firmware logs every echo, and the log had reached 58 MB within the first two minutes. The runner now keeps the first 20 echo lines and the first 20 loss reports of
each probe, and prints a count of all of them at the end. All other lines are kept. Its first board run was [step 3.7](#step-37-debug-with-a-panic-passes).

### Steps 2.12 and 2.16: measurements for the TF-A patch

They test the [likely cause](#step-210-likely-cause-the-m33-still-runs-after-a-stop) of the resets in step 2.10 and supply the results that the
[TF-A patch](../upstreaming.md#the-tf-a-patch) needs.

| Step | TF-A in the boot image | Expected                                         | What it decides         |
| ---- | ---------------------- | ------------------------------------------------ | ----------------------- |
| 2.12 | Current, unpatched     | `EARLY RETURN`, about 31 ms                      | Whether the bug is real |
| 2.16 | Patched                | `STOPPED IN TIME`, and RPMsg restarts still pass | Whether the patch works |

`scripts/hil/m33_stop` runs firmware that increments a counter in DRAM and measures how long it keeps counting after Linux reports `offline`, over five trials.

**Step 2.12: the M33 keeps running for 30.3 ms after Linux reports it offline.** `m33-stop-20261230-125534.log`, 5 of 5 trials, `EARLY RETURN`, `exit=0`.

| After Linux reported `offline` | Five trials                                                              |
| ------------------------------ | ------------------------------------------------------------------------ |
| M33 last counted               | +30.302 to +30.316 ms                                                    |
| `RST_STAT` asserted            | +30.329 to +30.344 ms                                                    |
| `RST_STAT` released            | +30.453 to +30.468 ms, about 124 µs later                                |
| `SRSR[M33PMIX_RST]`            | Set at +30.316 ms in trial 1. Linux could not clear it for trials 2 to 5 |

Linux got its answer after 0.4 ms. The sampler's longest gap was 32.4 µs, well below the 124 µs. The M33 stops when the watchdog expires, not when the
call returns. This confirms the early return. That it caused the resets in step 2.10 is still the likely explanation, not a proven one.

**The patch no longer uses the latched flag.** The first draft cleared `SRSR[M33PMIX_RST]` and waited for it. If the clear has no effect, the flag still reads as set from
the stop before, and the call returns early again. U-Boot's comment says `clear srsr in sec mode`, so TF-A may be able to clear it, but that is not tested. Both versions
now wait for `RST_STAT` to be asserted and then released, which is what this test measured. Both compile in the upstream tree.

The board runs NXP's TF-A, whose `src.c` is older than upstream's, so the upstream draft does not apply to it. A second version for NXP's `lf_v2.14` does. NXP's tree at `lf-6.18.20-2.0.0` builds
with it.

**Boot image for step 2.16**, made from a dump of the board's card as in [the guide](../upstreaming.md#building-the-patched-boot-image).

| File                       | MD5                                |
| -------------------------- | ---------------------------------- |
| Dump of the current image  | `5bf9710e22051b1945b069e20e7e4a37` |
| New image, 2,246,656 bytes | `242e8b4a1ef439a0738cd2edac1717b9` |

The ELE firmware, SPL, U-Boot and OP-TEE are unchanged, all load addresses are the same, and the hashes in the container are valid. Rebuilding the container with
the old TF-A gives the old container byte for byte.

**Step 2.16, stop test: PASS.** `m33-stop-20261230-131345.log`, `STOPPED IN TIME` in 5 of 5 trials, `exit=0`. The board boots, and its console shows
`BL31: v2.14.1(release):lf-6.18.20-2.0.0-m33stop`.

| Relative to Linux reporting `offline` | Step 2.12, NXP's TF-A       | Step 2.16, patched         |
| ------------------------------------- | --------------------------- | -------------------------- |
| M33 last counted                      | 30.30 to 30.32 ms **after** | 0.32 to 0.48 ms **before** |
| `RST_STAT` released                   | 30.45 to 30.47 ms after     | 0.17 to 0.33 ms before     |
| Time the stop takes                   | 0.39 to 0.43 ms             | 31.04 to 31.21 ms          |

The longer stop is the watchdog timeout, which the call now waits for.

**Step 2.16, restart runs: PASS**, factory tree, with `STOP_WAIT=0`. This removes the 1 s that the runner normally waits after each stop on i.MX93.

| Run                                                   | Log                             | Result   |
| ----------------------------------------------------- | ------------------------------- | -------- |
| `pair`, 30 s, 10 application and 10 firmware restarts | `hil-imx93-20261230-131605.log` | `exit=0` |
| `c-firmware`, a different image right after `pair`    | `hil-imx93-20261230-131647.log` | `exit=0` |

Only a file copy, or nothing at all, separates each stop from the next start. The same runs were not made without the wait on NXP's TF-A, and the resets of
step 2.10 were intermittent. So these runs show that the patch breaks nothing, and the stop test shows that it fixes the early return.

The first try (`hil-imx93-20261230-131404.log`) ended with `exit=2` and a shell syntax error in `hil/rpmsg/run.sh`. The copy on the board was damaged: it had been copied
just before a power cycle, without `sync`. A new copy of the same file worked.

### Steps 2.13 and 2.14: memory channels with the M33 on side A

COM-I gives memory channels the same MU1 sides as RPMsg and the factory tree.

| Side of MU1      | Before, step 2.4 | Now        | Interrupt |
| ---------------- | ---------------- | ---------- | --------- |
| A (`0x44220000`) | Linux, UIO       | M33        | 21        |
| B (`0x44230000`) | M33              | Linux, UIO | 22        |

- The chip database holds the change, for MU2 too. The generated M33 code now has the same mailbox type, interrupt and clock gate as the RPMsg firmware
  that passed in steps 2.8 to 2.11.
- `bench-imx93-mua.dtb` is `bench-imx93.dtb` with the `mu1` node moved and, after the failure below, its clock on a parent bus.
- Suites: `imx93-rpmsg-memory-mua` (SHA-256 `c25320a2`) and `imx93-platform-mua`.
- No speed change is expected, because the memory and the transport are the same.
- The i.MX95 needs no change. Linux is on side A of MU7 and the M7 on side B, in the factory tree and in both transports.

**Step 2.13, first run: FAIL.** `hil-imx93-20261230-125632.log`, `exit=135`. The Linux application died with a bus error before printing anything.

**Cause: the clock of side B was off.** This is the fault that [1 October](oct-1-imx93.md#problem-2-the-application-panics-the-kernel) recorded, and the reason the
sides were swapped then. The change for COM-I missed it.

- Linux turns off unused clocks during boot. `mu1_a` is exempt (`CLK_IGNORE_UNUSED`), `mu1_b` is not.
- The `clocks` line in the `generic-uio` node has no effect. `uio_pdrv_genirq` only calls runtime power management and never enables a clock.
- RPMsg is not affected, because Linux's mailbox driver enables the clock itself.

**Fix:** `mu1` now sits under a `simple-pm-bus` node that holds the clock. Opening the UIO device wakes the parent, which turns the clock on until the
device is closed. The generator needed the same change, because its trees also put `clocks` on the UIO node.

**Step 2.13, second run: PASS.** `hil-imx93-20261230-130112.log`, `exit=0`, same suite, tree with MD5 `be4e94db`.

| Check           | Step 2.4, M33 on side B | Step 2.13, M33 on side A                |
| --------------- | ----------------------- | --------------------------------------- |
| Mean round trip | 119 µs                  | 119 µs                                  |
| Each direction  | 5,865,665 B/s           | 5,856,606 B/s (709,894 packets in 60 s) |

The side makes no difference to speed. `44230000.mu1` sits under `mu1-bus`, and `mu1_b` had an enable count of 0 after the run, so the clock is released again
when the application exits.

**Step 2.14: PASS.** `hil-imx93-20261230-130259.log`, `exit=0`, suite `imx93-platform-mua` with `RESTART=1`. The handshake stages, P1 to P6 and R1 pass.
P7 passes too: after a restart without a reset, P1 to P6 pass again. A6 is `-`, which is informational: the runner samples the doorbell and can miss it.

**Steps 2.17 and 2.18: pending.** The UART and timer suites are rebuilt for the new sides (`imx93-uart-mua`, `imx93-timer-mua`) and need
`bench-imx93-mua.dtb`. The wired UART suite is rebuilt too. The CAN and scatter suites still use the old sides and `bench-imx93.dtb`.

### Step 2.19: secure fault record

**PASS**, `hil-imx93-20261230-132553.log`. The firmware (`f6e291a2…`) matches the staged image. It read the Secure address
`0x30000000` from Non-secure code on purpose, and Linux stayed up.

```text
breadcrumb: 5ec0f047
record: 5ec0fa17 00000000 00000000 00000048 30000000 e000ed38 2000e4a8 ffffffb9
```

| Word       | Value        | Meaning                                                                             |
| ---------- | ------------ | ----------------------------------------------------------------------------------- |
| SFSR       | `0x00000048` | AUVIOL and SFARVALID: a security attribution violation with a valid address         |
| SFAR       | `0x30000000` | The address the firmware read                                                       |
| CFSR, HFSR | `0`          | No bus or usage fault, and SecureFault was taken directly instead of as a HardFault |
| BFAR       | `0xe000ed38` | Not valid, because CFSR is 0                                                        |
| MSP_NS     | `0x2000e4a8` | In the firmware's Non-secure RAM                                                    |
| EXC_RETURN | `0xffffffb9` | Taken to Secure from Non-secure thread mode on MSP                                  |

This confirms the `__s_fault` fix on the board. The earlier handler overwrote `lr` before saving it, so its last word was a code address.
The old handler was not run with this suite.

The breadcrumb's low byte is `0x47`, not a reset step. The handler keeps the low byte of the first debug word, and by then that word held the
ring's `CDBG` magic, which ends in `G` (`0x47`). A breadcrumb names a step only if the fault came before the debug ring started.

## FRDM-i.MX95

Booted from the SD card.

### Step 3.1: ELE UID

`hil-imx95-20261230-112303.log`, bench tree, `RESULT: FAIL`. Every graded stage passed except A8.

| Stage | Result                                                                        |
| ----- | ----------------------------------------------------------------------------- |
| D3    | PASS: the M7 read the UID over ELE MU5 by polling, and its cached copy agrees |
| D3I   | PASS: a second read through IRQ 26, one entry, same UID                       |
| A8    | MISSING: `mu7 count did not move (0) although the handshake completed`        |

**A8** asks whether Linux had counted the M7's interrupt when the handshake returned. The log's timestamps show why it had not:

| Time after the request (A5) | Event                                            |
| --------------------------- | ------------------------------------------------ |
| 66 µs                       | The handshake returned                           |
| 476 µs                      | The `mu7` count was still 0                      |
| 1.0 s                       | The count went from 0 to 1 (A11)                 |
| 10 s                        | 10 messages received with no gaps, 10 interrupts |

The application found the M7's answer in shared memory at its first check, so it did not need the interrupt. No interrupt was counted for the answer or
for the first message, which was also read without one. The same line then worked for the messages that followed. The likely reason for the missing count is that
the application cleared the doorbell before Linux took the interrupt.

**Grading changed:** `run.sh` no longer requires A8. A11 checks the same interrupt line and is still required, and a line that says `HIL A8 FAIL` still fails the run. With
that rule this run has no failing stage.

**UID:** `scripts/hil/check-uid.sh` compares the log with Linux's `/sys/devices/soc0/serial_number`, which TF-A reads from ELE by itself, and optionally with U-Boot's
`ele_info`. It never prints a UID. **All 32 digits match in both comparisons.**

### Step 3.2: platform passes

`hil-imx95-20261230-113229.log`, bench tree, `RESULT: PASS`. P1–P4, R1 and every required IPC stage passed. A6 and A8 were absent, which the runner allows. A8 was absent
in step 3.1 too, so the fast handshake was not a one-off.

### Step 3.3: memory baseline

`hil-imx95-20261230-113438.log`, bench tree, `PASS imx95 memory`, `exit=0`, 10,584,815 packets. Firmware SHA-256 `daa60147`, the same in the suite and in `/lib/firmware`.

| Measure                        | FRDM-i.MX95 | FRDM-i.MX93        |
| ------------------------------ | ----------- | ------------------ |
| Mean round trip (R1)           | 116 µs      | 119 µs             |
| Bytes per second each way (R2) | 8,732,469   | about 5.87 million |

Throughput is about 49% higher than on the i.MX93, while the round trip is almost the same. The cause was not investigated.

Early in the run `a55-thermal` and `ana-thermal` read 42 °C. `pf09`, `pf53_soc` and `pf53_arm` read 105 °C, which is not a measurement: the System Manager's
`PF09_TempGet` and `PF53_TempGet` return 105 whenever none of the power chips' 110, 125, 140 and 155 °C flags is set.

### Step 3.4: RPMsg smoke test

`hil-imx95-20261230-115012.log`, factory tree, 30 seconds and 2 restarts, `PASS imx95 pair`, `exit=0`. Firmware SHA-256 `30d6d564`.
The M7 is `remoteproc0` and the device tree has `imx95-cm7/mboxes`. `remoteproc1` is `neutron-rproc`.

- R1: 73–90 µs mean round trip over ten probes.
- R2: 722,876 packets, 11,925,012 bytes/s in each direction. The [memory baseline](#step-33-memory-baseline) had 8,732,469 bytes/s and 116 µs, but over 600 seconds.
- R3 resumed. R4 passed two application and two firmware restarts. The slower round trips seen after firmware restarts on the i.MX93 did not appear.

### Step 3.5: `pair` passes

`hil-imx95-20261230-115654.log`, factory tree, 600 seconds and ten restarts of each kind, `PASS imx95 pair`, `exit=0`. Firmware SHA-256 `30d6d564`, as in step 3.4.

| Check                       | Result                                               |
| --------------------------- | ---------------------------------------------------- |
| R1 at the start             | 80 µs, then 110 µs after R3                          |
| R2, 600 s                   | 14,389,816 packets, 11,870,573 B/s in each direction |
| R3                          | PASS                                                 |
| R4, 10 application restarts | PASS, round trip 73–94 µs, mean 79 µs                |
| R4, 10 firmware restarts    | PASS, round trip 69–106 µs, mean 75 µs               |

Throughput is within 0.5% of the 30-second run in step 3.4, so the short run was representative. It is 2.9 times the i.MX93's and 36% above
this board's memory baseline. Firmware restarts do not slow the round trip here, unlike on the i.MX93.

### Step 3.6: all four interop runs pass

Factory tree, one after another in the same boot, each `exit=0`:

| Stage | Peer                   | Log                             |
| ----- | ---------------------- | ------------------------------- |
| R5    | OpenAMP firmware       | `hil-imx95-20261230-121319.log` |
| R6    | Linux `rpmsg_tty`      | `hil-imx95-20261230-121321.log` |
| R7    | C application on Linux | `hil-imx95-20261230-121322.log` |
| R8    | C firmware             | `hil-imx95-20261230-121324.log` |

The M7 was stopped and reloaded between the runs without a fault or a reset. On the i.MX93, R6 and R8 first reset the board in this
sequence ([step 2.10](#step-210-r5-and-r7-pass-r6-and-r8-reset-the-board)).

### Step 3.7: `debug` with a panic passes

`hil-imx95-20261230-121507.log`, factory tree, `PASS imx95 debug`, `exit=0`.

| Check                                 | Result                                                                         |
| ------------------------------------- | ------------------------------------------------------------------------------ |
| IPC with no debug console attached    | PASS                                                                           |
| R2, 600 s                             | 8,544,258 packets, 7,049,004 B/s in each direction                             |
| R3                                    | PASS                                                                           |
| Decoded debug text                    | PASS                                                                           |
| R4, application and firmware restarts | PASS, last round trips 88 and 106 µs                                           |
| Panic text on Linux                   | `HIL RPMsg panic`, with its file and line (`mcu.rs:116:16`)                    |
| Debug records dropped under load      | Yes, 1 at a time in the lines seen. Application traffic has priority by design |

**Traffic was 41% slower than in step 3.5** (11,870,573 B/s). That is about 70 µs per 495-byte frame instead of 42 µs. The `debug` firmware logs one message per frame and
sends the messages over the same RPMsg link, so logging is the likely cause. The two runs also used different firmware images. On the i.MX93 the `debug` run was
15% faster than `pair`, which is still unexplained.

The total number of dropped records was not counted. `remoteproc` still says `running` after the panic, as on the
i.MX93. The `offline` one is `neutron-rproc`.

**Runner bug, fixed.** The summary said `0 records lost in 14 reports` although each report said `count=1`. The console puts color codes between the name and the number,
so the runner did not find the number. The number of reports was right. The runner's test now uses colored lines.

### Memory transport against RPMsg

The question after steps 3.4 and 3.5 was why RPMsg moved more data than the memory transport. Payload is 495 bytes.

| Board and memory             | Memory, bytes/s each way | RPMsg, bytes/s each way | Memory round trip | RPMsg round trip |
| ---------------------------- | ------------------------ | ----------------------- | ----------------- | ---------------- |
| FRDM-i.MX95                  | 8,732,469                | 11,870,573              | 116 µs            | 69–110 µs        |
| FRDM-i.MX93                  | 5,865,665                | 4,156,731               | 119 µs            | 105–139 µs       |
| STM32MP25, M33 code in DDR   | 361,753                  | 389,020                 | 1706 µs           | 1399 µs          |
| STM32MP25, M33 code in SRAM2 | not compared             | not compared            | 68 µs             | 84 µs            |

The last row is from the timing suites and the others are from the 10-minute suites, so compare within a row only.

**The builds differ in logging.** The memory suites' firmware is built with `consortium_ipc_memory=trace` and formats at least four log messages for each
echoed frame. The RPMsg firmware logs nothing per frame. [Step 3.9](#step-39-logging-does-not-explain-the-gap) shows that this is **not** why the memory transport is slower on the
i.MX95. Other differences, from the code:

- The memory transport holds one frame per direction. RPMsg has 16 buffers per ring, so messages can queue.
- The memory transport computes a CRC-32 on each write and read. RPMsg has no such check.
- The i.MX93 memory window is in OCRAM. The i.MX95 window and all RPMsg buffers on the i.MX boards are in DDR.

On the i.MX95 the memory matters most: [step 3.10](#step-310-tcm-makes-the-memory-transport-faster-than-rpmsg) moved the window to TCM and the memory transport became faster than RPMsg in DDR. The other two are not measured.

### Step 3.8: Linux can use the M7's TCM

**Why TCM and not OCRAM.** `configs/other/mx95frdmrpmsg.cfg` in imx-sm gives OCRAM to the A55 only, so the M7 cannot use it with this boot image. It does
give the A55 access to the M7's TCM (`0x20380000`–`0x2047FFFF`).

**PASS**, `exit=0`. `scripts/hil/tcm-check.c` ran after step 3.5 in the same boot, with the M7 running the `pair` firmware. 32-bit, 64-bit and 8-bit writes
to 4 KiB at `0x20420000` (`0x20020000` on the M7) all read back correctly. The tool then put the old contents back. With 64-bit accesses through an uncached mapping:

| 496 bytes from Linux  | Time    | Per access   |
| --------------------- | ------- | ------------ |
| Read                  | 8.36 µs | about 135 ns |
| Write, with a barrier | 1.31 µs | about 21 ns  |

Reads are the expensive direction, about 6 times slower than writes. The transport copies 32 bits at a time, so its reads may take up to twice as long.

In step 3.9's boot, on the bench tree, the tool also timed DDR:

| 496 bytes from Linux | TCM     | DDR      |
| -------------------- | ------- | -------- |
| Read                 | 8.85 µs | 10.34 µs |
| Write                | 1.30 µs | 1.26 µs  |

From Linux, TCM is about 14% faster to read and no faster to write. This says nothing about the M7's side, which has the shorter path to TCM.

### Steps 3.9 and 3.10: memory transport without logging

60 seconds each, from a power cycle.

| Step | Suite                      | Tree                   | Firmware MD5 | Change                                    | Compare with |
| ---- | -------------------------- | ---------------------- | ------------ | ----------------------------------------- | ------------ |
| 3.9  | `imx95-rpmsg-memory-quiet` | `bench-imx95.dtb`      | `30b32eef`   | `DEFMT_LOG=info`, so no message per frame | step 3.3     |
| 3.10 | `imx95-rpmsg-memory-tcm`   | `imx95-memory-tcm.dtb` | `4a730f8d`   | The window moves to the M7's data TCM     | step 3.9     |

The window is 16 KiB, between the firmware's data and its stack. The toolchain cannot describe it yet, so `scripts/hil/tcm_window.py` makes the step 3.10
firmware from the step 3.9 one. It changes two address instructions and adds a segment that makes Linux clear the window when it loads the image.

### Step 3.9: logging does not explain the gap

`hil-imx95-20261230-123039.log`, bench tree, `PASS imx95 memory`. Firmware SHA-256 `9bcc8e24`, the same in the suite and in `/lib/firmware`.

| Measure               | Step 3.3, with logging, 600 s | Step 3.9, without, 60 s | RPMsg, step 3.5 |
| --------------------- | ----------------------------- | ----------------------- | --------------- |
| Round trip (R1)       | 116 µs                        | 105 µs                  | 69–110 µs       |
| Bytes/s each way (R2) | 8,732,469                     | 8,406,727               | 11,870,573      |

Without logging the round trip was 11 µs shorter, but throughput was 4% **lower**. One run of each cannot show whether that 4% is more than normal variation.
It does show that logging does not hold the throughput back. RPMsg is still 41% faster. The causes left are the single frame per direction, the CRC and the memory.

### Step 3.10: TCM makes the memory transport faster than RPMsg

`hil-imx95-20261230-123352.log`, `imx95-memory-tcm.dtb`, `PASS imx95 memory`, `exit=0`. Firmware SHA-256 `35c4b1b4`, the same in the suite and in `/lib/firmware`.

| Measure               | DDR, step 3.9 | TCM, step 3.10 | RPMsg in DDR, step 3.5 |
| --------------------- | ------------- | -------------- | ---------------------- |
| Round trip (R1)       | 105 µs        | 36 µs          | 69–110 µs              |
| Bytes/s each way (R2) | 8,406,727     | 14,423,250     | 11,870,573             |

Only the window's place changed from step 3.9. Throughput rose by 72% and is 22% above RPMsg in DDR, still with one frame per direction and the CRC. The RPMsg run was
600 s and these were 60 s, one run each.

Linux itself reads a frame from TCM only about 1.5 µs faster than from DDR (step 3.8), so most of the 69 µs saved per round trip must come from the M7's side. That side
was not timed on its own.

**This does not show that the memory transport is faster than RPMsg in general.** With RPMsg in TCM too, [RPMsg is faster](#step-311-rpmsg-in-tcm).

### Step 3.11: RPMsg in TCM

`hil-imx95-20261230-124738.log`, `imx95-rpmsg-tcm.dtb`, `PASS imx95 pair`, `exit=0`. R1 to R4 pass, with 10 application and 10 firmware restarts. The kernel log shows
`assigned reserved memory node vdevbuffer@20424000` on each start, so Linux did use TCM.

| Bytes/s each way (R2) | DDR              | TCM               | Gain |
| --------------------- | ---------------- | ----------------- | ---- |
| Memory transport      | 8,406,727 (3.9)  | 14,423,250 (3.10) | 72%  |
| RPMsg                 | 11,870,573 (3.5) | 20,829,428        | 75%  |

| Round trip (R1)                   | DDR                           | TCM                          |
| --------------------------------- | ----------------------------- | ---------------------------- |
| Memory transport, one measurement | 105 µs                        | 36 µs                        |
| RPMsg, during the restarts        | 69–106 µs, means 79 and 75 µs | 34–48 µs, means 39 and 39 µs |

- **Both transports gain about the same from TCM.** So the memory slows both, and does not explain the difference between them.
- **RPMsg moves 44% more data in TCM**, and 41% more in DDR. The causes left are the single frame per direction and the CRC. They are not separated yet.
- **The round trips are about equal in TCM.** With one message in flight, the queue does not help RPMsg. This points to the single frame per direction rather
  than to the CRC, but does not prove it.
- The first two R1 results of the run were 50 and 63 µs, before the traffic test.
- The DDR run of RPMsg was 600 s and the others were 60 s. One run each.

| Area    | Linux address | M7 address   | Size   |
| ------- | ------------- | ------------ | ------ |
| Ring 0  | `0x20420000`  | `0x20020000` | 8 KiB  |
| Ring 1  | `0x20422000`  | `0x20022000` | 8 KiB  |
| Buffers | `0x20424000`  | `0x20024000` | 32 KiB |

The tree is the factory RPMsg one with only these three areas moved. The firmware is the `pair` suite with the addresses changed in its generated module
(`scripts/hil/tcm_rpmsg.py`), SHA-256 `9ea23189`. The Linux application is the one from step 3.5. As a check, the same build without the change differs from step 3.5's
firmware in 6 bytes of code. The resource table stays in DDR.

## Still open

- R5's first timeout has no known cause. It did not return in six later runs, five of them after a cold boot. If it
  does, save the log and `/sys/class/rpmsg` before the power cycle, because `/tmp` is lost.
- The short on CN5 pin 28 (I2C2 SCL) is not located. HDMI, the camera and touch need that line.
- Decide whether RPMsg firmware should use [SRAM2](#sram2-on-the-board) by default on STM32MP25. The other suites
  share SRAM2 with their windows and rings, and need a layout first.
- Suites built before the aligned copies die at message 128, so rebuild them before any run over two minutes.
- The toolchain accepts a time driver whose clock has no known rate. It should reject it at build time.
- `run.sh` does not grade `clock` and `PLL` errors, so a release run can pass with a wrong clock.
- The i.MX 9 CAN driver rounds its nominal divider the same way (`presdiv` in
  `consortium-hal-imx9/src/can.rs`). A clock that 16 × the bit rate divides, such as CAN2's
  24 MHz at 500 kbit/s in the wired suites, is unaffected. Not fixed yet.
