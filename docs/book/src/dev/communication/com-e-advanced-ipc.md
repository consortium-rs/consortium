# COM-E Advanced IPC: Plan

_Written 2026-12-30, before implementation. Tracked in the [roadmap](../roadmap/communication.md#com-e-advanced-ipc)._

Hardware CRC, burst copies, batching, zero-copy and quality of service (QoS) all change the same path: how a frame is
copied, checked, published and scheduled. This plan puts them in one order, with one benchmark and one layout change.

## Where things stand

Measured on the STM32MP257F-DK on [30 December](../verification/log/dec-30-hardware-evaluation.md#step-114-memory-transport-timing),
with 495-byte payloads:

| Cost                               | M33 and frames in DDR | In SRAM2 |
| ---------------------------------- | --------------------- | -------- |
| Memory transport round trip        | 944 µs                | 68 µs    |
| CRC-32, once                       | about 344 µs          | 7 µs     |
| RPMsg round trip, which has no CRC | 926 µs                | 84 µs    |

**Memory placement matters more than anything in this plan.** Decide the placement first, and judge each item from both DDR and SRAM.

From the code:

- **CRC.** The memory and UART transports use `crc32fast` without its `std` feature. An AArch64 build then uses the CRC
  instruction only if the compiler was told the CPU has it, or if another dependency turns `std` on. Otherwise Linux
  uses the same lookup tables as the firmware. The tables take 16 KiB. RPMsg and CAN add no CRC of their own.
- **Copies.** `copy_to_shared` and `copy_from_shared` make aligned 32-bit volatile accesses on both sides. Linux maps the
  UIO window as Device-nGnRnE, which forbids unaligned access and merging of writes.
- **Depth.** The memory transport has one slot per direction, so one frame is in flight and each frame rings once.
  RPMsg already has many buffers per ring, and flags that suppress notifications.
- **QoS.** RPMsg lets debug logging hold only one outbound buffer, so it cannot starve application traffic. Nothing else has priorities.
  The [2026 QoS proposal](../stale/ipc-qos-design.md) is archived. E6 replaces it.

## Rules for every item

1. Compare against E1's baseline on the same board, build and placement. Drop an item that shows no useful gain, and record why.
2. Keep `try_send` and `try_recv` frame-atomic and synchronous. ISR, panic and logger callers depend on this.
3. Keep today's behavior as the default. The new forms are opt-in.
4. Change the memory layout **once**. E4 and E5 share CIPC version 3.
5. Extend the [formal models](formal.md) before changing the protocol, and rerun restart tests on a board after it.

## E1 Baseline

Run the `memory-timing` and `rpmsg-timing` suites on all three boards, from DDR and on-chip RAM where the board allows both.
Report copy, CRC, notification and wait times separately for 64, 255 and 495 bytes, plus a payload of at least 4 KiB for the memory transport.
Add sustained frames per second, CPU time and the 99th percentile and worst round trip. Averages hide what E6 is meant to fix.

Build both suites without per-frame logging, so that they match. On the i.MX 95 this made the memory transport no faster, and RPMsg still moved 41% more data
([30 December](../verification/log/dec-30-hardware-evaluation.md#step-39-logging-does-not-explain-the-gap)). The likely causes are what E2 (CRC) and E4 (one frame in flight) address.

**E1.1 On-chip placement as a supported option.** Let a manifest place the shared window, and the firmware where it fits, in on-chip RAM on each board:

| Board     | On-chip memory | State                                                                                                                                                                                                                                                                                                                                   |
| --------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| STM32MP25 | SRAM2          | Works in test builds. Needs a layout shared with the windows and debug rings                                                                                                                                                                                                                                                            |
| i.MX 93   | OCRAM          | The memory transport's window is there already                                                                                                                                                                                                                                                                                          |
| i.MX 95   | M7 TCM         | Works in a test build. The memory transport was 72% faster than in DDR ([30 December](../verification/log/dec-30-hardware-evaluation.md#step-310-tcm-makes-the-memory-transport-faster-than-rpmsg)). The M7 has no OCRAM in the System Manager configuration. The toolchain needs the two addresses of one window: the M7's and Linux's |

**RPMsg in on-chip RAM** works too, in a test build on the i.MX 95. It was 75% faster than in DDR and 44% faster than the memory transport in the same TCM
([30 December](../verification/log/dec-30-hardware-evaluation.md#step-311-rpmsg-in-tcm)). So a multi-slot ring (E4.2) is the first candidate for closing the gap. ST's STM32MP15 boards already keep their rings and buffers in on-chip
RAM in the mainline device tree. For the i.MX 95:

- 16 buffers of 512 bytes in each direction take 16 KiB. With two rings of at most 8 KiB each, that is 32 KiB of the M7's 256 KiB data TCM.
- In the device tree, `vdev0vring0`, `vdev0vring1` and the buffer pool move to TCM. They use Linux's addresses, `0x20400000` and up.
- Linux writes its own addresses into the resource table and the descriptors. The M7 firmware must subtract `0x400000` from them. `consortium-ipc-rpmsg` leaves this
  translation to its buffer pool. NXP's C firmware would need the same change.
- Linux must clear the area when it loads the firmware, as in the memory test, because TCM has ECC.

Compare transports only in the same memory.

## E2 Hardware CRC

The frame check stays CRC-32 (IEEE), so accelerated and software endpoints still understand each other. No version change.

- **E2.1 AArch64 instruction.** Enable `crc32fast/std` from the `std` feature of the memory and UART transports. It then detects the
  instruction at run time and keeps the software path as fallback. This is the smallest item here. _Evidence:_ known vectors,
  the same frames from both paths, and Linux CRC time before and after.
- **E2.2 Peripheral CRC.** Let a transport take a CRC provider, with software as the default. The interface belongs in the kernel, and the chip HAL
  implements it. STM32MP2 comes first, after its driver ([SUP-A1](../roadmap/support.md#sup-a-new-drivers)).
  - The peripheral is exclusive and holds state. A caller that finds it busy, such as an ISR, must use software and not wait.
  - It must reproduce CRC-32 exactly, including bit reflection, initial value and final inversion.
  - Compare CPU writes against DMA. DMA setup may cost more than it saves on short frames.
  - Measure the benefit from SRAM2 too, where the software CRC already takes only 7 µs.
  - Dropping the 16 KiB of software tables needs a small software fallback, such as E2.3.
- **E2.3 Slicing-by-4 for controller cores.** `crc32fast` uses slicing-by-16. Slicing-by-4 gives the same CRC with 4 KiB of tables instead of 16.
  - Both need one table lookup per byte. Without a data cache, smaller tables alone therefore do not make it faster, and it adds some
    work per byte.
  - The gain is placement: 4 KiB fits in SRAM or TCM while the rest of the firmware stays in DDR. Put the loop there too, because
    the M33 also fetches instructions slowly from DDR.
  - Compare slicing-by-16, slicing-by-4 and a single 1 KiB table, each with tables and loop in DDR and in SRAM.
  - `crc32fast` has no such option, so this needs another crate or a small implementation of our own, checked against `crc32fast` on random input.

| Target             | What exists                                                                    |
| ------------------ | ------------------------------------------------------------------------------ |
| Cortex-A on Linux  | CRC instruction, detected at run time                                          |
| STM32MP2 M33       | CRC peripheral in our chip data. Driver planned as SUP-A1                      |
| i.MX 95 and 952 M7 | The System Manager lists `CRC_A`. **Open:** may the M7 be granted it?          |
| i.MX 93 M33        | No CRC block in our chip data. Software, unless the reference manual shows one |

## E3 Burst and write-combining copies

No layout change. Two separate parts:

- **E3.1 Controller cores.** Use multi-word loads and stores (`LDM`/`STM`) for the aligned middle of a copy, on Normal memory only.
  The compiler already unrolls the word loop to four words in the timing firmware, so measure before writing assembly. Put it
  behind `copy_to_shared` and `copy_from_shared`, so the memory and RPMsg transports both gain.
- **E3.2 Linux.** First try aligned 64-bit accesses, which today's Device mapping allows. Then evaluate a write-combining mapping. The
  standard UIO driver maps physical windows uncached, so this needs a kernel change or another way to map the window.
  - Write-combining helps writes. Reads stay uncached.
  - **It weakens ordering.** The payload must reach the controller core before the valid flag, and the flag before the doorbell. Rust's
    release fence covers only the inner shareable domain on AArch64, which may not include the M-core. Use a barrier that covers it, and
    model the new ordering in the litmus tests.
  - Doorbell and other register windows must stay Device memory.

_Evidence:_ the existing copy test over every length and alignment, the litmus tests, and a long echo run with content checks on each board.

## E4 Batching

Send several frames, then notify once.

- **E4.1 RPMsg.** Publish every ready buffer, then ring once. No wire change, because the rings already allow it. Do this first.
- **E4.2 Memory, CIPC version 3.** Replace the single slot per direction with a small ring whose depth the manifest sets. Depth 1 keeps
  today's memory use. Move the payload to offset 64 in the same change, as [E5.1](com-e5-zero-copy.md#com-e51-make-the-slot-ready) requires.
- **E4.3 API.** A batch is a number of independent frames. Each one stays whole, and a full ring returns how many were accepted. The
  caller ends a batch explicitly. No hidden timer delays a frame, so a single send still rings at once.
- **Restart and acknowledgements.** Both ends must agree which frames survive a peer restart. An acknowledged send must resolve for
  its own frame, not for the batch.

_Evidence:_ the slot model extended from one slot to several, wraparound and full-ring tests, a restart in the middle of a batch, and doorbells per
frame and round-trip time at depths 1, 4 and 16.

## E5 Zero-copy

Follow the [COM-E5 plan](com-e5-zero-copy.md), with its own measurement gate. Three points follow from this plan:

- Its version 3 layout is the one from E4.2. Its open question about more than one slot per direction is answered there: a held
  frame then occupies one slot instead of stopping the peer.
- It starts on controller cores. Linux stays on the copying path unless E3.2 delivers a Normal mapping.
- The CRC still reads every byte. Zero-copy therefore saves less than its name suggests, and E2 decides how much.

## E6 QoS

Decide what happens when traffic exceeds capacity. This does not provide hard real-time guarantees.

- **E6.1 Priority.** A fixed class per channel, set in the manifest, not per message. The receiver serves ready channels by class, with a
  limit on consecutive turns so the lowest class still progresses. Extend RPMsg's low-priority credit to a reserved share of buffers.
- **E6.2 Full-queue policy.** One of: refuse the new frame (today's behavior), drop the oldest, or keep only the latest. Dropping a frame that the
  peer may be reading needs its own ownership rule. Sender and receiver count dropped frames, and an application can read the count.
- **E6.3 Age limit.** An optional maximum age, after which a queued frame is discarded instead of delivered. The two cores share no
  clock today, so the sender enforces it before publishing. Deadlines on waiting stay with the caller.
- **E6.4 Wired links.** CAN can map a class to its frame identifier. UART can reorder only between frames. State the longest time an urgent frame waits behind one
  already being sent.

_Evidence:_ a saturated low-class channel beside a periodic urgent one, on each board. Record the urgent channel's worst latency with and without load,
and check that every dropped frame was counted. The [Zenoh bridge](../roadmap/communication.md#com-d-zenoh-bridge) should reuse the same policies.

## Order

The [roadmap](../roadmap/communication.md#com-e-advanced-ipc) gives the cycle of each item.

| Item   | Needs                  | Layout change                           | Size   |
| ------ | ---------------------- | --------------------------------------- | ------ |
| E1     | Working board runs     | No                                      | Small  |
| E2.1   | E1                     | No                                      | Small  |
| E2.2   | E1, SUP-A1             | No                                      | Medium |
| E2.3   | E1                     | No                                      | Small  |
| E3.1   | E1                     | No                                      | Small  |
| E3.2   | E1, a mapping decision | No                                      | Large  |
| E4.1   | E1                     | No                                      | Medium |
| E4.2–3 | E4.1, extended models  | **CIPC version 3**                      | Large  |
| E5     | E4.2, E5.2 says go     | Shares version 3                        | Large  |
| E6     | E4.2                   | To be decided before version 3 is final | Large  |

Settle E6's needs before fixing version 3, even if E6 is built last. Otherwise it may need a version 4.

## Open questions

- Which application needs this first? Its message size, rate and latency limit should set the depth and the priorities.
- Does write-combining justify a kernel change, or is it enough to place frames in on-chip RAM?
- Should a channel be allowed to skip the CRC between two cores on one chip? RPMsg does without one. Decide only after E2.
