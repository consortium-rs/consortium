# SUP-R2–R4 and COM-A2 implementation plan

> **Archived.** Completed implementation plan. The remaining work is in the [INT-A plan](../verification/int-a-warm-resets.md).

Done (2026-12-18).

When this was planned, the baseline shipped CIPC v1. SUP-R2 depends on the SUP-R1 session exchange, so
implement that prerequisite in the same wire revision as COM-A2. Deploy both peers
together. Keep the descriptor and slot boundaries fixed.

1. Add recursive const schemas (a `Schema` trait, implemented by the IpcSafe derive
   and derivable alone). Combine ordered message
   schemas, codec format and MTU in core. Check generated memory channels during
   connect and exchange a framed hello on UART and CAN. Test incompatible peers.
2. Publish fresh sessions, clear stale slots and confirm both nonces with predicate
   waits. Retain session identity across split, reject mixed halves and surface peer
   restarts before delivery. Exercise reconnect in melt-pot and heap-backed tests.
3. Re-arm UIO before waiting and service registrations immediately. Verify generated
   binding order and exercise startup with socket pairs.
4. Advance the CDBG epoch at initialization, emit it first and resynchronize readers.
   Gate remoteproc startup on a fresh epoch where the application starts firmware.
5. Run focused Linux host tests, firmware checks where available, formatting and
   diff review. Keep hardware reruns and evidence collection in SUP-R5.
