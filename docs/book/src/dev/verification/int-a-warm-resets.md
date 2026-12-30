# INT-A Warm resets

_Tracked in the [roadmap](../roadmap/integration.md#int-a-warm-resets). Continues `2026/SUP-R0`, `R5` and `R6`. The session handshake,
peer restart, UIO re-arm and debug epoch are done. Their design is in the [2026 plan](../stale/sup-r-rerun-plan.md).
The [problem statement](rerun-state.md) records the failures that started this work._

## Goal

Most board results are valid only from a power-on reset. INT-A is done when the platform suite passes **five times in a row** on
STM32MP257F-DK, FRDM-i.MX93 and FRDM-i.MX95 for each supported event, with no power cycle in between:

| Event                   | How it is driven                                  | State                                            |
| ----------------------- | ------------------------------------------------- | ------------------------------------------------ |
| Application restart     | Kill and restart the application only             | Expected to be supported                         |
| Controller-core restart | `remoteproc` `stop`/`start`, then the application | Expected to be supported                         |
| Linux reboot            | Warm `reboot` while the firmware runs             | Unsupported today. A2 decides it for each family |

A run started against deliberately stale state must fail at `connect` with a named error. It must not pass falsely or hang.

**No protocol may depend on memory being cleared, or on memory being kept.** A run proves it is current by the handshake,
not by the bytes it finds.

## Where the state lives

The [problem statement](rerun-state.md#what-survives-what) lists what survives each
event, but by memory type (DDR, OCRAM) and not by what is stored there. The families
place the controller core's program differently, and that changes what a stale run can
find:

| State                      | STM32MP257F-DK (CM33)                     | FRDM-i.MX93 (CM33)                         | i.MX 95/952 (CM7)                                                                                                                                                                                       |
| -------------------------- | ----------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Firmware image and statics | DDR (`0x80100000..`, RAM at `0x80a00000`) | TCM (code `0x0FFE0000`, data `0x20000000`) | DDR `0x80000000..` (the database's EVK layout); TCM on the FRDM today, through the melt-pot manifests' `[remoteproc.cm7]` override, because the FRDM's RPMsg SM configuration grants Linux only the TCM |
| IPC window (melt-pot)      | SRAM2 (`0x20064000`)                      | OCRAM (`0x20480000`)                       | DDR (`0x88300000`)                                                                                                                                                                                      |
| Debug ring (melt-pot)      | SRAM2 (`0x20062000`)                      | OCRAM (`0x20484000`)                       | DDR                                                                                                                                                                                                     |
| Resource table, vrings     | DDR (`0x812f7000`, `0x812f8000`)          | TCM                                        | DDR (`0x88220000`, `0x88000000..0x88120000`)                                                                                                                                                            |
| Cache on the shared window | none                                      | none                                       | CM7 data cache when `config.cache = true`                                                                                                                                                               |

So DDR-resident firmware is not an i.MX 95 peculiarity: the STM32MP2 CM33 runs from
DDR too, with its shared windows in SRAM. i.MX 93 is the only board whose program is in
TCM, and i.MX 95 the only one whose shared windows are in DDR.

What this changes:

1. **A firmware image in DDR keeps everything the loader does not overwrite.** On
   `remoteproc` `start` the kernel's ELF loader writes each `PT_LOAD` segment and zeroes
   its `memsz - filesz` tail, and `cortex-m-rt` zeroes `.bss` and copies `.data` at
   reset. Anything outside those (a `NOLOAD` or `.uninit` section, the stack, a heap,
   DDR between segments) still holds the previous run's bytes. In TCM the same
   sections come back as whatever the power domain left: kept on a core reset, lost (and,
   with ECC, unreadable until written) if `remoteproc` `stop` powers the domain down. On
   i.MX 95 `stop` powers down `PD_M7` through the System Manager (`PD_M7 stop=2` in
   every NXP configuration), so the two layouts behave in opposite ways on the same
   event.
2. **A peer can outlive the other side's run.** On an application restart the
   controller core keeps running, already past `Connect`, with its IPC window and debug
   ring intact. The session check in CIPC version 2 notices it. Linux attaching to a controller
   core that kept running across a warm reboot leads to the same state, which A2 has to cover.
3. **A cached window can hide a stale peer.** The CM7 invalidates the window before
   each handshake read (`region.invalidate()`), which is right. The session fields get the
   same treatment and share no cache line with a field the other side writes.
4. **ECC TCM must be written before it is read.** On a TCM layout, any read of a word
   no run has written since the domain powered up can fault. Today that only matters for
   the stack and for sections the loader does not fill; A1 records whether the boards
   initialize TCM ECC, so the protocol never reads TCM it has not written.

## A1 Survival matrix

Measure what each event actually keeps, per memory and per
board, because the problem statement's table is partly inferred.

- A probe firmware writes a canary (a run counter and a fixed pattern) into: its own
  `.bss`, a `.uninit` section, the top of its stack, the IPC window's last cache line,
  and the debug ring's reserved bytes. The AP side writes its own canary into the IPC
  window through `/dev/mem` (`devmem`) or a UIO map.
- `scripts/hil/survive.sh <board> <app|rproc>` runs one event and reads every canary
  back, plus `remoteproc` `state` before and after, and on i.MX 95 whether the M7's
  logical machine was reset (the SM's `lmm` messages in `dmesg`).
- On i.MX 95 only the FRDM's TCM layout is measured. The DDR layout needs a System
  Manager configuration that grants Linux the M7's DDR, which the FRDM's `rpmsg`
  configuration does not; it is measured once
  [TCH-A2](../roadmap/toolchain.md#tch-a-yocto-integration) generates one. Until then the i.MX 95 DDR
  column is marked "not measured", and the STM32MP2 CM33 is the measured case of
  DDR-resident firmware.

**Evidence:** the table in [rerun-state.md](rerun-state.md#what-survives-what) replaced
by a measured one, one row per (event, memory), one column per board, dated. Any cell
that contradicts an assumption below changes the step that relies on it before it is
written. _1 day, mostly board time._

## A2 Quiesce and reclaim

Define, for each family, how to stop a core safely and take its resources back. Protect the running peer from stale writes and
unintended peripheral resets.

- **i.MX 93:** the Secure stage's TCM and CCM grants, and delayed SysTick wakes. The stage already revokes its grants first.
- **i.MX 95:** resources owned through the System Manager, whose `stop` powers down `PD_M7`.
- **STM32MP2:** RIF isolation and active DMA.
- **Suspend:** TF-A takes TRDC grants back on resume ([Issue 3](rerun-state.md#issue-3-a-core-suspend-takes-grants-back)). Record what
  [INT-C](../roadmap/integration.md#int-c-coordinated-suspend-and-resume) needs, and fix it there.

_Evidence:_ a sequence for each family, checked against the A1 matrix, and a list of unsupported directions with reasons.

## A3 Runner modes and evidence runs

- `scripts/hil/run.sh` gains `--event app|rproc` and `--repeat N`, and drops the
  "valid from power-on only" caveat for each case that passes.
- Its "Clear the stale IPC descriptor" step (a `devmem`/`memtool`/UIO write of 0 to the
  window's first word) goes away. It hides Issue 1 rather than fixing it, and the
  evidence runs must show the handshake rejecting stale state on its own.
- A `--stale` mode reproduces Issue 1 on purpose: it runs once, kills the application
  without letting it close, restarts the controller core first and the application
  second. It must pass with the right session
  numbers in both logs.
- As every HIL step: `sync` before a power cycle, and the board's `md5sum` of each
  staged artifact checked before a run counts.

**Evidence:** the [goal](#goal) matrix, on all three boards, recorded in a dated log
entry. On i.MX 95 it is run on the FRDM's TCM layout. _1 day plus board time._

## Order

A1, then A2, then A3. [MNT-B1](../roadmap/maintenance.md#mnt-b-hardware-automation) comes first, so that each run records its fixture and images.

## Deferred

- **The i.MX 95 DDR layout.** Rerun A1 and A3 on it once TCH-A2 generates a System Manager configuration that grants Linux the M7's DDR.
