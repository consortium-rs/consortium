# Checking CIPC protocols and production Rust

Run `just formal` from the repository root after setup. Use `just formal-tla`
for protocol interleavings, `just formal-herd` for AArch64 memory ordering,
`just formal-loom` for Rust wait paths, `just formal-kani` for framing or
`just formal-stateright` for the Rust handshake. Each suite includes negative
controls. `just formal-drift` checks the model references without a Rust build.

## Install the tools

Run these commands on the host. On macOS with Homebrew, use

```sh
brew install just openjdk@21 opam pkgconf gmp
just linux-image-full  # once for Rust checks, if the full Linux image is missing
just setup-tla
just setup-herd
just setup-kani
just formal
```

On Linux or WSL install `just`, Python 3, rustup, OpenJDK 21, Bash, curl, `shasum`, opam 2.x,
a C build toolchain, pkg-config and GMP headers. On Ubuntu the build packages
include `build-essential`, `libdigest-sha-perl`, `pkg-config` and `libgmp-dev`.
Run `just setup-tla`, `just setup-herd`, `just setup-kani` and `just formal`. Each suite can run independently.

### Stateright

Run `just formal-stateright`. The first run downloads the locked dependencies
of the standalone `formal/stateright` workspace, including Stateright 0.31.0.
It needs the repository Rust toolchain and Bash. On macOS the recipe invokes
`just linux-full`. Neither IPC nor firmware depends on Stateright.
The recipe also runs the erased-echo regression with the firmware-style
atomic waker and the Tokio host doorbell.

### Kani

Run `just setup-kani` once, then `just formal-kani` from the repository root.
On macOS build the full Linux image first. Both recipes invoke `just linux-full`
automatically. The release download runs on the host. Linux and WSL run
the recipes directly. The supported Linux architectures are x86_64 and AArch64.

Setup uses Cargo to install `kani-verifier` 0.69.0 with its locked dependencies,
checks the matching release archive against the SHA-256 in `formal/kani.sh`
and installs Rust `beta-2026-12-22` for Kani only. The archive lives in
`.cache/kani/`. The installation lives under `$CARGO_HOME/kani-0.69.0`
(default `~/.cargo/kani-0.69.0`, or the persistent Cargo volume on macOS).
Repeat setup after removing the volume or changing the pin.

### loom

Run `just formal-loom` from the repository root. On macOS this invokes
`just linux-full 'python3 formal/loom.py'` automatically. On Linux and WSL,
Python runs Cargo directly with the repository's pinned Rust toolchain.
Cargo fetches loom 0.7.3 from the lockfile. No global loom installation is needed.

The runner sets `--cfg loom` for the dedicated `loom_wait` test with the
`std,bell,gpio,loom` features and uses `target/formal-loom`. Keep these flags
local to this check. Chip drivers use the normal waker and hardware registers.

### herd7

`just setup-herd` initializes opam if needed without editing shell startup
files. It creates the `consortium-herd` switch with OCaml 4.14.2, checks the
herdtools7 7.59 source SHA-256 against the pin in `formal/herd.sh` and asks
opam to verify the downloads. The first build can take several minutes.
The check uses that switch directly, so shell activation is optional.

To put `herd7` on PATH without activating OCaml in every shell, run the
following with `~/.local/bin` on PATH and no existing `herd7` there.

```sh
mkdir -p ~/.local/bin
ln -s "$(opam var --switch=consortium-herd bin)/herd7" ~/.local/bin/herd7
herd7 -version
herd7 -model aarch64.cat formal/litmus/Magic.litmus
```

### TLC

The launcher
prefers `JAVA_HOME`, then Homebrew's OpenJDK 21 on macOS, then `java` on PATH.
It needs no system Java symlink. Setup downloads the TLA+ tools 1.7.4 jar
from GitHub into `$XDG_DATA_HOME/consortium` (default
`~/.local/share/consortium`). The launcher verifies the pinned SHA-256 before
installation and on every invocation. Repeat runs can work offline. Do not pin
1.8.0: it is a rolling release whose jar changes with every upstream commit.

For a user-wide `tlc` command, with `~/.local/bin` on PATH, run

```sh
mkdir -p ~/.local/bin
install -m 755 formal/tlc ~/.local/bin/tlc
tlc -help
```

Repeat the install after changing the launcher or tool pin. The recipes
always use the repository copy. To inspect a counterexample directly, run

```sh
cd formal/tla
../tlc -config LostEcho.cfg Memory
```

The last two states show the primary waiting for ACK and the secondary waiting
for CONFIRM. Exit 13 is expected here. Increase constants in a copy of a
configuration for larger local checks. Keep TLC's state files out of commits.

### Continuous integration

The `formal` workflow runs six Ubuntu jobs on relevant pull requests, pushes
to main, weekly runs and manual dispatches. The TLC job sets up Temurin 21
and runs `just setup-tla`, `just formal-memory` and `just formal-wait`.
The last two steps together make up `just formal-tla`. Changes to the kernel
wait or doorbell code and Linux IRQ dispatch also trigger this workflow.
The herd job selects the
OCaml 4.14.2 switch created by `ocaml/setup-ocaml` via `HERD_SWITCH`, then
runs `just setup-herd` and `just formal-herd`. The loom job runs
`just formal-loom`, including the seeded failures. Changes to the core crate,
workspace manifest, lockfile or Rust toolchain trigger the workflow.
The Kani job runs `just setup-kani`, `just formal-kani` and the UART block
boundary test and the oversized slot regression. Changes to the UART and
CAN transports also trigger it. The Stateright job runs `just formal-stateright`.
The drift job runs `just formal-drift` and records the revision table in the job
summary. Keep the workflow advisory during the first month of stable runs.

## COM-C2.1 coverage

The model in `formal/tla/Memory.tla` follows the v2 transport in
`crates/consortium-ipc-memory/src`. The source baseline was `31dfd4b9` on
2026-12-26, with the slot fences and lost-echo fix described below.
Each direction has one slot. To keep the state graph small the runs separate
full-duplex traffic from traffic across restarts. The local run completed
with 22,084 distinct states for Handshake, 67,718 for Duplex and 758,786
for Memory. All three passed and all five mutants produced the expected
violations.

| Configuration | Bounds                                                                   | Checks                                                                                  |
| ------------- | ------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- |
| Handshake     | Two sides, up to two restarts at any step                                | Session agreement, echo, eventual connection                                            |
| Duplex        | Three plain sends per side, no restart                                   | Concurrent traffic, including scans before the ring and reuse before the sender returns |
| Memory        | Three acknowledged sends from primary, up to two restarts of either side | All properties, including acknowledgement and delivery across reconnects                |

| TLC property             | Meaning and Rust code                                                                                                                                                 |
| ------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Agreement, Echo          | Both connected sides record the same pair as the window. The primary requires its own nonce back in `transport.rs`'s `Connect` implementations.                       |
| Authentic, Once, Ordered | Every whole message delivered by `scan_once` matches an issued send in the same direction and reset generation. IDs are unique and strictly increasing per direction. |
| Owned, NoTears           | `acquire_tx_slot` and `slot::write` never overwrite a valid slot. `slot::try_read` never has to reject a torn frame.                                                  |
| Acked                    | Every successful `send_acked_bytes` corresponds to a consumed ID.                                                                                                     |
| Connects, Delivery       | Eventually both peers stay connected and each issued send is consumed or its sender detects a restart or itself reboots.                                              |

Message IDs and reset generations are instrumentation. They never decide
whether a frame passes the CRC or a handshake succeeds. A send is recorded
when the writer takes ownership. The two payload fragments, length and CRC
carry the ID of the write that produced them. A perfect CRC rejects mixed
IDs, but a complete old frame still passes. This lets the history detect
stale delivery independently of the CRC. No independent corruption is injected.

## Results and limits

- **Ordering.** Pending writes and reads can drain in any order within a
  fence interval, once per address. Publishing VALID before finishing the
  body violates ownership (`EarlyFlag`). Removing publication and observation
  ordering permits a torn read (`NoFence`). `slot.rs` now releases VALID,
  CONSUMED and integrity failure, and acquires before reading or reusing a
  slot. The model assumes those fences work. It does not establish Arm
  instruction ordering, cache maintenance or Rust pointer validity.
- **Nonce reuse.** A zeroed window can yield nonce 1 twice. The old secondary
  could wait forever after its echo was erased (`LostEcho`). It now checks
  both its session and ACK while waiting and repeats the exchange if needed.
  The firmware-style `restart_and_reconnect` test failed before this change.
  Ignoring the nonce comparison accepts an old answer (`NoNonce`). Retaining
  slot headers permits old-session delivery (`KeepHeaders`). A nonce alone
  does not identify a unique boot.
- **Busy doorbells.** A line is a pending bit. A duplicate ring coalesces
  while that bit remains set. This check assumes receivers continue scanning
  and the handshake rechecks memory. COM-C2.2 checks the wait sequence
  and what happens when a previous acknowledgement is still pending.

The model fixes a compatible descriptor layout and schema. It splits magic,
session, echo, confirmation and slot flag accesses. It abstracts unchanged
layout words, dead header fields and descriptor publication fences. The
nonce generator increments without wrap. The primary can zero the window
on open. Otherwise shared words survive. Reset can interrupt any step.
The surviving handshake continues. Applications must quiesce data operations
on reset, discard unfinished copies and resume traffic after both connects.
The model excludes late writes by a previous application and concurrent
bytewise clearing of a live mapping. It assumes a surviving endpoint checks
for restart and reconnects. The transport alone cannot ensure this.

Safety checks require no fairness. Progress assumes weak fairness for each
handshake and active direction, working notifications and receive halves
that keep draining. Completed finite runs may stutter, so TLC checks temporal
properties instead of treating all terminal states as errors. These are
bounded design checks. Hardware verification remains open.

## COM-C2.2 Waiting and acknowledgement

Run `just formal-wait` after installing TLC. The suite checks both progress
and the expected failure traces. To inspect a particular counterexample,
run one of these commands from `formal/tla`.

```sh
../tlc -config StaleMask.cfg Wait
../tlc -config RawRing.cfg Memory
../tlc -config Unsplit.cfg Memory
```

### What TLC checks

`Line.tla` follows `consortium-core/src/wait.rs` and `bell/mod.rs`.
It separates the first check, waker registration, arming, raw status
sample, acknowledgement, disarming, second check and subsequent polls.
Interrupt service reads status, masks the asserted line and wakes the
registered task. A cancelled wait disarms the line. Only a successful
poll can consume a latched signal.

`Wait.tla` lets publication and notification interleave with those steps.
IPCC reports Busy for an occupied channel, MU GI sets a bit, and MU RF
leaves an existing token in the full register. A duplicate notification
can coalesce in each case. The UIO case puts IPCC behind the kernel mask,
fd drain, concurrent service and re-arm in `consortium-runtime-app/src/irq.rs`.
A fifth case models the host test's `RacyDoorbell`, which drops an edge
when no waiter has registered.

`Memory.tla`'s `AckSpec` starts after connection. It treats an ordered slot
publication and a CRC verdict as separate atomic steps. Each sender has a
dedicated acknowledgement line using the same wait model. The receiver
can drain a slot before the data ring, and the sender can observe the
result before the acknowledgement ring. TLC chooses acceptance or rejection
for each frame and checks that each return matches the corresponding
verdict in order, including `PeerIntegrityError`.

| Configuration | Bound and result on 2026-12-26                                                                                                                      | Distinct states |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | --------------: |
| Wait          | One publication, at most one stray ring and one cancellation followed by retry. No lost signal, false readiness, stuck wait or endless IRQ service. |           3,573 |
| AckDuplex     | One request each way with both receive halves active. Both sends finish for every combination of CRC outcomes.                                      |         138,748 |
| AckReuse      | Two successive requests in one direction, including a pending notification from the previous frame.                                                 |           6,228 |

Safety checks assume no fairness. Progress assumes weak fairness for
continuously enabled tasks, interrupt service and notification. Firmware
interrupts can preempt the local task. The UIO worker can interleave with
it outside the register lock. The model assumes one waiter per line, reliable
register access, visible slot writes before ringing and a working UIO fd.
The acknowledgement runs assume independent data scans, fixed sessions
and no resets. They do not compose the complete restart, IRQ and slot
state spaces or check the implementation of `AtomicWaker`.

### Counterexamples and fixes

- **StaleMask.** A UIO worker samples an asserted line. The old wait consumes
  it, then a new wait arms. Applying the old mask can leave the new waiter
  asleep through the next ring. `service` now serializes the snapshot and
  mask together and invokes wakers outside the lock. The threaded
  `FakeBell` test checks for register writes during this interval.
- **RawRing.** A sender sees CONSUMED before polling its acknowledgement
  line. IPCC can still report Busy on the next acknowledgement, making
  `scan_once` report an error after copying the frame. It now calls
  `notify_peer`, which accepts Busy only on blocks that guarantee a pending
  signal. The host regression delivers two frames without clearing the line.
- **NoRecheck**, **WakeFirst**, **NoMask**, **AckOnArm** and **AckOnCancel**
  test the registration race, mask-before-wake ordering, IRQ re-entry and
  premature consumption. **SilentCRC** strands a sender by omitting the
  notification after CRC rejection.
- **Unsplit** demonstrates a usage limit. If each peer awaits `send_acked`
  before it receives, both can sleep indefinitely. The runner requires a
  deadlock trace with both senders asleep. Run the receive halves independently
  when both peers need to send acknowledged frames concurrently.

## COM-C2.3 AArch64 memory ordering

On 2026-12-26, herd7 7.59 checked the following bad outcomes against Arm's
`aarch64.cat` bundled with herdtools7. See the
[Arm Architecture Reference Manual](https://developer.arm.com/documentation/ddi0487/)
for the application-level memory model. Each file under `formal/litmus`
describes two observers and one unwanted result. `Never` means the model
forbids that result. `Sometimes` means at least one allowed execution produces
it. The runner compares every observation to `formal/litmus/expected.txt`.

| Case    | Bad outcome                                                                               | With barriers | Both barriers removed |
| ------- | ----------------------------------------------------------------------------------------- | ------------- | --------------------- |
| Publish | `try_read` sees VALID but reads an old payload word from `slot::write`                    | Never         | Sometimes             |
| Reuse   | The receiver reads the next payload while the sender sees CONSUMED from that same receive | Never         | Sometimes             |
| Magic   | The secondary sees CIPC magic but reads an old schema word from `publish_descriptor`      | Never         | Sometimes             |

Two additional controls explain the scope of these results.

- `MagicNoAcquire` is **Sometimes** with the publisher's release alone.
  The raw `descriptor_ack` path previously had only a compiler fence after
  reading the header. The shared `published_header` helper now acquires
  after loading magic and before reading even the version byte.
  `Secondary::connect` already acquired before reading the primary nonce.
- `ReuseBranched` is **Never** without barriers when each store depends
  on a branch testing its preceding load. The other reuse cases deliberately
  omit control dependencies to isolate the barriers. The unfenced case
  demonstrates an allowed ordering of independent accesses. It does not
  establish a failure of a particular compiled CRC or slot-selection branch.

The instruction sequences represent one aligned word from each operation.
With rustc 1.101.0 and LLVM 23.1.8 the AArch64 release build emitted
`DMB ISH` for release and `DMB ISHLD` for acquire. Recheck the mapping
after compiler or transport changes. For example, on macOS run

```sh
just linux-full 'cargo rustc --release --target aarch64-unknown-linux-gnu -p consortium-ipc-memory --test async_tokio_test -- --emit=asm'
```

Inspect the emitted `async_tokio_test-*.s` under the container's
`target/aarch64-unknown-linux-gnu/release`. Check `slot::write`,
`slot::try_read`, `is_consumed` (possibly inlined), `publish_descriptor`
and the secondary header loads. The workflow checks hand-written litmus
tests. It does not extract or compare compiler output.

Both observers are assumed to use coherent Normal memory in the same
Inner Shareable domain. The model flags explicit DMB shareability arguments
as deprecated and groups ISH with full barriers and ISHLD with load barriers.
It cannot establish whether the board's mapping and interconnect satisfy
that assumption. Cortex-M ordering, Device memory, non-coherent cache
maintenance, Rust aliasing and actual board behavior are outside this check.

## COM-C2.4 Wait paths with loom

Run `just formal-loom`. The seven tests in `crates/consortium-core/tests/loom_wait.rs`
poll production futures with at most two threads and **two preemptions** per
execution. When a racing publication leaves a wait pending, the tests check
that the registered waker actually fired before polling again. Polling again
unconditionally could hide a lost wake.

- A two-line `FakeBell` races registration and cancellation against a ring.
  It also checks pending signals before arming, both lines masked before
  either wake, and an old interrupt service racing a fresh wait.
- `park_until` uses a doorbell that discards rings without a subscriber.
  The peer publishes independently of the subscription lock.
- `GpioSignal` races a wake against registration and checks that the next
  wait cannot reuse the consumed signal.

After the suite passes, `formal/loom.py` changes one fault at a time in a
temporary copy of the core crate. Each named test must fail at its expected
assertion. Compilation errors and skipped tests fail the check.

| Seed                  | Failure detected                                              |
| --------------------- | ------------------------------------------------------------- |
| NoRecheck             | The waiter parks after missing an edge during subscription.   |
| AckOnArm, AckOnCancel | Arming or dropping the waiter consumes a pending signal.      |
| NoMask, WakeFirst     | A waker runs while an asserted line is still enabled.         |
| StaleMask             | An old interrupt masks a newly armed wait on the same line.   |
| LateGPIO              | A GPIO wake falls between the pending check and registration. |

The first six faults correspond to the kernel cases in COM-C2.2. Transport
acknowledgements and the unsplit deadlock remain in TLC. Loom substitutes
its own atomics, fences, mutex and `AtomicWaker`. These bounded checks assume
the production waker works and model registers with atomics. They do not
verify volatile slot accesses, physical interrupt delivery or board timing.

## COM-C2.5 Framing and slot bounds

Run `just formal-kani` after `just setup-kani`. The runner checks the library
targets without default features. Kani 0.69.0 and CBMC 6.11.0 explore symbolic
inputs under the bounds below. An unwinding failure means a loop may need
more iterations. Keep unwinding assertions enabled.

| Harness                        | Inputs and property                                                                                                                                                                                                       |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| UART `deframer_step`           | Any byte, overflow flag and stored length up to the fixed accumulator capacity (0–32 bytes). A push stays in bounds and a delimiter resets the state.                                                                     |
| UART `arbitrary_decode`        | Any 0–8 bytes and channel. The real COBS decoder and frame parser return without panicking.                                                                                                                               |
| UART `uart_round_trip`         | Any channel and 0–2 payload bytes through the real COBS encoder and decoder. The wire fits `max_frame_len`, has a single trailing zero and recovers every payload byte.                                                   |
| UART `uart_wrapper_round_trip` | Any 0–32 payload bytes. Verify framing, length, delimiter and payload recovery assuming a reversible codec with one byte of overhead.                                                                                     |
| CAN `reassembly_step`          | Any 0–64 frame bytes and MTU up to 96. Start idle or collecting with `got < total <= mtu` and a six-bit sequence. Preserve those bounds, reject sequence gaps and bound the delivered length.                             |
| CAN `classic_round_trip`       | Payloads of 0–32 bytes through 8-byte frames, including up to five segments.                                                                                                                                              |
| CAN `fd_round_trip`            | Payloads of 0–72 bytes through 64-byte frames, including arbitrary padding up to the next legal DLC.                                                                                                                      |
| Memory `slot_bounds`           | Any header and payload in one aligned 44-byte slot, with a destination of 0–40 bytes. `read_channel_slot` limits `try_read` to the 32-byte payload. A delivered length must equal the header length and fit both buffers. |

The round trips check an arbitrary byte position, so every position within
the message is covered. The UART proofs share one arbitrary CRC value per
execution. The slot proof allows either CRC outcome. Neither proves the CRC
algorithm. The larger UART proof models the codec because nested COBS loops
make the full symbolic check expensive. Only the small real-codec proof
checks that the encoded body contains no zero. These sequential checks assume
a stable slot and a valid channel descriptor. They exclude concurrent writers
and hardware memory ordering.

The runner requires all eight harnesses. It then changes temporary source
copies to let a full UART accumulator accept one more byte and to skip the CAN
sequence comparison. Only the expected bounds failure and sequence assertion
count as successful controls. A build failure or a missing proof fails the job.

Run `just test communication host` (on macOS, `just linux-full 'just test communication host'`)
for the real CRC, COBS payloads around the 254-byte block boundary and
`corrupt_length_cannot_copy_beyond_the_channel`. That regression gives the
receiver a buffer larger than its channel and checks that an oversized length
leaves the extra byte untouched and the next valid frame readable.

## COM-C2.6 Model links and evidence

On 2026-12-26 [PR #132](https://github.com/consortium-rs/consortium/pull/132)
passed all six formal jobs on the [draft PR](https://github.com/consortium-rs/consortium/actions/runs/51915057113)
and again on [main at `0f691c23`](https://github.com/consortium-rs/consortium/actions/runs/51918633167).
The jobs check the expected counterexamples internally. For example, the
[Kani log](https://github.com/consortium-rs/consortium/actions/runs/51915057113/job/160508902318)
records the seeded UART bounds failure and CAN sequence gap after all eight
unmodified harnesses passed. Requiring the workflow remains a separate
decision after a month of stable runs.

Run `just formal-drift` when changing the handshake, slot protocol, wait
helpers, Type-A bells or Linux IRQ service. An action's `\* Rust:` comment
lists `crate/module:function` pairs relative to `crates/consortium-*/src`.
Keep it immediately above the operator. Put the matching `// TLA:` comment
immediately above the Rust function, after attributes. The two `connect`
implementations have separate links. Add new modeled steps to `ACTIONS` in
`formal/drift.py`. Initialization, environment choices, predicates and
operators that only compose actions have no individual Rust step.

The lint checks names and backlinks. Review changed behavior manually even
when the names still match. The PR template asks for that review when a
covered source changes without a corresponding model edit.

The evidence below was checked locally on 2026-12-26 against the working
tree based on `31dfd4b9`. The changes were uncommitted. Run
`python3 formal/history.py` from the root for the last commit and date per
scope. Attach that output and the check logs to a verification record. A
modified row includes work beyond the printed commit. CI uses full history
and records these columns from the checkout it actually checked.

| Scope    | Tool and property                               | Bound and principal assumption                                    | Production code                                      |
| -------- | ----------------------------------------------- | ----------------------------------------------------------------- | ---------------------------------------------------- |
| COM-C2.1 | TLC agreement, delivery, ownership and progress | Two endpoints, up to two resets, fixed layout, fair progress      | Memory transport, descriptor and slot                |
| COM-C2.2 | TLC wake and acknowledgement progress           | One waiter per line, bounded messages, fair service               | Core wait and bell, UIO IRQ, memory scan and send    |
| COM-C2.3 | herd7 forbidden AArch64 observations            | Eight litmus cases, coherent Inner Shareable memory               | Slot and descriptor barriers                         |
| COM-C2.4 | loom wake and cancellation safety               | Two preemptions, simulated registers and waker                    | Core bell, GPIO and wait futures                     |
| COM-C2.5 | Kani framing and slot bounds                    | Per-harness byte limits above, abstract CRC                       | UART and CAN framing, memory slot reader             |
| COM-C2.6 | Python reference consistency                    | 18 action definitions, 35 links, adjacent declarations            | Named functions in the three TLA+ modules            |
| COM-C2.7 | Stateright agreement and nonce echoes           | Two restarts, equal layouts and schemas, sequential word accesses | Both Connect implementations and handshake decisions |

## COM-C2.7 Production handshake

`just formal-stateright` explores the release build of the Rust decisions in
`crates/consortium-ipc-memory/src/handshake.rs`. Both `Connect` implementations
and the checker use `Probe::advance`, `publication` and `echo`. The checker uses
the firmware `next_nonce` rule. A retained window increments the previous
word. A primary that clears the window can repeat a nonce. The host random
nonce generator and wraparound after billions of boots are outside the bound.

The breadth-first search visited **26,708 distinct states**. Either core can
run first. At each handshake observation, write or line operation the other
side can run, or either side can restart, up to two restarts in total. Only
the primary can clear the window. Pending lines coalesce. The model permits
rechecks without a signal. Equal layouts and fingerprints make descriptor
body accesses unobservable, so the model represents publication by magic.
Traffic is quiescent during restart. The model checks two independent rules.

- **Agreement** requires both connected endpoints to record the same pair
  of nonces as the window.
- **Echo** requires the ACK to match the primary nonce when the primary
  advances to read the secondary nonce.

The search also requires reachable states with an erased echo after nonce
reuse and a completed handshake after two restarts. These are reachability
checks. TLC independently checks eventual connection under fairness and
requires `LostEcho` to violate it. Both checkers reject `NoNonce`. In a local
Rust counterexample the primary accepted ACK 2 for nonce 3. The runner changes
the comparison in a temporary source copy and requires an Echo failure.

### Cost of extraction

The local comparison used Rust 1.101.0, release optimization level 1, LTO
and abort-on-panic before and after extraction. The probe polls both
`Connect` futures over one 1,024-byte uncached window, two atomic pending
bits and two 64-byte channels. The before image includes the earlier COM-C2
fixes. Each row compares builds for the same target.

| Measurement                                                      |    Before |     After |
| ---------------------------------------------------------------- | --------: | --------: |
| Cortex-M `thumbv7em-none-eabihf` linked probe text               |  32,540 B |  32,560 B |
| Cortex-M probe stack frame, including nine saved registers       |     672 B |     672 B |
| Linux AArch64 combined future storage                            |     648 B |     648 B |
| Linux AArch64 median time for 500,000 64-byte send/receive pairs | 24.360 ms | 24.412 ms |

The host timings include one handshake per sample and use seven samples.
Both are about 20.5 million pairs/s. The difference is within run-to-run
variation. The frame size comes from the assembly prologue, excluding
callees. These figures measure a synthetic probe. Board throughput,
interrupt costs and peak firmware stack still need target measurements
before extending the checker to slot ownership or acknowledgements.
