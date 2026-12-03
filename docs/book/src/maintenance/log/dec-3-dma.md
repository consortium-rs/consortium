# MP25, i.MX 93 and i.MX 95, December 3, 2026 (Typed DMA on Hardware)

This run closes roadmap item P2.5 ([HAL gap roadmap](../dev/hal/embassy-gap-roadmap.md)).
The request numbers that P2.5 generates from `database/signal` had only been checked
against vendor headers and host tests. Each board ran its `Consortium.dma.toml` build
(`dist-dma`, see [the HIL procedure](../dev/hil/index.md#dma-check-p25)). It is the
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
and the firmware polls for completion, since `EDMA5_2` channels have no M7 interrupt
line until IRQSTEER (P2.7).

```text
HWCHK-DMA probe LPUART3 VERID=0x4040007
HWCHK-DMA control PASS EDMA5_2_CH2 mux=17 TDMAE=false STAT=0xc00000
HWCHK-DMA loopback PASS EDMA5_2_CH2 mux=17 TDMAE=true done=true rx=34/34 mismatches=0 elapsed_us=3030
```

34 bytes at 115200 baud take 2.95 ms, so 3.03 ms is paced by the UART. Without `TDMAE`
the armed channel moves nothing.

## Result

The generated request numbers match the silicon on all three families. Both kinds of
routing behave as the generated impls assume: fixed on i.MX eDMA3, and mux-routed on
i.MX eDMA2 and STM32MP2 HPDMA.

The run also found two bugs. The STM32MP2 PAC's DMA channel offsets were wrong, and are
now fixed. The STM32MP2 HAL's DMA tests could not catch that error, because they
encoded the same offsets.
