# Board verification assistance

Use the [board procedure](index.md#procedure) for commands. Keep host tests,
target builds and observations on a physical board separate in reports.

## Before a run

- When adding a HIL manifest, [generate and commit its IR snapshot](../toolchain/assistance.md#example-manifest-snapshots)
  with the suite. The runner's stage list and firmware build do not check it.
- Select the [family and suite](index.md#project-map) explicitly. Check the
  expected stages with `sh scripts/hil/run.sh <board> <suite> --stages`.
  Keep suite selection independent of generated Rust and firmware symbols.
- Use the [hardware runbook](index.md#header-wiring) for wiring and suite
  procedures. Check physical connector numbers against the chip signal data,
  [onboard I²C devices](index.md#onboard-i²c-ownership) and live BSP ownership.
  Retain both logs for [wired IPC](index.md#wired-ipc-com-a3).
- Check [vendor errata](vendor-errata.md) and [restart state](rerun-state.md).
  Record whether the run used a cold boot or a remoteproc restart.
- Confirm the board has the intended firmware by comparing the staged and
  deployed ELF checksums. Sync writes before a power cycle.

## Board-specific limits

- **FRDM-i.MX93**. Preserve the [secure-stage grants](../stale/secure-stage.md#rules-the-prototype-paid-for)
  for system TCM blocks 3–14 and 20–28 and secure write access to CCM/ANATOP
  (`0x6644`). Wider grants or `0x0044` caused resets on restart. Rerun
  [P7](index.md#frdm-imx93-sup-c29) after changing either policy.
- **STM32MP2**. Confirm [cut 2](../support/hal/index.md#stm32mp2-silicon-cuts)
  before relying on DMA numbers or FIFO sizes. On the STM32MP257F-DK OpenSTLinux
  image, OP-TEE denied M33 access to BSEC. Reading the UID reset the board
  (IAC 177). Keep [D3](index.md#stm32mp257f-dk) disabled on that setup.

## Interpreting evidence

Find the last completed AP and firmware stages in the HIL log. AP drain
timestamps on ring messages can lag the firmware event. For access checks,
use observations from the core that needs the grant. A debugger can access
memory through a different domain.

Record the board, software revision, manifest, setup, result and remaining
uncertainties in the [engineering log](log/index.md). A previous pass establishes
what ran on that revision. Recheck affected paths after changing doorbell,
cache, vector or initialization behavior.
