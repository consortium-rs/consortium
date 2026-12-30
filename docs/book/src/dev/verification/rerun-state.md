# Re-runs Without a Cold Reset

**Status:** recorded on 2026-12-02. The remaining work is in the [INT-A plan](int-a-warm-resets.md). As of 2026-12-30:

- **Issue 1:** fixed in code by `SUP-R1`–`R4` (2026-12-18). The five-in-a-row evidence runs
  (INT-A3) have not been done.
- **Issue 2:** fixed. The generated secure stage revokes first, and a `remoteproc` restart
  passed on the FRDM-i.MX93
  ([P7-09](log/dec-21-platform-runs.md#p7-09--full-platform-passes-warm-restart)).
- **Issue 3:** open. Suspend stays unsupported until [INT-C](../roadmap/integration.md#int-c-coordinated-suspend-and-resume).

The rest of this page is the problem as recorded. Everything Consortium validates on hardware
assumes the first run after a power-on reset. Three known failures appear on any later
run that does not start from one, on either core. They share a cause: state outlives the
run that created it, and nothing on either side tells "this run's" state from an earlier
run's. Fixing them needs one change to how a run begins, so they are kept together here
rather than patched one by one.

## What Survives What

| Event                                                 | Shared memory (DDR, OCRAM)                                            | MU, UIO interrupt                                                             | TRDC grants (i.MX 93 secure stage)                                                                                  |
| ----------------------------------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Application restart (`run.sh` kills and restarts it)  | Kept: the last descriptor, slots, and the debug ring's header         | MU kept; the UIO line may be masked by an interrupt taken before the new open | Kept                                                                                                                |
| Controller-core restart (`remoteproc` `stop`/`start`) | Kept                                                                  | MU kept                                                                       | Kept in `TRDC_A` and `TRDC_N` until the SoC resets                                                                  |
| Warm `reboot`, the partial reboot                     | DDR kept (seen on i.MX 95); `run.sh` cannot clear it without `devmem` | Reset                                                                         | Reset: TF-A re-initializes TRDC at boot                                                                             |
| A-core suspend and resume                             | Kept                                                                  | Depends on the power domain                                                   | `TRDC_N` (OCRAM) and `TRDC_W` (GPIO2–4, AIPS2/3) re-initialized by TF-A on NICMIX/WAKEUPMIX power-up; `TRDC_A` kept |
| Power-on reset                                        | Cleared                                                               | Reset                                                                         | Reset                                                                                                               |

Only the last row is what every HIL result so far has been measured from. Warm
`reboot` is not supported (decided 2026-12-05); its row stays as a record of what was
seen, and the [plan](int-a-warm-resets.md) targets the first two rows.

## Issue 1: The Second Handshake Completes on a Stale Session

First seen on the FRDM-i.MX95 after a warm `reboot`
([engineering log, Step 5](log/nov-7-imx95.md#step-5-the-second-run-fails-after-a-warm-reboot-open)).
The previous application, killed by `run.sh`, left a published descriptor (`state=3`) and
an unread message in DDR. Two bugs then combine:

1. **The secondary accepts the stale descriptor.** The controller core boots before the
   new application, finds the old descriptor, and acks it. When the application later
   zeroes the window, republishes and rings, nothing consumes it: the firmware has
   already left `Connect`. The application's `connect` takes the stale ack still pending
   in the MU as its reply, so the handshake is a false pass, and no message is ever read.
2. **The UIO interrupt is not re-armed on open.** That stale ack is an interrupt the
   kernel took before the new application opened `/dev/uioN`. `uio_pdrv_genirq` masks the
   line in its handler until userspace writes `1`, and `consortium-runtime-app`'s
   `irq.rs` assumes the kernel armed it at open. The line stays masked for the whole run.

The debug ring's header is stale in the same way: until the new firmware's logger
initializes it, the AP reads the previous run's header (or a previous probe's
breadcrumb) and can take it for this run's.

A power-on reset clears DDR and the next run passes every stage, which is why this stays
hidden on a fresh board.

## Issue 2: The Secure Stage Fails on Its Second Boot

Raised in review of the i.MX 93 secure-stage prototype (PR #89), and consistent with
the bring-up's own note that grants outlive the firmware. After one successful run,
`remoteproc` `stop`/`start` without a SoC reset leaves DID 2's grants in place:

- **User code's TCM blocks** still have `NSE` set in `TRDC_A`. The stage's first step
  reads user code's vector table (initial stack, reset handler) as a secure access, before
  the SAU is enabled again, and those blocks now refuse secure accesses. The stage
  cannot recover where to hand over.
- **OCRAM blocks** still have `NSE` set in `TRDC_N`, so the stage's breadcrumb writes
  through OCRAM's secure alias are dropped, silently.
- **Any all-secure firmware** loaded afterwards cannot start, for the same reason.

`scripts/hil/run.sh` stops and restarts `remoteproc` without rebooting, so repeated HIL
runs of the secure-stage firmware hit this on the second run.

## Issue 3: A-Core Suspend Takes Grants Back

Recorded as decision 3 of the [secure stage design](../stale/secure-stage.md#decisions).
TF-A rewrites `TRDC_N` and `TRDC_W` from its own table when NICMIX or WAKEUPMIX powers
back up after a Linux suspend. A non-secure controller-core firmware that kept running
loses OCRAM (its IPC window and debug ring) and any GPIO2–4 or AIPS2/3 peripheral, with
OCRAM accesses dropped silently and peripheral accesses faulting. TF-A's i.MX 93 PSCI code
also changes behaviour when it sees the CM33 active (`M33_ACTIVE_FLAG`, DDR retention),
which has not been looked at for a non-secure CM33.

## Direction

All three are fixed by making every run begin from a known state instead of assuming a
fresh board. Not designed in detail yet; the pieces that would be needed:

1. **A session identity in the shared-memory handshake.** The primary writes a per-run
   nonce into the descriptor; the secondary echoes it in its ack; `connect` on each side
   rejects a descriptor or ack from another session and waits for this one. The secondary
   must not leave `Connect` on a descriptor that predates its own boot. This is the fix for
   Issue 1's first bug, and clearing the window from `run.sh` would only hide it.
2. **UIO re-armed on open.** `consortium-runtime-app` writes `1` to the listener fd when
   it opens the device, then runs its bound services once, so an interrupt taken earlier
   cannot leave the line masked (Issue 1's second bug).
3. **The secure stage starts by revoking.** Its first step clears `NSE` for every block
   its table grants, through TRDC's secure alias, before it reads user code's vectors or
   writes a breadcrumb. That makes the stage idempotent across `remoteproc` restarts
   (Issue 2). The alternative, enabling the SAU first and reading through non-secure
   addresses when grants already exist, works only if the previous run's grants match
   this run's table.
4. **Re-applying grants on resume.** The first CMSE service in the secure stage design,
   a `regrant()` user code calls on wake (Issue 3), or TF-A's own table.
5. **Headers that name their run.** The debug ring and breadcrumbs carry a boot counter
   or the session nonce, so the AP never reads an earlier run's state as current.

Until INT-A3 passes, HIL results are only valid from a power-on reset, and `run.sh` should say so
when it cannot clear the shared windows.
