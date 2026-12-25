# i.MX 93, December 2, 2026 (Running Embassy Non-Secure)

The [hardware checks earlier that day](dec-2-hw-checks.md) found that the FRDM-i.MX93's
CM33 runs everything in secure state, and that it can rewrite its own TRDC record. This
entry is the prototype of roadmap P6.3 built on that: a short secure stage at reset
grants the firmware what it needs, then hands over to the unchanged Embassy firmware in
non-secure state. On the thirteenth board run that day, the firmware reported:

```text
HWCHK6 SCB.CPUID=0x411fd210 SCB_NS.CPUID=0x0 core="cm33"
```

`SCB_NS.CPUID` reads as zero only from non-secure state, so the Embassy firmware, its
executor, time driver, doorbell, IPC and `defmt` ring, ran non-secure. The stage table
of that run's HIL log was not captured with it.

Everything ran on the melt-pot bring-up manifest (`examples/melt-pot/imx93`,
`Consortium.bringup.toml`): no `[peripheral.*]`, MU1 doorbell, LPIT1 time driver, IPC
and the debug ring in OCRAM. The CM33 is started by NXP's `linux-imx` kernel through
remoteproc and NXP's TF-A, as before.

## Open Items

Status on 2026-12-22: 1, 2 and 4 are done, 3 and 5 are open.

1. **Generate the op table.** _Done: `SUP-C2.4`, and `mcu/src/secure.rs` is gone._ It is hand-written in `mcu/src/secure.rs`;
   `consortium-cfg` should emit it from the manifest (the i.MX 93 renderer of the
   access-control IR), with the block arithmetic from the
   [TRDC table](../../stale/references/hal-decisions.md#trdc-from-the-cm33).
2. **Make CCM read-only for user code.** _Done: `SUP-C2.5`/`C2.6`._ The prototype grants user code the whole CCM
   because HAL drivers still open their LPCG gates at runtime. The generated stage
   should open the gates itself and grant CCM read-only (Step 10), so `frequency()` can
   read the roots; the HAL's i.MX 93 `ungate` calls go away.
3. **Survive suspend.** _Open: suspend is unsupported._ TF-A rewrites `TRDC_N` (OCRAM) and `TRDC_W` when NICMIX or
   WAKEUPMIX powers back up, which would take OCRAM back from a running non-secure
   firmware. Needs TF-A's table, or shared memory moved to system TCM (`TRDC_A`).
4. **Strip the diagnostics.** _Done: the generated stage replaced the prototype. The
   firmware's HardFault breadcrumb and the stage's own breadcrumbs are kept on purpose._ The `HWCHK6` and `HWCHK7` checks were removed from the
   firmware on 2026-12-03 (HWCHK7's probe, stage ops and copy loop are in commit
   `9ca2671` if it needs re-running). The stage's breadcrumbs and probes, the
   firmware's HardFault breadcrumb and the `pre_init` marker remain as bring-up aids;
   the generated stage keeps only the grants, SAU, core settings and the handover.
5. **Cover the `csti` change.** `objcopy_firmware` now leaves `.vector_table` unrenamed
   when the firmware already links the boot-vector section (Step 1); it has no test of
   its own yet.

## The Design

One crate, one link, one ELF. The secure stage is a fixed assembly routine,
`mcu/src/secure.s`, embedded with `global_asm!(include_str!("secure.s"), options(raw))`,
so it needs no external assembler and no CMSE support in the compiler. It walks a table
of `{ address, clear_mask, set_bits }` read-modify-writes (`S_OPS` in
`mcu/src/secure.rs`), routes every interrupt to non-secure, and branches to the
firmware's reset handler:

```asm
    ldr     r6, =NS_VECTORS             @ user code's vector table, read first:
    ldr     r7, [r6]                    @ once its TCM is granted, secure reads fail
    ldr     r8, [r6, #4]
    ldr     r0, =S_OPS
1:  ldmia   r0!, {r2, r3, r4}           @ address, clear_mask, set_bits
    cbz     r2, 2f
    ldr     r5, [r2]
    bic     r5, r5, r3
    orr     r5, r5, r4
    str     r5, [r2]
    b       1b
    ...
    .inst.w 0xF3878888                  @ MSR MSP_NS, r7
    bic     r0, r8, #1
    .inst.n 0x4704                      @ BXNS r0
```

The two TrustZone instructions are raw encodings, checked with
`arm-none-eabi-objdump -m armv8-m.main`. The table grants DID 2 (the CM33) its TRDC
blocks, programs four SAU regions, and sets `NSACR` and `SHCSR`:

| Grant                                   | Where                                  | Blocks                     |
| --------------------------------------- | -------------------------------------- | -------------------------- |
| User code (vector table, `.text`, data) | `TRDC_A` MBC1 `mem0`, code TCM         | 2–31 of 32 × 4 KiB         |
| User RAM, stack, resource table         | `TRDC_A` MBC1 `mem1`, system TCM       | 1–31 of 32 × 4 KiB         |
| MU1 side B, LPIT1, CCM                  | `TRDC_A` MBC0 `mem0`, AIPS1            | 35, 47, 69 of 128 × 64 KiB |
| IPC window and debug ring               | `TRDC_N` MBC3 `mem0` and `mem1`, OCRAM | 0–7 of 40 × 16 KiB         |

The manifest moves the firmware up 8 KiB and places the stage at the boot address,
through hooks the schema already had:

```toml
[remoteproc.cm33]
vector = { origin = 0x0FFE2000, length = 0x1000 }
flash  = { origin = 0x0FFE3000, length = 0x1D000 }

[remoteproc.cm33.regions.S_CODE]
origin  = 0x0FFE0000
length  = 0x2000
reserve = false
execute = true
sections = [
  { output = ".interrupts", inputs = [".s0_vectors", ".s1_text", ".s2_ops"], keep = true, insert_after = ".rodata" },
]
```

With no debugger attached, a silent failure looked the same at every stage, so most of
the work below is making the board say where it stopped.

## Step 1: The Secure Stage Never Ran

The first run printed `SCB_NS.CPUID=0x411fd210`: the firmware was still secure, and
behaved exactly as before.

NXP's kernel does not start the CM33 at a fixed address. `imx_rproc_get_boot_addr`
(`linux-imx` `lf-6.12.y`) returns the address of the ELF section named `.interrupts`,
and `imx_rproc_start` passes it to TF-A (`IMX_SIP_RPROC_START`), which writes it to
`REG_SRC_GLOBAL_GPR9` (`plat/imx/imx93/src.c`; 0 selects the default `0x0FFE0000`).
`csti` renames `cortex-m-rt`'s `.vector_table` to `.interrupts` for i.MX 93, so the CM33
booted straight into the firmware at `0x0FFE2000`, skipping the stage at `0x0FFE0000`.

**Fix:** the stage's output section is named `.interrupts`, and `csti` leaves
`.vector_table` unrenamed when the firmware already links the boot-vector section
(`consortium-builder` `compile/firmware.rs`).

## Step 2: No Way to Read the Breadcrumbs

The next run never reached `init()`. The stage left progress markers in system TCM block
0, which stays secure for the CM33, but Linux could not read them: there is no `devmem`
on the image, `dd if=/dev/mem` returned nothing, and the same read through Python's
`mmap` died with a Bus error.

**Fix:** the breadcrumbs moved into the debug ring's header at `0x20484000`, which the
AP's HIL trace already prints as `CDBG magic=<word 0> write=<+6> read=<+8> cap=<+0xA>
flags=<+0xC>` while the ring is not yet live. Every later step reads from that line.
The stage writes there through OCRAM's secure alias `0x30484000` until it hands OCRAM
over; user code writes `0x5EC00004` on entering `main` and `0x5EC00006` from a
`#[pre_init]` hook, and its HardFault handler records the PC there.

## Step 3: The Stage Locked Itself Up

```text
CDBG magic=0x5ec00003 write=38400 read=33 cap=65024 flags=0xfe00
```

Marker 3 is the handover. The OCRAM grant was then the stage's last TRDC write, made
after the SAU was enabled. The SAU's region 3 makes `0x4000_0000–0x4FFF_FFFF`
non-secure, so the write to `0x4902_6440` went out as a non-secure access, which TF-A's
protection of TRDC's own registers (secure privileged only) refuses. The fault handler
made the same write to undo the grant, faulted again, and the core locked up.

**Fix:** all TRDC accesses use the secure alias (`0x5…`), which the SAU leaves secure.

## Step 4: Is `TRDC_N` Reachable?

The same marker came back. The stage now read `TRDC_N` before writing it, one marker per
access, and the fault handler only revoked a grant that a flag in secure TCM said had
landed:

```text
CDBG magic=0x5ec00003 write=1040 read=8452 cap=65024 flags=0x0
```

`HWCFG0` = `0x2104_0410` (four MBCs), DID 2's OCRAM word read `0`, and no fault was
recorded. `TRDC_N` was fine.

## Step 5: Is the Attribution Right?

The stage recorded `SAU_TYPE` and ran `TT` on the firmware's addresses:

```text
CDBG magic=0x5ec00003 write=0 read=62 cap=8 flags=0x3e
```

Eight SAU regions; `TT(0x0FFE3000)` = `0x003E_0000` (SAU region 0 valid, read-write from
both states, S = 0), and the stack the same. The attribution was right.

This step also found why every failure so far had been silent: the table set
`AIRCR.BFHFNMINS` early, so any later fault was taken non-secure through `VTOR_NS`,
which was not set until the handover. `BFHFNMINS` moved to just before `BXNS`.

## Step 6: Non-Secure Access Works

The stage read through addresses the SAU marks non-secure (secure loads from them go out
as non-secure transactions, as user code's would), then called an empty firmware
function with `BLXNS`:

```text
CDBG magic=0x5ec00003 write=18450 read=0 cap=15 flags=0x3e
```

The code TCM read returned `0x4812`, the firmware's first `Reset` instruction; the stack
TCM and MU1 side A read back; and `__ns_probe` returned, after a non-secure fetch and a
non-secure stack push. What remained between the probe and the real handover was the
OCRAM grant, `VTOR_NS` and `BFHFNMINS`.

## Step 7: OCRAM Writes Vanish

The stage wrote marker `0x45` through OCRAM's non-secure address right after granting
it. The line still read `0x5ec00003`, with no fault recorded: the write was dropped
without a bus error. That also explains the runs since Step 2: user code probably ran,
and every OCRAM write it made (markers, the logger header, the IPC descriptor) vanished.

Block size was the first suspect, since NXP's TF-A opens only blocks 0–3 to Linux. The
stage recorded the geometry:

```text
CDBG magic=0x5ec00003 write=40 read=14 cap=40 flags=0x3e
```

`MBC3` `mem0` `GLBCFG` = `0x000E_0028`: 40 blocks of 16 KiB, and `mem1` also has 40.
The IPC window is block 0 and the ring block 1, so the original grant already covered
both.

**Fix:** grant the same word in `mem1`. TF-A opens Linux's non-secure blocks only in
`mem0`; the CM33's accesses are checked in `mem1`.

## Step 8: The Firmware Talks

The next run produced ordinary `defmt` output from the non-secure firmware:

```text
hardfault: pc=0x0ffe4fa0 lr=0x0ffe37d3 xpsr=0x09000000
hardfault: cfsr=0x00008200 hfsr=0x40000000 mmfar=0x44230128 bfar=0x44230128 sfsr=0x00000000 sfar=0x00000000
```

A precise BusFault at `0x4423_0128`, raised while `init()` built the doorbell: MU1
**side B** (`0x4422_0000 + 0x1_0000`, AIPS1 block 35), the CM33's window. The table
had granted block 34, side A, which Linux drives. A denied peripheral access raises a
bus error, unlike OCRAM.

**Fix:** grant block 35 instead of 34.

## Step 9: The Probe Was the Problem

Two runs stopped at marker `0x42`, the stage's own read of MU1. First it still read
side A, no longer granted; then side B, whose clock gate stays closed until the
firmware's doorbell opens it. Neither read returned, and no fault was recorded. The
peripheral probe was removed; the firmware's own fault in Step 8 had already proven the
MU path.

The next run printed `HWCHK6 … SCB_NS.CPUID=0x0`.

## Step 10: A Read-Only Grant (December 3)

Roadmap Phase 2 needed to know whether user code can keep reading clock roots once the
CCM is secure-only. TRDC's per-block word holds only a policy index and `NSE`; the
policies are MBC0's eight global `GLBAC` registers, shared by all domains. NXP's TF-A
(`imx-atf` `lf_v2.12`, `plat/imx/imx93/trdc_config.h`) configures only policies 0
(`0x6666`), 6 and 7 on `TRDC_A` MBC0, and its lock pass rewrites only those, so 1–5
are free and unlocked.

HWCHK7 tested it on IOMUXC (AIPS1 block 60), standing in for the CCM: same MBC, always
clocked, and unused by the bring-up firmware, whose drivers still write CCM gates. The
stage wrote `GLBAC1 = 0x44` (`NP(R) | NU(R)`) and set block 60 to policy 1 with `NSE`.
User code, non-secure, then read and wrote CAN2's RX input select (`0x443C_0364`,
unused on the FRDM), with a BusFault handler that steps over a faulting access:

```text
HWCHK7 TRDC_A MBC0 GLBAC0-7=[0x6666, 0x44, 0x0, 0x0, 0x0, 0x0, 0x0, 0x6000] DID2 blk56-63=0x00090000
HWCHK7 read  0x443c0364 -> 0x1 ok
HWCHK7 write 0x443c0364 FAULT cfsr=0x8200 bfar=0x443c0364, now Some(1)
```

- The policy write held, and policies 2–6 read as zero.
- The non-secure read succeeded.
- The non-secure write was refused with a precise BusFault (`PRECISERR | BFARVALID`,
  `BFAR` the target) and the register kept its value.

So the stage can give user code read-only access to a block. `TRDC_A` is never
re-initialized by TF-A, so this grant also survives an A-core suspend.

## What the Generated Stage Must Do

- **Boot from `.interrupts`.** On NXP's kernel that section's address is the CM33's
  boot address; the stage owns it.
- **Write TRDC through its secure alias,** and finish every TRDC write before relying on
  a block's new state. Once the SAU is on, `0x4…` accesses are non-secure, and TF-A lets
  only secure privileged accesses reach TRDC.
- **Grant OCRAM in `mem1`** (the CM33's path), at 16 KiB granularity.
- **Grant each peripheral's own window,** such as MU1 side B, not the block Linux uses.
- **Touch nothing it does not grant, and nothing whose clock gate is closed.** A
  secure-stage access to either can stall rather than fault.
- **Set `BFHFNMINS` last,** with `VTOR_NS`, right before `BXNS`.
- **Expect three failure behaviours:** a denied peripheral access is a precise
  BusFault, a denied OCRAM access is silently dropped, and a gated or ungranted access
  from the stage can hang.
- **A block can be granted read-only** through a free MBC policy (Step 10): a refused
  write is a precise BusFault.
- **Grants outlive the firmware.** `TRDC_A` keeps them until the SoC resets, so an older,
  all-secure firmware will not start again until the board reboots.
