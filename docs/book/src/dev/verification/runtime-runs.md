# SUP-D Runtime Runs (Runbook)

**Date:** 2026-12-20
**Covers:** the board checks for the work that landed after the last engineering log
([Dec 7, SCMI on the FRDM-i.MX95](log/dec-7-imx95-scmi.md)) and that the
[Stage-C Platform Runs](platform-runs.md) and the [SUP-R re-run plan](sup-r-rerun-plan.md)
do not already cover:

- [SUP-D1.8](../support/hal/sup-d1-gpio-edges.md): GPIO edge interrupts, on the DK and
  the FRDM-i.MX93;
- SUP-D2: the interrupt executor on both boards (the STM32MP2 unique ID is left out on
  the DK: its OP-TEE denies the M33 BSEC);
- [SUP-D5](../support/cfg/pipeline.md#systick-sup-d5): the SysTick time driver on both
  boards.

**Not covered:** the FRDM-i.MX95 (see [Gaps](#gaps)). CLN-B, CLN-C and CLN-F1/F2 moved
code without changing what runs on a board; the bring-up and platform runs on current
firmware are their check.

Each of the two boards has a `Consortium.runtime.toml` beside its bring-up manifest: the
bring-up body (IPC and the debug ring) with `time_driver = "systick"`, an
`[executor.fast]` on an interrupt line nothing else raises, and two `[gpio]` pads, an
output (`edge_drive`) and an input taking both edges (`edge_sense`), joined by a jumper.
The generated module hands out `EDGE_SENSE`, `mcu/build.rs` sees it and sets
`cfg(runtime_check)`, and the firmware runs `mcu/src/runtime_check.rs` once after
`init()`, before the IPC stages. It prints graded `HIL D<n> PASS`/`FAIL` lines into the
debug ring. `run.sh` grades them with the usual `HIL A<n>`/`HIL M<n>` stages and the
application's `HIL R1`, which here measures the SysTick rate.

Use `opt-level = 2` in the MCU's `[profile.dev]` even for debug builds when
the image fits. SysTick reload and wake latency depend on compiler optimization.
Record the MCU profile with the hardware log. The DK's December 21 traces used
a 500 µs D2 period, 90% of periods and a 150 µs D4 limit. Keep those verdicts with
the limits they ran under. The current limits (2 ms period, half of the periods, 1 ms
lateness) need a new run on each board.

The STM32MP25 runtime firmware also prints ungraded `HIL DWT` measurements.
At 400 MHz, divide cycles by 400 for µs. The trace records alarm programming,
SysTick entry, task enqueue and task poll. `split` separates queue processing,
rearming, the handler tail and executor dispatch. SPI8 can preempt SysTick,
so `tail_to_poll` can be negative. DWT may pause in sleep. Use the SysTick
entry lag and the graded elapsed time alongside it. After D4, `pair` repeats
5 ms waits with different preceding delays and `DDR` compares arithmetic and
loads. Neither probe contributes to the verdict.

## Procedure

The same as the [platform-run procedure](platform-runs.md#procedure), with a different
manifest and tree. On the build host, in the Linux container (`just linux-full`), from
the board's example directory:

```bash
csti build --linux /root/linux --manifest Consortium.runtime.toml --dist dist-runtime
```

Then:

1. **Restore the committed generated files.** The build rewrites
   `mcu/src/consortium.gen.rs`, `app/src/consortium.gen.rs` and `mcu/memory.x`;
   `git checkout` them before committing anything.
2. **Fit the jumper** (below), with the board powered off.
3. **Copy `dist-runtime/` to the board, `sync`, and compare `md5sum` of
   `firmware/<core>.elf`** with the build's.
4. **Run it** as root, from a power-on reset: `sh run.sh <board> dist-runtime`.
   `run.sh` sees `HIL D1` in the firmware ELF and runs for 25 s, as R1 needs.
5. **Keep the log** (`/tmp/hil-<board>-<timestamp>.log`) for the dated log entry. Copy
   the stage table and every `HIL D` line into it, including the measurements the
   verdict lines do not show (`max_latency_us`, the alarm table, the core clock).

## The stages

| Stage | Passes when                                                                                                                                                                                                                                                                                                                                                                                               |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1    | The input follows the output both ways (else `FAIL` naming the jumper). 100 toggles each complete an armed `wait_for_any_edge` within 1 ms, alternating rising and falling. An armed wait with no edge times out (20 ms). After a wait is dropped by its timeout, an edge with nothing armed does not complete the next wait, and the edge after it does. `wait_for_low` on a low input completes at once |
| D2    | The fast executor sleeps 2 ms per period while thread mode spins for 100 ms. It completes at least half of 50 periods and at most one extra (25–51 inclusive).                                                                                                                                                                                                                                            |
| D3    | Left out on the DK: its OP-TEE denies the M33 BSEC, and `uid::uid()`'s read made OP-TEE reset the board (IAC ID 177). `run.sh` grades D3 only for a firmware that logs it                                                                                                                                                                                                                                 |
| D4    | 200 ms of Embassy time, spun on so the core stays awake, equals the DWT cycle count within 0.5%. Six `Timer::after_micros` alarms, from 60 µs to past a full SysTick lap, wake no earlier than asked and at most 1 ms late                                                                                                                                                                                |
| R1    | The firmware's 1 s send period, timed with SysTick, is 1 s ± 2% on Linux's clock                                                                                                                                                                                                                                                                                                                          |

What each stage tells apart:

- **D1** is the SUP-D1 pattern on silicon: the handler records the edge and the wait
  completes only on a record made after it armed. The cancel step fails if a dropped
  wait leaves its slot armed (the unarmed edge would complete the next wait) or if
  re-arming loses an edge. On i.MX 93 it also shows that `ISFR[1]` flags the pin whose
  `IRQS` is set, and that the secure stage's `ICNS.NSE1` lets the non-secure CM33 take
  it, both open facts in the plan.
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

## STM32MP257F-DK

The M33 counts on its SysTick (TIM2 stays free). The executor is on `SPI8` (vector 156),
which nothing in the manifest raises. The pads are PF13 (`edge_drive`) and PF14
(`edge_sense`, pulled down, both edges on `EXTI1_14`): the SUP-C1.8 USART6 pads, which
Linux's DK device tree leaves alone. **Jumper pins 8 and 10** of the 40-pin expansion
header (PF13 to PF14), as for the SUP-C1.8 UART loopback. The RIF snippet staged in
`dist-runtime/platform/` gives the M33 both pads and EXTI1 line 14; apply it to the
boot firmware as for the platform run.

## FRDM-i.MX93

The CM33 counts on its SysTick (LPIT1 stays free). The executor is on `LPSPI8`
(vector 194). The pads are GPIO_IO05 (`edge_drive`) and GPIO_IO06 (`edge_sense`, pulled
down, both edges on `GPIO2_1`): the SUP-C2.9 GPIO pads, which Linux's FRDM device tree
leaves alone. **Jumper GPIO_IO05 to GPIO_IO06** on the expansion header. Pin 1 is top-left with EXPI on the header's right; the manual
doesn't say ([vendor errata](vendor-errata.md#frdm-imx93-expansion-header-pin-1)). The secure
stage claims both pads, and its pad claim sets `ICNS.NSE1` (stage ABI 2). There is no
D3 on i.MX 9: the unique ID comes from the EdgeLock Enclave (`SUP-D2.1`).

## Gaps

- **FRDM-i.MX95.** SysTick now backs the M7 (`SUP-D5.1`), but the run is not written
  yet: the M7's GPIO grants under `mx95frdmrpmsg.cfg` have not been checked against a
  pair of free pads. Its D1.8 facts (the reset value of `ICNS`, whether the M7 reaches
  `ICR`/`ISFR[1]` as reset leaves them) stay open.
- **`ICR.LK` against a Linux probe.** Linux probes the GPIO port at boot, before
  remoteproc loads the firmware, so these runs never show that `LK` keeps an armed pin
  through a probe. Checking it means rebinding `gpio-vf610` while a pin is armed, which
  needs the check to run past the IPC stages.
- **SysTick under WFI.** SysTick stops while the core sleeps if its clock is gated in
  sleep. D4's alarms and R1 both sleep between wakes, so a stopped SysTick shows as late
  alarms and a long R1 period; neither run tells which clock stopped. On the
  FRDM-i.MX93 the 1 s period took 3.4–6 s and D4 alarms woke up to 42 ms late
  (2026-12-21). The result depends on the build: images with the same configuration
  passed and failed from a power-on reset, so the cause is open. The suspects are the
  driver's uneven 3/25 ratio and a wake lost in sleep. Both are cleared: a 1 MHz tick
  fails, and the GPC shows the CM33 never leaving RUN
  ([Run 13](log/dec-21-platform-runs.md#run-13-the-gpc-says-the-cm33-never-left-run)).
  The suspect is the driver's reload reprogramming.
  Run 14's DWT trace settled it: SysTick stops, or wakes late, while the CM33 sleeps.
  Since `SUP-D5.2`, a SysTick core never sleeps on any family, so D4 and R1 exercise
  SysTick awake. **Power-cycle before every runtime run.**

## After a run

When every stage passes on a board, mark `SUP-D1.8` `Done (YYYY-MM-DD)` in the
[Support roadmap](../roadmap/support.md) and the SUP-D1 plan if both boards have passed,
describe the run in the [Support changelog](../changelog/support.md) under that date,
add one line to the [project changelog](../changelog/index.md), and write the dated log
entry under [Engineering Logs](log/index.md) with the stage table and the `HIL D` lines.
A failing stage goes into the log with its trace, and the item stays open.
