# SUP-R: Re-runs Without a Cold Reset (Plan)

> **Archived.** SUP-R1 to R4 are done (2026-12-18). SUP-R0, R5 and R6 continue in the [INT-A plan](../verification/int-a-warm-resets.md).

**Date:** 2026-12-05
**Status:** Plan for SUP-R (moved after SUP-C on 2026-12-07; SUP-R1–R4 done
2026-12-18; moved after Horizon 1 and widened to warm resets from either side on
2026-12-21, which reopens the warm-`reboot` decision below as `SUP-R6`) under
[2027/INT-A](../roadmap/integration.md#int-a-warm-resets).
Decided on 2026-12-05: warm `reboot` is not supported and is not a SUP-R event;
firmware recovers from a restarted peer by reconnecting through `unsplit`; i.MX 95 is
measured on the FRDM's TCM layout only, until SUP-C3.5 emits a System Manager configuration
that grants Linux the M7's DDR. `SUP-R0`, `R5` and `R6` remain.
**Scope:** the whole of SUP-R. The problem statement is
[Re-runs Without a Cold Reset](../verification/rerun-state.md). This page turns its "Direction" into
steps, adds the memory-placement work it did not cover, and says what counts as done.
**Not in scope:** the i.MX 93 secure stage's revoke-first step (Issue 2), which landed in
SUP-C with the generated stage; re-granting on resume (Issue 3), which is SUP-D; and
warm `reboot` (below).

## Goal

Every HIL result so far is valid only from a power-on reset. SUP-R is done when, on
each of the three boards (STM32MP257F-DK, FRDM-i.MX93, FRDM-i.MX95), the melt-pot
bring-up passes **five times in a row** for each of these events, with no power cycle
in between:

| Event                   | How `run.sh` drives it                            |
| ----------------------- | ------------------------------------------------- |
| Application restart     | kill and restart the application only             |
| Controller-core restart | `remoteproc` `stop`/`start`, then the application |

and when a run started against deliberately stale state (below) fails at `connect`
with a named error instead of passing falsely or hanging.

**Warm `reboot` is not supported.** It is not one of the events above, `run.sh` does not
offer it, and a run after a warm reboot is not evidence. The supported way to start
over after a reboot is a power-on reset. The problem statement keeps its warm-reboot
row as a record of what was observed, not as a target.

The rule behind every step: **no protocol may depend on memory being cleared, or on
memory being kept.** A run proves it is current by the handshake, not by the state of
the bytes it finds.

## Where the state lives

The [problem statement](../verification/rerun-state.md#what-survives-what) lists what survives each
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
   ring intact. Nothing in today's protocol notices; [SUP-R2](#sup-r2-noticing-a-restarted-peer)
   does. (The other way to get there, Linux attaching to a controller core that kept
   running across a warm reboot, is out of scope with warm `reboot` itself.)
3. **A cached window can hide a stale peer.** The CM7 invalidates the window before
   each handshake read (`region.invalidate()`), which is right; SUP-R1's new fields need the
   same treatment, and must not share a cache line with a field the other side writes
   while this side is writing (see [SUP-R1](#sup-r1-a-session-in-the-handshake)).
4. **ECC TCM must be written before it is read.** On a TCM layout, any read of a word
   no run has written since the domain powered up can fault. Today that only matters for
   the stack and for sections the loader does not fill; SUP-R0 records whether the boards
   initialize TCM ECC, so the protocol never reads TCM it has not written.

### SUP-R0: Measure the survival matrix

Before changing a protocol, measure what each event actually keeps, per memory and per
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
  configuration does not; it is measured once SUP-C3.5 emits one. Until then the i.MX 95 DDR
  column is marked "not measured", and the STM32MP2 CM33 is the measured case of
  DDR-resident firmware.

**Evidence:** the table in [rerun-state.md](../verification/rerun-state.md#what-survives-what) replaced
by a measured one, one row per (event, memory), one column per board, dated. Any cell
that contradicts an assumption below changes the step that relies on it before it is
written. _1 day, mostly board time._

## SUP-R1: A session in the handshake

Done (2026-12-18).

### The bug

Two waits in today's `Connect` take any event as the answer:

- the **secondary** accepts any descriptor whose magic matches, including one a
  previous primary left in DDR, acks it and leaves `Connect`;
- the **primary**, after publishing, takes the first edge on its receive line as the
  ack, including one still pending in the MU from the previous run.

Both are fixed by naming the run in the descriptor and turning each wait into a check of
a condition, which `consortium_core::wait::park_until` already provides: a stale edge
only causes one more check.

There is a third, smaller bug the same change fixes: the primary rewrites the descriptor
body while the previous run's magic is still valid, so a secondary that reads during the
rewrite sees a torn descriptor. The primary must invalidate the magic first.

### Protocol (CIPC version 2)

Four words in today's cache-line padding after the channel table, so the table and slot
offsets do not move:

| Offset | Field               | Writer    | Meaning                                    |
| ------ | ------------------- | --------- | ------------------------------------------ |
| `0xE0` | `primary_session`   | primary   | `P`, this primary run's nonce              |
| `0xE4` | `primary_confirm`   | primary   | the `S` the primary accepted; 0 until then |
| `0xE8` | `secondary_session` | secondary | `S`, this secondary run's nonce            |
| `0xEC` | `secondary_ack`     | secondary | the `P` the secondary accepted             |

`VERSION` becomes 2; a version-1 peer fails the header check. Nonce 0 is reserved for
"none", so a zeroed window never matches.

**Primary:**

1. Pick `P` (see [nonces](#nonces)).
2. Write the magic to zero, release fence.
3. Write the body as today, plus `primary_session = P` and `primary_confirm = 0`; zero
   each slot header, so a message the previous run left unread is not delivered.
4. Release fence, write the magic, flush, ring.
5. `park_until(secondary_ack == P)`, invalidating before each check. Stale edges and
   stale acks fail the check.
6. Read `S = secondary_session`, write `primary_confirm = S`, flush, ring. Done.

**Secondary:**

1. Pick `S`. Write `secondary_session = S` once this run accepts a descriptor (step 3),
   never before, so a primary that zeroes the window after this point has it rewritten.
2. `park_until(descriptor published)`: magic valid, then read `P` and the body, then
   magic still valid and `primary_session` still `P` (a sequence check, since the primary
   may be rewriting).
3. Validate as today (`accept_descriptor`, including the acknowledgement-capability
   check), write `secondary_session = S` and `secondary_ack = P`, flush, ring.
4. `park_until(primary_confirm == S || primary_session != P || magic invalid)`:
   - `primary_confirm == S`: done;
   - otherwise a new primary has started (or is zeroing the window): go back to step 2
     and accept the new descriptor. `S` stays the same: it names this secondary run.

Every interleaving of the two boot orders ends with both sides agreeing on (`P`, `S`),
and neither side can complete on a previous run's write: the primary needs an ack that
echoes a `P` chosen after it started, and the secondary needs a confirm that echoes an
`S` chosen after it started.

`Connect` keeps its contract: one call, async, no timeout, `Params` unchanged
(`DescriptorLayout`). Generated code does not change. After `connect`, each half keeps
(`P`, `S`) for [SUP-R2](#sup-r2-noticing-a-restarted-peer).

### Nonces

A nonce only has to differ from the previous run's value in the same window.

- **`std` builds** (the AP, whichever role it has): 32 bits from
  `std::hash::RandomState`, which the standard library seeds from the OS. No new
  dependency.
- **`no_std` builds**: the previous value in the window plus one, skipping 0. A
  controller core never zeroes the window, so the old value is there to read; if a
  primary on the AP zeroed it, the old value is 0 and the stale fields it would compare
  against are 0 too.

SUP-R0 confirms the second rule's premise: that a `no_std` primary's window is not cleared
between its runs by something else. If the probe finds otherwise on some board, that
side needs an entropy source (the chips' TRNG, through a later HAL driver) instead.

### Cache lines

The four words share one 64-byte line, written by both sides. That is safe only
because the handshake alternates: each side writes its words, flushes and rings, and
the other side invalidates before it reads. SUP-R1 keeps that discipline and adds a test
over `CachedRegion` with a fake doorbell. The existing fields (`state`, the agreed
transfer size) already rely on the same alternation.

### Tests

In `crates/consortium-ipc-memory/tests/`, over heap regions and fake
doorbells, each in the Tokio and `async_atomic_waker` suites:

- a stale version-2 descriptor from run _k_ in the window, the secondary started
  first: it acks _k_, then completes only on run _k_+1's descriptor;
- a stale edge pending on the primary's receive line before it publishes: the primary
  completes only on the real ack;
- the window zeroed between the secondary's ack and the primary's publish (the AP's
  `UioRegion::zeroed`);
- both boot orders, and a primary that restarts during the secondary's step 4;
- a slot message left unread by run _k_ is not delivered in run _k_+1;
- a version-1 descriptor fails the header check.

_2–3 days._

## SUP-R2: Noticing a restarted peer

Done (2026-12-18).

SUP-R1 makes a fresh pair of runs agree. It does not cover one side restarting while the
other stays past `Connect`, which is what an application restart is.

Detection is cheap, because every receive already wakes on the peer's doorbell and
reads the descriptor region:

- the **secondary**'s receive path checks `primary_session` against its `P` whenever it
  wakes; a change is `Error::PeerRestarted`;
- the **primary**'s receive path checks `secondary_session` against its `S` in the same
  way.

Recovery, one per side:

- **Firmware:** reconnect. Because `Connect` must precede `split()`, the halves are
  rejoined first: SUP-R2 adds `SharedMemoryTransport::unsplit(tx, rx)`, which checks the two
  halves came from one transport, and the melt-pot MCU example runs the loop: on
  `PeerRestarted`, drop the channels, `unsplit`, `connect`, rebuild the channels. The
  firmware does not reset itself.
- **AP:** exit non-zero; the generated systemd unit restarts the application, which
  connects again as a fresh primary.

**Tests:** a primary that restarts after `connect` makes the secondary's next receive
return `PeerRestarted`, and `unsplit` + `connect` then completes with the new primary.
_1 day._

## SUP-R3: The UIO interrupt re-armed on open

Done (2026-12-18).

`uio_pdrv_genirq` masks the line in its handler until userspace writes `1`. An
interrupt the kernel took before the application opened `/dev/uioN` (a stale ack from
the previous run) leaves the line masked for the whole run, because `irq_loop` waits
before it ever writes.

- `UioDevice::open` with `enable_irq` writes `1` to the fd once, then runs every bound
  service once, before `irq_loop`'s first wait. A service that finds nothing asserted
  does nothing, and a Type-A bell's service masks what it finds before waking, as it
  does for a real interrupt.
- The comment in `irq.rs` that the loop "never writes to the fd before its first wait"
  becomes the opposite rule, with the reason.
- Services bound after `open` miss that first pass, so the generated AP `init()` binds
  every doorbell before it calls anything that waits; SUP-R3 checks that order in the
  generated code and states it on `bind_service`.

**Tests:** the socketpair harness in `irq.rs` gains a case where a count is already
pending before the loop starts, and one where the write must come before the first
wait. _Half a day._

## SUP-R4: Debug-ring headers that name their run

Done (2026-12-18).

Until the new firmware's logger initializes the ring, the AP reads whatever the last
run left, and takes it for this run's.

- `CDBG` version 1 uses its two reserved bytes (`0x0E`) as `epoch: u16`.
  `ConsortiumLogger::init` reads the old value, writes old + 1 (skipping 0), then
  resets the cursors as today. The header size and `DATA_START` do not change.
- The generated controller `init()` logs the epoch as its first frame, so the decoded
  log of every run starts with its number.
- The AP console records the epoch when it opens the ring. A change while it reads is
  "firmware restarted (epoch _a_ → _b_)": it resynchronizes its read cursor and goes on.
  When the application starts the controller core itself (`RemoteProc::start`), it
  records the epoch before starting and trusts the ring only once the epoch has changed.
- Breadcrumbs written outside the logger (the secure stage's) adopt the same epoch in
  SUP-C.

**Tests:** `crates/consortium-dbg-memory/tests/descriptor.rs` (init increments, skips 0) and
`tests/ring.rs` (a reader that sees the epoch change resynchronizes and reports it).
_1 day._

## SUP-R5: `run.sh` and the evidence runs

- `scripts/hil/run.sh` gains `--event app|rproc` and `--repeat N`, and drops the
  "valid from power-on only" caveat once SUP-R1–SUP-R4 are in.
- Its "Clear the stale IPC descriptor" step (a `devmem`/`memtool`/UIO write of 0 to the
  window's first word) goes away. It hides Issue 1 rather than fixing it, and the
  evidence runs must show the handshake rejecting stale state on its own.
- A `--stale` mode reproduces Issue 1 on purpose: it runs once, kills the application
  without letting it close, restarts the controller core first and the application
  second. Before SUP-R this passes falsely; after, it passes with the right session
  numbers in both logs.
- As every HIL step: `sync` before a power cycle, and the board's `md5sum` of each
  staged artifact checked before a run counts.

**Evidence:** the [goal](#goal) matrix, on all three boards, recorded in a dated log
entry. On i.MX 95 it is run on the FRDM's TCM layout. _1 day plus board time._

## Order and estimate

```text
SUP-R0 measure ──► SUP-R1 handshake ──► SUP-R2 peer restart ──┐
          └──► SUP-R3 UIO re-arm ─────────────────────┼──► SUP-R5 evidence runs
          └──► SUP-R4 debug epoch ────────────────────┘
```

SUP-R3 and SUP-R4 are independent of SUP-R1 and of each other.

| Step      | Contents                           | Estimate         |
| --------- | ---------------------------------- | ---------------- |
| SUP-R0    | Survival matrix (i.MX 95 TCM only) | 1 day            |
| SUP-R1    | CIPC v2 session handshake          | 2–3 days         |
| SUP-R2    | `PeerRestarted`, `unsplit`         | 1 day            |
| SUP-R3    | UIO re-arm on open                 | 0.5 day          |
| SUP-R4    | `CDBG` epoch                       | 1 day            |
| SUP-R5    | `run.sh` modes, three-board matrix | 1 day + board    |
| **SUP-R** |                                    | **6.5–7.5 days** |

That is more than the 4–6 days the old implementation order gave, because of SUP-R0 and SUP-R2,
the memory-placement half. SUP-R depends on nothing in SUP-B or C. On 2026-12-07,
before it had started, it was moved after SUP-C: SUP-C's board runs take a cold
reset between attempts, and SUP-R0's matrix is measured on the layouts SUP-C produces.

## Deferred

- **The i.MX 95 DDR layout**, measured once SUP-C3.5 emits a System Manager configuration
  that grants Linux the M7's DDR; SUP-R0's probe and SUP-R5's matrix are rerun on it then.
