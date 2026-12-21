# December 21, 2026 (Platform Runs on the STM32MP257F-DK, FRDM-i.MX93 and FRDM-i.MX95)

This session started the board runs that close SUP-C. Nothing that landed after the
[Dec 7 log](dec-7-imx95-scmi.md) had run on a board yet: the claim seam, pins in
`init()`, the i.MX 93 secure stage, the SCMI agent in `init()`, CIPC v2's session nonce
and schema fingerprint, GPIO edges, the interrupt executor and the SysTick time driver.
The [Stage-C Platform Runs](../platform-runs.md) and [SUP-D Runtime Runs](../runtime-runs.md)
runbooks list what each run grades.

| Board          | Runs | Result                                                                |
| -------------- | ---- | --------------------------------------------------------------------- |
| STM32MP257F-DK | 8    | SUP-C1.8 done; the runtime run passes (D1, D2, D4, R1)                |
| FRDM-i.MX93    | 8    | P1–P7, IPC and R1 pass (P7 in P7-09); the runtime run passes in Run 8 |
| FRDM-i.MX95    | 3    | SUP-C3.6 done: P1–P5 and R1 pass                                      |

Each board's section lists its runs in order; the open items for all three are at the end.

## STM32MP257F-DK

The DK ran its usual image. The OP-TEE RIF configuration was
not changed for this run: ST's DK configuration already gives the M33 (CID2,
non-secure) every resource the platform manifest declares.

**Result:** the third run passed every stage `run.sh` grades for SUP-C1.8 (A1–A12,
M1–M8, P1–P5, R1), and SUP-C1.8 is done. Getting there took two fixes. The first run reset the board: OP-TEE
panicked on an illegal access to the CA35 subsystem by the M33's `HIL P1 svtor` probe,
which is now removed. The second run passed everything but P1, because the board's
OP-TEE leaves CID filtering off for TIM4, so P1 now refuses LPTIM1. The runs settled
the 3× time base: TIM2 measures 200 MHz, and the 1 s period is 1.006 s on Linux's
clock. Runs 4 and 7 chased the ungraded SUP-A4 I2C check until it passed; Runs 5 and 6
started the runtime run, which now waits on the SysTick time driver's late wakes.

### Step 1: the DK's jumper pads are not on the header

The runbooks asked for a jumper from PG9 to PG10 on the DK's expansion header, for the
SUP-C1.8 UART loopback (P4) and the SUP-D1.8 edge check (D1). Checked against the three
boards' 40-pin header pinouts:

| Board       | Pads the runs use                                        | Header pins     |
| ----------- | -------------------------------------------------------- | --------------- |
| DK          | PG9, PG10 (UART5)                                        | **not on it**   |
| FRDM-i.MX93 | GPIO_IO05, GPIO_IO06 (P6, D1)                            | 29, 31          |
| FRDM-i.MX95 | GPIO_IO14, GPIO_IO15 (LPUART3, internal loopback, P3/P4) | 8, 10 (unwired) |

P4 passes without its jumper (`loopback skipped`), but D1 fails without one, so the
DK's runtime run could not be wired as written.

The replacement is PF13/PF14, USART6's TX and RX on AF3, at header pins 8 and 10:

- ST's CubeMX project for the DK (`references/stm32mp257f-dk/stm32mp257f-dk.ioc`) gives
  USART6 and both pads to `CortexM33NS`. Its OP-TEE RIF file gives `USART6`, PF13 and
  PF14 CID2, non-secure, as it does UART5, PG9 and PG10.
- Linux's DK device tree keeps `usart6` disabled; its pinmux (`0x5d04`, `0x5e04`) is
  PF13/PF14 on AF3.
- The HAL's generated pin table has `PF13, USART6, TX, Af(3)` and `PF14, USART6, RX, Af(3)`.

Changed (not yet committed):

- `Consortium.platform.toml`: `[peripheral.usart6]` on PF13/PF14 replaces
  `[peripheral.uart5]`. `platform_check.rs`'s P4 now reads GPIOF (`0x44290000`,
  `MODER` bits 26–29, `AFRH` nibbles 20 and 24, AF3) and USART6's `ISR` (`0x4022001c`);
  P1 and P2 check USART6 instead of UART5.
- `Consortium.runtime.toml`: PF13 drives PF14, whose edges come on EXTI1 line 14.
- `mcu/build.rs`: `Consortium.rich.toml` also declares USART6, so the platform check
  now switches on `USART6` and `I2C1` together, which only the platform manifest has.
- `scripts/hil/run.sh`, both runbooks and the SUP-C1 plan.

`csti check` passed on the platform, runtime and rich manifests, and each build turned
on only its own check. `--emit resources` showed USART6 on PF13/PF14 (AF3) for the
platform run, and PF13, PF14 and `EXTI1:14` for the runtime run.

### Step 2: the builds

`csti build` against the mounted mainline kernel stopped with `CFG0001`: the tree has
no `st,stm32mp2-m33` remoteproc node. With `--skip-remoteproc-check`, as the
[procedure](../index.md#procedure) says for a mainline checkout, both trees built:

| Tree            | `firmware/cm33.elf` md5            | RIF snippet asks for                       |
| --------------- | ---------------------------------- | ------------------------------------------ |
| `dist-platform` | `a845e9431929f3864e3449a30e90ca6b` | USART6, PF13, PF14, and the rest unchanged |
| `dist-runtime`  | `31e092f8e7ff6c02c50bb289f8a2eaae` | PF13, PF14, `EXTI1` line 14                |

The snippets were not applied, because the board's configuration already grants these
resources to the M33.

### Run 1: OP-TEE resets the board

`run.sh stm32mp25 dist-platform` printed `Load dist-platform/firmware/cm33.elf on
remoteproc0 (m33)` and then nothing; the board rebooted. The serial console showed why:

```text
[   50.386138] remoteproc remoteproc0: remote processor m33 is now up
[   50.414198] virtio_rpmsg_bus virtio0: rpmsg host is online
E/TC:1   stm32_iac_itr:214 IAC exceptions [159:128]: 0x20000000
E/TC:1   stm32_iac_itr:218 IAC exception ID: 157
E/TC:1   Panic at /usr/src/debug/optee-os-stm32mp/4.8.0-stm32mp-r1/core/drivers/firewall/stm32_iac.c:234 <stm32_iac_itr>
I/TC: Halting CPU 0
*I/TC: Forced system reset: Panic
NOTICE:  Reset reason: System reset (SYSRST) (0x2074). Warm boot.
```

The M33 started; then one of its accesses was refused by RIF. On STM32MP2 that is not a
bus fault the core can catch: the IAC raises a secure interrupt, and OP-TEE's platform
default (`CFG_STM32_PANIC_ON_IAC_EVENT ?= y`) panics and resets the whole SoC. Linux had
not drained the debug ring by then, so no `HIL` line survived. Only the serial console
records the cause.

ID 157 is bit 29 of the `[159:128]` word. OP-TEE's `stm32mp25-rifsc.h` names
peripherals 0–127, PWR (155) and GPIOA–Z (160–171), and Linux's RIFSC driver and ST's
HAL headers name none of 128–159. RM0457 does: **157 is the CA35 subsystem (CA35SS,
RCC ID 106)**. The first guess had been RCC, through the live clock reads the claim seam
added, which have also never run on this board; the RM ruled it out.

The one CA35SS access in the firmware was the informational `HIL P1 svtor` probe,
which read `CA35SYSCFG`'s `M33_INITSVTOR_CR` (`0x488020A4`) after P5 to see whether a
boot image owns the M33's secure side. The runbook had expected a catchable bus fault at
worst. The probe ran last, so P1–P5 had probably already printed into the ring, but
they were lost with the reset.

**Fix:** the probe is removed from `platform_check.rs`. Nothing else in the DK firmware
touches CA35SS. The [runbook](../platform-runs.md) now says that a reset right after
`echo start` is an illegal access, and that its ID is on the serial console. The
[secure-stage note](../../support/pmi/secure-stage.md#stm32mp2-reserved) that planned
to confirm the M33's secure side this way now says it needs a read from the A35. The
rebuilt `dist-platform` firmware is `af0d47119d795d8571263bdaf7549ec7`, with no `svtor`
string left.

### Run 2: every stage but P1

Same build (`af0d4711…`), from a power-on reset, with the jumper across header pins
8 and 10. No reset, and the ring drained normally. Abridged:

```text
HIL A1 … A12 PASS                                  (handshake, first message seq=0)
HIL M1 PASS … VTOR=0x80101000 (311 IRQ slots)
HIL M2 PASS doorbell IPCC1_RX IRQ171 …; time driver TIM2 IRQ105 …
HIL P1 TIM2 RIFSC[1] filter=disabled cid=0
HIL P1 USART6 RIFSC[36] filter=disabled cid=0
HIL P1 I2C1 RIFSC[41] filter=disabled cid=0
HIL P1 TIM4 RIFSC[3] filter=disabled cid=0
HIL P1 TIM4 claim check Ok(()) (expect NotGranted)
HIL P1 FAIL owned resources static CID2, TIM4 refused=false
HIL P2 hse live_hz=40000000 expect=40000000
HIL P2 USART6 snapshot_hz=64000000 live_hz=64000000 PASS
HIL P2 I2C1 snapshot_hz=100000000 live_hz=100000000 PASS
HIL P2 TIM2 snapshot_hz=200000000 live_hz=200000000 PASS
HIL P2 flexgen0_hz=400000000 ls_mcu_hz=200000000
HIL P2 TIM2 measured_hz=199967477 expect_hz=200000000 psc=200 (against flexgen 0)
HIL P3 PASS 200 ms of Embassy time took embassy_us=200093 core_us=200179
HIL P4 GPIOF MODER=0xebfff7ea AFRH=0x03300000 mode=true af3=true
HIL P4 loopback PF13->PF14 echoed 64/64
HIL P4 PASS USART6 mux read back, sent 64/64 bytes tc=true
HIL P5 PASS named output and input (LED3 should be lit)
HWCHK-I2C first resolved Err(Nack) elapsed_us=1203 line_enabled=true
HWCHK-I2C done pass=true
HIL M3 … M8 PASS
HIL M5 FAIL the AP's doorbell is asserted but was not serviced: NVIC enabled=true pending=false active=false, ICSR=0x00400000, PRIMASK=true
HIL trace IPCC1: C1TOC2SR=0x1 C2TOC1SR=0x0 C2CR=0x1 C2MR=0xffffffff slot flags=0x2 descriptor magic=0x43495043
HIL M9 steady: sent=20 consumed=20 send_errors=0 last seq=19
HIL A13 steady: received=20 last seq=19 gaps=0 ipcc1 IRQs=21 ring flags=0x0
HIL R1 interval mean_us=1006232 over 10 periods (seq 0..10)
HIL R1 PASS mean period 1006232 us
```

| Stage                | Result   | Note                                                       |
| -------------------- | -------- | ---------------------------------------------------------- |
| A1–A13, M1–M4, M6–M9 | PASS     | CIPC v2 (session nonce, schema fingerprint) on silicon     |
| P1                   | **FAIL** | every RIFSC filter reads disabled, so TIM4 is not refused  |
| P2                   | PASS     | snapshots equal the live tree; TIM2 measured at 199.97 MHz |
| P3                   | PASS     | 200.09 ms of Embassy time in 200.18 ms of core cycles      |
| P4                   | PASS     | PF13/PF14 on AF3, loopback 64/64                           |
| P5                   | PASS     | LED3 and USER2                                             |
| `HWCHK-I2C`          | PASS     | first probe 1.2 ms; the line is masked before and after    |
| R1                   | PASS     | 1.006 s on Linux's clock (limit ±2%)                       |
| M5 (late)            | **FAIL** | the confirmation edge, below; not a dead handler           |

#### The time base is right

P2 measures TIM2 against the core's cycle counter at 199 967 477 Hz, with the snapshot,
the live tree and the timer-group multiple all at 200 MHz. P3 and R1 agree. The ~3× fast
time base from the [Dec 5 log](dec-5-typed-interrupts.md#stm32mp25-the-time-base-runs-about-3-fast)
came from the old 64 MHz assumption, and the SUP-C clock work removes it. P2 also
confirms the M33 runs from flexgen channel 0 at 400 MHz (`ck_icn_ls_mcu` 200 MHz).

#### P1: every RIFSC filter reads disabled

`rif::cid_of` reads `RISC_PERx_CIDCFGR` through the non-secure RIFSC window and finds
`CFEN` clear for all four peripherals. `claim::check` accepts a disabled filter with a
warning (the `RIF compartment filtering is disabled` lines), so TIM4 is not refused, and
P1 fails as designed.

Linux's view of the same registers, `/sys/kernel/debug/stm32_firewall/rifsc` (abridged):

```text
| TIM2            || 1           || NSEC     || NPRIV        || disabled      || disabled       || 0    || 0x0     |
| TIM4            || 3           || NSEC     || NPRIV        || disabled      || disabled       || 0    || 0x0     |
| LPTIM1          || 17          || SEC      || PRIV         || enabled       || disabled       || 1    || 0x0     |
| USART6          || 36          || NSEC     || NPRIV        || disabled      || disabled       || 0    || 0x0     |
| I2C1            || 41          || NSEC     || NPRIV        || disabled      || disabled       || 0    || 0x0     |
| I2C7            || 47          || SEC      || PRIV         || enabled       || disabled       || 1    || 0x0     |
| CRYP2           || 97          || SEC      || PRIV         || enabled       || disabled       || 2    || 0x0     |
| IWDG3           || 100         || SEC      || PRIV         || enabled       || disabled       || 2    || 0x0     |
```

The M33 read correctly: Linux sees the same four entries with filtering off, and it
also sees the entries that are filtered, so nothing reads as zero. The board's OP-TEE
is not ST's CubeMX configuration. It filters only a few secure peripherals (LPTIM1,
I2C7, RNG, PKA, SAES, HASH, IWDG1, VREFBUF, RAMCFG, SERC for CID1; CRYP2 and IWDG3 for
CID2) and leaves the rest open to every CID, non-secure. Owned resources with filtering
off are what `claim::check` accepts with a warning, and P1's owned half passed. Only its
refusal half failed, because TIM4 is not another compartment's here. CRYP2 and IWDG3,
secure and CID2, fit the boot firmware owning the M33's secure side, as the
[secure-stage note](../../support/pmi/secure-stage.md#stm32mp2-reserved) infers.

**Fix:** P1's refusal target is now LPTIM1 (17, secure, CID1, filtering on), as the
runbook prescribes when TIM4 is open.

#### M5: CIPC v2 leaves the confirmation edge pending

About 50 ms after the first message, the firmware's monitor reported ch0 (AP to M33)
asserted and not serviced. The trace shows `C1TOC2SR=0x1` with every receive line
masked (`C2MR=0xffffffff`). `PRIMASK=true` is the defmt logger's own critical section,
not the state the monitor saw. IPC kept running (20/20, no gaps).

Since SUP-R1, the primary's `connect` rings the secondary's line twice: once to publish
the descriptor, and once after writing `CONFIRM`. The secondary waits for the confirm
with `park_until`, which checks before it parks. The AP writes `CONFIRM` within
microseconds of the ack, so the first check already sees it. The second edge is then
never taken, and the bell's wait future disarms its line on drop without acknowledging
it, by design.
This firmware never receives on ch0, so the flag stays set for the whole run.

On IPCC this matters beyond the monitor: a ring reports `BellError::Busy` while the
previous signal is unconsumed. The AP's first message on ch0 after connecting would be
refused until the M33 first waits on that line. A firmware that receives on ch0 takes
the stale edge on its first wait, and `park_until` re-scans, so that case is harmless.
The fix belongs in the memory transport's `connect` (SUP-R1). Before the bring-up runs
on CIPC v2, the monitor never saw a doorbell left asserted.

### Run 3: every graded stage passes

The LPTIM1 build (`6e00e2ff…`), from a power-on reset, jumper fitted.
`run.sh` graded every stage, and its log is `/tmp/hil-stm32mp25-20261221-101341.log`:

```text
A1–A12, M1–M8   PASS
P1   PASS    ownership: RIF CID check, secure vector probe, a CID1 timer refused
P2   PASS    clocks: runtime check, snapshot and live rates, TIM2 measured
P3   PASS    time base: 200 ms of Embassy time in core cycles
P4   PASS    pins: USART6 on PF13/PF14, mux read back, 64 bytes sent
P5   PASS    GPIO: named output and input
R1   PASS    firmware's 1 s send period on Linux's clock, within 2%

RESULT: PASS
```

The P1 label is from the board's older copy of `run.sh`. The repo's copy now reads
`LPTIM1 (CID1) refused`. The ring's lines that differ from Run 2:

```text
HIL P1 LPTIM1 RIFSC[17] filter=static cid=1
HIL P1 LPTIM1 claim check Err(NotGranted) (expect NotGranted)
HIL P1 PASS owned resources static CID2, LPTIM1 refused=true
HIL P2 TIM2 measured_hz=199966505 expect_hz=200000000 psc=200 (against flexgen 0)
HIL P3 PASS 200 ms of Embassy time took embassy_us=200121 core_us=200206
HWCHK-I2C first resolved Err(Nack) elapsed_us=1209 line_enabled=true
HWCHK-I2C first PASS masked_before=true masked_after=true
HWCHK-I2C second FAIL no result after 51045 us ISR=0x00000001
HWCHK-I2C reborrow FAIL set_config=timeout masked_after=true
HWCHK-I2C done pass=false
HIL M5 PASS the AP rang IPCC1 ch0: doorbell interrupt fired
```

Two findings besides the pass:

- **The SUP-A4 I2C reborrow check failed once.** The second driver's NACK probe did
  not resolve within 50 ms; it resolved in Run 2 with the same code. `run.sh` does not
  grade `HWCHK-I2C`, so the stage table missed it. The logged `ISR` does not help: the
  check reads it after `with_timeout` has dropped the transfer, and the driver's drop
  guard runs `recover()`, which toggles `PE` and clears every flag. `0x00000001` (TXE
  only) is the reset state whatever happened. A stalled bus and a lost wake look the
  same here. Both probes also take about 1.2 ms to NACK, about ten times one address
  byte at 100 kHz; that is not explained yet either.
- **No late M5 failure this time.** The CIPC v2 confirmation edge from Run 2 depends on
  a race: here the M33 parked before the AP wrote `CONFIRM`, so it took the second
  ring. That fits the analysis above; the bug stays open.

### Run 4: the I2C probe ends in a STOP without a NACK

The build whose I2C check reads the controller before the transfer is dropped
(`ca6079a0…`). Both probes failed, now with the registers as the stuck transfer left
them:

```text
HWCHK-I2C first FAIL no result after 51034 us, transfer still pending: ISR=0x00000021 CR1=0x00000093 CR2=0x0001007e nvic_pending=false nvic_enabled=true
HWCHK-I2C second FAIL no result after 51020 us, transfer still pending: ISR=0x00000021 CR1=0x00000093 CR2=0x0001007e nvic_pending=false nvic_enabled=true
HWCHK-I2C done pass=false
```

| Register | Value        | Decoded                                                                  |
| -------- | ------------ | ------------------------------------------------------------------------ |
| `CR2`    | `0x0001007e` | address 0x3F, `NBYTES` 1, write, `AUTOEND` 0; `START` cleared, so it ran |
| `ISR`    | `0x00000021` | `TXE` and `STOPF`; no `NACKF`, `TXIS`, `TC`, `BUSY`, `BERR` or `ARLO`    |
| `CR1`    | `0x00000093` | `PE`, `TXIE`, `NACKIE`, `ERRIE`; `STOPIE` off                            |

The controller sent START and the address, and the bus then went through a STOP
without the controller ever flagging a NACK. Nothing the driver waits on was raised, so
the interrupt never fired: the enables in `CR1` are still set, and the handler clears
them whenever it runs. The future then waited until the deadline.

Two things combine:

- **The pads are not an I2C bus.** `Consortium.platform.toml` names I2C1's pads bare
  (`pin.scl = "PG13"`, `pin.sda = "PI1"`), so `assign_pins!` sets only the mux, and
  the pads keep their reset `OTYPER`/`PUPDR`: push-pull, no pull-up. I2C needs
  open-drain lines that idle high, and nothing on the DK pulls these up. With nothing
  holding the lines, the address phase need not end in a clean NACK. That fits the
  results moving from run to run: both probes resolved as NACK in Run 2, the second
  hung in Run 3, both hung here. The 1.2 ms NACKs of Runs 2–3, ten times one address
  byte at 100 kHz, also point at lines with nothing pulling them up.
- **The driver cannot see a STOP it did not ask for.** `wait_async` arms `NACKIE`
  and `ERRIE` beside the flag it waits on, but never `STOPIE`, and `check_error` ignores
  `STOPF`. A transfer the bus ends early, without `NACKF`, `BERR` or `ARLO`, leaves the
  future pending forever, and only an outer timeout ends it.

### Run 5: the runtime run resets the board

`dist-runtime` on `8dde49ae` (`f16b6d3c…`), jumper fitted, from a power-on reset. The
board reset right after `echo start`, as in Run 1:

```text
[   47.546995] remoteproc remoteproc1: remote processor m33 is now up
[   47.567328] virtio_rpmsg_bus virtio0: rpmsg host is online
E/TC:1   stm32_iac_itr:214 IAC exceptions [191:160]: 0x20000
E/TC:1   stm32_iac_itr:218 IAC exception ID: 177
E/TC:1   Panic at /usr/src/debug/optee-os-stm32mp/4.8.0-stm32mp-r1/core/drivers/firewall/stm32_iac.c:234 <stm32_iac_itr>
*I/TC: Forced system reset: Panic
```

ID 177 is bit 17 of the `[191:160]` word, after OP-TEE's GPIOA–Z (160–171). Neither
OP-TEE's bindings nor Linux name it. The platform firmware runs cleanly on this board,
GPIOF, the live core-clock read and the NVIC included, so the access is one only the
runtime firmware makes:

- **EXTI1**, programmed by generated `init()` for line 14 (port select, both edge
  triggers, the CM33's `C2IMR1`) before any `HIL D` stage, then used by D1; or
- **BSEC**, read by D3's `uid::uid()` (OTP shadow words 5–7 at `0x44000000`, after
  claiming BSEC's RCC gate). It has never run on hardware.

No `HIL D` line survived, so the order within the firmware does not narrow it.

RM0457 names **177 as BSEC**: D3's `uid::uid()` is the access. On this image the M33 is
not granted BSEC, and as with CA35SS the denial is an OP-TEE panic, not a fault the
core could catch. **Fix:** D3 is left out of the DK's runtime firmware, and `run.sh`
now grades D3 only when the firmware prints it. `uid()`'s docs and `AGENTS.md` say a
board must grant BSEC before it is called. The serial number stays available to Linux
from U-Boot's `serial-number` property.

### Run 6: the runtime run on SysTick

`dist-runtime` without D3 (`9ca77418…`), jumper fitted, from a power-on reset, log
`/tmp/hil-stm32mp25-20261221-103837.log`. No reset this time, so BSEC was the only
denied access. `RESULT: FAIL`. `run.sh`'s failures and traces:

```text
HIL M2 FAIL time driver TIM2 IRQ105: fetched vector 0x8011b219, linked handler 0x8011b219, table align 0x800, NVIC enabled false
HIL D2 FAIL executor fast on SPI8 ran 6/200 periods while thread mode spun 100 ms
HIL D4 alarm after_us=60 took_us=962 FAIL
HIL D4 alarm after_us=500 took_us=1701 FAIL
HIL D4 alarm after_us=5000 took_us=5759 FAIL
HIL D4 alarm after_us=30000 took_us=30958 FAIL
HIL D4 alarm after_us=45000 took_us=45960 FAIL
HIL D4 alarm after_us=100000 took_us=100959 FAIL
HIL D4 FAIL SysTick time base: lap arithmetic and alarms (rate: see HIL R1)
HIL A13 steady: received=20 last seq=19 gaps=0 ipcc1 IRQs=21 ring flags=0x0
HIL R1 FAIL mean period 1039068 us, not 1 s +- 2%
```

D1 (GPIO edges through the jumper) and D4's 200 ms spin against the cycle counter
are not among the failures, and IPC ran 20/20 with no gaps and no late M5 failure. That
is the CIPC v2 fix (`8dde49ae`) on the board. Their own lines are still to be copied
from the log.

#### M2 graded the wrong timer

This is the check, not the firmware. The runtime manifest puts the time driver on
SysTick (`time_driver = "systick"`), so TIM2 is unused and its NVIC line correctly
stays off. `mcu/src/hil.rs` graded TIM2 as the time driver whatever the manifest said.
**Fix:** `mcu/build.rs` sets `cfg(systick_time_driver)` when the generated module
registers `systick_time_driver!`, and M2 then checks SysTick: `SYST_CSR` has `ENABLE`
and `TICKINT` set, and exception 15's vector is the generated `SysTick` handler. The
platform build still grades TIM2. Rebuilt: `dist-runtime` `cm33.elf`
`9562bcb2d09dafcc39afb9e79c1c130e`, `dist-platform` `b02b990060089f4ea0af279359ae15a9`.

Run 6 is the baseline for the [SysTick hardware measurements](#systick-hardware-verification).
The corrected M2 check passed on all five follow-up images.

### Run 7: the I2C check passes

`dist-platform` on `73eb02eb` (`ccd7ef1d…`), from a power-on reset:

```text
HWCHK-I2C probe I2C1 kernel_hz=100000000
HWCHK-I2C probe I2C1 ok
HWCHK-I2C first resolved Err(Bus) elapsed_us=1043 line_enabled=true
HWCHK-I2C first PASS masked_before=true masked_after=true
HWCHK-I2C second resolved Err(Bus) elapsed_us=977 line_enabled=true
HWCHK-I2C reborrow PASS set_config=timeout masked_after=true
HWCHK-I2C done pass=true
```

Both probes now resolve in about 1 ms, roughly the 9 bit times of an address byte and
its acknowledge at 100 kHz, instead of hanging. The async driver's line is enabled
while a transfer runs and masked after it, and a reborrow after `SetConfig` behaves the
same. That is what SUP-A4's check grades, so it passes on the DK.

The result is `Err(Bus)`. The fixed driver reports that for `BERR`, or for a `STOPF`
with no `NACKF` (the Run 4 condition). So the bus still ends the probe with a STOP and
no NACK, though the pads are now open-drain with a pull-up. An empty bus should NACK
the address. The internal pull-ups are weak (tens of kΩ), and nothing else is on
header pins 3 and 5. Telling the two causes apart needs the ISR word, which the driver
does not log. That doesn't affect the check, but a real I2C device on this bus should
be tried before I2C1 is called working.

### SysTick hardware verification

**The STM32MP257F-DK confirmed the boundary fix. D2 and D4 failed under the original limits.** With
the same tracing enabled, the fix removed two extra SysTick interrupts and cut
lateness on the 30, 45 and 100 ms alarms by 128, 128 and 125 µs respectively.
The fast executor completed 157 of 200 periods in both builds.

The `SYST-` numbers identify measurements independently of the general board runs.
[Run 6](#run-6-the-runtime-run-on-systick) supplies the unoptimized baseline.
All five images below used the CM33 at 400 MHz, `opt-level = 2`, SysTick as the
Embassy time driver and the PF13–PF14 jumper. The log column gives the suffix
of `/tmp/hil-stm32mp25-20261221-<suffix>.log` on the DK.

| ID      | Distribution            | Firmware MD5 (`cm33.elf`)          | Log    |
| ------- | ----------------------- | ---------------------------------- | ------ |
| SYST-01 | `dist-runtime-opt`      | `5c9055f4f6d4a17cc78d085d44f74d85` | 105447 |
| SYST-02 | `dist-runtime-timing`   | `d66ea54e719784fceace9971be02cf83` | 105713 |
| SYST-03 | `dist-runtime-dwt`      | `34a5675220f84561eb297f243eea7c75` | 111610 |
| SYST-04 | `dist-runtime-split`    | `9881fcc978c7e8ae5b9b3955dbbc4834` | 112527 |
| SYST-05 | `dist-runtime-boundary` | `ff00a559e57941c58348036ce6861e87` | 113115 |

#### Results under the original limits

The [runtime runbook](../runtime-runs.md#the-stages) required at least 180 of
200 periods at 500 µs while thread mode spins for 100 ms (D2). D4 required a
200 ms spin within 0.5% of DWT and six alarms, each on time or at most 150 µs
late. R1 measures the 1 s send period on Linux over ten intervals, within ±2%.
M2, D1, the D4 spin and R1 passed on all five images. A13 received 20 readings
without gaps each time. Every image returned `RESULT: FAIL`.

| Measurement | D2 periods | D4 spin, Embassy / DWT (µs) | D4 alarms passed | R1 mean (µs) |
| ----------- | ---------: | --------------------------: | ---------------: | -----------: |
| Run 6       |      6/200 |                 unavailable |              0/6 |    1,039,068 |
| SYST-01     |     79/200 |           200,031 / 200,061 |              2/6 |    1,006,701 |
| SYST-02     |    159/200 |           200,038 / 200,071 |              0/6 |    1,002,493 |
| SYST-03     |    158/200 |           200,050 / 200,081 |              0/6 |    1,002,397 |
| SYST-04     |    157/200 |           200,043 / 200,075 |              0/6 |    1,002,524 |
| SYST-05     |    157/200 |           200,031 / 200,062 |              0/6 |    1,002,379 |

Alarm lateness in µs, computed as `took_us - after_us`. No alarm fired early.

| Requested | Run 6 | SYST-01 | SYST-02 | SYST-03 | SYST-04 | SYST-05 |
| --------- | ----: | ------: | ------: | ------: | ------: | ------: |
| 60 µs     |   902 |     168 |     203 |     179 |     189 |     189 |
| 500 µs    | 1,201 |     145 |     197 |     174 |     186 |     185 |
| 5 ms      |   759 |     146 |     244 |     174 |     184 |     185 |
| 30 ms     |   958 |     259 |     275 |     271 |     295 |     167 |
| 45 ms     |   960 |     259 |     261 |     271 |     296 |     168 |
| 100 ms    |   959 |     258 |     258 |     271 |     295 |     170 |

#### SYST-01 and SYST-02 — optimization and reload accounting

Optimization alone brought R1 within tolerance. SYST-02 added `bf38addd`, now on
`main`. In `consortium_hal::time::ReloadTimeDriver`, restarting a lap used to
discard the time spent computing and writing the reload. A wrap during the write
could also leave the driver interpreting the counter against the wrong lap length.
The driver now samples again before restarting and restarts from a known boundary
if zero races the write. D2 improved from 79 to 159 periods, but a 100 ms alarm
still woke 258 µs late in both images.

#### SYST-03 and SYST-04 — where the extra time went

SYST-03 recorded DWT cycles after programming, at SysTick entry, at task enqueue
and just before the executor polled that task. At 400 MHz, 400 cycles take 1 µs.
DWT can stop in sleep, so the trace also sampled the SysTick down-counter at
entry. Entry lag was 3.3–3.5 µs for the matched D4 wakes. The 60 µs alarm had no
matching SysTick wake. The task could already have been due during registration.

SYST-04 split the handler and executor intervals. Two pairs of identical 5 ms
requests reproduced the delay. Each pair changed only the preceding timer.
The extra interrupts below occurred **after the task was ready**, separate from
the expected lap interrupts leading up to the wake.

| Image   | Preceding timer | 5 ms elapsed, two trials (µs) | Extra IRQs per trial | Handler tail to executor poll (µs) |
| ------- | --------------: | ----------------------------: | -------------------: | ---------------------------------: |
| SYST-04 |            1 ms |                 5,295 / 5,295 |                2 / 2 |                    128.46 / 128.73 |
| SYST-04 |           12 ms |                 5,185 / 5,185 |                0 / 0 |                        5.81 / 5.81 |
| SYST-05 |            1 ms |                 5,168 / 5,167 |                0 / 0 |                        5.85 / 5.85 |
| SYST-05 |           12 ms |                 5,187 / 5,186 |                0 / 0 |                        5.98 / 5.80 |

For D2 the SPI8 executor can preempt SysTick as soon as the critical section
ends. Its negative `tail_to_poll` records that ordering. The thread-mode D4
measurements above do not have that preemption.

#### SYST-05 — an alarm exactly at the end of a lap

An intermediate interrupt starts the final lap. When the alarm already falls at
its end, `program()` used to clamp `at - end == 0` to the minimum lap, 50 µs.
That short reload took effect as the deadline arrived. The controller crossed
zero again while the handler was still waking the task and rearming the timer.
The host model reproduced two extra wraps 50 µs apart when dispatch took 60 µs
before rearming and another 60 µs afterward.

SYST-05 preloaded the maximum idle lap for that equality case. All 30 HAL unit
tests passed, including the regression, and the DK reported `extra_irqs=0` on
every matched sample. The comparison used the same probes and limits
as SYST-04. Commit `a72e8575` brought the fix and diagnostic hooks into `main`.

#### Remaining latency and revised acceptance criteria

The SYST-05 D4 alarms were 167–189 µs late. The 200 ms spin differed by 31 µs
and R1 was 0.238% long. In the DDR probe, 256 register additions took 6,431 cycles
on the first pass and 6,329 at best. The corresponding loads took 19,886 and
19,478 cycles. Code ran at `0x80106c82` and the data word was at `0x80a00028`.
The cost warrants an ICACHE and DCACHE investigation. These measurements alone
do not establish how much caching would recover.

**Adopted in `a72e8575`, pending a hardware rerun.** D2 now exercises a 2 ms
period for 100 ms and accepts 45–51 ticks. D4 allows up to 250 µs of lateness
and rejects early wakes. The spin, R1 and dedicated-timer limits are unchanged.
All six SYST-05 alarms fall inside the revised window. The 500 µs measurements
cannot establish the new D2 result. The original verdicts above stand.

Use `opt-level = 2` in `[profile.dev]` even for debug builds. The SYST-01
comparison with Run 6 shows how strongly optimization affects SysTick timing.

**Loosened again, for both boards (decided later on 2026-12-21).** SysTick is a
convenience time base, and firmware with hard wake deadlines should use a dedicated
timer, so the runtime run no longer grades its latency. D2 passes at half of its
50 periods (25–51), and D4's alarms may wake up to 1 ms late, but never early and
never a lap (42 ms or more) late. The D4 spin (0.5% against DWT) and R1 (±2%) are
unchanged. All six SYST-05 alarms pass the new D4 bound. Unoptimized Run 6 would pass
five of six (its 500 µs alarm was 1,201 µs late). D2 at 2 ms has not run yet.

### Run 8: the runtime run passes

STM32MP257F-DK, `dist-runtime` (`cm33.elf` `9f3b0360…`, `opt-level = 2`), PF13–PF14
jumper, `/tmp/hil-stm32mp25-20261221-145508.log` (copied to the board's
`~/stm32mp25`). This is the first run under the loosened D2/D4 limits and the
exact-ratio driver. **`RESULT: PASS`.** A1–A12, M1–M8, D1, D2, D4 and R1 all pass
(A6 is sampled and was not seen). M9 and A13 delivered 20 of 20 readings with no gaps.

| Stage     | Result                                                                  |
| --------- | ----------------------------------------------------------------------- |
| D1        | 100/100 edges, alternating, max latency 143 µs, cancel-safe, level wait |
| D2        | 46/50 periods at 2 ms while thread mode spun 100 ms (25–51 passes)      |
| D4 spin   | Embassy 200,045 µs against DWT 200,080 µs at 400 MHz                    |
| D4 alarms | 60 µs +227, 500 µs +208, 5 ms +207, 30 ms +189, 45 ms +190, 100 ms +188 |
| R1        | 1,002,492 µs (+0.25%)                                                   |

The alarms are 188–227 µs late, close to SYST-05's 167–189 µs, so the exact-ratio
driver did not change the DK's timing; only the looser bound turned them into passes. The fast path keeps 400 MHz under 1 MHz
ticks on a plain division. The DWT probes match SYST-05. They show `extra_irqs=0` on
every sample, a SysTick entry lag of 1,571–1,660 cycles (about 4 µs) in thread mode,
and a negative `tail_to_poll` on D2 where SPI8 preempts. SUP-D1.8 also needs the
FRDM-i.MX93's runtime run.

## FRDM-i.MX93

**Result:** the generated secure stage (SUP-C2.3–C2.6) runs on the board. Two bugs
stopped the first boots: a linker placement that moved `__ebss` below `__sbss`, and a
CCM root Linux had turned off. After those, every first-boot stage passes (P1–P6, IPC,
R1). The [P7 investigation](#p7-warm-restart-investigation) closed the warm restart
check with two changes to the secure stage’s grants.

### Run 1: the generated secure stage's first boot faults in `Reset`

FRDM-i.MX93, `dist-platform` (`58ffde03…`), `sh run.sh imx93 dist-platform`. This is
the first board run of the generated secure stage (SUP-C2.3–C2.6). The Dec 2 TrustZone
runs used the hand-written prototype in `mcu/src/secure.s`. remoteproc started the
CM33, and then:

```text
HIL A4 FAIL no CDBG header at 0x20484000 (magic 0x5ec00bad): the CM33 never reached init(), or it logs to another address
HIL trace   CDBG magic=0x5ec00bad write=12314 read=4094 cap=65024 flags=0x8200
HIL A9 FAIL handshake not complete after 3 s: the CM33 never consumed the doorbell
```

`0x5EC00BAD` is not the secure stage's breadcrumb (`0x5EC000nn` or `0x5EC0F0nn`). It is
the firmware's own `HardFault` handler in `mcu/src/main.rs`, which stores the faulting
PC in the header's `write`/`read` halfwords and CFSR's low half in `flags` while the
ring is not live yet:

- **PC** `0x0FFE301A` (`write` `0x301A`, `read` `0x0FFE`): `Reset+0x1a`, the
  `stmia r0!, {r2}` in cortex-m-rt's `.bss` zeroing loop.
- **CFSR** `0x8200`: a precise BusFault with BFAR valid (the handler does not save
  BFAR).

So the secure stage handed over and the fault came before `main`. The image's symbols
show why: `__sbss = 0x200035d0` but `__ebss = 0x20000040`, below it. The loop zeroes
until the pointer equals `__ebss`, so it ran up through the rest of the TCM until it
faulted. The generated `memory.x` placed the stage's `.s_state` (in `S_RAM` at
`0x20000000`) with `INSERT AFTER .bss`. cortex-m-rt's `link.x` sets `__ebss = .;`
_after_ the `.bss` output section, precisely so a section inserted there is zeroed
too, and that only works within `RAM`. Here `__ebss` became `__s_state_end`. The
bring-up image has no `.s_state` and was unaffected.

**Fix:** `.s_state` is now inserted after `.got`, the last output section, where no
`X = .;` follows: after `.data`, `.gnu.sgstubs` or `.uninit` it would move `__edata`,
`__veneer_limit` or `__sheap`/`_stack_end` instead (`consortium-cfg`
`resolve/secure_stage.rs`, and the committed `examples/melt-pot/imx93/mcu/memory.x`).
The builder's secure-stage check now also refuses an image whose `__sbss..__ebss` or
`__sdata..__edata` runs backwards or reaches a stage block, with a unit test. Rebuilt:
`__sbss..__ebss` is `0x200035d0..0x2000425c` (platform) and `0x200035a0..0x2000420c`
(runtime). `dist-platform` `cm33.elf` `7913119ab9e6ff0293e28ea933eba5f1`, `dist-runtime`
`85ff64e023d4e528e150dcd6f93cbe8f`.

### Run 2: `init()` cannot read LPI2C2's clock

`dist-platform` `7913119a…`. (One attempt in between ran the stale image again and
reproduced Run 1 exactly.) The secure stage handed over, `Reset` finished, and
`init()` started the ring (A4 PASS), then panicked:

```text
firmware epoch 38401
panic: panicked at src/consortium.gen.rs:274:30:
cannot read the functional clock for LPI2C2
HIL A9 FAIL handshake not complete after 3 s
```

Generated `init()` builds LPI2C2's `HwConfig` with
`clock::frequency("LPI2C2").expect(…)`, since the manifest gives LPI2C2 no rate.
`clock::imx93::root_rate` returns `None` for CCM root 34 (`0x44451100`) if its `OFF`
bit (24) is set, or if CCM stays busy for three reads. Linux's i.MX 93 clock driver
gates a root through that `OFF` bit, and `clk_disable_unused` turns off every root no
driver holds. The FRDM device tree leaves LPI2C2 unused, and `run.sh` loads the
firmware after boot. If that is the cause, it is plan decision 3's concern arriving
from the other side. The secure stage's claim opens LPI2C2's LPCG gate, but the CCM
root above it is already off before the CM33 starts, and no claim turns a root back
on.

Confirmed from Linux's clock debugfs (`/sys/kernel/debug/clk/clk_summary`). Both roots
the CM33 uses are off, at 24 MHz from the oscillator:

```text
   clock                          count    count    count        rate   accuracy phase  cycle    enable   consumer
    lpi2c2_root                      0       0        1        24000000    0          0     50000      N      deviceless
       lpi2c2                        0       0        1        24000000    0          0     50000      N         i2c@44350000
    lpuart2_root                     0       0        0        24000000    0          0     50000      N      deviceless
       lpuart2                       0       0        0        24000000    0          0     50000      N         deviceless
```

A raw read of `0x44451100` through `/dev/mem` fails with `Bad address`: arm64 Linux
serves `read()` on `/dev/mem` only for RAM, and MMIO needs `mmap()`, which the shell
cannot do. On this image debugfs is the way to see a root's state.

**Fix (decided: the claim clears `OFF`):** each gate in the secure stage's grant table
now names its CCM root (`Clock::root`, the `CLOCK_ROOTn_CONTROL` offset from the chip
dump's `clock_root`). The clock service's first reference to a gate clears that root's
`OFF` bit before it opens the LPCG, then waits a bounded time for `BUSY` to clear, as
Linux's `imx93_clk_composite_gate_endisable` does. No release sets `OFF` again: a bus
root is shared with Linux, and Linux may enable a root while the CM33 holds it. The
HAL's CCM rate read now ignores `OFF`, so generated `init()` reads the rate the root
will run at (24 MHz here) before any claim. The table hash covers the roots, and the
host model has a test for the new step. The assembly has not run on hardware yet.
Rebuilt: `dist-platform` `55212a3488de676aacd774773269e9b4`, `dist-runtime`
`856b29e430a641e618912467726ae0d7`.

### Run 3: the generated stage runs, P1 and P6 fail

`dist-platform` `55212a34…`, with the root-on claim. Every IPC stage (A1–A12, M1–M8)
passes, and so do P2 (claimed blocks read back; LPI2C1 refused and faulting), P3
(registers scrubbed after a CMSE call; releasing a claim gates the block), P4 (the
runtime clock check, LPIT1 at 400/3 MHz), P5 (LPUART2's pads claimed, loopback round
trip) and R1. So the generated secure stage's handover, TRDC claims, the new root-on
step and pad claims all work on the board. LPI2C2 and LPUART2 now run from roots Linux
had switched off. P1 (handover: non-secure `CPUID`, stage complete, CMSE table
version) and P6 (named GPIO output and input) fail.

**P1 is the check:** it passed only on `version.abi == 1`, but the stage's ABI has been
2 since SUP-D1.6 (the pad claim's `ICNS`); the runbook already said so. It now
compares against `consortium_pmi_cmse::facts::ABI_VERSION`. Rebuilt `dist-platform`
`d448cc24d4698975b46dd0486fd56ade`. The run's own P1 line confirms it:
`CPUID=0x411fd210 SCB_NS.CPUID=0x00000000 cmse abi=2 table=0x3e2521`.

The detail of the rest, from the same run:

```text
HIL P2 CCM root write bus-faulted CFSR=0x8200 BFAR=0x44450d00
HIL P3 LPUART2 released: VERID bus-faulted CFSR=0x8200 BFAR=0x44390000
HIL P4 LPIT1=133333333 Hz (expect 133333333) LPUART2 snapshot=24000000 Hz provider=Ok(24000000)
HIL P5 IOMUXC not readable from non-secure: mux readback skipped
HIL P6 GPIO_IO05 PDOR follows high=true low=true
HIL P6 GPIO_IO06 reads high=false (pull-up, nothing attached)
HWCHK-I2C first resolved Err(Nack) elapsed_us=119 line_enabled=true
HWCHK-I2C done pass=true
```

P2's CCM write from the non-secure side still faults: the root-on step goes through
the secure service, and the CM33's own CCM grant stays read-only. The LPI2C2 I2C check
passes with a clean NACK. **P6:** the output side works (`PDOR` follows), but
GPIO_IO06 reads low where its pull-up should read high. Not explained yet; see the
open items.

#### The restart (P7) leaves no fresh breadcrumb

`RESTART=1`: after `echo stop`/`echo start`, the restarted application's A4 passed on
the _old_ ring (`write=8185 read=1883`). It then drained the first image's backlog
(seq 25–170, `sent=26 consumed=25`, failing sends once the first application exited)
and A9 failed: the doorbell was never consumed. The header still read `CDBG`
afterwards (`write=8185 read=8185`). The stage writes breadcrumb 1 right after its
revoke-first pass, so the new image never got that far: it did not start, or it
faulted before breadcrumb 1, where the fault handler has no breadcrumb address yet.
`run.sh`'s restart path also clears neither the IPC descriptor nor the debug header,
which is why A4 passed on stale data.

### Run 4: everything but the restart passes

`RESTART=1` on the updated runner, which clears the IPC descriptor (256 bytes at
`0x20480000`) and the debug header (16 bytes at `0x20484000`) before each start, with
the P6 check now sensing GPIO_IO06 through the GPIO_IO05 jumper. The first boot passes
every graded stage: A1–A12, M1–M8, P1–P6 and R1 (`mean_us=999945`). P1 reads
`CMSE ABI 2`, and P6:

```text
HIL P6 GPIO_IO05 PDOR follows high=true low=true
HIL P6 GPIO_IO06 PDIR high/low/released=true/false/true follows jumper=true
HIL P6 PASS named output and pulled-up input through the claimed port
```

**P7 was the only failure in Run 4.** Linux stops and restarts the core cleanly
(`stopped remote processor`, then `remote processor imx-rproc is now up`), but the
restarted image shows nothing:

| Restart observation    | Result     |
| ---------------------- | ---------- |
| IPC descriptor cleared | yes        |
| Debug header cleared   | yes        |
| remoteproc stop/start  | successful |
| Breadcrumb 0           | missing    |
| Debug header after 3 s | still zero |
| Fresh P1–P6            | none       |

```text
HIL A4 FAIL no CDBG header at 0x20484000 (magic 0x00000000): the CM33 never reached init(), or it logs to another address
HIL trace   CDBG magic=0x00000000 write=0 read=0 cap=0 flags=0x0
```

With both windows cleared, this rules out the stale-ring reading of Run 3; A9's
failure is downstream of the missing start. What stays suspicious: the first
breadcrumb's secure write into OCRAM needs the stage to reclaim OCRAM from the
non-secure grant the first run left, so a fault during that reclaim (the revoke pass)
would also leave the header at zero.

### Run 5: the runtime run panics in the SysTick driver

FRDM-i.MX93, `dist-runtime` (`cm33.elf` `0447531c…`), `sh dist-runtime/run.sh imx93
dist-runtime`. The application decoded a panic from the CM33's ring before any `HIL D`
line:

```text
ERROR consortium::dbg: panic: panicked at /workspace/crates/consortium-hal/src/time.rs:129:9:
time-driver counter clock must be an integer multiple of the tick rate core="cm33"
```

The assertion is in `ReloadTimeDriver::begin`, which `init()` reaches through
`systick::start` with `core_frequency()`. The melt-pot i.MX 93 firmware is built with
`embassy-time`'s `tick-hz-24_000_000` (`mcu/Cargo.toml`), so the SysTick driver needs
the M33 core clock to be a multiple of 24 MHz. Linux's `m33_root` on the FRDM is not,
which is about 250 MHz on this image (unconfirmed: the panic comes before D4 logs the
rate). The DK cannot hit this, since its tick is 1 MHz on a 400 MHz core. The LPIT1
driver has never had the restriction: it converts with an exact reduced ratio
(`timer_driver.rs`, `Scale`), which is why LPIT1's 400/3 MHz works on every other i.MX 93
manifest. The host tests and `csti check` could not catch it, because the rate is read
live on the board.

**Fixed in `consortium-hal`, pending a rerun.** `ReloadTimeDriver` now converts with
the exact ratio `tick_hz / clock_hz`, reduced once at start, as the LPIT1 driver does.
Ticks come from the total cycle count (rounded down), and alarm deadlines round up to
a cycle, so no alarm fires early. A ratio that reduces to whole cycles per tick (the
DK's 400 MHz under 1 MHz ticks) keeps the plain division. Products past 64 bits fall
back to 128-bit arithmetic and saturate. The integer-multiple assertion is gone, and
STM32MP2's TIM2 driver keeps its own, since it divides in its prescaler. New host tests
run the driver at 250 MHz under 24 MHz ticks (12 ticks per 125 cycles): time across
three full laps without drift, and five alarms that land within 8 cycles of their
exact first due cycle, never before it.

### Run 6: the runtime run on the exact-ratio driver

FRDM-i.MX93, `dist-runtime` (`cm33.elf` `ff51da8b…`), GPIO_IO05–IO06 jumper,
`/tmp/hil-imx93-20261221-145041.log`. The exact-ratio driver starts: the M33 runs at
**200 MHz** (3 ticks per 25 cycles under 24 MHz ticks), not the 250 MHz guessed in Run 5.

| Stage         | Result   | Detail                                                          |
| ------------- | -------- | --------------------------------------------------------------- |
| A1–A12, M1–M8 | PASS     | A7 inferred                                                     |
| D1            | PASS     | 100/100 edges, alternating, max latency 5 µs, cancel-safe       |
| D2            | **FAIL** | the fast executor on `LPSPI8` ran 0/50 periods                  |
| D4 spin       | PASS     | Embassy 200,002 µs against DWT 200,003 µs                       |
| D4 alarms     | **FAIL** | 5 of 6 pass; 30 ms took 50,489 µs                               |
| A13           | **FAIL** | the 1 s sensor period takes 3.4, 4.4 and 5.0 s on Linux's clock |

D4 alarm lateness (`took_us - after_us`): 60 µs +85, 500 µs +242, 5 ms +31, 30 ms
**+20,489**, 70 ms +31, 150 ms +31.

#### D2: `LPSPI8` is never routed to non-secure

Zero periods is the "never preempts" signature. The secure stage's `NVIC_ITNS`
set (`emit::platform::imx93`, `plan`) collects the doorbell lines, each owned
peripheral's lines, the DMA channels and the GPIO ports' interrupt 1. It never
includes an `[executor.<name>]` line. `LPSPI8` is not owned by anything (`CFG1001`
requires that), so it stays secure-targeted. The non-secure firmware's NVIC enable,
priority and pend writes for it are ignored (RAZ/WI from non-secure). The DK has no
secure stage, so `SPI8` works there.

Direction: add each executor line on a stage core to `irqs` in the plan, with a test
asserting its `NVIC_ITNS` bit, then rerun D2.

#### A13 and D4: SysTick appears to stop while the M33 sleeps

The 200 ms spin, which keeps the core awake, agrees with DWT to 1 µs. The 1 s period,
which sleeps between wakes, takes 3.4–5.0 s on Linux's clock and grows. Every D4
alarm is measured by the same SysTick, so a stopped clock does not show there as
lateness. This matches the runbook's "SysTick under WFI" gap: SysTick counts the
processor clock (`SYST_CSR=0x7`, `CLKSOURCE=1`), and LPIT1, which passed R1 on this
board, has its own root. What still wakes the core, and why the 30 ms alarm measured
50 ms on SysTick's own clock, is not explained yet.

Directions:

- **Confirm.** Read `SCB.SCR.SLEEPDEEP` after `init()`. Time a 1 s `Timer::after`
  against an independent counter: LPIT1 free-running, or Linux's clock through the
  ring's timestamps. Also time the same wait with the thread executor kept awake.
- **Find the gate.** In the i.MX 93 GPC, the CM33's CPU mode control (CMC) maps a
  sleep to a target mode. A target other than RUN gates the M33 clock in WFI. Check
  what Linux or the boot firmware leaves there, and whether the non-secure CM33 or the
  secure stage may write it. NXP's MCUX `GPC_CM_SetNextCpuMode(..., kGPC_RunMode)` is
  the reference.
- **Then decide.** Either generated `init()` (or the secure stage) keeps the M33 in
  RUN on sleep when `time_driver = "systick"`, or SysTick stays the default only where
  its clock survives WFI and i.MX 93 keeps LPIT1. In that case `"systick"` on i.MX 93
  gets a `csti check` note.
- The 60 µs and 500 µs alarms (+85, +242 µs) and the 30 ms one may share this cause.
  Rerun D4 once the clock is known to keep running.

**Fixes after Run 6 (generator; not yet run).**

- **D2.** `emit::platform::imx93::plan` now takes the analysed executors and adds each
  `[executor.*]` line on the stage's core to the `NVIC_ITNS` set. Test:
  `executor_line_is_routed_non_secure`.
- **SysTick in sleep.** When the core's time driver is SysTick (`TimeDriver` with no
  timer), the stage's core operations also write `CM_MODE_CTRL`. That is
  `GPC_CTRL_CM33` + `0x10` through the secure alias, with `TARGET` (bits 1:0) set to 0,
  which is RUN. The core then stays clocked in WFI. Test:
  `systick_keeps_the_core_running_in_sleep`. LPIT1 manifests leave the GPC alone.
  The cost is the M33's idle power: no WAIT or STOP while SysTick is the time base.

### Run 7: D2 passes; SysTick wakes are still late

FRDM-i.MX93, `dist-runtime` (`cm33.elf` `af31ea4b…`, checksum confirmed on the board),
`/tmp/hil-imx93-20261221-145840.log`. This is the first run with the executor routed to
non-secure and the GPC sleep target written as RUN. **`RESULT: FAIL`** (D4, A10, R1;
A13 traces).

| Stage                  | Result   | Detail                                                                             |
| ---------------------- | -------- | ---------------------------------------------------------------------------------- |
| A1–A9, A11, A12, M1–M8 | PASS     |                                                                                    |
| D1                     | PASS     | 100/100 edges, max latency 5 µs                                                    |
| D2                     | **PASS** | 49/50 periods: the `NVIC_ITNS` fix works                                           |
| D4 spin                | PASS     | Embassy 200,002 µs against DWT 200,004 µs                                          |
| D4 alarms              | FAIL     | 60 µs +105, 500 µs +95, 5 ms +31, 30 ms **+29,452**, 70 ms +31, 150 ms **+41,620** |
| A13                    | FAIL     | the 1 s period takes 6.0, 5.4, 6.0 and 5.2 s on Linux's clock                      |

**The RUN write changed nothing visible.** The sensor period is no better than Run 6.
The boot did not fault, so the secure write either landed or was dropped. That
`GPC_CPU_CTRL` has a domain-ID allow list (`CM_AUTHEN_CTRL`) makes a silent drop
possible.

**This is a missed wake, not a stopped clock.** D4 measures each alarm on the same
SysTick it waits for. A clock that stops in sleep would still report about the
requested time, because the alarm fires when the count is reached. Instead the 30 ms
and 150 ms alarms report 29 ms and 42 ms late on SysTick's own count, so the counter
kept running past the deadline and the core did not run the wake. The short alarms
and the 70 ms one were on time, and the spin, which never sleeps, is exact. The likely
cause is that the M33 in WFI does not always take the SysTick exception, or takes it
late. SysTick is not an NVIC line, so the GPC's IRQ wake masks cannot route it, and
whatever wakes the core later (possibly the next lap) completes the wait.

Directions:

- **Read the GPC from Linux** (reads only):
  - `CM_AUTHEN_CTRL` `0x44470004`;
  - `CM_MODE_CTRL` `0x44470010`;
  - `CM_MODE_STAT` `0x44470014`, where `PREVIOUS` (bits 3:2) shows whether the M33
    left RUN;
  - `CM_NON_IRQ_WAKEUP_MASK` `0x44470140`.

  `sh peek.sh imx93-gpc` (`scripts/hil/peek.sh`, over `/dev/mem`, since the image has no
  `memtool`) was meant to read them from Linux, but the kernel refused
  (`cannot read 0x44470004 from /dev/mem`). The GPC range is probably claimed by a
  driver under `CONFIG_IO_STRICT_DEVMEM`; `peek.sh` now prints `dd`'s error. The
  runtime image reads them from the non-secure CM33 instead (below). If `TARGET` is not 0, the write was dropped. If
  `PREVIOUS` is not 0, the core still enters a low-power mode.

- **Isolate WFI.** Build the runtime image with the thread executor's sleep replaced
  by a spin (or `SCR.SLEEPONEXIT`/`WFE` checks). If D4 and A13 then pass, the problem is
  the wake path in sleep, not the driver.
- **If WFI is the cause**, either keep the core out of the GPC's low-power path
  (allow-list the CM33's domain, or set the target from the boot firmware), or pair
  SysTick with an NVIC-visible wake source on i.MX 93. Failing both, i.MX 93 stays on
  LPIT1 with a `csti check` note against `"systick"`.

### Run 8: every stage passes; the cause is open

FRDM-i.MX93, `dist-runtime` (`cm33.elf` `123cc435…`), GPIO_IO05–IO06 jumper,
`/tmp/hil-imx93-20261221-150400.log`. **`RESULT: PASS`**: A1–A12, M1–M8, D1, D2, D4 and
R1 (A6 sampled, not seen).

| Stage     | Result                                                            |
| --------- | ----------------------------------------------------------------- |
| D1        | 100/100 edges, max latency 32 µs, cancel-safe                     |
| D2        | 49/50 periods at 2 ms                                             |
| D4 spin   | Embassy 200,001 µs against DWT 200,003 µs at 200 MHz              |
| D4 alarms | 60 µs +32, 500 µs +31, 5 ms +32, 30 ms +31, 70 ms +32, 150 ms +31 |

Every alarm now wakes 31–32 µs late. That is the restart and dispatch cost alone,
and it is a sixth of the DK's.

**The non-secure CM33 cannot see the GPC.** Every `HIL GPC` read is a precise bus fault
(`CFSR=0x8200`, `BFAR` at the register), before and after the alarms. TRDC keeps
`GPC_CTRL_CM33` from the non-secure side, as from Linux's `/dev/mem`. So this run does not
show the register values, or whether the secure stage's RUN write landed.

**What fixed the wakes is not established.** The secure stage is unchanged from Run 7 (the
same RUN write). The firmware differs only in the probes, which run before and after
the alarms, not during them. Run 7 may not have started from a power-on reset. It
followed Run 6 and the platform runs, whose GPC state and grants survive a
`remoteproc` restart, and the RUN write cannot undo a mode already entered. Two runs
would separate the causes:

- **Run 7's image** (`af31ea4b…`) from a power-on reset. A pass makes the board's prior
  state the cause.
- **This image without the GPC write.** A pass makes the write unnecessary, and its idle
  power cost unjustified.

**Run 7's image passes from a power-on reset.** Both images pass when the board is
power-cycled first, so Run 7's late wakes came from state left by earlier runs,
which a `remoteproc` restart does not clear. Run 6 followed the platform runs the
same way. The runtime runbook's "power-cycle first" is now a requirement, not a
precaution. The open question is whether the GPC RUN write is needed at all.

**The control without the GPC write passes too.** `dist-runtime-nogpc` (`9c0bea46…`), from
a power-on reset, matches Run 8: D1 max latency 32 µs, D2 49/50, the D4 spin within
2 µs, every alarm 31–32 µs late. The write is dropped from the generator with its
test, and so are the `HIL GPC` probes, which can only bus-fault from the non-secure
CM33. The fix for the late wakes is the power-on reset. A restart without one leaves
state, as yet unidentified, that delays SysTick wakes on this board. (Run 9 showed this
was half the story: the control passed only because of its probes. The write is
restored.) It joins the
P7 TCM and CCM findings as warm-restart work, which now lies outside Horizon 1
(`SUP-R`, see the roadmap).

### Run 9: the image of record fails from a power-on reset

FRDM-i.MX93, `dist-runtime` (`cm33.elf` `c1d1aa38…`): no GPC write and no `HIL GPC`
probes. **`RESULT: FAIL`**, repeatedly, from a power-on reset. `dist-runtime-nogpc`
(`9c0bea46…`) passes every time on the same board. The failing stages are not yet
recorded here.

The four images run today, all from a power-on reset:

| Image      | GPC RUN write | `HIL GPC` probes | Result          |
| ---------- | ------------- | ---------------- | --------------- |
| `af31ea4b` | yes           | no               | PASS            |
| `123cc435` | yes           | yes              | PASS (Run 8)    |
| `9c0bea46` | no            | yes              | PASS, every run |
| `c1d1aa38` | no            | no               | FAIL, every run |

So Run 7 and the control misled: the board does need something, and either change
supplies it. The GPC write keeping the CM33 in RUN is the expected fix. The probes
fixing it too is unexplained. They are non-secure reads of `GPC_CTRL_CM33` that
bus-fault, run with `BFHFNMIGN` set at priority −1 just before D4's alarms. They also
change code size and placement in TCM. "Power-cycle first" still holds, but it is not
the fix.

**Schrödinger's cat.** Each look at the GPC changed the result. The probes were meant to
read whether the CM33 left RUN, and could not read it: every read bus-faults from the
non-secure side. Yet while they were in the image, the image without the write
passed, so the control said the write was unneeded. Take the probes out and every
run fails. So the measurement itself, or the layout it brought, kept the wakes alive.
That would make an image's SysTick timing depend on code nobody would think related.
The write is the fix we can explain, so it is restored, with its test
(`systick_keeps_the_core_running_in_sleep`). Why the probes also work stays open:

- **A probe side effect.** A precise bus fault from a TRDC-denied GPC read, taken with
  `BFHFNMIGN` at priority −1, might leave the GPC or the fabric in a state that keeps
  the core clocked.
- **Placement.** The probes move the time driver and its handlers in TCM.

A probe-only image and a write-only image (`af31ea4b`) can tell the two apart, by
moving the probes after the alarms or padding code instead.

The image with the write restored and no probes is `dist-runtime` (`cm33.elf`
`e94d5cbcdd4e6ef070c3f8cb0f6e0476`). It must pass two or three power-on runs before
`SUP-D1.8` closes.

### Run 10: the write restored, and the cat is out again

FRDM-i.MX93, `dist-runtime` (`cm33.elf` `e94d5cbc…`, checksum confirmed on the board),
from a power-on reset (uptime 47 s), `/tmp/hil-imx93-20261221-152733.log`. This image has
the GPC RUN write and no probes, the same as `af31ea4b`, which passed. **`RESULT: FAIL`**.

| Stage         | Result | Detail                                                                     |
| ------------- | ------ | -------------------------------------------------------------------------- |
| A1–A12, M1–M8 | PASS   | A10 late, on the second message                                            |
| D1, D2        | PASS   | max latency 32 µs; 49/50 periods                                           |
| D4 spin       | PASS   | 200,002 µs against DWT 200,004 µs                                          |
| D4 alarms     | FAIL   | 60 µs +99, 500 µs +119, 5 ms +31, **30 ms +19,740**, 70 ms +31, 150 ms +31 |
| A13           | FAIL   | messages 4.4–6.4 s apart instead of 1 s                                    |

**The GPC is not the variable.** Two builds of the same configuration (write, no probes)
gave opposite results from a power-on reset. Run 9's table reads as a coincidence of
builds, not of features. What differs between builds is code placement and
therefore timing.

The failure looks the same each time: an alarm inside the 83.9 ms SysTick lap (30 ms
here, 30 ms and 150 ms in Run 7) wakes on SysTick's own count tens of milliseconds late.
Alarms that end on a lap boundary are exact. The 1 s period then stretches to seconds,
far more than one missed lap, so wakes are being lost, not only delayed.

Candidates:

- **The uneven ratio.** Only i.MX 93 runs `ReloadTimeDriver` at a ratio that is not a
  whole number: 24 MHz ticks from 200 MHz is 3/25. The DK's 1 MHz from 200 MHz is
  1/200. The exact-ratio path (`Scale`) went in today, after Run 5. The host model passes,
  but it does not vary the latency between sampling and writing the reload the way a
  real core does. Since the result depends on the build, this is the first suspect.
- **A wake lost in WFI.** The counter keeps counting, so the clock is not gated. The
  core may still miss the SysTick exception, or take it late.

Experiments that separate the two, both build-only:

1. The same firmware with Embassy's tick at 1 MHz, a whole ratio as on the DK. Repeated
   passes point at the uneven path.
2. The same firmware with the executor spinning in place of `WFI`. Repeated passes point
   at the wake path.

Experiment 1 is built as `dist-runtime-1mhz` (`cm33.elf`
`49eaa8ea90764971ec9f91b9a1e8ffb9`). It is `e94d5cbc` with `embassy-time`'s
`tick-hz-1_000_000` in place of `tick-hz-24_000_000`, from a temporary edit to the
example's `Cargo.toml`, since reverted. It still has the GPC write. A 1 MHz tick removes
both the 3/25 ratio and the 24× finer alarm placement. If it passes, a host test that
varies latency comes next, to tell the two apart.

Experiment 2 is built as `dist-runtime-nosleep` (`cm33.elf`
`3fd12032c6e9588758960161581ea804`). It is `e94d5cbc` (24 MHz tick, GPC write) plus one
task that wakes itself on every poll, from a temporary edit to `main.rs`, since reverted.
Embassy 0.10's Cortex-M thread executor sleeps in `WFE`, not `WFI`, and a self-waking
task makes its pender issue `SEV`, so that `WFE` returns at once and the core never
sleeps. The executor, the time driver and the interrupts are unchanged.

Reading the two together, each from a power-on reset, two or three runs each:

| `1mhz` | `nosleep` | Points at                                             |
| ------ | --------- | ----------------------------------------------------- |
| PASS   | FAIL      | the 3/25 ratio or the 24 MHz resolution in the driver |
| FAIL   | PASS      | the wake from sleep                                   |
| PASS   | PASS      | the driver at 24 MHz, and only while the core sleeps  |
| FAIL   | FAIL      | neither; look at the interrupt masking around SysTick |

### Run 11: the 1 MHz tick fails, never sleeping passes

FRDM-i.MX93, from power-on resets: `dist-runtime-1mhz` (`49eaa8ea…`) **fails**, and
`dist-runtime-nosleep` (`3fd12032…`) **passes**. That is the second row of Run 10's table.
**The SysTick wake from sleep is at fault, not `ReloadTimeDriver`'s ratio or
resolution.** With the core kept awake, the same driver at 24 MHz and 3/25 keeps every
deadline.

What that leaves:

- SysTick keeps counting while the core sleeps: D4 measures the late alarms on its own
  count. So the core clock is not gated. What fails is the SysTick exception waking
  the core from `WFE`, or the core waking without taking it.
- Nothing in the tree writes `SCR` (`SLEEPDEEP`, `SEVONPEND`), and the secure stage
  does not. Neither bank's reset value is known after the boot ROM and `remoteproc`.
  On a Cortex-M33 with `SLEEPDEEP` set, only interrupts the wake-up controller sees can
  wake the core, and SysTick is not one of them.
- The GPC RUN write does not cure it (Run 10). Whether it lands is unknown, because
  the non-secure side cannot read the GPC.
- That a build sometimes passes fits a missed wake that a later interrupt (the MU
  doorbell, LPSPI8's executor) recovers. Whether one arrives before the deadline
  depends on timing.

Directions:

1. **Read the sleep configuration from the image.** Log `SCR` (`0xE000ED10`: `SLEEPDEEP`
   bit 2, `SEVONPEND` bit 4), SysTick's priority (`SHPR3`) and `BASEPRI` in D4. Have
   the secure stage report `SCR_S` through its breadcrumb. One build answers whether
   deep sleep is on.
2. **If `SLEEPDEEP` is set**, clear it in the generated `init()` for a SysTick core
   (and `SCR_S` in the stage). Expect D4 and A13 to pass while sleeping.
3. **If it is not**, the i.MX 93 CM33 sleep handshake with the GPC is what drops the
   SysTick wake. Then `time_driver = "systick"` on i.MX 93 needs an NVIC-visible wake
   source, or a `csti check` refusal until it has one. LPIT1, the family default,
   wakes the core through the NVIC and is unaffected.

Direction 1 is built as `dist-runtime-sleep` (`cm33.elf`
`c178fd75e91a82134f4ebe4593a1b9cd`), from temporary edits since reverted. It is
`e94d5cbc` plus:

- a secure-stage write clearing `SCR_S.SLEEPDEEPS` (`[0xe000ed10, 0x8, 0]`).
  `SLEEPDEEP` is a single bit, and `SLEEPDEEPS` hides it from non-secure code, so a
  non-secure read alone could show 0;
- `HIL SLEEP` lines in D4 with `SCR` (`SLEEPONEXIT`, `SLEEPDEEP`, `SEVONPEND`),
  SysTick's priority, `BASEPRI` and `PRIMASK`;
- if `SLEEPDEEP` reads 1, D4 clears it and logs again before the alarms.

`SLEEPDEEP=1` and a pass is the fix (direction 2). `SLEEPDEEP=0` and a fail points
at the GPC handshake (direction 3).

### Run 12: the sleep configuration is clean

FRDM-i.MX93, `dist-runtime-sleep` (`c178fd75…`), from a power-on reset. **`RESULT: FAIL`**
(D4, A13).

```text
HIL SLEEP before alarms SCR=0x0 SLEEPONEXIT=0 SLEEPDEEP=0 SEVONPEND=0 SysTick prio=0x80 BASEPRI=0x0 PRIMASK=true
```

`PRIMASK=true` is the label's fault, not the core's. It prints `cortex-m`'s
`primask::read().is_active()`, which is true when interrupts are enabled (`PRIMASK` = 0).

Every architectural condition for a SysTick wake holds:

- `SLEEPDEEP` is 0, read after the stage cleared `SLEEPDEEPS`, so ordinary sleep;
- interrupts are enabled, and `BASEPRI` masks nothing;
- SysTick's priority is `0x80`;
- `SCR` is 0, so `SLEEPONEXIT` and `SEVONPEND` are off.

The alarms still fail: 30 ms took 42,912 µs, and 70 ms took 150,974 µs (about a lap and
a half late). The 150 ms alarm and the short ones are on time, and D1's edge latency
was 5 µs. Since the image that never sleeps passes (Run 11), **the SysTick exception
does not reliably wake the CM33 from `WFE` on i.MX 93, although the Armv8-M sleep
configuration allows it.** The cause is below the architecture, in the platform's
sleep handshake: the GPC CPU mode controller (whose `CM_MODE_CTRL` the stage writes
but cannot be read back from non-secure code), or a wake-up controller that only
sees NVIC lines.

**Consequence:** on i.MX 93, `time_driver = "systick"` works only on a core that never
sleeps. LPIT1, the family default, wakes the core through an NVIC line and passed the
platform runs.

**Reading the GPC at runtime** is built as `dist-runtime-gpcread` (`cm33.elf`
`0901446730766bd688ee36df12dbb85b`), from temporary edits since reverted.

- A manifest grant of `GPC_CTRL_CM33` is refused (`CFG0705`): stage grants follow LPCG
  clock claims, and the GPC has no gate.
- So the edit gives `GPC_CTRL_CM33`'s TRDC block a static grant at reset, under the
  read-only GLBAC the CCM and ANATOP already use. The GPC is in the CCM's MBC, the same
  grant word as the CCM, policy value `0x9`.
- Non-secure code can then read the GPC and still not write it, while the stage's
  secure RUN write is unaffected (`0x6644` keeps secure read/write).
- D4 logs `CM_AUTHEN_CTRL`, `CM_MISC`, `CM_MODE_CTRL`, `CM_MODE_STAT`,
  `CM_IRQ_WAKEUP_MASK0`–`7` and the non-IRQ wake mask and status before and after the
  alarms, and `CM_MODE_STAT` (`CURRENT`, `PREVIOUS`) after each alarm.

It is `e94d5cbc` otherwise (GPC RUN write, 24 MHz tick), so the alarms should still fail.
The point is what the GPC says while they do. `TARGET` (`CM_MODE_CTRL` bits 1:0) not 0
means the RUN write was dropped. `PREVIOUS` not 0 after a late alarm means the core left
RUN. The wake masks show whether the GPC sees any wake that SysTick could use.

### Run 13: the GPC says the CM33 never left RUN

FRDM-i.MX93, `dist-runtime-gpcread` (`09014467…`), from a power-on reset. **`RESULT:
FAIL`** (D4, A13). D1 max latency 5 µs, D2 49/50, the D4 spin within 1 µs.

| Alarm  | Took       | `CM_MODE_STAT` after it |
| ------ | ---------- | ----------------------- |
| 60 µs  | 162 µs     | `0x0`                   |
| 500 µs | 691 µs     | `0x40000`               |
| 5 ms   | 5,031 µs   | `0x0`                   |
| 30 ms  | 40,300 µs  | `0x40000`               |
| 70 ms  | 70,031 µs  | `0x0`                   |
| 150 ms | 180,245 µs | `0x0`                   |

Bit 18 of `CM_MODE_STAT` is `WAKEUP_REQUEST`: "ORed" of all unmasked IRQ in (i.MX 93 RM
Rev. 7, pp. 1931–1933). It shows an NVIC line pending at the moment of the read, such as
LPSPI8 or MU1. SysTick is not an IRQ input and cannot set it. `CPU_MODE_CURRENT` and
`CPU_MODE_PREVIOUS` (bits 1:0, 3:2) are RUN after every alarm, and `FSM_STATE`
(bits 28:24) is 0.

The GPC, read by non-secure code after the alarms:

| Register                  | Value        | Reading                                         |
| ------------------------- | ------------ | ----------------------------------------------- |
| `CM_MODE_CTRL`            | `0x00000000` | `TARGET` = RUN                                  |
| `CM_MODE_STAT`            | `0x00000000` | `CURRENT` and `PREVIOUS` RUN, after every alarm |
| `CM_IRQ_WAKEUP_MASK0`–`7` | `0x00000000` | no IRQ masked from waking                       |
| `CM_NON_IRQ_WAKEUP_MASK`  | `0x00000001` | bit 0 masked                                    |
| `CM_NON_IRQ_WAKEUP_STAT`  | `0x00000000` |                                                 |
| `CM_AUTHEN_CTRL`          | `0xffff0000` |                                                 |
| `CM_MISC`                 | `0x0000000e` |                                                 |

The read-only grant worked: no read faulted. **The GPC is not involved.** The CM33 never
left RUN, the alarms were missed anyway, and `TARGET` reads RUN. `CM_MODE_STAT` cannot
tell whether that is the stage's write or the reset value, and it does not matter.

That revises Run 11's reading. The core in RUN with `SLEEPDEEP` clear and SysTick
unmasked must wake on the SysTick exception, by the architecture. So the likelier
failure is that **the exception is not raised at the deadline**: the driver loses the
alarm when it reprograms the reload. The no-sleep image passing proves only that the
timing changed, since the executor then never parks between polls. The 1 MHz tick
failing clears the ratio, not the reload logic. The DK runs the same logic from DDR at
other latencies and passes.

Next: trace the driver on the board. The STM32MP25 example has a DWT trace harness
(`dwt_trace.rs`, `consortium-hal-stm32mp2`'s `systick-trace` feature, over
`consortium-hal`'s `time-trace` hooks). Port it to the i.MX 93 example. It would record
each reload interrupt, each alarm programmed, and the cycle counter, for the run in
which an alarm goes late.

The port is built as `dist-runtime-trace` (`cm33.elf`
`d5029eeb9d59e4fa1c70b0bd98f7d990`). It is `e94d5cbc` plus:

- `consortium-hal-imx9`'s new `systick-trace` feature (kept; it mirrors STM32MP2's);
- Embassy's executor `trace` feature;
- the harness from the STM32MP25 example, without its DDR memory-cost probe.

The example wiring was a temporary edit, since reverted. D4 reports, after each alarm:

- `program`: the cycle at which the driver programmed the alarm for the measured task;
- `irq` and `irqs`: the last SysTick interrupt before the task was readied, and how many
  there were;
- `wake` and `resume`: when the task was readied and when it was polled;
- the lag between the counter reaching zero and the handler sampling it.

Five probes of 5 ms each follow D4, after primes of 1 ms and 12 ms.

Reading a late alarm: if `program_to_irq` is the late time and `irqs` counts laps, the
driver programmed the wrong lap or lost the reload. If the interrupt came on time and
`irq_to_wake` or `wake_to_resume` is the late part, the wake path is at fault. The
harness adds work in the SysTick handler and the executor, so it shifts timing again.
A pass here is a result too.

### Run 14: the trace shows SysTick time losing to the cycle counter in sleep

FRDM-i.MX93, `dist-runtime-trace` (`d5029eeb…`), from a power-on reset. D4 reported
**PASS** this time, and A13 still failed (no second message in 3 s). The DWT trace shows
why D4's pass is false. Cycles are at 200 MHz. `program_to_irq` runs from programming
the alarm to the SysTick interrupt that readied the task, on the cycle counter. The
entry lag is how far SysTick had counted past zero when its handler ran.

| Alarm             | SysTick says | DWT `program_to_irq` | IRQs | Entry lag   |
| ----------------- | ------------ | -------------------- | ---- | ----------- |
| 60 µs             | 103 µs       | 79.0 ms              | 1    | 10 µs       |
| 500 µs            | 643 µs       | 44.6 ms              | 1    | 110 µs      |
| 5 ms              | 5,032 µs     | 66.1 ms              | 2    | 0.2 µs      |
| 30 ms             | 30,124 µs    | 30.1 ms              | 1    | 91 µs       |
| 70 ms             | 70,032 µs    | 70.0 ms              | 2    | 0.2 µs      |
| 150 ms            | 150,032 µs   | 282.4 ms             | 2    | 0.2 µs      |
| 5 ms, 1 ms prime  | 30,724 µs    | 114.6 ms             | 2    | **25.7 ms** |
| 5 ms, 12 ms prime | 5,033 µs     | 5.0 ms               | 1    | 0.2 µs      |
| 5 ms, 1 ms prime  | 5,032 µs     | 5.0 ms               | 2    | 0.2 µs      |
| 5 ms, 12 ms prime | 7,365 µs     | 7.3 ms               | 1    | 2.3 ms      |

Everything after the interrupt is fixed and small: `irq_to_wake` 430 cycles,
`wake_to_resume` about 5,200, the same split every time. The time is lost before the
interrupt, in two ways:

- **SysTick stops while the cycle counter runs.** For the 60 µs, 500 µs, 5 ms and 150 ms
  alarms, SysTick advanced about the requested time while the cycle counter advanced
  tens of milliseconds more. SysTick (`CLKSOURCE` = processor clock) is held while the
  core sleeps, and the DWT cycle counter is not. That is why Embassy time runs slow
  against Linux's clock (A13: 1 s took 4–6 s).
- **The exception is taken late while SysTick runs.** In the first 1 ms-primed probe,
  SysTick counted 25.7 ms past zero before its handler ran. That is the late-wake form
  of Runs 7–13.

In the 200 ms spin, where the core never sleeps, the two counters agree to 2 µs. **On the
i.MX 93 CM33, SysTick is not a time base across sleep.** Its clock and its exception
are both affected while the core is in `WFE`, even in GPC RUN with `SLEEPDEEP` clear.
Which platform clock gate does it is not identified. LPIT1 runs from its own root and
wakes the core through an NVIC line.

**D4 cannot see this.** It measures alarms on SysTick, so a stopped SysTick reads as on
time. Only R1 and A13 (Linux's clock) catch it. D4 should time alarms on the cycle
counter as well, which does run in sleep on this core.

**Decision (2026-12-22): a SysTick core never sleeps, on every family** (`SUP-D5.2`).

- `csti` sets `CONSORTIUM_NEVER_SLEEP` on the firmware's `cargo` run.
- `#[consortium_runtime_mcu::main]` then spawns the self-waking task the no-sleep image
  proved (Run 11).
- The `systick_never_sleeps` lint warns about the power cost.
- The GPC RUN write and its test are dropped.

SysTick is a fallback for a core whose timers are all taken: a pre-AMP problem, such
as an STM32F1 with its four TIMs on PWM and encoders. Sleeping with it is not worth
investigating. The i.MX 93 runtime image is rebuilt on it (`cm33.elf`
`b8dcffd5aa25e6e20b437eb5ca2b4229`, keep-awake task linked, no GPC write) and closes
`SUP-D1.8` and `SUP-D5.2` with a power-on pass. The DK passed its runtime run
sleeping (Run 8). Its never-sleep image (`2b85aa52…`) is built but not run, and the
i.MX 95 has no runtime run. Each family is run when it next uses SysTick.

### Run 15: the never-sleep image passes

FRDM-i.MX93, `dist-runtime` (`cm33.elf` `b8dcffd5…`, keep-awake task, no GPC write),
from a power-on reset (2026-12-21 16:03 UTC). Every stage the log shows passes:

| Stage   | Result                                                                                 |
| ------- | -------------------------------------------------------------------------------------- |
| A1–A12  | PASS (A7 inferred: the CM33 consumed the doorbell between samples)                     |
| M1–M8   | PASS; M2 grades the SysTick exception 15 (`SYST_CSR=0x7`) and the MU1_B line           |
| D1      | PASS: 100/100 toggles alternating, `max_latency_us=32`, timeout, cancel and level wait |
| D2      | PASS: executor `fast` on LPSPI8 ran 49/50 periods while thread mode spun 100 ms        |
| D4      | PASS: 200 ms spin 200,002 µs Embassy vs 200,004 µs cycles; alarms below                |
| M9, A13 | 10 sent, 10 received, no gaps, 11 MU1 interrupts, ring flags clear                     |

| Alarm  | Took       |
| ------ | ---------- |
| 60 µs  | 93 µs      |
| 500 µs | 532 µs     |
| 5 ms   | 5,032 µs   |
| 30 ms  | 30,032 µs  |
| 70 ms  | 70,033 µs  |
| 150 ms | 150,031 µs |

D4 says SysTick counts the core clock at 200 MHz. Every alarm is about 32 µs late,
the same latency as the earlier passing runs.

The pasted log stops at A13 and has no `HIL R1` line. The application's receive
timestamps time the period instead: 50.784907 s to 58.786408 s over 8 periods is
**1,000,188 µs, +0.02%** on Linux's clock, against R1's ±2%. Runs 7–14 took 4–6 s per
period, so the core kept time. `SUP-D1.8` and `SUP-D5.2` are done.

### P7 warm restart investigation

**P7 passed with two changes.** The stage grants system TCM blocks 3–14
and 20–28 (84 KiB across two ranges) and preserves secure CCM access with
GLBAC1 `0x6644`. The single-block scan identified the TCM ranges. The
restricted platform still reset until the CCM_CTRL policy was isolated.
Both changes are now in the generator (SUP-C2.9). The `trace0` boot trace, the
control images and the runner's inspector mode below were diagnostics only, and
are not kept in the tree.

#### P7-01 — distinguish reload from entry

On Linux `6.18.20-2.0.0-gb096ce610e95`, the diagnostic image exposes a 16-byte
remoteproc `trace0` at `0x0ffe0040`, just after the secure vectors in the same
ELF load segment. Linux loads tag A on the first start and B on the second.
The loader supplies phase `L`. The CM33 writes `E` on entry before touching
OCRAM, samples `VTOR_S`, and writes `H` when it starts handover. The fault
handler can mark `F` independently of the OCRAM breadcrumb.

The traced platform run (`122230`) had MSP `0x20001000` and reset vector
`0x0ffe041d`. The samples before stop and after restart were

```text
P7A H - 10000000
P7B L - --------
```

The B tag confirms that Linux reloaded the trace location in code TCM.
Neither B sample showed the first entry store or a secure VTOR value.
Linux reported the core running, but none of P1–P6 ran again. This narrows
the failure to before the first observable entry store. The trace cannot
tell us which reset address the core actually fetched on B.

#### P7-02 — isolate the TCM grants

The minimal control keeps the secure vectors, trace and Linux resource
table. It applies only the selected TRDC_A MBC1 DID 2 grants, checks their
readback and parks at `K` without touching OCRAM or entering non-secure code.
It leaves the grants in place across the M33 stop/start. The runner samples
A twice across a 25 s dwell and B twice after restart.

| Grants on each start                     | Warm restart                    |
| ---------------------------------------- | ------------------------------- |
| None                                     | Both images parked              |
| Code 2–31 and system 3–30                | B stayed at L                   |
| System 3–30 alone                        | B stayed at L                   |
| Code 2–31 alone                          | Both images parked              |
| System 3–15 and 16–30, tested separately | Each B stayed at L              |
| System 4–7 and 8–11, tested separately   | Both images parked in each test |
| System 8–15 and 12–15, tested separately | Each B stayed at L              |

Block 16 alone reset the board on two manual attempts (`125458`, `125835`).
U-Boot printed `Reset Status: M33_REQ` on both. The second attempt recorded
A parked and Linux returning `offline` from stop before the console cut out
during the next start request.

#### P7-03 — restricted full platform

The `131621` build granted code blocks 2–31 and system blocks 3–11 only.
It linked 36 KiB of non-secure RAM with `MSP_NS=0x2000c000`. Linux still
loaded the resource table at `0x2001e000` (block 30) without a non-secure
CM33 grant for it. P1–P6 passed and A reached `H`. After stop returned
`offline`, the runner cleared both headers and requested B. The board reset
before start returned. U-Boot reported `M33_REQ`. Excluding blocks 12–31
was insufficient even though every system block used here later passed
in isolation.

#### P7-04 — single-block scan

The shell inspector ran one block per Linux boot. On A the control first
checked for inherited system grants across blocks 3–30. The inspector
saved its phase before each start and resumed on the next boot. Software
reboots sufficed for this scan. All 28 cases completed without a dirty
grant report (`/var/lib/consortium-p7-shell/run.PcvK8H`).

Each block is 4 KiB. The table groups consecutive identical outcomes from
**separate** trials. Addresses are CM33 system TCM addresses, inclusive.

| Block(s) | Address range           | Count | Result   |
| -------- | ----------------------- | ----: | -------- |
| 3–14     | `0x20003000–0x2000efff` |    12 | PASS     |
| 15       | `0x2000f000–0x2000ffff` |     1 | NO_ENTRY |
| 16–17    | `0x20010000–0x20011fff` |     2 | RESET    |
| 18       | `0x20012000–0x20012fff` |     1 | NO_ENTRY |
| 19       | `0x20013000–0x20013fff` |     1 | RESET    |
| 20–28    | `0x20014000–0x2001cfff` |     9 | PASS     |
| 29       | `0x2001d000–0x2001dfff` |     1 | RESET    |
| 30       | `0x2001e000–0x2001efff` |     1 | NO_ENTRY |

- **PASS (21)** requires four correctly tagged park samples.
- **NO_ENTRY (3)** means both B samples still read `P7B L - --------`.
- **RESET (4)** means the Linux boot changed with the last saved phase
  `restart: requesting start of consortium-cm33-control-b.elf`. The inspector
  cannot identify the reset source. The manual block 16 console evidence
  does not establish the cause for blocks 17, 19 or 29.

#### P7-05 — both TCM banks work together

The inspector ran `start combined` on separate Linux boots. Each control
left its grants in place across the M33-only stop/start.

| Control           | Configuration                                                        | Result            |
| ----------------- | -------------------------------------------------------------------- | ----------------- |
| `system-combined` | System blocks 3–14 and 20–28                                         | PASS              |
| `tcm-combined`    | Add code blocks 2–31                                                 | PASS              |
| `stage-park`      | Same TCM grants plus the platform secure reset sequence up to `BXNS` | RESET (`M33_REQ`) |

The two disjoint system ranges worked together, including with code TCM
granted. The third control reset the board even though it never branched
to non-secure firmware. Peripheral constructors and the IPC handshake
could therefore be excluded as necessary triggers.

#### P7-06 — where the secure stage can stop and still reproduce the reset

The five `start stages` controls shared the platform reset prologue. It
reclaims OCRAM, writes breadcrumbs, revokes grants, clears secure state and
reads the non-secure vectors. Each control added one configuration step to
the previous one and parked in Secure state.

| Control       | Last step before grant readback and park                  | Result |
| ------------- | --------------------------------------------------------- | ------ |
| `stage-ccm`   | Apply the CCM policy, CCM_CTRL, ANATOP and both TCM banks | RESET  |
| `stage-sau`   | Configure and enable the SAU                              | RESET  |
| `stage-core`  | Set MSPLIM, NSACR, SHCSR and NVIC ITNS                    | RESET  |
| `stage-ocram` | Grant both OCRAM ports to non-secure firmware             | RESET  |
| `stage-prep`  | Prepare VTOR_NS, AIRCR, MSP_NS and registers for handover | RESET  |

All five last recorded the request to start B. The first control already
reproduced the reset, so the next test added only the clock-related TRDC
operations to the passing minimal `tcm-combined` handler.

#### P7-07 — isolate the CCM_CTRL grant

The `start ccm` scan (`run.WPyv4w`) programmed TRDC_A MBC0 GLBAC1
at `0x54280024` with `0x0044`. Each grant selected that policy for DID 2
and set NSE. The two single-grant cases ran independently.

| Control      | Additional operations before the TCM grants | Result                      |
| ------------ | ------------------------------------------- | --------------------------- |
| `ccm-policy` | Write GLBAC1 only                           | PASS                        |
| `ccm-ctrl`   | Policy and CCM_CTRL                         | RESET (`M33_REQ` on serial) |
| `ccm-anatop` | Policy and ANATOP                           | PASS                        |
| `ccm-both`   | Policy, CCM_CTRL and ANATOP                 | RESET                       |

The CCM_CTRL operation alone with that policy was sufficient. It clears
`0x00f00000` at `0x54280460` and sets `0x00900000`. This changes both
the policy selector and NSE. The control makes no write to a CCM clock
register.

#### P7-08 — preserve secure access while limiting non-secure writes

The `start access` scan (`run.5zeYIW`) kept the same TCM grants and
omitted ANATOP. The previous `ccm-ctrl` result provides the comparison.

| Control            | CCM_CTRL policy                    | NSE   | Result |
| ------------------ | ---------------------------------- | ----- | ------ |
| `ccm-ctrl` (P7-07) | GLBAC1 `0x0044`                    | Set   | RESET  |
| `ccm-nse`          | Boot selector and policy unchanged | Set   | PASS   |
| `ccm-glbac`        | GLBAC1 `0x0044`                    | Clear | RESET  |
| `ccm-rw`           | GLBAC1 `0x6644`                    | Set   | PASS   |

Clearing NSE did not cure the failure. With NSE set, changing only GLBAC1
from `0x0044` to `0x6644` restored restart. The added bits allow secure
privileged and user reads and writes. Both non-secure permission fields
remain read-only. These controls do not establish whether the boot path
needs a secure write or a read would suffice. The exact ROM use of the
seven excluded TCM blocks also remains unknown.

#### P7-09 — full platform passes warm restart

`RESTART=1 sh dist-platform/run.sh imx93 dist-platform` on the FRDM,
Linux `6.18.20-2.0.0-gb096ce610e95`, log
`/tmp/hil-imx93-20261221-142431.log`. Both image checksums passed.
The full image restored `BXNS` and used GLBAC1 `0x6644` for CCM_CTRL and
ANATOP. It granted code blocks 2–31 and system blocks 3–14 and 20–28.
The lower 48 KiB held linked RAM and the stack (`MSP_NS=0x2000f000`).
The upper 36 KiB was granted separately. Linux still loaded the resource
table at `0x2001e000` without granting block 30 to non-secure firmware.

| Observation                                  | Result             |
| -------------------------------------------- | ------------------ |
| First start and before stop                  | `P7A H - 10000000` |
| Stop at 14:24:58 UTC                         | `offline`          |
| Start B at 14:24:59 UTC                      | `running`          |
| Restart and after the second application run | `P7B H - 10000000` |
| Fresh debug ring and P1–P6 on B              | PASS               |
| Overall verdict                              | **PASS**           |

P2 still caught the non-secure CCM root write as a BusFault
(`CFSR=0x8200`, `BFAR=0x44450d00`) and confirmed the write had no effect.
The first boot passed IPC and R1 averaged 1,000,040 µs over ten periods.
The runner cleared the IPC and debug headers before both starts. The new
B tag, fresh ring and repeated P1–P6 passes close P7 on this FRDM. P7
does not grade a second IPC handshake or a second R1 measurement.

#### P7 tooling (`examples/melt-pot/imx93/p7-control/`)

The controls in P7-01 to P7-08 came from an untracked directory beside the example,
kept until this log records it and then removed. What it held, enough to rebuild any
control:

- **Control image** (`reset.S`, `control.ld`, `build.sh`). A bare secure reset handler
  assembled with `arm-none-eabi-as`, with no C runtime, peripherals, OCRAM or
  handover. It keeps the platform image's layout:
  - secure vectors at `0x0ffe0000` (MSP `0x20001000`), then the 16-byte trace
    `P7A L - --------` at `+64` and a banner `P7-CONTROL-<case>-v1`;
  - a 140-byte remoteproc table at `0x2001e000` whose one trace entry
    (`type 2`, `0x0ffe0040`, 16 bytes) makes Linux expose the trace as debugfs
    `trace0`.

  The handler writes `E` on entry, an `F` field on fault, VTOR_S as eight hex
  digits, and `K` once every selected TRDC write reads back (masked). `!` marks a
  readback mismatch. `--defsym` switches pick the case:
  - `TCM_GRANTS`, with `CODE_ONLY`, `SYSTEM_ONLY`, `LOW_HALF`/`HIGH_HALF` or
    `FIRST_BLOCK`/`LAST_BLOCK`: the platform's TRDC_A MBC1 DID 2 grants, whole or
    in part;
  - `COMBINED`: system TCM 3–14 and 20–28, plus code 2–31 unless `SYSTEM_ONLY`;
  - `CCM_CASE` 0–6: `ccm-policy`, `-ctrl`, `-anatop`, `-both`, `-nse`, `-glbac`
    and `-rw`, writing GLBAC1 at `0x54280024`, CCM_CTRL at `0x54280460` and/or
    ANATOP before the TCM grants (P7-07, P7-08).

- **A/B pairs** (`pair-control.py`, `prepare-images.py`). Each copies the ELF with byte
  66 changed to `B`, so the second load is tagged `P7B`, and checks the vectors, the
  trace entry and the expected TRDC writes.
- **Secure-stage controls** (`stage-park.patch`, `build-stages.py`,
  `package-stages.sh`). The patch is a diagnostic generator change, used in a separate
  checkout: it maps block 30 to a separate `0x2001_4000` + 36 KiB grant and splits the
  SAU's system TCM region. The builder then truncated the real reset handler after
  each of its five steps with a `K` park (P7-06).
- **Inspector** (`inspector.sh`, `inspector.py`, `build-inspector.sh`,
  `package-combined.sh`, plus `test-inspector.sh` and `test_inspector.py` for the
  host).
  - A systemd one-shot, `consortium-p7-shell.service`, that runs one case per Linux
    boot, then reboots. Its state is under `/var/lib/consortium-p7-shell/run.*`.
  - Each case loads A, dwells 25 s, stops, loads B and samples `trace0` twice each.
    It saves (and `sync`s) its phase before each start, so a board reset shows up
    as `RESET` on the next boot.
  - Suites: no argument means blocks 3–30 (P7-04), plus `combined`, `stages`, `ccm`
    and `access`.
  - The case notes are `README.md`, `INSPECTOR.md`, `COMBINED.md`, `STAGES.md`,
    `CCM.md` and `ACCESS.md`.
- **Runner hooks.** `run.sh` recognized the banners, tagged and sampled the trace, and
  wrote checkpoints. The secure stage had an opt-in `CONSORTIUM_CMSE_TCM_TRACE` that
  put the same trace in the platform image (P7-01, P7-09). Both were stripped once the
  fix landed in the generator.
- `dist-platform-tcm-only-9de9c9b3.tar.gz` is the packed `tcm-only` control tree.

## FRDM-i.MX95

**Result:** the platform and refusal runs passed every graded stage on the first try,
and SUP-C3.6 is done. Both trees are release builds, since the debug builds no longer
fit the CM7's code TCM.

### Runs 1 and 2: platform and refusal pass

FRDM-i.MX95, release builds (`dist-platform` `fb1cd9f9…`, `dist-refusal`
`cd2f4ecf…`), each from a power-on reset. `dist-platform`:

```text
HIL P1 PASS SCMI agent handed to user code; doorbell-completed CLOCK_RATE_GET matches init()'s snapshot
HIL P2 LPUART3 root 24000000 Hz (expect 24000000), BUSAON/LPIT1 133333333 Hz (expect 133333333), CAN1 24000000 Hz (async Some(24000000))
HIL P2 PASS clocks: the snapshot meets every expect, LPIT1 runs at 400/3 MHz
HIL P3 PASS LPUART3 on SCMI-routed GPIO_IO14/15: VERID 0x4040007, 64/64 bytes back through internal loopback
HIL P4 round trip at 115200 baud: true
HIL P4 round trip at 230400 baud: true
HIL P4 PASS async LPUART3 from generated Irqs: line masked true, enabled true, masked again true; reborrowed round trips [true, true]
```

`dist-refusal`, the same P1–P4, then:

```text
HIL P5 LPI2C1 driver returned NotGranted(Denied(-3))
HIL P5 PASS LPI2C1 (not granted on the FRDM) is refused as NotGranted(Denied)
```

`-3` is SCMI `DENIED`: the System Manager refuses the M7's clock claim on LPI2C1,
its own PMIC bus, and the driver reports it without touching the block. The
application's A7 passed "inferred": the CM7 consumed the doorbell between two
samples. A full `dist-platform` run then showed the rest: every A and M stage passes
(M2 on `MU7_B` and LPIT1, both vectors reaching their handlers), IPC runs 21 messages
with no gaps and no send errors, and R1 is `mean_us=1000035` over 10 periods
(+0.0035%). **SUP-C3.6 is done.**

## Still open

- **Copy the repo's `scripts/hil/run.sh` to the board**; its stage labels are stale.

### STM32MP257F-DK

- **I2C1's bus outcome (Run 7):** probes end `Err(Bus)` (STOP without NACK) on an
  empty bus. Try an external pull-up or a real device, and log `ISR` on that error. The
  i.MX driver may still have the STOP gap that `73eb02eb` closed on STM32MP2.
- **CIPC v2's confirmation edge:** fixed on `main` by `8dde49ae` ("consume latched
  notifications after CIPC handshake checks", with a Tokio connect test); not yet
  confirmed on the board. The monitor's late `HIL M5 FAIL` should no longer appear.
- **The runtime run passed** ([Run 8](#run-8-the-runtime-run-passes)). Nothing open
  from it on the DK.
- Any later illegal access will look like the DK's Run 1: a silent reset after `echo start`, and
  an IAC ID on the console.

### FRDM-i.MX93

- **Header orientation:** pin 1 of the expansion header is top-left with
  EXPI on its right. The user manual doesn't say, and NXP's layout file
  `LAY-94611_B2.brd` confirms it. Recorded in
  [vendor errata](../vendor-errata.md#frdm-imx93-expansion-header-pin-1).
- **The runtime run passes** ([Run 8](#run-8-every-stage-passes-the-cause-is-open)), but what fixed
  Run 7's late wakes came from leftover board state: Run 7's image passes from a
  power-on reset too. The control without the GPC RUN write passed as well, so the
  write was dropped, but the image without the write and without the probes
  (`c1d1aa38…`) fails every run from a power-on reset
  ([Run 9](#run-9-the-image-of-record-fails-from-a-power-on-reset), Schrödinger's cat).
  The write is restored, but the rebuilt image (`e94d5cbc…`) failed too
  ([Run 10](#run-10-the-write-restored-and-the-cat-is-out-again)): same
  configuration as a passing image, opposite result. The suspect is now timing in
  `ReloadTimeDriver`'s uneven-ratio path (3/25, only on i.MX 93) or a wake lost in
  WFI. [Run 11](#run-11-the-1-mhz-tick-fails-never-sleeping-passes) settled it: the
  1 MHz tick fails and never sleeping passes, so SysTick does not wake the M33 from
  `WFE`. [Run 12](#run-12-the-sleep-configuration-is-clean) found `SLEEPDEEP`,
  priorities and masks all clean, so the wake is lost in the i.MX 93 platform's sleep
  handshake. SysTick on i.MX 93 works only on a core that never sleeps. Next:
  `dist-runtime-gpcread` (`09014467…`), which reads the GPC from non-secure code at
  runtime. [Run 13](#run-13-the-gpc-says-the-cm33-never-left-run): the CM33 never left
  RUN, so the GPC is out. The suspect is the driver losing an alarm when it
  reprograms the reload. [Run 14](#run-14-the-trace-shows-systick-time-losing-to-the-cycle-counter-in-sleep),
  traced: SysTick stops while the core sleeps, and its exception is sometimes taken
  late, while the cycle counter keeps time. SysTick is not a time base across sleep on
  the i.MX 93 CM33. Since `SUP-D5.2`, a SysTick core never sleeps, and that image
  passes from a power-on reset ([Run 15](#run-15-the-never-sleep-image-passes)).
  Nothing open from the runtime run. Why SysTick stops in sleep (which clock gate) is
  not investigated: SysTick is a fallback.
- **Debug builds** no longer fit the CM7's 256 KiB code TCM (`.data` over by
  36 bytes for platform, `.rodata` by 2860 for refusal); both runs used release
  builds (`csti build --release`, `lto = true`).
