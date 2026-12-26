------------------------------ MODULE Memory ------------------------------
EXTENDS Naturals, Sequences, FiniteSets, Line

CONSTANTS Messages, Restarts, Directions, Ack, Bug
Sides == {"P", "S"}
VARIABLES h, slot, tx, rx, history, resets
vars == <<h, slot, tx, rx, history, resets>>

\* h contains descriptor words, local handshake registers and pending lines.
Window == [magic |-> FALSE, p |-> 0, s |-> 0, ack |-> 0, confirm |-> 0]
Primary == [pc |-> "nonce", p |-> 0, s |-> 0]
Secondary == [pc |-> "nonce", p |-> 0, s |-> 0]
Up == h.a.pc = "up" /\ h.b.pc = "up"
Body == {"len", "lo", "hi", "crc"}
Empty == [k \in Body |-> 0]
Free == [flag |-> "free", body |-> Empty]
Sender == [pc |-> "idle", n |-> 0, pending |-> {}]
Reader == [pending |-> Body \cup {"flag"}, buf |-> Empty]
Log == [sent |-> <<>>, accepted |-> <<>>, consumed |-> {}, success |-> {},
        rejects |-> 0, overwrite |-> FALSE, noticed |-> 0]
Init ==
    /\ h = [w |-> Window, a |-> Primary, b |-> Secondary, lines |-> {}]
    /\ slot = [i \in Sides |-> Free]
    /\ tx = [i \in Sides |-> Sender]
    /\ rx = [i \in Sides |-> Reader]
    /\ history = [i \in Sides |-> Log]
    /\ resets = 0

\* transport.rs Primary::connect, including publish_descriptor's release
\* of magic. Equal layouts and fingerprints throughout. Clear one flags
\* word at a time. Other header fields are dead until the next publication.
A(pc) == [h EXCEPT !.a.pc = pc]
B(pc) == [h EXCEPT !.b.pc = pc]
\* Rust: ipc-memory/transport:connect ipc-memory/handshake:advance ipc-memory/handshake:publication ipc-memory/descriptor:publish_descriptor
PrimaryStep ==
    LET a == h.a  w == h.w IN
    CASE a.pc = "nonce" -> h' = [A("invalidate") EXCEPT !.a.p = w.p + 1]
      [] a.pc = "invalidate" -> h' = [A("publish") EXCEPT !.w.magic = FALSE]
      [] a.pc = "publish" -> h' = [A("unconfirm") EXCEPT !.w.p = a.p]
      [] a.pc = "unconfirm" -> h' = [A("unack") EXCEPT !.w.confirm = 0]
      [] a.pc = "unack" -> h' = [A("P") EXCEPT !.w.ack = 0]
      [] a.pc \in Sides -> h' = A(IF a.pc = "P" THEN "S" ELSE "magic")
      [] a.pc = "magic" -> h' = [A("ring") EXCEPT !.w.magic = TRUE]
      [] a.pc = "ring" -> h' = [A("ack") EXCEPT !.lines = @ \cup {"S"}]
      [] a.pc = "ack" -> /\ (w.ack = a.p \/ (Bug = "NoNonce" /\ w.ack # 0))
                          /\ h' = A("readS")
      [] a.pc = "readS" -> h' = IF w.s = 0 THEN A("ack") ELSE
                              [A("confirm") EXCEPT !.a.s = w.s, !.lines = @ \ {"P"}]
      [] a.pc = "confirm" -> h' = [A("notify") EXCEPT !.w.confirm = a.s]
      [] a.pc = "notify" -> h' = [A("up") EXCEPT !.lines = @ \cup {"S"}]
      [] a.pc = "up" -> /\ w.s # a.s
                        /\ h' = [h EXCEPT !.a = Primary]

\* Secondary::connect. Acquire magic, revalidate after accept_descriptor,
\* release ACK after the session store. Recheck the echo even on nonce reuse.
\* Rust: ipc-memory/transport:connect ipc-memory/handshake:advance ipc-memory/handshake:echo ipc-memory/descriptor:accept_descriptor ipc-memory/descriptor:commit_descriptor
SecondaryStep ==
    LET b == h.b  w == h.w IN
    CASE b.pc = "nonce" -> h' = [B("magic") EXCEPT !.b.s = w.s + 1]
      [] b.pc = "magic" -> /\ w.magic
                            /\ h' = B("readP")
      [] b.pc = "readP" -> h' = [B("validate") EXCEPT !.b.p = w.p]
      [] b.pc = "validate" -> h' = B(IF w.magic THEN "check" ELSE "magic")
      [] b.pc = "check" -> h' = B(IF w.p = b.p /\ b.p # 0 THEN "echo" ELSE "magic")
      [] b.pc = "echo" -> h' = [B("ack") EXCEPT !.w.s = b.s, !.lines = @ \ {"S"}]
      [] b.pc = "ack" -> h' = [B("ring") EXCEPT !.w.ack = b.p]
      [] b.pc = "ring" -> h' = [B("checkP") EXCEPT !.lines = @ \cup {"P"}]
      [] b.pc = "checkP" -> h' = B(IF w.p = b.p THEN "checkMagic" ELSE "magic")
      [] b.pc = "checkMagic" -> h' = B(IF w.magic THEN "checkS" ELSE "magic")
      [] b.pc = "checkS" -> h' = B(IF Bug = "LostEcho" \/ w.s = b.s THEN "checkAck" ELSE "magic")
      [] b.pc = "checkAck" -> h' = B(IF Bug = "LostEcho" \/ w.ack = b.p THEN "confirm" ELSE "magic")
      [] b.pc = "confirm" ->
          \/ /\ w.confirm = b.s
             /\ h' = [B("up") EXCEPT !.lines = @ \ {"S"}]
          \/ /\ w.confirm # b.s /\ "S" \in h.lines
             /\ h' = [B("checkP") EXCEPT !.lines = @ \ {"S"}]
      [] b.pc = "up" -> /\ (~w.magic \/ w.p # b.p \/ w.s # b.s)
                        /\ h' = [h EXCEPT !.b = Secondary]

Handshake ==
    /\ UNCHANGED <<tx, rx, resets>>
    /\ \/ /\ PrimaryStep
          /\ slot' = IF h.a.pc \in Sides /\ Bug # "KeepHeaders"
                     THEN [slot EXCEPT ![h.a.pc].flag = "free"] ELSE slot
       \/ /\ SecondaryStep
          /\ UNCHANGED slot
    \* A surviving sender only learns of a restart when Link::restarted
    \* takes it out of the connected state.
    /\ history' = [j \in Sides |->
         IF (IF j = "P" THEN h.a.pc = "up" /\ h'.a.pc = "nonce"
                         ELSE h.b.pc = "up" /\ h'.b.pc = "nonce")
         THEN [history[j] EXCEPT !.noticed = resets] ELSE history[j]]

\* A supervisor quiesces traffic on reset. The surviving connect continues.
\* P is the opener in the zeroing run. Pending stores may already have
\* drained in any subset before the crash. IDs never repeat across boots.
\* Rust: ipc-memory/transport:restarted
Restart(i, zero) ==
    /\ resets < Restarts /\ (zero => i = "P")
    /\ resets' = resets + 1
    /\ h' = [h EXCEPT !.w = IF zero THEN Window ELSE @,
                      !.a = IF i = "P" THEN Primary ELSE @,
                      !.b = IF i = "S" THEN Secondary ELSE @]
    /\ slot' = IF zero THEN [j \in Sides |-> Free] ELSE slot
    /\ tx' = [j \in Sides |-> [Sender EXCEPT !.n = tx[j].n]]
    /\ rx' = [j \in Sides |-> Reader]
    /\ history' = [history EXCEPT ![i].noticed = resets']

\* acquire_tx_slot, slot::write, notify_peer, send_acked_bytes.
\* Each pending address drains once. The release orders VALID after Body.
Peer(i) == IF i = "P" THEN "S" ELSE "P"
\* Rust: ipc-memory/transport:acquire_tx_slot ipc-memory/slot:write ipc-memory/transport:try_send_bytes
Send(i) ==
    LET t == tx[i]  q == slot[i] IN
    /\ UNCHANGED <<rx, resets>>
    /\ CASE t.pc = "idle" ->
              /\ t.n < Messages /\ q.flag # "valid"
              /\ tx' = [tx EXCEPT ![i] = [pc |-> "write", n |-> t.n + 1,
                                          pending |-> Body \cup {"flag"}]]
              /\ history' = [history EXCEPT ![i].sent = Append(@, resets)]
              /\ UNCHANGED <<slot, h>>
         [] t.pc = "write" ->
              /\ \E k \in t.pending :
                   /\ CASE Bug = "EarlyFlag" -> ("flag" \in t.pending => k = "flag")
                        [] Bug = "NoFence" -> TRUE
                        [] OTHER -> (k = "flag" => t.pending = {"flag"})
                   /\ slot' = IF k = "flag" THEN [slot EXCEPT ![i].flag = "valid"]
                              ELSE [slot EXCEPT ![i].body[k] = t.n]
                   /\ tx' = [tx EXCEPT ![i].pending = @ \ {k},
                                       ![i].pc = IF t.pending = {k} THEN "ring" ELSE "write"]
              /\ history' = [history EXCEPT ![i].overwrite = @ \/ q.flag = "valid"]
              /\ UNCHANGED h
         [] t.pc = "ring" ->
              /\ h' = [h EXCEPT !.lines = @ \cup {Peer(i)}]
              /\ tx' = [tx EXCEPT ![i].pc = IF Ack THEN "wait" ELSE "idle"]
              /\ UNCHANGED <<history, slot>>
         [] t.pc = "wait" ->
              /\ q.flag = "consumed"
              /\ history' = [history EXCEPT ![i].success = @ \cup {t.n}]
              /\ tx' = [tx EXCEPT ![i].pc = "idle"]
              /\ UNCHANGED <<slot, h>>

\* scan_once / slot::try_read. Without acquire, reads can precede VALID.
\* A perfect CRC rejects a mixture of generations, but not a stale whole.
Whole(b) == \A k \in Body : b[k] = b.lo
\* Rust: ipc-memory/transport:scan_once ipc-memory/slot:try_read
Receive(i) ==
    LET r == rx[i]  q == slot[i]  b == r.buf IN
    /\ UNCHANGED <<tx, resets>>
    /\ IF r.pending # {} THEN
         /\ \E k \in r.pending :
              /\ IF k = "flag" THEN q.flag = "valid"
                 ELSE Bug = "NoFence" \/ "flag" \notin r.pending
              /\ rx' = [rx EXCEPT ![i].pending = @ \ {k},
                                  ![i].buf = IF k = "flag" THEN @ ELSE [@ EXCEPT ![k] = q.body[k]]]
         /\ UNCHANGED <<slot, history, h>>
       ELSE
         /\ slot' = [slot EXCEPT ![i].flag = IF Whole(b) THEN "consumed" ELSE "error"]
         /\ history' = IF Whole(b) THEN
               [history EXCEPT ![i].accepted = Append(@, <<b.lo, resets>>),
                               ![i].consumed = @ \cup {b.lo}]
            ELSE [history EXCEPT ![i].rejects = @ + 1]
         /\ rx' = [rx EXCEPT ![i] = Reader]
         /\ h' = [h EXCEPT !.lines = @ \ {Peer(i)}]

Traffic(i) == Up /\ i \in Directions /\ (Send(i) \/ Receive(i))
Next == Handshake \/ (\E i \in Sides : Traffic(i) \/ \E z \in BOOLEAN : Restart(i,z))
Spec == Init /\ [][Next]_vars /\ WF_vars(Handshake /\ PrimaryStep)
        /\ WF_vars(Handshake /\ SecondaryStep)
        /\ \A i \in Directions : WF_vars(Traffic(i))

Agreement == Up => h.a.p = h.b.p /\ h.a.s = h.b.s /\ h.a.p = h.w.p /\ h.b.s = h.w.s
Echo == h.a.pc = "readS" => h.w.ack = h.a.p
Authentic == \A i \in Sides :
    LET l == history[i] IN \A j \in DOMAIN l.accepted :
        LET m == l.accepted[j] IN m[1] \in DOMAIN l.sent /\ l.sent[m[1]] = m[2]
Once == \A i \in Sides : Cardinality(history[i].consumed) = Len(history[i].accepted)
Ordered == \A i \in Sides : LET a == history[i].accepted IN
    \A j \in 2..Len(a) : a[j-1][1] < a[j][1]
Owned == \A i \in Sides : ~history[i].overwrite
Acked == \A i \in Sides : history[i].success \subseteq history[i].consumed
NoTears == \A i \in Sides : history[i].rejects = 0
Connects == <>[]Up
\* Finite sends and resets: eventually every issued ID stays resolved.
Delivery == <>[](\A i \in Directions : LET l == history[i] IN
                  \A n \in DOMAIN l.sent : n \in l.consumed \/ l.noticed > l.sent[n])

\* COM-C2.2. Start after a successful Connect. Collapse the ordered body
\* copies above to one publication and one CRC verdict. Expand the wait
\* for each requested acknowledgement with the same line as Wait.tla.
\* i indexes the sender: its peer drains slot[i] and rings tx[i].line.
AckInit ==
    /\ Ack /\ Restarts = 0
    /\ resets = 0 /\ h = [lines |-> {}]
    /\ \E block \in {"IPCC", "GI", "RF", "UIO"} :
         tx = [i \in Sides |-> [pc |-> "publish", n |-> 0, line |-> NewLine(block)]]
    /\ slot = [i \in Sides |-> "free"]
    /\ rx = [i \in Sides |-> "scan"]
    /\ history = [i \in Sides |-> [drained |-> <<>>, returned |-> <<>>]]

\* send_acked_bytes: choose a free slot, publish, notify, then park_until.
\* An acknowledgement can arrive before the first check or after return.
\* Rust: ipc-memory/transport:send_acked_bytes ipc-memory/slot:write
AckSender(i) ==
    LET t == tx[i]  l == t.line  q == slot[i] IN
    /\ CanRun(l, Bug)
    /\ UNCHANGED <<rx, resets>>
    /\ CASE t.pc = "publish" ->
              /\ t.n < Messages /\ q # "valid"
              /\ slot' = [slot EXCEPT ![i] = "valid"]
              /\ tx' = [tx EXCEPT ![i].n = @ + 1, ![i].pc = "notify",
                                  ![i].line = DropLine(l, "check", Bug)]
              /\ UNCHANGED <<history, h>>
         [] t.pc = "notify" ->
              /\ h' = [h EXCEPT !.lines = @ \cup {Peer(i)}]
              /\ tx' = [tx EXCEPT ![i].pc = "wait"]
              /\ UNCHANGED <<history, slot>>
         [] t.pc = "wait" ->
              LET next == PollLine(l, q \in {"consumed", "error"}, Bug) IN
              /\ next # l
              /\ tx' = [tx EXCEPT ![i].line = next,
                                  ![i].pc = IF next.pc = "done" THEN "publish" ELSE "wait"]
              /\ history' = IF next.pc # "done" THEN history ELSE
                   [history EXCEPT ![i].returned =
                      Append(@, IF q = "error" THEN "PeerIntegrityError" ELSE "Ok")]
              /\ UNCHANGED <<slot, h>>

\* scan_once: an independent receiver may scan before the data ring.
\* An unsplit endpoint instead receives only after its own send returns.
\* Rust: ipc-memory/transport:scan_once ipc-memory/slot:try_read
AckReceiver(i) ==
    /\ UNCHANGED resets
    /\ (Bug # "Unsplit" \/ Len(history[Peer(i)].returned) = Messages)
    /\ CASE rx[i] = "scan" ->
              /\ slot[i] = "valid"
              /\ \E valid \in BOOLEAN :
                   /\ slot' = [slot EXCEPT ![i] = IF valid THEN "consumed" ELSE "error"]
                   /\ history' = [history EXCEPT ![i].drained =
                                      Append(@, IF valid THEN "Ok" ELSE "PeerIntegrityError")]
                   /\ rx' = [rx EXCEPT ![i] = IF ~valid /\ Bug = "SilentCRC"
                                              THEN "scan" ELSE "ring"]
              /\ h' = [h EXCEPT !.lines = @ \ {Peer(i)}]
              /\ UNCHANGED tx
         [] rx[i] = "ring" ->
              /\ tx' = [tx EXCEPT ![i].line = Ring(@)]
              /\ rx' = [rx EXCEPT ![i] = IF Bug = "RawRing" /\ Busy(tx[i].line)
                                         THEN "failed" ELSE "scan"]
              /\ UNCHANGED <<slot, history, h>>
         [] OTHER -> FALSE

\* Rust: core/bell/mod:service
AckIRQ(i) ==
    /\ tx' = [tx EXCEPT ![i].line = Service(@, Bug)]
    /\ tx' # tx
    /\ UNCHANGED <<slot, history, rx, h, resets>>

AckComplete == \A i \in Directions :
    Len(history[i].returned) = Messages /\ rx[i] = "scan"
AckNext ==
    \/ \E i \in Directions : AckSender(i) \/ AckReceiver(i) \/ AckIRQ(i)
    \/ AckComplete /\ UNCHANGED vars
AckSpec ==
    /\ AckInit /\ [][AckNext]_vars
    /\ \A i \in Directions :
          /\ WF_vars(AckSender(i)) /\ WF_vars(AckReceiver(i)) /\ WF_vars(AckIRQ(i))

AckResults == \A i \in Directions : LET log == history[i] IN
    /\ Len(log.returned) <= Len(log.drained)
    /\ \A n \in DOMAIN log.returned : log.returned[n] = log.drained[n]
NoBusyFailure == \A i \in Directions : rx[i] # "failed"
AckProgress == <>AckComplete
=============================================================================
