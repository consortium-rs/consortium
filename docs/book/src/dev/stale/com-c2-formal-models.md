# COM-C2 Formal Models of the IPC Protocols: Implementation Plan

> **Archived.** Every item is done (2026-12-26). See [formal checks](../communication/formal.md) for current coverage.

_Written 2026-12-19, before implementation, against `518f423e`. Item COM-C2 of the
[roadmap](../roadmap/archive/2026/communication.md#com-c-prospective)._

Host tests run the interleavings we thought of. The bugs that have cost board time here were
the others: a doorbell edge lost between a check and a wait, and a handshake completed by an
earlier run's answer ([re-run state](../verification/rerun-state.md)). This plan checks every
interleaving of small models, and every input of the framing code up to a bound.

**Delivered 2026-12-26.** [PR #132](https://github.com/consortium-rs/consortium/pull/132)
implemented COM-C2.1–7. See [formal verification](../communication/formal.md) for current
coverage and assumptions.

## Delivered scope

- TLC checks the memory handshake, slots, acknowledgement and restart.
- Loom explores wait and interrupt interleavings.
- Kani checks UART and CAN framing and slot bounds within the documented limits.
- Stateright exercises production Rust handshake decisions.
- CI checks model links and verifies that the tools detect seeded defects.

**It is not a safety certificate.** A model check says the design has a property under the
model's assumptions. The plan writes those assumptions down next to each result.

## Baseline before implementation

Checked in the workspace at `518f423e`. None of TLA+, Kani, `loom`, `shuttle` or `proptest` is
used in our code or CI.

| Part             | Code                                                               | Tested today                                             |
| ---------------- | ------------------------------------------------------------------ | -------------------------------------------------------- |
| Slots, handshake | `slot.rs`, `descriptor.rs`, `transport.rs` in the memory transport | Heap-backed regions, fake doorbells, restart cases       |
| Waiting          | `consortium_core::wait::park_until`                                | One chosen race, through `RacyDoorbell`                  |
| Type-A doorbells | `consortium_core::bell` (`LineWait`, `service_interrupt`)          | `FakeBell`, one interleaving per test, one threaded test |
| UART framing     | `frame.rs`: COBS, CRC, deframer                                    | Examples: garbage, overflow, truncation                  |
| FDCAN framing    | `frame.rs`: segmenter, reassembler, control frames                 | Examples: gaps, orphans, padding                         |

Reading the code for this plan and for [COM-C1](../communication/com-e5-zero-copy.md) already raised three
questions that the models should settle:

1. **Slot ordering.** No fence separates the payload copy from the `FLAG_VALID` store, or the
   `FLAG_VALID` load from the copy out. A receiver scanning at the wrong moment can fail the
   CRC on a good message.
2. **Nonces that repeat.** Without `std`, a session nonce is the previous one plus one, read
   from the shared window. If the window was zeroed in between, the next nonce is 1 again. Can
   a side then take an old session for the current one?
3. **What "busy" means.** Doorbells differ: IPCC reports `Busy` while the last ring is
   unconsumed, and MU drops a duplicate. Linux's IPCC driver frees the channel only after its
   handler has run ([COM-B1](com-b1-rpmsg.md)). Is a ring ever skipped when the peer has
   already looked at memory for the last time?

## Decisions

The first is from the roadmap. The rest are proposed here.

1. **Safety properties come first** (decided 2026-12-11).
2. **The first property is: a receiver never accepts a message that its peer did not send,
   whole, in the current session, and never accepts one twice.** Corruption, repetition and
   insertion are among the communication faults that functional-safety standards ask a design
   to address. It is also a safety property in the formal sense, so it needs no fairness
   assumption.
3. **TLA+ with TLC for the protocols,** not P. The protocol is two state machines over
   shared memory, which is what TLA+ describes directly. P is built around machines that
   exchange messages, so the shared window would itself have to be modeled as one.
4. **One tool per question.** TLA+ checks the design, Stateright checks production Rust
   state transitions, litmus tests check memory ordering, `loom` checks the real wait code,
   and Kani checks the real framing code.
5. **Every check must be able to fail.** Each has at least one seeded bug that it has to
   catch, run in CI next to the good case.
6. **Small bounds, stated.** Two sides, one slot per direction, up to three messages and two
   restarts in the CI run. Larger bounds run by hand.

## COM-C2.1 The slot and handshake model

Implemented for CIPC v2. See [running formal checks](../communication/formal.md) for setup,
checked bounds, regression cases and assumptions about restarts.

_Files:_ `formal/tla/Memory.tla` with one `.cfg` per configuration; `formal/README.md`.

**State:** the descriptor words, both slots, each side's program counter and recorded
sessions, the doorbell lines, and a history of what was sent and accepted, which only the
properties read.

**Steps** are single shared-memory accesses, not whole functions. `slot::write` is therefore
at least four steps, and the peer can run between any two.

**Memory ordering.** TLC runs steps in order, while hardware need not. The model gives each
side a set of pending writes, drained in any order unless a fence step or the same address
orders them. The reading side gets the same treatment for reads that are not separated by a
fence. This is coarser than Arm's rules: it allows at least the reorderings that we care
about. COM-C2.3 checks the fences against the real model.

**Restart** can strike a side at any step. It loses its private state. Shared memory stays as
it was, and the Linux side may also zero the window, as it does today when it opens it.

| Property                                                                   | Kind     |
| -------------------------------------------------------------------------- | -------- |
| Every accepted message was sent by the peer, whole, in the current session | Safety   |
| No message is accepted twice                                               | Safety   |
| No accepted message overtakes an earlier one                               | Safety   |
| A slot is written only while its sender owns it                            | Safety   |
| When both sides are connected, they agree on the two session nonces        | Safety   |
| `send_acked` returns success only if the peer consumed that message        | Safety   |
| If both sides keep running and stop restarting, both leave `connect`       | Liveness |
| A sent message is accepted or the sender learns of a restart               | Liveness |

Payload bytes are abstract: a message is a number and a slot holds it whole, torn, or stale.
The CRC is modeled as always catching a torn payload, so the model also counts how often it
has to. With correct fences the answer should be never.

_Evidence:_ TLC finishes with no violation in the CI bounds. The seeded bugs are found: the
flag stored before the payload, the fences removed, the handshake without nonces, and slot
headers not cleared on reconnect. The three questions above are answered in the README, and
a real bug found is fixed with a host test that reproduces it.

## COM-C2.2 Waiting and acknowledgement

See [the wait and acknowledgement checks](../communication/formal.md#com-c22-waiting-and-acknowledgement)
for the model bounds, reproducible failures and two fixes.

_Files:_ `formal/tla/Wait.tla`, and the acknowledgement steps in `Memory.tla`.

`Wait.tla` models `park_until`, `LineWait` and the interrupt service over one doorbell line,
with a variant for each block's behavior: IPCC with `Busy`, MU general interrupts, MU
receive-full lines, and the Linux path through UIO.

| Property                                                                  | Kind     |
| ------------------------------------------------------------------------- | -------- |
| A waiter is never parked forever while its condition is true              | Liveness |
| A cancelled wait does not consume the signal                              | Safety   |
| The interrupt is not re-entered without end while no task runs            | Liveness |
| An acknowledged sender wakes whether the message was accepted or rejected | Liveness |

The known deadlock, with both peers awaiting acknowledgement and neither receiving, is in the
documentation as a limit. The model should find it. A configuration in which both receive
halves run must be free of it.

_Evidence:_ no violation for any block. Seeded bugs found: no second check after arming, waking
before masking, acknowledging on arm, and acknowledging on cancel.

## COM-C2.3 Memory ordering on Arm

See [the AArch64 cases and their limits](../communication/formal.md#com-c23-aarch64-memory-ordering)
for the checked instructions, setup and results.

_Files:_ `formal/litmus/*.litmus`.

Two or three litmus tests for `herd7` with Arm's published AArch64 model: publish then
consume, consume then reuse, and the handshake's magic word. Each has a form with the fences
that the code compiles to, where the bad outcome must be impossible, and one without, where it
must be possible.

This covers Normal memory between observers that follow the A-profile model. It does not cover
the Cortex-M side, Device memory, or cache maintenance on the non-coherent path. Those
remain arguments in comments, with a reference to the architecture manual, and the README
lists them as assumptions.

_Evidence:_ the expected result for each file is checked in, and CI compares.

## COM-C2.4 `loom` on the wait path

Implemented. See [running loom](../communication/formal.md#com-c24-wait-paths-with-loom) for the bound and counterexamples.

_Files:_ a `sync` module in `consortium-core` that names the atomics, fence, waker and lock;
`tests/loom_wait.rs`.

`loom` runs real Rust code over every interleaving that its memory model allows, if the code
uses `loom`'s types. Under `cfg(loom)` the `sync` module re-exports those, including
`loom::future::AtomicWaker`, since the `atomic-waker` crate has no `loom` support of its own.
Normal builds are unchanged.

- `LineWait` and `service_interrupt` over a `FakeBell` whose registers are `loom` atomics:
  ring against register, cancel against ring, two lines at once.
- `park_until` with a doorbell that stores no permit, against a peer that writes memory and
  rings. This is the `RacyDoorbell` case without choosing the moment.
- `GpioSignal`, which has the same shape with a pending flag.

The slot code stays out. It uses volatile accesses to a raw window, which `loom` cannot see.
COM-C2.1 and COM-C2.3 cover it. `loom` also explores its own waker, not the `atomic-waker`
crate, so that crate's correctness is an assumption.

_Evidence:_ the suites pass with a stated preemption bound, and each seeded bug from COM-C2.2
that exists in this code fails.

## COM-C2.5 Kani on the framing code

See [running Kani](../communication/formal.md#com-c25-framing-and-slot-bounds) for setup, actual bounds and assumptions.

_Files:_ `#[cfg(kani)] mod proofs` beside each `frame.rs` and the memory transport's `slot.rs`.

| Code                   | Proved for every input within the bound                                      |
| ---------------------- | ---------------------------------------------------------------------------- |
| UART `Deframer::push`  | No panic and no write outside the accumulator, for any byte from any state   |
| UART encode and decode | The decoded payload equals the sent one; the encoding fits `max_frame_len`   |
| UART `decode_frame`    | No panic on arbitrary bytes                                                  |
| FDCAN reassembler      | No panic on any frame from any valid state; the length never exceeds the MTU |
| FDCAN segmenter        | Reassembly returns the payload, for classic CAN and for FD with padding      |
| `slot::try_read`       | No read outside the slot for any header contents                             |

Round trips are bounded to a few dozen bytes, which crosses every segment boundary of classic
CAN but not COBS's 254-byte block. That one gets its own proof of the block step, or
stays an ordinary test if Kani cannot finish it. CRC computation is expensive for a solver, so
round-trip proofs replace it with a stub that returns the same arbitrary value for the same
input. The stub is listed as an assumption. COBS itself comes from a dependency and is proved
only through our use of it.

Kani does not check concurrency, and these proofs do not claim it.

_Evidence:_ all proofs complete in CI time. Seeded bugs fail: an off-by-one in the overflow
check, and a sequence number that is not compared.

## COM-C2.6 CI and keeping models true

[Model links and evidence](../communication/formal.md#com-c26-model-links-and-evidence) records the local
checks and revision reporting. The draft PR ran the negative controls in CI and the merged revision passed again.

- A `just formal` recipe runs everything. Each tool has its own recipe, and its version is
  pinned with a checksum: the TLA+ tools jar, Kani, and `herd7`.
- A separate `formal.yml` workflow runs when the covered files or `formal/` change, and weekly.
  It is not a required check until it has been stable for a month.
- **Drift is the main danger.** Each TLA+ action names the function and step it stands for, and
  those functions carry a comment pointing back. A lint fails when a named function no longer
  exists. A change to a covered file without a change under `formal/` gets a reminder in the PR
  template, not a failure.
- `formal/README.md` holds the table that a safety case would cite: property, tool, bounds,
  assumptions, the code it covers, and the date and commit of the last change.

_Evidence:_ [The draft PR run](https://github.com/consortium-rs/consortium/actions/runs/51915057113)
checked seeded faults inside the jobs. A missing expected failure fails the job.
The workflow itself passed.

## COM-C2.7 Check production Rust transitions with Stateright

See the [bounded search and cost comparison](../communication/formal.md#com-c27-production-handshake).
The production decisions live in `handshake.rs`. The standalone checker lives in
`formal/stateright`.

Start with the two `Connect` implementations in `consortium-ipc-memory/src/transport.rs`.
Extract their decisions into an allocation-free `no_std` state machine. The transport
executes its actions against the shared window and doorbells. A host-only Stateright
harness calls the same Rust transition functions against simulated memory and lines.
Keep Stateright out of firmware dependencies.

1. Allow a scheduling choice at each shared access. Exercise both boot orders, a retained
   or zeroed window, repeated nonces and up to two restarts under the
   [COM-C2.1 assumptions](../communication/formal.md).
2. Check session agreement and nonce echoes against independent predicates corresponding
   to `Agreement` and `Echo` in `Memory.tla`. Keep safety checks in both tools. TLC also
   checks eventual connection and delivery under explicit fairness assumptions.
3. Run the bounded search and a seeded missing nonce comparison in the `formal` workflow.
   Require both checkers to catch the stale echo. Replay the erased-echo regression
   in the Rust host tests and retain `LostEcho` as a TLC liveness check.

_Evidence:_ record explored bounds, counterexamples and the production functions exercised.
Compare firmware size, stack usage and transport throughput before and after extraction on
the same target and build profile. Review those results before extending the harness to
slot ownership and acknowledgement. The safety result covers Rust decisions under the
modeled observations. Arm ordering, raw memory accesses and interrupt behavior still
need separate verification.

## Order and size

| Item       | Needs              | Size   |
| ---------- | ------------------ | ------ |
| `COM-C2.1` | —                  | Large  |
| `COM-C2.2` | C2.1               | Medium |
| `COM-C2.3` | —                  | Small  |
| `COM-C2.4` | —                  | Medium |
| `COM-C2.5` | —                  | Medium |
| `COM-C2.6` | First of C2.1–C2.5 | Small  |
| `COM-C2.7` | C2.1               | Medium |

Start with C2.1 for the first property only, without acknowledgement, and add CI for it. That
gives a usable result early. C2.5 needs no protocol knowledge and is the best piece to hand to
someone else. C2.3 belongs with the fence fix in `COM-C1.1`.

New protocol work should extend the model first: the CIPC v3 layout and loans of `COM-C1`,
a deeper slot ring if it comes, and the vrings of `COM-B1` as a model of their own.

## Risks

- **A wrong model proves the wrong thing.** Single-access steps, seeded bugs and the mapping to
  functions reduce that. A second person should read `Memory.tla` against the code.
- **State explosion.** Restarts and reordering multiply. Split the handshake from the data
  phase if the CI configuration exceeds about ten minutes.
- **Tool upkeep.** Kani pins its own Rust toolchain, and may lag ours. It is run by its own
  recipe, so a lag there does not block other work.

## Open questions

- Does a particular standard matter to a user, such as ISO 26262 or IEC 61508? It would fix
  the wording of the properties and the evidence format. The fault names in decision 2 need to
  be checked against its text.
- Should the model cover three parties? The protocol is strictly between two, so the plan says
  no, and lets two links be two instances.
