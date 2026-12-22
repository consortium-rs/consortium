# MP25, i.MX 93 and i.MX 95, December 5, 2026 (Typed Interrupts on Hardware)

This run is step 6 of the [P2.6 + P3.1 plan](../../support/hal/sup-a4-typed-interrupts.md): the
hardware run for typed interrupt bindings and reborrowable `Peri<'d, T>` drivers. Each
board ran its `Consortium.dma.toml` build (`dist-dma`, see
[the HIL procedure](../index.md#i2c-check-sup-a4)). That build now carries two
kinds of check. The [Dec 3](dec-3-dma-irq.md) DMA and IRQ checks bind their vectors
through `bind_interrupts!` instead of hand-written `#[interrupt]` functions. A new
`mcu/src/i2c_check.rs` builds an async I2C driver from the `Irqs` struct that
`consortium-cfg` generates, then does a reborrow round trip. The boards were an
FRDM-i.MX93, an FRDM-i.MX95 and an STM32MP257F-DK.

**Result:** MP25 and i.MX 93 passed everything. On i.MX 95 the DMA check passed through
`bind_interrupts!`, but the I2C check faulted because the System Manager does not grant
the M7 LPI2C1. That check moves to stage C. A re-run without it passed the IRQSTEER
check through `bind_interrupts!`. The MP25 logs also showed that its Embassy time base
runs about three times fast, which also moves to stage C (clocks).

## The I2C check

Each board uses an I2C instance that Linux's device tree leaves alone: I2C1 on MP25,
LPI2C2 on i.MX 93 and LPI2C1 on i.MX 95. The pads are not muxed and nothing is wired, so
a write to address `0x3F` can only end in an error, which the driver sees only through its
interrupt. The check passes if:

1. the line is masked before the driver exists, and `I2c::new(p.X, Irqs, …)` enables it;
2. the probe gives a result within 50 ms;
3. dropping the driver masks the line again;
4. the same singleton, reborrowed, builds a second driver, `set_config` moves it to
   400 kHz, its probe gives a result, and dropping it masks the line.

## STM32MP25: I2C1

```text
HWCHK-DMA typed PASS request=96 HPDMA3_Channel0 elapsed_us=10547 expected_us=8000 CCR1=8000
HWCHK-IRQ dma PASS HPDMA3_Channel0 line=65 hits=1
HWCHK-DMA control PASS request=97 HPDMA3_Channel1 timed out
HWCHK-I2C probe I2C1 RCC_I2C1CFGR=0x6
HWCHK-I2C probe I2C1 ok
HWCHK-I2C first resolved Err(Nack) elapsed_us=2609 line_enabled=true
HWCHK-I2C first PASS masked_before=true masked_after=true
HWCHK-I2C second resolved Err(Nack) elapsed_us=2607 line_enabled=true
HWCHK-I2C reborrow PASS set_config=400kHz masked_after=true
HWCHK-I2C done pass=true
```

The DMA vector, now bound with `bind_interrupts!`, still runs exactly once. RIF lets the
M33 reach I2C1 once the check enables its RCC kernel clock. Both probes took 2.6 ms, the
same at 100 and 400 kHz, so the time is not set by the bus rate. One address byte takes
about 0.1 ms at 100 kHz. The manifest's 64 MHz kernel clock is still an unverified guess at
flexgen channel 12. Stage C's P2.3 (live `frequency()` from flexgen) is where to find out.
These durations are also in the MP25's fast time base;
[see below](#stm32mp25-the-time-base-runs-about-3-fast).

## i.MX 93: LPI2C2

```text
HWCHK-DMA typed PASS chie=false request=23 DMA3_CH23 elapsed_us=8194 expected_us=8000 C0V=8000
HWCHK-IRQ dma PASS DMA3_CH23 line=118 hits=1
HWCHK-DMA control PASS request=24 DMA3_CH24 timed out
HWCHK-I2C probe LPI2C2 root=0x01000000->0x00000000
HWCHK-I2C probe LPI2C2 ok
HWCHK-I2C first resolved Err(Nack) elapsed_us=118 line_enabled=true
HWCHK-I2C first PASS masked_before=true masked_after=true
HWCHK-I2C second resolved Err(Nack) elapsed_us=35 line_enabled=true
HWCHK-I2C reborrow PASS set_config=400kHz masked_after=true
HWCHK-I2C done pass=true
```

LPI2C2's clock root read `0x01000000`: `OFF` set. Linux had switched off the root of a
peripheral no kernel driver claims, as it closes the LPCG gates, so the check sets the root
to the 24 MHz oscillator first. The secure stage adds a TRDC grant for LPI2C2. The probe
times follow the bus rate: 118 µs at 100 kHz and 35 µs at 400 kHz, about a START, an
address byte and a STOP at each rate. That also shows `set_config` reprogrammed the timing.

## i.MX 95: LPI2C1 is not the M7's

```text
HWCHK-DMA probe LPUART3 VERID=0x4040007
HWCHK-DMA control PASS EDMA5_2_CH2 mux=17 TDMAE=false STAT=0xc00000
HWCHK-IRQ dma PASS EDMA5_2_CH2 line=129 hits=1
HWCHK-DMA loopback PASS EDMA5_2_CH2 mux=17 TDMAE=true done=true rx=34/34 mismatches=0 elapsed_us=3039 STAT=0x40d00000
HWCHK-I2C probe LPI2C1
hardfault: pc=0x00007040 lr=0x0000cc8d xpsr=0x01000000
hardfault: r0=0x00000001 r1=0x00000003 r2=0x44340010 r3=0x00000000 r12=0x00000002
hardfault: cfsr=0x00000400 hfsr=0x40000000 mmfar=0x00000000 bfar=0x00000000
```

The DMA loopback passed, with the channel pair's vector bound through `bind_interrupts!`.
The fault came on the first LPI2C1 register access after the `probe` line. `r2` holds
`0x44340010`, LPI2C1's `MCR`. `CFSR` `0x400` is an imprecise BusFault, escalated to a
HardFault (`HFSR.FORCED`). The bus refused the write, so NXP's FRDM RPMsg System Manager
configuration (`mx95frdmrpmsg.cfg`) does not grant the M7 LPI2C1. The default
`Consortium.toml` also gives the M7 LPI2C1; its firmware builds no driver on it, but one
that did would fault the same way on this board.

The I2C check is taken out of the i.MX 95 build and moves to stage C. There, step 11
emits the System Manager configuration (P6.4) and runs the first SCMI hardware check, so
the M7 can be given an I2C bus with its clock. `mcu/src/i2c_check.rs` for i.MX 93 is the
template: only the instance changes, and the root setup becomes an SCMI clock call.

## i.MX 95 re-run: IRQSTEER through `bind_interrupts!`

The first run's fault came before `irq_check.rs`, which now binds its ten output vectors
with `bind_interrupts!` and a typed `Output<N>` handler. The re-run used `dist-dma`
rebuilt without the I2C check:

```text
HWCHK-IRQ dma PASS EDMA5_2_CH2 line=129 hits=1
HWCHK-DMA loopback PASS EDMA5_2_CH2 mux=17 TDMAE=true done=true rx=34/34 mismatches=0 elapsed_us=3034 STAT=0x41c00000
HWCHK-IRQ probe IRQSTEER ok pending0=0
HWCHK-IRQ steer PASS out=0 line=224 forced=3 hits=1 vector=0 seen=0x0000000000000008
…
HWCHK-IRQ steer PASS out=9 line=233 forced=636 hits=1 vector=9 seen=0x1000000000000000
HWCHK-IRQ steer done 20/20
HWCHK-IRQ msgintr PASS source=246 input=12 out=0 hits=1 vector=0 seen=0x0000000000001000 MSIR0=0x1 left=0x0
HWCHK-IRQ scan MSGINTR1 MSI0 rose input=12 out=0 source=246
HWCHK-IRQ scan MSGINTR2 MSI0 rose input=13 out=0 source=247
HWCHK-IRQ ring seq=1 asserted input=10 out=0
```

Every output's vector ran once for its forced input, and the numbering matches
[Dec 3](dec-3-dma-irq.md#mu7_a-and-the-rule): MSGINTR1 on input 12, MSGINTR2 on 13, MU7_A
on 10, so input = source − 234. The bound vectors behave as the hand-written ones did.

## STM32MP25: the time base runs about 3× fast

On i.MX 9x the sensor frames arrive once a second. On MP25 the same loop,
`Timer::after_secs(1)` between sends, logged them about 0.33 s apart on Linux's clock:

```text
06:07:31.691871Z sensor seq=1 temp_mdc=20500
06:07:32.045738Z sensor seq=2 temp_mdc=21000
06:07:32.347749Z sensor seq=3 temp_mdc=21500
06:07:32.700231Z sensor seq=4 temp_mdc=22000
06:07:33.002076Z sensor seq=5 temp_mdc=22500
06:07:33.354915Z sensor seq=6 temp_mdc=23000
06:07:33.662251Z sensor seq=7 temp_mdc=23500
```

Six intervals of 0.30–0.35 s average 0.33 s, so Embassy time runs about 3× fast.
`timer_driver::bringup` programs TIM2's prescaler for a 64 MHz kernel clock, a fixed
assumption the boot handoff is supposed to honour. The real clock is about three times
that. A timer clock near 200 MHz would fit, but nothing has measured it.

The [Dec 3](dec-3-dma-irq.md) TIM3 check could not see this. It assumes the same 64 MHz
and measures with the same fast clock, so 8 PWM periods still read as about 8 ms. Every
MP25 duration in these logs is in fast time: the I2C probes' 2.6 ms is about 0.85 ms of
real time. The I2C1 kernel clock guess may be wrong in the same way.

This moves to stage C with the STM32MP2 clock work: P2.3 reads the live rate from
flexgen, and the time driver should take its TIM2 rate from there instead of a constant.

## Still open

Updated 2026-12-22:

- **A steered source driving a real driver** is still not covered (`SUP-C3.8`). The RPMsg System Manager
  configuration grants the M7 no DMA5_3 channel.
- ~~**i.MX 95 I2C** and the **MP25 time base**: stage C, as above.~~ Both closed in the
  [Dec 21 runs](dec-21-platform-runs.md): the driver reports LPI2C1 as `NotGranted`, since
  the System Manager grants the M7 no LPI2C, and MP25's 1 s period is 1.006 s.
