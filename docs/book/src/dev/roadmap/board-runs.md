# Board runs · December 2026 onward

Use the [verification procedure](../verification/index.md#procedure) and start
each baseline from power-on reset. The implementation and harness history stays in
[2026 Support](archive/2026/support.md) and [2026 Communication](archive/2026/communication.md).
These checkboxes track hardware evidence. Keep partial passes by board and fixture
in the [engineering log](../verification/log/index.md) across the year boundary.

## ELE UID · SUP-D2.1

Follow the [UID runbook](../verification/index.md#ele-uid-sup-d21). Keep the
polling result even if the interrupt stage fails.

- [x] **FRDM-i.MX95 M7** Done (2026-12-30). Confirm the deployed MU grant and ELE-visible buffer. Grade D3 polling first. Only on success run D3I with a cleared buffer, one RX interrupt on IRQ 26 and the same UID. No polling fallback.
- [ ] **i.MX 93 M33** Confirm the RT S3MU grant, TRDC_A MBC0 memory 1 geometry and buffer access. Prepare the M33 fixture and repeat polling then RX on IRQ 32.
- [ ] **i.MX 952 M7** Build for the actual board, verify its System Manager grants and interrupt route, then repeat both stages independently.

The HAL check exercises GET_INFO. [EXP-C3](expansion.md#exp-c3-full-ele-support)
owns the full ELE client.

## Driver checks · SUP-E1

Run the [driver suites](../support/hal/sup-e1-driver-parity.md) on each available
fixture. Record the actual modes exercised and leave missing pin routes or peers open.

- [ ] **E14 · SUP-E1.4** [DMA](../verification/index.md#dma-scatter) chains, ordering and completion before dependent DMA transfers.
- [ ] **E11 · SUP-E1.1** [UART](../verification/index.md#uart-loopback) framing, loopback and receive paths.
- [ ] **E15 · SUP-E1.5** [CAN](../verification/index.md#can-loopback) classic and FD frames, filters and receive order.
- [ ] **E12 · SUP-E1.2** [SPI](../verification/index.md#serial-buses) widths and DMA. Track target mode and wider words separately where extra wiring is needed.
- [ ] **E13 · SUP-E1.3** [I²C](../verification/index.md#serial-buses) addressing, timing and transfers with a suitable peer.
- [ ] **E16 · SUP-E1.6** [Timers](../verification/index.md#timer-loopback) capture, quadrature or one-pulse as applicable.

## Communication checks

- [x] **COM-B1.7** Done (2026-12-30). Run [RPMsg](../verification/index.md#rpmsg-board-runs) on STM32MP257F-DK, FRDM-i.MX93 and FRDM-i.MX95. Exercise C peers and compare against shared memory using separate images. This can proceed alongside driver checks.
- [ ] **COM-B1.8** On both IPCC and MU, congest and disconnect the debug console, reconnect it and capture a panic. Verify application traffic continues under logging pressure and sessions stay separate.
- [ ] **COM-A3** After E11 for UART or E15 for CAN, grade [wired W1–W9](../verification/index.md#wired-ipc-com-a3) on STM32MP25 and i.MX 93 with a physical peer. Run classic CAN and capable FD pairs separately. Include startup, error recovery, reconnect, latency and throughput.

For each result attach the board revision, boot image, manifest, firmware and peer
revisions, wiring, reset method, graded output and logs with device identifiers redacted. Record failures and
blocked cases separately. Link passing evidence from the [changelog](../changelog/index.md).
Reuse these baselines for [INT-A](integration.md#int-a-warm-resets) and
[board qualification](support.md#board-qualification).
