------------------------------- MODULE Line --------------------------------
\* One park_until call, one waiter. Shared by Wait and the Memory ack checks.
\* Status is independent of the line mask. owed tracks a latched signal
\* until a poll actually completes, even across a cancelled wait.
NewLine(block) ==
    [kind |-> block, pc |-> "check", registered |-> FALSE, wake |-> FALSE,
     enabled |-> FALSE, raw |-> "empty", owed |-> FALSE, irq |-> "idle",
     fired |-> FALSE, masked |-> FALSE, earlyWake |-> FALSE]

Pending(l) == l.raw # "empty"
Asserted(l) == l.enabled /\ Pending(l)
Busy(l) == l.kind \in {"IPCC", "UIO"} /\ Pending(l)

\* BellA::notify_peer. UIO here fronts an IPCC line. MU GI sets a bit,
\* MU RF writes a token only if the transmit register is empty.
\* RacyDoorbell's notify_waiters drops an edge before registration.
\* Rust: core/bell/mod:ring core/bell/mod:notify_peer
Ring(l) ==
    CASE l.kind = "Edge" ->
           IF l.registered THEN [l EXCEPT !.wake = TRUE] ELSE l
      [] l.kind = "GI" -> [l EXCEPT !.raw = "GI", !.owed = TRUE]
      [] l.kind = "RF" -> IF Pending(l) THEN l ELSE
                            [l EXCEPT !.raw = "token", !.owed = TRUE]
      [] l.kind \in {"IPCC", "UIO"} -> IF Pending(l) THEN l ELSE
                            [l EXCEPT !.raw = "occupied", !.owed = TRUE]

\* LineWait::drop. A new call rechecks shared memory, even when a
\* previous signal is still pending. Dropping never clears that signal.
\* Rust: core/bell/mod:drop
DropLine(l, pc, bug) ==
    [l EXCEPT !.pc = pc, !.enabled = FALSE, !.registered = FALSE,
              !.wake = FALSE, !.fired = FALSE,
              !.raw = IF bug = "AckOnCancel" /\ l.pc = "sleep" THEN "empty" ELSE @]

\* park_until -> LineWait::poll. The first poll is followed by a memory
\* check even if it returned Ready. Await polls again before sleeping.
\* Re-polls register again but do not unmask an already armed future.
\* Rust: core/wait:park_until core/bell/mod:poll
PollLine(l, ready, bug) ==
    CASE l.pc = "check" -> [l EXCEPT !.pc = IF ready THEN "done" ELSE "register"]
      [] l.pc = "register" -> [l EXCEPT !.registered = TRUE, !.pc = "arm"]
      [] l.pc = "arm" -> [l EXCEPT !.enabled = l.kind # "Edge", !.pc = "sample",
                                   !.raw = IF bug = "AckOnArm" THEN "empty" ELSE @]
      [] l.pc = "sample" ->
           [l EXCEPT !.pc = IF Pending(l) THEN "ack" ELSE "recheck"]
      [] l.pc = "ack" ->
           [l EXCEPT !.raw = "empty", !.owed = FALSE, !.pc = "disarm"]
      [] l.pc = "disarm" ->
           [l EXCEPT !.enabled = FALSE, !.registered = FALSE, !.wake = FALSE,
                     !.fired = TRUE, !.pc = "recheck"]
      [] l.pc = "recheck" ->
           IF ready /\ bug # "NoRecheck" THEN DropLine(l, "done", bug)
           ELSE IF l.fired THEN DropLine(l, "check", bug)
           ELSE [l EXCEPT !.pc = "await"]
      [] l.pc = "await" -> [l EXCEPT !.registered = TRUE, !.pc = "poll"]
      [] l.pc = "poll" ->
           IF l.kind = "Edge" /\ l.wake THEN DropLine(l, "check", bug)
           ELSE [l EXCEPT !.pc = IF Pending(l) THEN "take" ELSE "sleep"]
      [] l.pc = "take" ->
           [l EXCEPT !.raw = "empty", !.owed = FALSE, !.pc = "finish"]
      [] l.pc = "finish" -> DropLine(l, "check", bug)
      [] l.pc = "sleep" /\ l.wake ->
           IF l.kind = "Edge" THEN DropLine(l, "check", bug)
           ELSE [l EXCEPT !.wake = FALSE, !.pc = "await"]
      [] OTHER -> l

\* Firmware service preempts the local task. The UIO listener runs
\* concurrently: kernel mask/count, drain, service, fd re-arm.
CanRun(l, bug) ==
    \/ l.irq = "idle"
    \/ /\ l.kind = "UIO"
       \* service holds serialized from asserted() through disarm_all().
       /\ (bug = "StaleMask" \/ l.irq # "mask" \/ l.pc \notin {"arm", "disarm", "finish", "recheck"})
ReturnIRQ(l) == IF l.kind = "UIO" THEN "rearm" ELSE "idle"
\* masked records this service's mask step. A later UIO waiter can
\* legitimately arm again while the worker is about to call wake().
\* Rust: core/bell/mod:service runtime-app/irq:drain_count runtime-app/irq:rearm_irq
Service(l, bug) ==
    CASE l.irq = "idle" /\ Asserted(l) ->
           [l EXCEPT !.masked = FALSE, !.irq = IF l.kind = "UIO" THEN "drain" ELSE "snapshot"]
      [] l.irq = "drain" -> [l EXCEPT !.irq = "snapshot"]
      [] l.irq = "snapshot" ->
           [l EXCEPT !.irq = IF ~Pending(l) THEN ReturnIRQ(l)
                             ELSE IF bug \in {"WakeFirst", "NoMask"} THEN "wake"
                             ELSE "mask"]
      [] l.irq = "mask" -> [l EXCEPT !.enabled = FALSE, !.masked = TRUE, !.irq = "wake"]
      [] l.irq = "wake" ->
           [l EXCEPT !.wake = @ \/ l.registered, !.registered = FALSE,
                     !.earlyWake = @ \/ ~l.masked,
                     !.irq = IF bug = "WakeFirst" THEN "lateMask" ELSE ReturnIRQ(l)]
      [] l.irq = "lateMask" -> [l EXCEPT !.enabled = FALSE, !.irq = ReturnIRQ(l)]
      [] l.irq = "rearm" -> [l EXCEPT !.irq = "idle"]
      [] OTHER -> l
=============================================================================
