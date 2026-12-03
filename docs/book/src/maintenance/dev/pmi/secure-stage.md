# Secure Stage (i.MX 93)

**Status:** decided on 2026-12-02, after a hand-written prototype ran the melt-pot
firmware non-secure on an FRDM-i.MX93
([engineering log](../../log/dec-2-imx93-trustzone.md)). Nothing below is generated
yet. This is roadmap P6.3.

The i.MX 93 CM33 starts in secure state, and nothing in today's firmware leaves it, so
user code runs with every right its domain has. On STM32MP2 and i.MX 95 the controller
core's user code is non-secure, and the rule for every family is that it should be. The
secure stage closes that gap: a short generated routine runs at reset in secure state,
grants user code exactly the resources the manifest gives it, and branches to the
unchanged Embassy firmware in non-secure state.

It belongs to PMI because granting a core the resources it does not own is PMI's job.
On i.MX 95 the System Manager does it from its configuration; on STM32MP2, TF-A and
OP-TEE do it from their device trees; on i.MX 93 nobody does it for the CM33, so
Consortium does it at boot. PMI also takes over the access-control scope of the April
[RPI design](../rpi/index.md): the
[access-control IR](../hal/pin-assignment.md#access-control-ir) is where an ownership
decision is made once, and the secure stage is its i.MX 93 renderer.

## Decisions

Decided on 2026-12-02:

1. **On by default.** Every i.MX 93 CM33 build gets the stage. One manifest field turns
   it off, for debugging or for firmware that must stay all-secure; the proposed
   spelling is `[remoteproc.cm33] secure_stage = false`. STM32MP2 and i.MX 95 have no
   stage: their user code is already non-secure.
2. **A new crate, `consortium-pmi-trustzone`.** It holds the fixed assembly routine,
   the op type, the boot-section layout, and later the CMSE pieces. `consortium-pmi`
   stays a pure trait seam, and `consortium-runtime-mcu` stays portable.
3. **Suspend is unsupported for now, and documented.** TF-A re-initializes `TRDC_N`
   (OCRAM) and `TRDC_W` (GPIO2–4, AIPS2/3) from its own table when NICMIX or WAKEUPMIX
   powers back up, which takes those grants back from a running non-secure firmware.
   The fix is the first CMSE service (below) or TF-A's table, not the first version.
4. **Breadcrumbs stay when there is a debug ring.** With `[dbg.cm33]`, the stage leaves
   progress markers and SecureFault state in the ring's header, and the AP decodes them
   into a sentence. Without a ring, the stage is the bare grants and handover.

Decided with them, as consequences of the prototype rather than open choices:

5. **`consortium-cfg` generates only data.** The routine is fixed and reviewed once; the
   manifest-specific part is a table of `{ address, clear_mask, set_bits }`
   read-modify-writes. A wrong table is a host-testable snapshot diff, not new code.
6. **Pads and clock gates move into the stage.** IOMUXC stays secure-only and CCM
   becomes **read-only** for user code, so user code can neither re-mux a pad nor gate
   a clock it was not given, but it can read the clock roots for `frequency()`
   (roadmap P2.3). The read-only grant is a free `TRDC_A` MBC0 policy set to
   `NP(R) | NU(R)`; it was confirmed on hardware on 2026-12-03
   ([engineering log, Step 10](../../log/dec-2-imx93-trustzone.md#step-10-a-read-only-grant-december-3)).
   The HAL's i.MX 93 `clock::ungate` calls in driver constructors go away, and the
   prototype's full CCM grant becomes the read-only one.
7. **The stage owns the boot section.** NXP's kernel boots the CM33 from the ELF section
   named `.interrupts`. The stage's vector table opens that section at the boot address;
   `cortex-m-rt`'s `.vector_table` keeps its name, one TRDC block group higher.
8. **One crate, one link, one ELF.** The routine is `global_asm!` in the firmware's own
   link, as in the prototype. No second image, no merge step, and the `defmt` table
   stays in the same ELF the AP decodes with.

## What the Stage Does

In order, all from the CM33's boot address (code TCM `0x0FFE0000`, TRDC blocks 0–1,
which stay secure):

1. **Read user code's vector table** (initial stack, reset handler) into registers.
   After its TCM is granted, secure reads of it are refused.
2. **Apply the op table:**
   - pads (IOMUXC) and clock gates (CCM LPCG), while every block is still secure-only;
   - the read-only policy (a free MBC0 `GLBAC` slot, `NP(R) | NU(R)`), then CCM's
     block under it with `NSE`;
   - TRDC grants (`NSE` set for DID 2) for user code's TCM blocks, peripherals and GPIO
     ports, through TRDC's secure alias (`0x5…`);
   - the SAU's non-secure regions, then `SAU_CTRL.ENABLE`;
   - `NSACR` (FPU to non-secure) and `SHCSR.SECUREFAULTENA`.
3. **Route every interrupt to non-secure** (`NVIC_ITNS`).
4. **Grant shared memory last.** OCRAM blocks are granted after the last breadcrumb, so
   the stage can report up to the handover.
5. **Hand over:** `VTOR_NS`, `AIRCR.BFHFNMINS` (only now: once set, faults go through
   `VTOR_NS`), `MSP_NS`, then `BXNS` to user code's reset handler.

The rules the prototype paid for, which the generator and `Session` enforce:

- **TRDC through its secure alias.** Once the SAU is on, `0x4…` accesses are
  non-secure, and TF-A lets only secure privileged accesses reach TRDC's registers.
- **OCRAM in `TRDC_N` MBC3 `mem1`.** That memory checks the CM33's accesses; Linux's are
  checked in `mem0`. Blocks are 16 KiB.
- **A peripheral's own window.** MU1's CM33 side is side B (AIPS1 block 35); side A
  (block 34) is Linux's.
- **The stage touches only what it grants, and nothing whose clock gate is closed.**
  Either can stall the bus instead of faulting.
- **Read-only is a policy, not a bit.** The block word selects one of MBC0's eight
  shared `GLBAC` policies; TF-A uses 0, 6 and 7, so the stage takes a free one and
  must not change those three.
- **Three ways a denial shows up:** a precise BusFault for a peripheral, a silently
  dropped access for OCRAM, and a possible hang from inside the stage. The breadcrumbs
  exist because two of the three are silent.
- **Grants outlive the firmware.** `TRDC_A` keeps them until the SoC resets, so an
  all-secure firmware loaded afterwards cannot start until the board reboots.

## Integration into the Build Pipeline

```text
Consortium.toml
  │ Session: owners, pins, regions (+ stage checks)
  ▼
access-control IR  ── i.MX 93 renderer ──► op table + layout
  │                                            │
  ▼                                            ▼
consortium.gen.rs                          memory.x
  consortium_pmi_trustzone::stage!{..}       S_CODE region, `.interrupts` section,
  (op table, breadcrumbs on/off)             user code moved up 8 KiB
  │                                            │
  └──────────────► cargo build (one link) ◄────┘
                        │
                        ▼
                csti objcopy + ELF checks ──► dist/firmware/cm33.elf
```

**`consortium-data`.** Records what the generator needs and the prototype measured, per
TRDC instance: base, power domain, whether TF-A re-initializes it, and per MBC memory
the block count and size (`TRDC_A` AIPS1 128 × 64 KiB, code and system TCM 32 × 4 KiB;
`TRDC_N` OCRAM 40 × 16 KiB, CM33 in `mem1`). Each peripheral's block follows from its
address, which the chip dump already has.

**`Session`.** With the stage on, every resource user code touches (TCM, the manifest's
peripherals and GPIO ports, the `[[ipc.channel]]` and `[dbg.cm33]` windows) must map to
a grantable block. A resource whose block another owner uses is an error. One in a
domain TF-A re-initializes gets a warning that suspend is unsupported (decision 3).

**Lowering and codegen.** The i.MX 93 renderer turns the IR into the op table. The
generated module invokes the crate's macro, which places the table in `.s2_ops` under the
symbol the routine reads, and selects the breadcrumb variant when `[dbg.cm33]` exists:

```rust
::consortium_pmi_trustzone::stage! {
    breadcrumbs: 0x2048_4000,       // `[dbg.cm33]` base; omitted without a ring
    ops: [
        // TRDC_A MBC1 mem0 (code TCM), DID 2, blocks 2-7: user code
        [0x5428_2440, 0x8888_8800, 0x8888_8800],
        // ...
    ],
}
```

**Memory layout.** `remoteproc.rs` moves the vector and flash windows up by the stage's
size and adds the `S_CODE` region with its `.interrupts` output section, the lowering
the prototype wrote by hand in `[remoteproc.cm33]`. User code's RAM starts after system
TCM block 0, which the stage keeps.

**`csti` post-processing.** The rename rule is already in place: when the firmware links
the boot-vector section itself, `.vector_table` keeps its name
(`consortium-builder` `compile/firmware.rs`). The ELF checks grow by three: `.interrupts`
starts at the boot address and fits in the stage's blocks, `.vector_table` starts at the
moved vector origin, and no user-code segment falls in a stage block.

**The AP side.** `consortium-dbg`'s host recognizes a breadcrumb in place of the `CDBG`
magic and reports it, for example "secure stage stopped after step 3; SecureFault, SFAR
0x…", instead of "no CDBG header". The HIL harness prints it as it does today.

**Tests.** The op table and `memory.x` are snapshot tests in `consortium-cfg`; the ELF
checks get fixture ELFs in `consortium-builder`; the HIL run proves the handover with a
generated `trace!`-level line of `SCB_NS.CPUID` (zero only from non-secure state).

## Expanding to CMSE

None of this needs CMSE: the stage runs once and never returns. CMSE, a non-secure
callable region with secure gateway veneers, is for when user code needs the secure side
again at runtime. That may be far off, so this section fixes the direction rather than
the details.

**What would justify it, in order:**

1. **Re-applying grants after suspend.** A secure `regrant()` that replays the op
   table's `TRDC_N`/`TRDC_W` entries, called by user code on wake. It closes decision
   3's gap without a custom TF-A, and reuses the stage's own table walker.
2. **Runtime clock and pad changes.** With CCM and IOMUXC secure-only (decision 6), user
   code that needs to gate a clock or re-mux a pad at runtime must ask. That is a PMI
   provider: a `ClockProvider`/`PinctrlProvider` backend that calls veneers, next to
   `consortium-pmi-scmi`, so drivers and generated code do not change. The secure side
   checks each request against the manifest's grants.
3. **Secure-only peripherals,** such as EdgeLock (ELE) services, if a use case appears.

**How it would grow:**

- **Phase 1: assembly veneers.** The services above are table replays and checked
  register writes, so they fit in assembly, as the stage does. The crate gains a
  non-secure-callable region (an SAU region with `NSC` set, 32-byte aligned, in the
  stage's TCM blocks), one `SG; B.W <service>` veneer per service, and a Rust-side
  `extern "C"` declaration per veneer for user code. Returning uses `BXNS lr` after
  clearing the registers that carried secure state.
- **Phase 2: Rust services.** Once secure-side logic outgrows assembly, the secure side
  becomes its own Rust program with its own stack, data and panic path. That ends "one
  crate, one link": `csti` builds a secure image and a non-secure image, links the
  non-secure one against the secure image's import library (LLVM's linker can emit one
  for CMSE), and merges the two into one ELF. Rust's CMSE ABIs
  (`cmse-nonsecure-entry`, `cmse-nonsecure-call`) were nightly-only when last checked;
  phase 2 waits until they are stable or the repository accepts a nightly secure crate.

**Rules for every service, whichever phase:**

- Arguments are untrusted. Check every pointer from user code with `TT` against its
  non-secure permissions before using it, and copy rather than alias.
- A service only grants or changes what the manifest gave this core; the manifest's
  ownership remains the single source of truth.
- Secure state never leaks back: clear general and FPU registers before `BXNS`, and keep
  secure data out of non-secure memory.

## Not Built

1. `consortium-pmi-trustzone`, with the routine moved out of
   `examples/melt-pot/imx93/mcu/src/secure.s` and the macro.
2. TRDC geometry in `consortium-data`, the i.MX 93 renderer, `Session` checks, and the
   automatic layout shift.
3. Pads and clock gates in the stage, and removing the HAL's i.MX 93 `ungate` calls.
4. The three new ELF checks, and fixture tests for the existing rename rule.
5. Breadcrumb decoding in `consortium-dbg`'s host.
6. Suspend support (decision 3), and everything under CMSE.
7. Surviving a `remoteproc` restart without a SoC reset: the stage must revoke its
   previous grants before reading user code's vectors. Recorded with the other re-run
   failures in [Re-runs Without a Cold Reset](../hil/rerun-state.md).
