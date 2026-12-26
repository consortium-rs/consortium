------------------------------- MODULE Wait --------------------------------
EXTENDS Line
CONSTANTS Blocks, Bug
VARIABLES line, publication, stray, cancelled
vars == <<line, publication, stray, cancelled>>

Init ==
    /\ \E b \in Blocks : line = NewLine(b)
    /\ publication = "empty" /\ stray = FALSE /\ cancelled = FALSE

\* Publication precedes notification. Allow one unrelated ring at any step,
\* including before the waiter starts and while a prior signal is pending.
\* Rust: ipc-memory/slot:write
Publish ==
    /\ publication = "empty" /\ publication' = "visible"
    /\ UNCHANGED <<line, stray, cancelled>>
\* Rust: core/bell/mod:notify_peer
Notify ==
    /\ publication = "visible" /\ publication' = "sent"
    /\ line' = Ring(line)
    /\ UNCHANGED <<stray, cancelled>>
\* Rust: core/bell/mod:ring
Stray ==
    /\ ~stray /\ stray' = TRUE /\ line' = Ring(line)
    /\ UNCHANGED <<publication, cancelled>>
\* Rust: core/bell/mod:drop
Cancel ==
    /\ ~cancelled /\ CanRun(line, Bug) /\ line.pc = "sleep"
    /\ (Bug = "StaleMask" \/ line.irq # "mask")
    /\ cancelled' = TRUE /\ line' = DropLine(line, "check", Bug)
    /\ UNCHANGED <<publication, stray>>
\* Rust: core/wait:park_until
Task ==
    /\ CanRun(line, Bug) /\ line' = PollLine(line, publication # "empty", Bug)
    /\ UNCHANGED <<publication, stray, cancelled>>
\* Rust: core/bell/mod:service runtime-app/irq:irq_loop
IRQ ==
    /\ line' = Service(line, Bug)
    /\ UNCHANGED <<publication, stray, cancelled>>
Next == Publish \/ Notify \/ Stray \/ Cancel \/ Task \/ IRQ
Spec == Init /\ [][Next]_vars /\ WF_vars(Publish) /\ WF_vars(Notify)
        /\ WF_vars(IRQ) /\ WF_vars(Task)

SignalPreserved == line.owed => Pending(line)
MaskBeforeWake == ~line.earlyWake
NoFalseReady == line.pc = "done" => publication # "empty"
Completion == (publication # "empty") ~> (line.pc = "done")
Quiescence == <>[](line.irq = "idle" /\ ~Asserted(line))
=============================================================================
