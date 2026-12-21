# Stage-C Platform Runs (Runbook)

**Date:** 2026-12-15
**Covers:** the board runs that close SUP-C on each family:
[SUP-C1.8](../support/hal/sup-c1-stm32mp2.md#sup-c18-the-board-run) (STM32MP257F-DK),
[SUP-C2.9](../support/hal/sup-c2-imx93.md#sup-c29-the-board-run) (FRDM-i.MX93) and
[SUP-C3.6](../support/hal/sup-c3-imx95.md#sup-c36-the-board-run) (FRDM-i.MX95).
**Not covered:** SUP-C1.9 (STM32MP235 on the DK, see [Gaps](#gaps)), SUP-C1.10 and
SUP-C3.7 (no board).

Each board has a `Consortium.platform.toml` beside its bring-up manifest: the bring-up
body (IPC, the debug ring, the time driver) plus resources the controller core owns.
The generated module hands those out, `mcu/build.rs` sees them and sets
`cfg(platform_check)`, and the firmware runs `mcu/src/platform_check.rs` once after
`init()`, before the IPC stages. It prints graded `HIL P<n> PASS`/`FAIL` lines into the
debug ring, so `run.sh` grades them with the usual `HIL A<n>`/`HIL M<n>` stages. The
application adds one measurement, `HIL R1`: the firmware's 1 s send period on Linux's
clock, which `run.sh` grades at 1 s ± 2%.

All three boards passed on 2026-12-21 ([log](log/dec-21-platform-runs.md)), the
FRDM-i.MX93 including the P7 restart; build the i.MX 95 trees with
`csti build --release`, since the debug builds no longer fit the CM7's code TCM. Every firmware type-checks with `csti check`,
and the i.MX 93 one also links (its CMSE probe names a secure-stage symbol).

## Procedure

The same as the [bring-up procedure](index.md#procedure), with a different manifest
and tree. On the build host, in the Linux container (`just linux-full`), from the
board's example directory:

```bash
csti build --linux /root/linux --manifest Consortium.platform.toml --dist dist-platform
```

Then:

1. **Restore the committed generated files.** The build rewrites
   `mcu/src/consortium.gen.rs`, `app/src/consortium.gen.rs` and `mcu/memory.x`;
   `git checkout` them before committing anything.
2. **Copy `dist-platform/` to the board, `sync`, and compare `md5sum` of
   `firmware/<core>.elf`** with the build's. An unsynced copy reverts on power-off.
3. **Run it** as root: `sh run.sh <board> dist-platform`. `run.sh` sees `HIL P1` in the
   firmware ELF and runs for 25 s (R1 needs ten send periods after the handshake).
4. **Keep the log** (`/tmp/hil-<board>-<timestamp>.log`) for the dated log entry each
   item closes with. Copy the stage table and every `HIL P` line into it.

Run from a power-on reset: earlier runs leave state behind
([Re-runs Without a Cold Reset](rerun-state.md)). The one exception is the i.MX 93
restart stage below, which is what it tests.

## STM32MP257F-DK (SUP-C1.8)

Resources, chosen from what the DK's reference configuration gives the M33
(`CortexM33NS` in `references/stm32mp257f-dk/stm32mp257f-dk.ioc`): USART6 on PF13/PF14
(pins 8 and 10 of the 40-pin expansion header; Linux's DK device tree leaves `usart6`
disabled), I2C1 on PG13/PI1 (the carried SUP-A4 check), the orange LED (LED3, PH6, active low) and
the USER2 button (PC11, pulled up on the board).

| Stage | Passes when                                                                                                                                                       |
| ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1    | TIM2, USART6 and I2C1 have a static CID2 (or disabled) RIFSC filter, and LPTIM1 (secure, CID1 on the board's OP-TEE) is refused by `claim::check` as `NotGranted` |
| P2    | HSE reads 40 MHz live, and the USART6, I2C1 and TIM2 snapshot rates equal the live tree; TIM2's measured rate is logged                                           |
| P3    | 200 ms of Embassy time, spun on so the core stays awake, takes 200 ms ± 2% in core cycles                                                                         |
| P4    | PF13/PF14 read back alternate function 3, 64 bytes leave USART6 and `TC` sets; with a jumper across header pins 8 and 10 all 64 also come back                    |
| P5    | LED3 driven active reads `ODR` bit 6 low (and the LED stays lit), inactive reads it high; USER2 reads high while not pressed                                      |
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

## FRDM-i.MX93 (SUP-C2.9)

Resources Linux's FRDM device tree leaves alone: LPUART2 (disabled there) on
UART2_TXD/RXD, LPI2C2 (the carried SUP-A4 check, pads unmuxed), GPIO_IO05 as a releasable
output and GPIO_IO06 as a pulled-up input (no pinctrl group uses either pad; both are on
the expansion header). The secure stage's generated grant table gives each to the
CM33. Pin 1 of that header is top-left with EXPI on its right, which the
manual doesn't say ([vendor errata](vendor-errata.md#frdm-imx93-expansion-header-pin-1)).

| Stage | Passes when                                                                                                                                                                                            |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| P1    | `CPUID` reads non-zero and its `SCB_NS` alias zero (the core is non-secure), and `__pmi_cmse_version()` answers ABI 2 (1 before SUP-D1.6); the table hash is logged                                    |
| P2    | LPUART2 and LPI2C2 read back `VERID` under a claim; LPI2C1 bus-faults; `I2c::new_blocking_raw` on LPI2C1 is `NotGranted`; a change to LPUART2's CCM root divider does not take; an IOMUXC write faults |
| P3    | `r1`–`r3` and `r12` are zero after a CMSE entry returns; with no claim held LPUART2's `VERID` bus-faults, and reads again under a new claim; `set_rate` is `Unsupported`                               |
| P4    | LPIT1 reads 400/3 MHz, and LPUART2's snapshot rate equals what the CMSE provider reads live                                                                                                            |
| P5    | the UART2 pads read back mux mode 0 (or IOMUXC is not readable, logged), and 64 bytes round-trip through LPUART2's internal loopback                                                                   |
| P6    | GPIO_IO05 follows high and low in `PDOR`. GPIO_IO06 reads high while driven high and after release                                                                                                     |
| P7    | with `RESTART=1`: after a `remoteproc` stop/start without a reset, P1–P6 all pass again                                                                                                                |
| R1    | the sensor period is 1 s ± 2% on Linux's clock                                                                                                                                                         |

P6 accepts either wiring. With the runtime jumper fitted, expect GPIO_IO06
to read `true/false/true` as GPIO_IO05 drives high, drives low and then switches
to input. Without it, expect `true/true/true`. The middle sample reports whether
the input followed the low drive. Only the released sample tests the pull-up.
A high middle sample with a jumper fitted calls for a wiring check even if P6 passes.

Run P7 as `RESTART=1 sh run.sh imx93 dist-platform`. With remoteproc offline,
the script clears the 256-byte CIPC descriptor and 16-byte CDBG header before
both starts. P7 requires fresh P1–P6 passes in
`/tmp/hil-imx93-<timestamp>-restart.log`. It prints the kernel messages from
stop through start and saves them beside the log as `*-restart-dmesg.log`.
IPC is graded on the first run only.

If P1 is missing, inspect A4 and the debug header. Step 0 (`0x5ec00000`)
means the stage reclaimed OCRAM and started the full revoke. Step 1 means it
also finished initializing secure state, before reading the non-secure TCM
vectors ([Dec 2 failure](log/dec-2-imx93-trustzone.md)). A fault marker
`0x5ec0f0nn` retains the last step. A zero word leaves both a failed start and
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

## FRDM-i.MX95 (SUP-C3.6)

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
csti build --linux /root/linux --manifest Consortium.refusal.toml --dist dist-refusal
```

`sh run.sh imx95 dist-refusal` grades P1–P4 again plus **P5**: LPI2C1, which the FRDM's
System Manager keeps for itself, is refused at its clock claim as
`NotGranted(Denied(_))` rather than faulting.

The roadmap names SUP-C3.6 "with SUP-A4's I2C check". On this board that check needs an
LPI2C the System Manager grants the M7, and `mx95frdmrpmsg` grants none; P5 is the part
of it that can run here.

## Gaps

- **SUP-C1.9 (STM32MP235).** The same firmware cannot simply be rebuilt for the MP235
  image: the MCU crate selects the HAL's `stm32mp25x` feature in its `Cargo.toml`, and a
  `stm32mp235…` manifest needs `stm32mp23x`. Writing that run needs a way for the
  example to select the chip feature first.

## After a run

Mark the item `Done (YYYY-MM-DD)` in the [Support roadmap](../roadmap/support.md) and its
plan only when every stage passes, describe the run in the
[Support changelog](../changelog/support.md) under that date, add one line to the
[project changelog](../changelog/index.md), and write the dated log entry with the stage
table.
