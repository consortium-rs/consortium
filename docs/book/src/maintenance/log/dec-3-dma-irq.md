# MP25, i.MX 93 and i.MX 95, December 3, 2026 (DMA and IRQ on Hardware)

The first runs close roadmap item P2.5 ([HAL gap roadmap](../dev/hal/embassy-gap.md)).
A later run the same day checks the interrupt lines and the IRQSTEER driver of P2.7 on
the FRDM-i.MX95; see [i.MX 95: Interrupt Lines and IRQSTEER](#imx-95-interrupt-lines-and-irqsteer-p27).
The request numbers that P2.5 generates from `database/signal` had only been checked
against vendor headers and host tests. Each board ran its `Consortium.dma.toml` build
(`dist-dma`, see [the HIL procedure](../dev/hil/index.md#dma-check-sup-a1)). It is the
bring-up firmware plus one `[peripheral.*]` entry and `mcu/src/dma_check.rs`, which runs
once after `init()` and logs `HWCHK-DMA` lines into the debug ring. The boards were an
FRDM-i.MX93, an FRDM-i.MX95 and an STM32MP257F-DK.

Each check streams a buffer into a peripheral one element per DMA request, so the
transfer only completes if the request reaches the channel, and the time it takes shows
it is paced by the request rather than by software. A control transfer, set up the same
way but on a request nothing raises, must time out. The source buffers live at the
tail of the `sensor` IPC window, since the DMA engines cannot read the cores' TCM.

## i.MX 93: TPM1 on eDMA3

Here `timer::Dma<TPM1, Ch0>` is implemented only for `DMA3_CH23`, because request
_n_ on eDMA3 reaches only channel _n_.

```text
HWCHK-DMA start TPM1 max_duty=33333 C0SC=0x28 scratch=0x20483f00
HWCHK-DMA typed PASS chie=false request=23 DMA3_CH23 elapsed_us=8199 expected_us=8000 C0V=8000
HWCHK-DMA control PASS request=24 DMA3_CH24 timed out
```

The first run took 1.45 ms instead of 8 ms, with the right final value. TPM1 runs from
the 133.33 MHz (400/3) bus clock, not 24 MHz, like LPIT1 in the
[Nov 7 log](nov-7-imx95.md), so each assumed 1 kHz period was 180 µs. The check now
assumes 400/3 MHz. `CnSC.DMA` alone raises the request: the driver does not need to set
`CHIE`.

## STM32MP25: TIM3 on HPDMA3

```text
HWCHK-DMA TIM3 RCC_TIM3CFGR=0x6 CR1=0x81 PSC=0 ARR=63999 CNT=13022->37820
HWCHK-DMA typed PASS request=96 HPDMA3_Channel0 elapsed_us=9522 expected_us=8000 CCR1=8000
HWCHK-DMA live channel=0x404200d0 DIER=0x200 CCR1=8000 CCR=0x3f01 CSR=0x0 CTR2=0x461 CBR1=0x10
HWCHK-DMA HPDMA3 SECCFGR=0x0 PRIVCFGR=0xffff CCIDCFGR=0x21 CSEMCR=0x0
HWCHK-DMA control PASS request=97 HPDMA3_Channel1 timed out
```

The first run timed out with `CCR1=0`, and no fault. The generated PAC was wrong. CMSIS
gives HPDMA channel register offsets relative to the controller (`CxLBAR` at 0x50).
Each channel instance, however, is based at its own `CxLBAR` (controller + 0x50 +
0x80·_x_). Every channel register access therefore landed 0x50 too far. The HAL's host
tests had encoded the same offsets, so they passed. IR patch
`scripts/pac/patches/ir/0003-stm32mp2-dma-channel-offsets.diff` rebases the offsets on
`CxLBAR`, and the tests now use them.

The `live` line is the control channel, still armed. It has request 97 (`CTR2`), and all
16 bytes are still pending (`CBR1`). The RIF settings are permissive enough for this
check: the M33 reaches TIM3 and HPDMA3 channels 0/1 (`CCIDCFGR=0x21`: static CID 2, the
M33). Reaching the check also means the new cut 1 refusal in `init()` passed on this cut
2 board.

## i.MX 95: LPUART3 on eDMA2

The TPM1 check faulted. It hit an imprecise BusFault on the first write to channel 26's
register page (`r0=0x441B0000`), while TPM1's `VERID` read fine. NXP's
`mx95frdmrpmsg.cfg` gives the M7 `EDMA1_MP` and only `EDMA1_CH6`, the PDM request. It
also gives it `EDMA2_MP` access, `EDMA2_CH2_3`, `LPTPM1` and `LPUART3`. Channels 26/27
of eDMA1 (the HAL's eDMA3 at `0x4400_0000`) belong to Linux.

The check therefore moved to LPUART3 TX on `EDMA5_2_CH2`, which is eDMA2 at
`0x4200_0000`. eDMA2 routes any request through a per-channel mux, so this exercises the
other half of the generated impls. The request comes from
`<EDMA5_2_CH2 as uart::TxDma<LPUART3>>::REQUEST`. The UART runs in internal loopback,
and the firmware polls for completion. (This run assumed `EDMA5_2` channels had no M7
interrupt line until IRQSTEER. That was wrong: they have direct lines, 128–159, which the
old generator failed to look up. The [P2.7 run](#imx-95-interrupt-lines-and-irqsteer-p27)
takes channel 2's completion on line 129.)

```text
HWCHK-DMA probe LPUART3 VERID=0x4040007
HWCHK-DMA control PASS EDMA5_2_CH2 mux=17 TDMAE=false STAT=0xc00000
HWCHK-DMA loopback PASS EDMA5_2_CH2 mux=17 TDMAE=true done=true rx=34/34 mismatches=0 elapsed_us=3030
```

34 bytes at 115200 baud take 2.95 ms, so 3.03 ms is paced by the UART. Without `TDMAE`
the armed channel moves nothing.

## DMA Result

The generated request numbers match the silicon on all three families. Both kinds of
routing behave as the generated impls assume: fixed on i.MX eDMA3, and mux-routed on
i.MX eDMA2 and STM32MP2 HPDMA.

The run also found two bugs. The STM32MP2 PAC's DMA channel offsets were wrong, and are
now fixed. The STM32MP2 HAL's DMA tests could not catch that error, because they
encoded the same offsets.

## i.MX 95: Interrupt Lines and IRQSTEER (P2.7)

P2.7 replaced each driver's single `Instance::IRQ` with a `Lines` struct: one field per
interrupt signal, each a `consortium_hal::line::Line`, either `Nvic(n)` or
`Steered { input, output, line }`. It also added the `irqsteer` module to
`consortium-hal-imx9`. The `dist-dma` build gained `mcu/src/irq_check.rs`, which runs
after the DMA check and logs `HWCHK-IRQ` lines (see
[the HIL procedure](../dev/hil/index.md#irq-check-sup-a3)). The board ran NXP's
`mx95frdmrpmsg.cfg` System Manager configuration, as before. The run had four parts:

1. **dma.** The LPUART3 loopback above also enables `EDMA5_2_CH2`'s completion line,
   taken from the generated `LINES.ch`, and counts entries into its vector
   `DMA5_2_2_3`.
2. **probe.** It logs a line before the first access to IRQSTEER and to MSGINTR1, so a
   block the System Manager denies the M7 shows up as a hardfault right after its probe.
3. **steer.** For each of the 10 outputs, it forces inputs 3 and 60 of that output's
   group through the `CHn_SET` words, one input in each status word. A step passes if
   only that output's vector ran, once, and `irqsteer::pending` reported only the forced
   input. Each handler masks what it saw, stops the forcing, and disables its own NVIC
   line, so a wrong guess about the layout costs one entry, not an interrupt storm.
4. **msgintr.** It writes `MSI[0].MSIIR` of MSGINTR1 (source 246, input 6 on output 0
   by the generator's `source - 240` numbering) and expects output 0 to fire with
   input 6 pending.

```text
HWCHK-IRQ dma PASS EDMA5_2_CH2 line=129 hits=1
HWCHK-DMA loopback PASS EDMA5_2_CH2 mux=17 TDMAE=true done=true rx=34/34 mismatches=0 elapsed_us=2986 STAT=0x41c00000
HWCHK-IRQ probe IRQSTEER ok pending0=0
HWCHK-IRQ steer PASS out=0 line=224 forced=3 hits=1 vector=0 seen=0x0000000000000008
HWCHK-IRQ steer PASS out=0 line=224 forced=60 hits=1 vector=0 seen=0x1000000000000000
HWCHK-IRQ steer PASS out=1 line=225 forced=67 hits=1 vector=1 seen=0x0000000000000008
...
HWCHK-IRQ steer PASS out=9 line=233 forced=636 hits=1 vector=9 seen=0x1000000000000000
HWCHK-IRQ steer done 20/20
HWCHK-IRQ probe MSGINTR1 ok MSIR0=0x0
HWCHK-IRQ msgintr FAIL source=246 input=6 out=0 hits=0 vector=255 seen=0x0000000000000000 MSIR0=0x0 left=0x1
```

What this shows:

- **The generated direct line is right.** Line 129 fired exactly once for the transfer,
  and the loopback still passed (34/34 bytes in 2.99 ms, paced by the UART).
- **The System Manager grants the M7 IRQSTEER and MSGINTR1** under
  `mx95frdmrpmsg.cfg`. Neither probe faulted, and the MSGINTR1 write landed
  (`left=0x1`).
- **The register model is right on every output.** All 20 steps passed: each forced
  input reached the vector of its own output (lines 224–233), and nothing else. The
  mask, `SET` and status words are indexed from the top, as in Linux's
  `irq-imx-irqsteer.c`, output _m_ serves inputs `64m..64m+63`, and `MINTDIS` bit _m_
  gates output _m_.
- **The source numbering is not confirmed.** MSGINTR1 held its message (`MSIR0` bit 0
  still set afterwards), but input 6 never asserted, so output 0 never fired. Forcing
  exercises IRQSTEER alone, so nothing here yet ties a source to an input. Either
  MSGINTR1 is not input 6 on the M7's IRQSTEER (the `source - 240` rule is wrong for
  it, or for all sources), or MSGINTR1 needs an enable the check does not set. The
  scan below tells them apart.

The app's `HIL A*` lines interleave with these because both cores' output is stamped
when the AP drains the ring; the IPC bring-up then ran as usual.

### Where MSGINTR Lands

A second i.MX 95 run added a `scan` step (see
[the HIL procedure](../dev/hil/index.md#irq-check-sup-a3)). It switches off the ten output
lines, unmasks all 640 inputs, then writes each MSI channel of MSGINTR1 and MSGINTR2 and
logs every input whose status went from 0 to 1. Steps 1–3 repeated the first run's
results.

```text
HWCHK-IRQ scan start asserted=0 CHANCTRL=0x0 MSTRSTAT=0x0
HWCHK-IRQ scan MSGINTR1 MSI0 rose input=12 out=0 source=252
HWCHK-IRQ scan MSGINTR1 MSI0 done rose=1 MSIR=0x1 MSTRSTAT=0x0
HWCHK-IRQ scan MSGINTR1 MSI1 rose input=12 out=0 source=252
HWCHK-IRQ scan MSGINTR1 MSI2 rose input=12 out=0 source=252
HWCHK-IRQ probe MSGINTR2 ok
HWCHK-IRQ scan MSGINTR2 MSI0 rose input=13 out=0 source=253
HWCHK-IRQ scan MSGINTR2 MSI1 rose input=13 out=0 source=253
HWCHK-IRQ scan MSGINTR2 MSI2 rose input=13 out=0 source=253
HWCHK-IRQ scan end
```

(`source=` is the check's own `input + 240`, not the chip dump's number.)

- **MSGINTR needs no enable.** Every MSI channel of each block raises the block's one
  line, with nothing set beyond the write.
- **The chip dump's numbers are off by six for these two.** MSGINTR1 is source 246 in
  MCUX's `IRQn` enum, and so in the chip dump, but it asserts **input 12**. MSGINTR2 is
  247 and asserts **input 13**. The generator's `source - 240` puts them on inputs 6 and
  7, so the step-3 failure was the numbering, not the hardware.
- **Two adjacent points do not give the rule.** `source - 234` fits both, but so does any
  mapping that just moves these two. Sources 240–245 are the MU sides (MU4_A/B, MU5_B,
  MU6_B, MU7_A, MU8_A), and MU7_A is the side the CM7 rings for the IPC doorbell, so it
  was measured next ([below](#mu7_a-and-the-rule)).
- **The M7's block needs no channel enable.** Offset 0, Linux's `CHANCTRL`, reads 0, yet
  forced inputs reached their vectors in step 2 and real sources set their status bits
  here. The check never had to set it.
- The firmware MSGINTR2 probe did not fault, so `mx95frdmrpmsg.cfg` grants the M7 that
  block as well.

### MU7_A and the Rule

A third i.MX 95 run left every input unmasked after the scan. Right after each of the
first five sensor sends, which ring MU7 side A (source 244), it read the status words
64 times and logged every asserted input (`ring` in
[the HIL procedure](../dev/hil/index.md#irq-check-sup-a3)). MU7_A stays asserted only
until Linux's doorbell service masks it, so a send can come back with nothing seen.

```text
HWCHK-IRQ ring seq=0 asserted input=10 out=0
HWCHK-IRQ ring seq=0 done asserted=1
```

MU7*A asserts **input 10**. `source - 240` gives 4; `source - 234` gives 10, as it does
for MSGINTR1/2 (12, 13). Three sources across the range agree, so the rule is: source
\_n* (240 and up) is input `n - 234`. Inputs 0–5 have no MCUX number. The generator and
`consortium-data` now use base 234, with 240 still the first steered number. Every
generated `Line::Steered` on i.MX 95 moved six inputs up (EDMA5_3_CH0 is now input 128
on output 2, line 226). i.MX 952 is assumed to number alike; it has not been measured.

A fourth run used firmware built with the new rule, whose `msgintr` step expects
MSGINTR1 on input 12:

```text
HWCHK-IRQ msgintr PASS source=246 input=12 out=0 hits=1 vector=0 seen=0x0000000000001000 MSIR0=0x1 left=0x0
```

This is the first real steered source carried all the way to the core. The MSGINTR1
write raised input 12, output 0's vector ran once and found only that input pending
(`seen` bit 12), its handler read `MSIR0` (bit 0 set), and that read dropped the source
(`left=0x0`).

## i.MX 93 and STM32MP25: DMA Interrupt Lines (P2.7)

The same `dist-dma` builds now count entries into the typed transfer's channel vector.
Both typed transfers passed as in the first runs.

```text
MX93: HWCHK-IRQ dma PASS DMA3_CH23 line=118 hits=1
MP25: HWCHK-IRQ dma PASS HPDMA3_Channel0 line=65 hits=20
```

The generated `LINES.ch` is the line each channel raises on both boards. The STM32MP25
vector ran 20 times for one eight-element transfer. The one-shot future enabled the
half-transfer interrupt every time it polled. The handler masked the interrupt and woke
the future while leaving the half-transfer flag set. The next poll then re-enabled the
same pending source. The driver now arms only completion and error interrupts during
setup, and the STM32MP25 check requires exactly one vector entry. The rerun passed:

```text
MP25: HWCHK-IRQ dma PASS HPDMA3_Channel0 line=65 hits=1
```

## IRQ Result

- The generated direct lines are right on all three boards: i.MX 93 eDMA3 (118),
  i.MX 95 eDMA2 (129) and STM32MP25 HPDMA3 (65).
- IRQSTEER's register model is right on all 10 i.MX 95 outputs.
- Steered source _n_ is input `n - 234`, measured with MU7_A (10), MSGINTR1 (12) and
  MSGINTR2 (13). The generated data used `n - 240` and was six inputs low; it is now
  regenerated with the measured rule. With it, MSGINTR1 runs end to end: unmask, output
  vector, dispatch by `irqsteer::pending`, source cleared. `consortium-cfg` still refuses
  steered lines until P2.8 generates IRQSTEER vectors.
