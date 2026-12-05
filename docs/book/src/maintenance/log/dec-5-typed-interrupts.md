# MP25, i.MX 93 and i.MX 95, December 5, 2026 (Typed Interrupts on Hardware)

This run is step 6 of the [P2.6 + P3.1 plan](../dev/hal/typed-interrupts.md): the
hardware run for typed interrupt bindings and reborrowable `Peri<'d, T>` drivers. Each
board ran its `Consortium.dma.toml` build (`dist-dma`, see
[the HIL procedure](../dev/hil/index.md#i2c-check-p26p31)). That build now carries two
kinds of check. The [Dec 3](dec-3-dma-irq.md) DMA and IRQ checks bind their vectors
through `bind_interrupts!` instead of hand-written `#[interrupt]` functions. A new
`mcu/src/i2c_check.rs` builds an async I2C driver from the `Irqs` struct that
`consortium-cfg` generates, then does a reborrow round trip. The boards were an
FRDM-i.MX93, an FRDM-i.MX95 and an STM32MP257F-DK.

**Result:** MP25 and i.MX 93 passed everything. On i.MX 95 the DMA check passed through
`bind_interrupts!`, but the I2C check faulted because the System Manager does not grant
the M7 LPI2C1. That check moves to stage C. The fault also stopped the firmware before
the IRQSTEER check, so that check still needs a re-run.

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

## Still open

- **The i.MX 95 IRQSTEER check** (`irq_check.rs`, now bound with `bind_interrupts!`) did
  not run, because the firmware ran it after the I2C check. It needs a re-run of the
  rebuilt `dist-dma`.
- **A steered source driving a real driver** is still not covered. The RPMsg System Manager
  configuration grants the M7 no DMA5_3 channel.
