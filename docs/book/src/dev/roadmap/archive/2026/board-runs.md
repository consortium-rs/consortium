# Board runs · December 2026

**Closed (2026-12-30).** Every item below is done or has a 2027 item. Nothing here
blocks the [2027 roadmap](../../index.md). Evidence is in the
[30 December log](../../../verification/log/dec-30-hardware-evaluation.md). Use the
[verification procedure](../../../verification/index.md#procedure) for new runs and
start each baseline from power-on reset. The implementation history stays in
[2026 Support](support.md) and [2026 Communication](communication.md).

## ELE UID · SUP-D2.1

- [x] **FRDM-i.MX95 M7** Done (2026-12-30).

| Moved       | To                                                     | Why it did not run                                                          |
| ----------- | ------------------------------------------------------ | --------------------------------------------------------------------------- |
| i.MX 93 M33 | [EXP-C3](../../expansion.md#imx-93)                    | No M33 suite exists, and the mailbox and buffer grants are not checked yet. |
| i.MX 952 M7 | [SUP-C3.1](../../support.md#sup-c-in-family-additions) | No board.                                                                   |

## Driver checks · SUP-E1

A driver item is done once its check passes on
[one family's board](../../../stale/sup-e1-driver-parity.md#rules-for-every-item).
The other family's run is then a follow-up.

- [x] **E11 · SUP-E1.1** [UART](../../../verification/index.md#uart-loopback). Done (2026-12-30).
- [x] **E12 · SUP-E1.2** [SPI](../../../verification/index.md#serial-buses). Done (2026-12-30).
- [x] **E13 · SUP-E1.3** [I²C](../../../verification/index.md#serial-buses). Done (2026-12-30).
- [x] **E14 · SUP-E1.4** [DMA](../../../verification/index.md#dma-scatter). Done (2026-12-30).
- [x] **E15 · SUP-E1.5** [CAN](../../../verification/index.md#can-loopback). Done (2026-12-30).
- [x] **E16 · SUP-E1.6** [Timers](../../../verification/index.md#timer-loopback). Done (2026-12-30).

| Check       | STM32MP257F-DK               | FRDM-i.MX93              | FRDM-i.MX95 |
| ----------- | ---------------------------- | ------------------------ | ----------- |
| UART        | Pass                         | Pass                     | No suite    |
| SPI         | Pass, 8 and 16 bits          | No suite, pins available | No suite    |
| I²C         | Pass, clock on pin 40        | No suite, pins available | No suite    |
| DMA scatter | Not run, needs OP-TEE grants | Pass                     | No suite    |
| CAN         | Pass, internal loopback      | Pass, internal loopback  | No suite    |
| Timers      | Pass                         | Pass                     | No suite    |

[SUP-F](../../support.md#sup-f-remaining-driver-checks) owns the gaps in this table.

## Communication checks

- [x] **COM-B1.7** [RPMsg](../../../verification/index.md#rpmsg-board-runs) on all three boards. Done (2026-12-30).
- [x] **COM-B1.8** Debug logging on IPCC and MU. Done (2026-12-30).

| Moved                                         | To                                                 | Why it did not run                                 |
| --------------------------------------------- | -------------------------------------------------- | -------------------------------------------------- |
| COM-A3, wired UART, CAN and CAN FD            | [COM-C1](../../communication.md#com-c-wired-links) | No USB-UART adapter, CAN transceiver or CAN cable. |
| Console disconnect while the application runs | [INT-D](../../integration.md#int-d-observability)  | The runs restarted the whole application instead.  |

For later runs attach the board revision, boot image, manifest, firmware and peer
revisions, wiring, reset method, graded output and logs with device identifiers redacted. Record failures and
blocked cases separately. Link passing evidence from the [changelog](../../../changelog/index.md).
