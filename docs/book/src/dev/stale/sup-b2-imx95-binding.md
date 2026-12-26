# SUP-B2 i.MX 95 System Manager Binding (Plan)

> **Archived.** Completed implementation plan. See [current guidance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/support/assistance.md#scmi-shared-memory).

**Date:** 2026-12-05
**Status:** Done (2026-12-07); see the [changelog](../changelog/support.md#dec-7-2026) and the [board run](../verification/log/dec-7-imx95-scmi.md)). Plan for SUP-B2 of the
[roadmap](../roadmap/archive/2026/support.md#sup-b-shared-seams)
(the first SUP-B step is the [Configuration Pipeline](pipeline.md), SUP-B1).
Decided on 2026-12-05: i.MX 952 uses the same MU5 sides as i.MX 95; SUP-B supports
NXP's official and `rpmsg` System Manager configurations only; the BASE board check
moves into SUP-B. No open questions.
**Scope:** the first item of [What is not built](references/platform-management.md#what-is-not-built): which MU,
which lines and which SMT window the System Manager gives the M7, recorded in the chip
database, with configuration reserving them. Plus the agent changes the record turns
out to need. Lowering clock and pin settings into SCMI calls (SUP-C0.1–SUP-C0.3) and the System
Manager configuration emitter (SUP-C3.5) stay in SUP-C3.

## Supported configurations

SUP-B supports these System Manager configurations
(`submodules/imx-sm/configs/`, tag `android-17.0.0_1.0.0`), and no others:

| Chip     | Official                      | `rpmsg`                                               |
| -------- | ----------------------------- | ----------------------------------------------------- |
| i.MX 95  | `mx95evk.cfg`, `mx95frdm.cfg` | `other/mx95evkrpmsg.cfg`, `other/mx95frdmrpmsg.cfg`   |
| i.MX 952 | `mx952evk.cfg`                | `other/mx952evkrpmsg.cfg`, `other/mx952frdmrpmsg.cfg` |

The `alt`, `android`, `jailhouse`, `netc`, `sof`, `rte` and `frdm-pro` variants are not
supported. A board running another configuration needs SUP-C3.5, which emits the
configuration from the manifest; until then there is no manifest override for the
record.

## What the configurations say

All seven declare the same agent for the M7:

```text
SCMI_AGENT0         name="M7"
MAILBOX             type=mu, mu=9, test=8, priority=high
CHANNEL             db=0, xport=smt, check=crc32, rpc=scmi, type=a2p, test=default
CHANNEL             db=1, xport=smt, check=crc32, rpc=scmi, type=p2a_notify, notify=24
CHANNEL             db=2, xport=smt, check=crc32, rpc=scmi, type=p2a_priority
```

What each part means, read from the System Manager's sources:

- **Which MU.** On i.MX 95, `mu=9` indexes the System Manager's `MU_BASE_PTRS` from zero
  (`devices/MIMX95/MIMX95_MU.h`), and entry 9 is `AON__MUI_A5__MUB`. The System Manager
  drives MU5's B side, so the M7 drives its A side. On i.MX 952 the reference manual
  says the same: the M7 takes MU5_A and the M33 takes MU5_B (IMX952RM Rev. 2,
  2026-10-23, p. 2833). The chip databases already agree: MU5 lists `cm7` on window `a`
  (IRQ 205, `0x04610000`) and `cm33` on window `b`, on both chips, and MU5_A is one of
  the M7 vectors `consortium-cfg` can generate.
- **Which lines.** The System Manager's MU mailbox (`sm/rpc/mb_mu/mb_mu.c`) signals with
  the MU's general-purpose interrupts: doorbell _n_ is GI line _n_
  (`MU_TriggerInterrupts(base, kMU_GenInt0InterruptTrigger << db)`). `MuDoorbell`'s
  channels 0–3 are exactly those lines. GI 1 and GI 2 carry notifications and priority
  messages from the platform; the agent does not consume them yet, but they are reserved.
- **How a reply is signalled.** For the request line, the System Manager's SMT transmit
  path (`RPC_SMT_Tx` in `sm/rpc/smt/rpc_smt.c`), when it answers as callee, sets the
  free bit and then rings the **same** doorbell (GI 0), **only if** the request's
  `channelFlags` had `SMT_COMP_INT` set. `consortium-pmi-scmi` sets that flag (bit 0
  of `flags`, offset `0x10`) exactly when the client uses `Completion::Doorbell`. So:
  - `Completion::Doorbell(Chan(0))`: the agent rings GI 0 and parks on GI 0. The MU
    keeps the two directions apart (this side's `GCR` raises the other side's `GSR`), so
    ringing and waiting on one index is not a loopback. A `MuDoorbell` test checks that
    one channel can be rung and waited on by the same side;
  - `Completion::Poll`: no flag, no interrupt; the agent watches the free bit.

  The completion line is a fact about this configuration, so it goes in the record.
  SUP-C's generated `init()` uses the doorbell form from an async context and
  `blocking_call` with polling from the synchronous one.

- **Which window.** `MB_MU_SmaGet` puts channel _n_'s buffer at the MU's base plus
  `0x1000` plus _n_ × `SM_MB_MU_BUF_SIZE` (128, `sm/rpc/mb_mu/mb_mu_config.h`), unless
  the configuration names an address; none of the supported ones does. That is the MU's
  internal SRAM. Linux's agent on i.MX 95 uses MU2's A side plus `0x1000` as
  `mmio-sram` (`imx95.dtsi`, `sram@445b1000`), while the System Manager uses MU2's B
  side plus `0x1000`, so both windows reach the same SRAM. For the M7, channel 0's
  buffer is at `0x44611000`, 128 bytes. The chip database stores peripheral windows as
  canonical offsets (MU5's `cm7` party is `0x04610000`), and a core adds the
  peripheral alias for its world, non-secure `0x40000000` here, as `consortium-cfg`
  does for doorbell windows; the record's `shmem` follows the same convention. The
  first board run of SUP-B2.4 used the canonical `0x04611000` as an address and took a
  precise bus fault on `channel_status` (2026-12-07).
- **The buffer is 128 bytes.** `SMT_BUFFER_SIZE` is 128 with a 24-byte header, and the
  System Manager rejects a `length` over 104 (the header word and 100 payload bytes)
  with `SM_ERR_PROTOCOL_ERROR`. The PMI note's "up to ~2 KB" pinctrl requests do not
  fit; SUP-C must split `PINCTRL_SETTINGS_CONFIGURE` to the window, and the record's
  length is what tells the client.
- **`check=crc32` is required, and the agent does not do it yet.** The System Manager
  writes the check kind into `impStatus` (offset `0x08`) and a CRC over the header and
  payload into `impCrc` (`0x0C`) on every message it sends, and checks both on every
  message it receives. A request that fails the check still gets a reply: the SCMI
  dispatcher (`RPC_SCMI_A2pTx` in `sm/rpc/scmi/rpc_scmi.c`) puts the System Manager's
  own error, `SM_ERR_CRC_ERROR` = −129 (`sm/boot/sm.h`), raw into the status word.
  `consortium-pmi-scmi`'s `smt` treats `0x08` and `0x0C` as reserved, so every request
  from the M7 would fail today.
- **Memory type.** The System Manager clears each buffer "+ ECC" with 32-bit stores
  before use. The MU SRAM is ECC-protected, so the agent should use only aligned 32-bit
  accesses as well; a byte store becomes a read-modify-write the ECC logic may reject.

## The record

A new top-level `platform` table in each chip database (`database/memory/<chip>.yaml`,
schema in `consortium-data/src/database/schema.rs`). The i.MX 95 and i.MX 952
records are identical except for `source`:

```yaml
platform:
  scmi:
    # SCMI_AGENT0 in mx95evk.cfg, mx95frdm.cfg, other/mx95evkrpmsg.cfg and
    # other/mx95frdmrpmsg.cfg (imx-sm android-17.0.0_1.0.0).
    - agent: M7 # checked by BASE_DISCOVER_AGENT
      core: cm7
      source: [mx95evk, mx95frdm, mx95evkrpmsg, mx95frdmrpmsg]
      doorbell: MU5 # a `peripheral.doorbells` entry
      window: a # the side `core` drives; must match MU5's cm7 party
      channels:
        - db: 0
          kind: a2p
          completion: doorbell # SMT_COMP_INT honoured, rung on this db
          shmem: { base: 0x04611000, length: 0x80 }
          check: crc32
        - db: 1
          kind: p2a_notify
          shmem: { base: 0x04611080, length: 0x80 }
          check: crc32
        - db: 2
          kind: p2a_priority
          shmem: { base: 0x04611100, length: 0x80 }
          check: crc32
```

```rust
pub struct PlatformDatabase { pub scmi: Vec<ScmiAgentRecord> }      // default: empty

pub struct ScmiAgentRecord {
    pub agent: String,
    pub core: VisibleCore,
    pub source: Vec<String>,            // the supported configurations it was read from
    pub doorbell: String,
    pub window: DoorbellWindow,         // the existing a/b type
    pub channels: Vec<ScmiChannel>,
}

pub struct ScmiChannel {
    pub db: u8,
    pub kind: ScmiChannelKind,          // A2p | P2aNotify | P2aPriority
    pub completion: Option<ScmiCompletion>,   // a2p only: Doorbell | Poll
    pub shmem: Window,                  // { base, length }
    pub check: SmtCheck,                // None | Crc32
}
```

Two checks keep the record honest:

- **Rules**, in a `consortium-data` test over every bundled database: `doorbell` names a
  doorbell whose `parties` include `core` on `window`; each `db` is below the doorbell's
  `channels` and appears once; each `shmem` lies inside that party's register window
  (`memory` to `memory + window_length`), is 4-byte aligned, at least the SMT minimum,
  and does not overlap another; exactly one `a2p` channel, which has a `completion`.
- **Provenance**, in `just pac-test`, since it reads the `imx-sm` submodule as the PAC
  scripts do: for every configuration named in `source`, its `SCMI_AGENT0` stanza is
  parsed and its MU index, doorbells, kinds and checks compared with the record, and
  `MU_BASE_PTRS[mu]` for i.MX 95 must be MU5's B side. A submodule bump that changes the
  agent fails there, not on a board.

## Reserving it in configuration

The System Manager owns MU5's B side and uses the A side's lines 0–2 whether or not the
firmware ever calls it, so the reservation is unconditional on a chip with a record:
no `[[ipc.channel]]` may use MU5 on the M7.

In the [pipeline](pipeline.md#functions) this is the `ScmiAgent` function the
note already sketches:

- a `scmi` resolver adds the grants `DoorbellWindow { MU5, A }` and
  `DoorbellChannel { MU5, 0..=2 }` to `Owner::Platform(ScmiAgent)`, with
  `Reason::Generated { by: ScmiAgent }`, plus a `Memory` resource per SMT buffer;
- an `[[ipc.channel]]` claiming any of them is a `freeze` conflict, with one label on
  the channel's `doorbell` key and a note naming the System Manager agent and the
  record's `source`;
- `--emit ir` shows the reservation, so the IR snapshots of the i.MX 95 melt-pot
  manifests change to include it.

That needs M1 of the pipeline (resolvers and `freeze`), which landed with M0–M5 on
2026-12-06; `PlatformUser::ScmiAgent` already exists in the IR. SUP-B2.3 reads the record,
so it follows SUP-B2.1 and lands before the agent changes: the order is SUP-B2.1, SUP-B2.3, SUP-B2.2,
SUP-B2.4. The SMT buffers are `Memory` resources inside MU5's A register window, which the
same resolver grants as a `DoorbellWindow`; `freeze` must accept that nesting for one
owner, and SUP-B2.3 tests it.

No generated code changes in SUP-B2. SUP-C3 is the first to construct the
agent in generated `init()`.

## Agent changes in `consortium-pmi-scmi`

1. **The SMT check.** `Smt::new` stays as it is (no check).
   `Smt::with_check(region, SmtCheck::Crc32)` makes the send path write
   `impStatus = 3` and `impCrc`, and the receive path verify both and report a mismatch
   as a new error. The CRC variant (polynomial, reflection, initial value, final XOR)
   comes from `components/crc/sm_crc.c`, with a test vector computed by that code, not
   from memory. `tests/fake_server.rs` gains a CRC mode and a case where a corrupted
   reply is rejected.
2. **Vendor statuses.** `Status` gains a vendor range, as `arm-scmi`'s `StatusCode`
   has: a code at or below −128 is a vendor status, and −129 is named as NXP's
   `CrcError` instead of `Unknown(-129)`. The standard range grows to SCMI 4.0's −11
   (`IN_USE`) and −12 (`PARTIAL_ERROR`). `Unknown` is left for codes in neither range.
3. **ECC-safe access.** Header, payload and CRC writes into the window are aligned
   32-bit volatile stores; a payload that is not a multiple of 4 is padded in a local
   word. Reads likewise. A test over a `Region` that records access widths checks it.
4. **Reply ordering.** `try_recv_message` issues `fence(Acquire)` after it sees the free
   bit and before it reads the reply. The doorbell path is ordered only when the wait
   future itself observed the reply, and the polling path not at all. The M7 sees the
   MU SRAM at `0x4461_1000`, in its Peripheral region, which the default memory map
   makes Device memory, so accesses stay in order there; the fence matters for other
   regions, such as a Normal non-cacheable window on an A-core. `arm-scmi` 0.2.1 fixed
   the same gap.
5. **The window bound.** A message whose `length` would exceed the window (104 here) is
   rejected before anything is written, with tests at 104 and 108.
6. **Completion on the request line.** A fake-server case where the platform rings the
   request's own channel only when `SMT_COMP_INT` was set, as `RPC_SMT_Tx` does, for both
   `Completion` forms.
7. **Cross-checked payloads.** `arm-scmi` (Arm's TrustedFirmware agent, written against
   SCMI 4.0 beta 0) is a second source for the Base and Power message ids and layouts,
   beside Linux's `drivers/firmware/arm_scmi`. Two of its fixes become fake-server cases:
   a status-only error reply (`length` 8, no return values) to a message that normally
   returns data, and the variable-length `BASE_DISCOVER_LIST_PROTOCOLS` reply.
   `arm-scmi` is a reference, not a dependency: it is blocking only, never requests
   doorbell completion, zeroes the `check=crc32` fields, does not guarantee 32-bit
   stores, has no Clock, Pin Control or Reset, and needs Rust 1.88.

## Steps

| Step      | Contents                                                                                                                                       | Evidence                                                     | Estimate         |
| --------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ | ---------------- |
| SUP-B2.1  | `PlatformDatabase` schema; the i.MX 95 and i.MX 952 records                                                                                    | `consortium-data` rule test; the `pac-test` provenance check | 1 day            |
| SUP-B2.3  | The `scmi` resolver and its conflict                                                                                                           | one diagnostic UI test; IR snapshots                         | 0.5–1 day        |
| SUP-B2.2  | SMT CRC32, vendor statuses, ECC-safe access, reply fence, window bound, completion, cross-checked payloads; the `MuDoorbell` same-channel test | `just test support host`, `just check-pmi-m`                 | 1–1.5 days       |
| SUP-B2.4  | BASE check on the FRDM-i.MX95                                                                                                                  | see below; a dated log entry                                 | 1 day            |
| **Total** |                                                                                                                                                |                                                              | **3.5–4.5 days** |

The rows are in landing order. All four: done (2026-12-07); see the
[changelog](../changelog/support.md#dec-7-2026). The
System Manager's CRC is implemented in the agent with its own 16-entry table rather
than a crate, whose byte- or slice-wise tables cost 1–16 KiB on a controller core. SUP-B2.2 depends on neither SUP-B2.1 nor SUP-B2.3. SUP-B2.4 needs both
SUP-B2.1's values and SUP-B2.2's CRC and ECC-safe access, since the System Manager answers an
unchecked request with −129. If SUP-B2.4 finds the record wrong, SUP-B2.1 is corrected and
SUP-B2.3's IR snapshots are regenerated.

### SUP-B2.4: the BASE check

A hand-written M7 firmware, loaded through the FRDM's TCM layout under
`mx95frdmrpmsg`, builds the agent from the record's values: `MuDoorbell` on `MU5_MUA`,
`Smt::with_check` over `0x44611000`/128 (canonical `0x04611000` plus the non-secure
peripheral alias), request line 0. It calls BASE
`PROTOCOL_VERSION`, `DISCOVER_VENDOR` and `DISCOVER_AGENT` twice, once with
`Completion::Poll` and once with `Completion::Doorbell(Chan(0))`, and logs the results
over the debug ring.

The firmware is `examples/melt-pot/imx95/mcu-scmi`, built with
`csti build --manifest Consortium.scmi.toml --dist dist-scmi` from that directory. The
manifest is the bring-up system with the CM7 endpoint swapped, so the firmware serves
the `sensor` channel after the check and the CA55 application runs unchanged. It is a
crate of its own because the reservation generates nothing `mcu/build.rs` could switch
on. Generated code emits vectors only for manifest doorbells, so the firmware installs
`MU5_A` itself and enables its NVIC line. The corrupted request is written through
`Smt::write_request` with a correct CRC, then one bit of `impCrc` is flipped before the
ring. It compiles in `../mcu`'s `hil.rs`, so `scripts/hil/run.sh imx95 dist-scmi` grades the
usual bring-up stages plus `HIL S1`, this check's verdict; the `HWCHK-SCMI` lines
before it carry the details. The board image needs no change: only the application and
firmware from `dist-scmi` are used.

Passes when: the agent name reads back as `M7`, both completion forms return the same
answers, and one deliberately corrupted CRC comes back with status −129
(`SM_ERR_CRC_ERROR`), which shows the System Manager checks it.

**Passed on 2026-12-07** ([log](../verification/log/dec-7-imx95-scmi.md)), on the third run. BASE
v2.1, vendor `NXP`, agent 1 `M7`, the same on both forms, and the corrupted CRC came
back −129. Run 1 used the canonical `shmem` value as an address and bus-faulted. Run 2
compared the 16-byte name fields whole, including the bytes after the NUL, which the
System Manager leaves as residue. Both were bugs in the check firmware. The record and
the agent needed no change.

This brings BASE forward from SUP-C3's "first SCMI hardware run". BASE needs no clock
or pin rights; SUP-C3.6 keeps the check that the configuration grants the M7 its clocks.
i.MX 952 has no board, so its record is checked by the provenance test only.
