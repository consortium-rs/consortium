# Board Verification Changelog (`BRD`)

What each finished `BRD` item delivered, how it was verified and what it carried forward,
under the date it was done. The [Support roadmap](../roadmap/support.md#sup-g-board-qualification) orders the work, and
the [project changelog](index.md) has one line per item.

## December 30, 2026

The [hardware evaluation](../verification/log/dec-30-hardware-evaluation.md) ran every pending check that needs no USB-UART adapter, CAN cable or OP-TEE rebuild.

| Board                                                                              | Passed                                                                        |
| ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| [STM32MP257F-DK](../verification/log/dec-30-hardware-evaluation.md#stm32mp257f-dk) | CAN loopback, platform, UART, timers, SPI, I²C, memory and all RPMsg modes    |
| [FRDM-i.MX93](../verification/log/dec-30-hardware-evaluation.md#frdm-imx93)        | CAN loopback, DMA scatter, platform, UART, timers, memory and all RPMsg modes |
| [FRDM-i.MX95](../verification/log/dec-30-hardware-evaluation.md#frdm-imx95)        | ELE UID, platform, memory and all RPMsg modes                                 |

Still open: wired UART and CAN, STM32MP25 DMA scatter, and the i.MX 93 UART and timer suites with the M33 on side A of MU1.

## Expansion headers

The [board pin reference](../verification/board-pins.md) records the physical
pinouts of CN5, P11, J19, P12 and J2. Selected mux functions were checked
against the STM32MP25, i.MX 93 and i.MX 95 signal databases. Board routing
and runtime ownership still require verification on each board revision.

No `BRD` item is finished yet. Work from before the roadmap existed is in the
[project changelog](index.md).
