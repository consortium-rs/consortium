# Secure Stage and CMSE (`consortium-pmi-cmse`)

> **Archived.** This design records the i.MX 93 implementation. See [platform management](../support/pmi/index.md) for current behavior and [EXP-D](../roadmap/expansion.md#exp-d-crypto-cry) for further CMSE work.

**Status:** decided on 2026-12-02, after a hand-written prototype ran the melt-pot
firmware non-secure on an FRDM-i.MX93
([engineering log](../verification/log/dec-2-imx93-trustzone.md)). Revised on 2026-12-08:

- the crate is renamed from `consortium-pmi-trustzone` to `consortium-pmi-cmse`;
- the reset stage keeps only what must happen before the handover;
- claiming a peripheral's clock and pads becomes a CMSE service that generated `init()`
  calls after the handover;
- clock rates are never changed;
- STM32MP2's M33 is reserved as the second user.
- _(later on 2026-12-08)_ claims go through `consortium-hal::claim`, a seam in the HAL,
  and this crate provides its i.MX 93 backend instead of a `Claims` handle of its own.

This is roadmap SUP-C2, built in [SUP-C2](sup-c2-imx93.md). The reset stage,
the grant table, the services and generated `init()`'s use of them exist
(SUP-C2.1–C2.6). On the FRDM-i.MX93 the first boot and a `remoteproc` restart pass
every graded stage (SUP-C2.9, [Dec 21 log](../verification/log/dec-21-platform-runs.md#p7-warm-restart-investigation)).

The i.MX 93 CM33 starts in secure state, and nothing in today's firmware leaves it, so
user code runs with every right its domain has. On STM32MP2 and i.MX 95 the controller
core's user code is non-secure, and the rule for every family is that it should be. On
i.MX 93 nobody grants the CM33 its resources, so Consortium does. The crate has two
parts:

- a short **reset stage** that runs in secure state, grants user code what it needs to
  start, and hands over to the unchanged Embassy firmware in non-secure state;
- a small set of **secure services**, CMSE entry points that stay resident in the
  stage's TCM. Generated `init()` calls them to claim each owned peripheral's clock and
  pads. User code may call the same services later.

It belongs to PMI because granting a core the resources it does not own is PMI's job.
On i.MX 95 the System Manager does it from its configuration. On STM32MP2, TF-A and
OP-TEE do it from their device trees. On i.MX 93 nobody does it for the CM33, so
Consortium does it in the firmware. PMI also takes over the access-control scope of the
April [RPI design](rpi.md): the
[access-control IR](pin-assignment.md#access-control-ir) is where an ownership
decision is made once, and this crate is its i.MX 93 renderer.

## One sequence on every family

Generated MCU code follows the same order on every family. Each family carries out each
phase its own way, and some phases are done by someone else:

| Phase                            | STM32MP2 (A35-TD)                                          | i.MX 93                                       | i.MX 95/952                                |
| -------------------------------- | ---------------------------------------------------------- | --------------------------------------------- | ------------------------------------------ |
| 0. Initial claim (secure, reset) | OP-TEE/TF-A through RIF; ST's secure M33 image             | **The reset stage** (below)                   | the System Manager's `.cfg`                |
| 1. Handover                      | ST's secure image `BXNS`es to the NSVTOR Linux programmed  | **`BXNS`** from the reset stage               | none: the Cortex-M7 has no TrustZone       |
| 2. Logger, MPU, NVIC             | generated `init()`                                         | generated `init()`                            | generated `init()`, plus the SCMI agent    |
| 3. **Claim runtime resources**   | the HAL's register backend: CID check, `rcc::enable`, pads | the **CMSE backend** → services: clocks, pads | the SCMI backend: `CLOCK_CONFIG_SET`, pins |
| 4. Snapshot, check, time driver  | generated `init()`                                         | generated `init()`                            | generated `init()`                         |
| 5. Channels, then user code      |                                                            |                                               |                                            |
| 6. Runtime enable/disable        | `claim::enable`/`disable`                                  | `claim::enable`/`disable`                     | `claim::enable`/`disable`, SCMI provider   |

Phase 3 is where the families align. Every family claims through the HAL's
`consortium-hal::claim` seam: `claim::enable::<T>()` per gated instance and
`assign_pins!` for pads. Each chip HAL holds one installed `ClaimBackend` and counts
references per key, so the same calls run on every family against a different backend:

- STM32MP2's built-in register backend;
- `consortium-pmi-cmse`'s CMSE backend on i.MX 93;
- `consortium-pmi-scmi`'s backend on i.MX 95/952.

Drivers claim in their constructors and release on `Drop`
([SUP-C, STM32MP2, decision 5](../support/hal/sup-c1-stm32mp2.md#decisions-to-confirm),
decided 2026-12-08). The
STM32MP25 CM0+ has no TrustZone, and uses the register backend.

## Decisions

Decided on 2026-12-02, revised where marked:

1. **On by default.** Every i.MX 93 CM33 build gets the stage. One manifest field turns
   it off, for debugging only: `[remoteproc.cm33] secure_stage = false`. With it off,
   the CM33 runs all-secure, and generated `init()` installs `hal-imx9`'s built-in
   register backend (today's `ungate` and IOMUXC applier, moved behind the seam, valid
   only in secure state) instead of the CMSE one. STM32MP2 and i.MX 95 have no stage: their user code is
   already non-secure.
2. **One crate, `consortium-pmi-cmse`** _(renamed 2026-12-08)_. It holds the fixed
   reset routine, the grant-table format, the `stage!` macro, the CMSE entry points,
   and `Cmse`, the non-secure handle that implements `consortium_hal::claim::ClaimBackend`
   and `consortium_hal::pmi::ClockProvider`. It is named after how requests travel, as
   `consortium-pmi-scmi` is. `consortium_hal::pmi` stays a pure trait seam, and
   `consortium-runtime-mcu` stays portable.
3. **Suspend is unsupported for now, and documented.** TF-A re-initializes `TRDC_N`
   (OCRAM) and `TRDC_W` (GPIO2–4, AIPS2/3) from its own table when NICMIX or WAKEUPMIX
   powers back up. That takes those grants back from a running non-secure firmware.
   The fix is a `regrant()` service ([Later services](#later-services)) or TF-A's
   table, not the first version.
4. **Breadcrumbs stay when there is a debug ring.** With `[dbg.cm33]`, the reset stage
   leaves progress markers and SecureFault state in the ring's header, and the AP decodes
   them into a sentence. Without a ring, the stage is the bare grants and handover.
   After the handover the logger runs, so a refused claim is a `defmt` message, not a
   breadcrumb.
5. **`consortium-cfg` generates only data.** The routine and the services are fixed
   code, reviewed once. The manifest-specific part is the grant table. A wrong table
   is a host-testable snapshot diff, not new code.
6. **IOMUXC stays secure-only, and CCM is read-only for user code** _(revised
   2026-12-08)_. User code can neither re-mux a pad nor gate a clock directly, and it
   reads the clock roots for `frequency()` (roadmap SUP-C0.2). The read-only grant is a
   free `TRDC_A` MBC0 policy set to `NP(R) | NU(R)`, confirmed on hardware on
   2026-12-03
   ([engineering log, Step 10](../verification/log/dec-2-imx93-trustzone.md#step-10-a-read-only-grant-december-3)).
   Pads and clock gates are applied by services that check each request against the
   grant table, not by reset ops. The HAL's i.MX 93 `clock::ungate` calls and its CM33
   register pad applier go away.
7. **The stage owns the boot section.** NXP's kernel boots the CM33 from the ELF section
   named `.interrupts`. The stage's vector table opens that section at the boot address.
   `cortex-m-rt`'s `.vector_table` keeps its name, one TRDC block group higher.
8. **One crate, one link, one ELF.** The routine and the services are `global_asm!` in
   the firmware's own link, as in the prototype. There is no second image and no merge
   step, and the `defmt` table stays in the same ELF the AP decodes with.
9. **Clocks: enable and disable only** _(2026-12-08)_. No family's controller core
   changes a clock rate, parent or divider at runtime. On both M33 families the clock
   tree keeps the rates the board set (Linux's CCM on i.MX 93, OP-TEE's flexgen on
   STM32MP2):
   - a `clock = <Hz>` request or a pinned `source` on an M33 peripheral is rejected at
     build time (`CFG0811`), with a hint to use `expect`. On STM32MP2 that also means
     no flexgen snippet;
   - `expect` and `tolerance` are accepted, because they only check;
   - `ClaimBackend` has no rate operation, and `Cmse`'s `ClockProvider::set_rate`
     returns `Unsupported`.

   The reasons: both M33s behave the same; neither owns the roots it would change, so a
   change would race Linux's clock framework or rewrite OP-TEE's configuration; and the services stay
   plain read-modify-writes with no `BUSY` polling. The words are `enable`/`disable`,
   as in `ClockProvider` and STM32MP2's `rcc::enable`. On i.MX 93, `enable` opens the
   peripheral's LPCG ("ungate") and `disable` closes it. The first `enable` of a gate
   also clears its CCM root's `OFF` bit: an on/off gate, not a rate, and Linux's
   `clk_disable_unused` sets it on every root no Linux driver holds (FRDM-i.MX93,
   2026-12-21). That write waits for the root's `BUSY`, as Linux's does.

10. **Stable Rust only** _(2026-12-08)_. Rust's `cmse-nonsecure-entry` and
    `cmse-nonsecure-call` ABIs are not used. The crate does by hand, in assembly,
    what they would generate ([CMSE on stable Rust](#cmse-on-stable-rust)).
11. **STM32MP2's M33 is reserved** _(2026-12-08)_. It makes the same claim calls now,
    through the HAL's built-in register backend, so generated code and user code are
    the same on both M33s. A secure backend in this crate is reserved for a future M33
    secure side ([STM32MP2: reserved](#stm32mp2-reserved)).
12. **The seam is in the HAL** _(2026-12-08)_. `ClaimBackend` lives in `consortium-hal`,
    and this crate implements it; no chip HAL depends on this crate. A chip HAL calling
    a PMI crate directly would close the cycle `consortium-core → chip HAL → PMI crate
→ consortium-core`, and Cargo rejects package cycles even through optional
    dependencies. SUP-C removes the first edge too, by moving the doorbell
    constructors into the chip HALs
    ([SUP-C, STM32MP2, SUP-C1.0](../support/hal/sup-c1-stm32mp2.md#sup-c10-doorbell-constructors-move-to-the-chip-hals)).

## What the Stage Does

At reset, in secure state, from the CM33's boot address (code TCM `0x0FFE0000`, TRDC
blocks 0–1, which stay secure):

1. **Revoke first.** When breadcrumbs are enabled, reclaim both OCRAM ports
   before writing step 0 through the secure alias. Walk the full grant table
   and apply each grant entry's `clear` only, including OCRAM again. This
   clears `NSE` for DID 2 on every block the table can grant, including blocks that
   only services grant. On a cold boot it is a no-op. On a `remoteproc` restart it takes
   back the previous run's grants, so the next step's secure reads succeed.
2. **Read user code's vector table** (initial stack, reset handler) into registers.
   After its TCM is granted, secure reads of it are refused.
3. **Apply the reset part of the table:**
   - CCM's policy (a free MBC0 `GLBAC` slot, `0x6644`: secure read/write, non-secure
     read-only), then CCM's and ANATOP's blocks under it with `NSE`;
   - TRDC grants (`NSE` set for DID 2) for user code's TCM blocks, through TRDC's
     secure alias (`0x5…`): code TCM blocks 2–31, and system TCM blocks 3–14 and
     20–28 only (see [the restart rules](#rules-the-prototype-paid-for));
   - the SAU's non-secure regions and the non-secure-callable (NSC) region that holds
     the entry points, then `SAU_CTRL.ENABLE`;
   - `MSPLIM_S` at the base of the services' secure stack, `NSACR` (FPU to non-secure)
     and `SHCSR.SECUREFAULTENA`.
4. **Route the interrupts assigned to CM33 firmware to non-secure** (`NVIC_ITNS`).
5. **Grant shared memory last.** OCRAM blocks for the IPC and debug windows are granted
   after the last breadcrumb, so the stage can report up to the handover.
6. **Hand over:** `VTOR_NS`, `AIRCR.BFHFNMINS` (only now: once set, faults go through
   `VTOR_NS`), `MSP_NS`, clear `r0`–`r12` and the flags, then `BXNS` to user code's
   reset handler.

Peripherals are not granted here. The doorbell's MU window, LPIT1 for the time driver,
and every owned peripheral are claimed after the handover through the services, so a
refused claim is a `ClaimError` instead of a breadcrumb.

## The Services

The entry points `Cmse` calls after the handover, on behalf of the HAL's claims and
user code's `ClockProvider`. Each takes
at most four 32-bit scalars in `r0`–`r3` and returns a status in `r0`:

| Entry point                                  | Arguments                                              | Does                                                                                                               |
| -------------------------------------------- | ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| `__pmi_cmse_version()`                       | none                                                   | returns the ABI version (bits 31:24) and 24 bits of the grant table's FNV-1a hash                                  |
| `__pmi_cmse_clock_enable(key)`               | the instance's LPCG offset (its HAL `ClockKey`)        | if an entry has that key: the first reference turns its CCM root on and opens the LPCG, then grants the TRDC block |
| `__pmi_cmse_clock_disable(key)`              | the same                                               | the last reference revokes the TRDC block, then closes the LPCG                                                    |
| `__pmi_cmse_pad_claim(pad, mux, daisy, ctl)` | mux offset; mux word; daisy offset and value; CTL mask | writes `SW_PAD_CTL`, `SELECT_INPUT` and `SW_MUX_CTL` if the tuple matches an entry                                 |

Statuses:

| Status | Meaning                               | Through the seam             |
| ------ | ------------------------------------- | ---------------------------- |
| `0`    | ok                                    |                              |
| `1`    | not granted: no table entry matches   | `ClaimError::NotGranted`     |
| `2`    | invalid argument                      | `ClaimError::Denied(status)` |
| `3`    | reference-count overflow or underflow | `ClaimError::Denied(status)` |
| `4`    | unsupported                           | `ClaimError::Denied(status)` |

A clock claim, made by a driver constructor, returns `ConfigError::NotGranted`. A pad
claim, made by `assign_pins!` in generated `init()`, panics with the manifest entry, as
the i.MX 95 `Denied` path does (`peripheral.lpuart5.pin.tx: not granted`).

How they behave:

- **Grant and gate move together.** `enable` opens the gate before it grants the block.
  `disable` revokes the block before it closes the gate. A stray access to a disabled
  peripheral is then a precise BusFault, never an access to a closed gate, which can
  stall the bus.
- **Two reference counts.** One per gate, because MU1 and MU2 share one. One per TRDC
  block, because two CM33 peripherals may share a 64 KiB block (two _owners_ may not;
  see `Session` below). As on STM32MP2, the gate count records whether the gate was
  open before the first reference and restores that state on the last.
- **The root comes on first, and stays on.** Each gate's entry names the functional
  root above it (`CLOCK_ROOTn_CONTROL`, from the chip dump's `clock_root`). The first
  reference clears that root's `OFF` bit if it is set, before the LPCG write, and
  waits a bounded time for `STATUS0.BUSY`, as Linux's
  `imx93_clk_composite_gate_endisable` does. No release sets `OFF` again: a bus root
  is shared with Linux, and Linux may enable a root while the CM33 holds it, so turning
  it off would stop Linux's clock. The cost is the root's idle power after the last
  release. The HAL's rate read (`clock::imx93`) ignores `OFF` for the same reason, so
  generated `init()` can read a rate before any claim.
- **The LPCG write follows Linux's `imx93_clk_gate_do_hardware`:** through `LPM_CUR`
  when `AUTHEN.CPULPM_EN` is set, otherwise through `DIRECT.ON`. The branch is code in
  the service, decided at runtime, as in today's `clock::ungate`.
- **CCM is lifted around the write.** User code reads CCM through a non-secure,
  read-only grant, and a TRDC block with `NSE` set refuses _secure_ accesses. So the
  service returns CCM's block to its boot state (secure, GLBAC0, as revoke-first
  leaves it), writes the LPCG through the secure alias, and restores the grant, all
  under `PRIMASK_S`. CCM's grant is the first reset grant in the table. ANATOP,
  whose PLLs the HAL's CCM reader also reads, gets the same read-only grant.
- **Pads are claim-only.** No service releases or re-muxes a pad. A GPIO-function pad's
  claim also sets its port's `PCNS.NSE<n>` bit, so non-secure code may drive the pin,
  and the GPIO port is claimed as a peripheral (`clock_enable` on its gate and block).
  A GPIO pad claim requires the port's clock to be held already (a pin claims its
  bank first), and because the granted block refuses secure accesses, the service
  lifts the bank's `NSE` bit around the secure `PCNS` write, as it does for CCM.
  `ICNS`, which non-secure GPIO interrupts would need, is not written yet.
- **Requests are checked against the table, never trusted.** A clock key must name an
  entry, and a pad claim must match one exactly. The non-secure side cannot name an
  arbitrary register: it passes a key or a value tuple, and the service writes only
  addresses from the table.
- **No service touches a rate.** There is no rate, parent or divider service
  (decision 9).
- **Reentrancy.** Each service raises `PRIMASK_S` around its read-modify-writes and
  reference counts, then restores it, so a non-secure interrupt that calls a service
  cannot interleave with one in progress. The services do not wait on hardware, so the
  masked window is a few dozen cycles.
- **Secure state** (reference counts, the secure stack) lives in system TCM block 0,
  which the stage keeps secure. The counts are in `.s3_state` at its base, which the
  reset stage zeroes on every start, as revoke-first clears the grants. A gate the
  previous run left open is then found open and left open on the last release.

## The Non-Secure Side

`consortium_pmi_cmse::Cmse` is a zero-sized handle. Generated `init()` installs it in
`hal-imx9`'s claim slot, and user code gets it in `Peripherals::PLATFORM`, the field
i.MX 95 uses for its SCMI provider.

- **`consortium_hal::claim::ClaimBackend`:** `clock_enable(key)`/`clock_disable(key)`
  call the services with the LPCG offset. The HAL counts references per key, so the
  services see only the first enable and the last disable. They still count per gate
  and per block themselves, because they cannot trust their caller.
- **`PadApplier`** (the seam's supertrait): computes the IOMUXC words from the `PadId`,
  `Mux` and `PinConfig`s that `assign_pins!` passes, and makes one `pad_claim` call per
  pad. The slice never crosses into secure state, only the four words it produced.
- **`consortium_hal::pmi::ClockProvider`**, for runtime use: `enable`/`disable` go through the
  same counted path as the HAL's claims, `set_rate` returns `Unsupported`, and `rate`
  reads the HAL's CCM reader. The services never wait, so the futures resolve on their
  first poll.

Generated `init()` checks `__pmi_cmse_version()` against the table it was generated
with, then calls `claim::install(Cmse)` before the first driver, the doorbell and the
time driver. Clock keys are the instances' own `T::LPCG`, so no ids are generated and
none appear in user code.

## CMSE on Stable Rust

Rust's `extern "cmse-nonsecure-entry"` and `extern "cmse-nonsecure-call"` ABIs were
nightly-only when last checked, and the repository uses stable Rust. Both are
**secure-side** ABIs. The non-secure caller needs neither: it declares each entry point
as an ordinary `extern "C"` function and calls it with `bl`. What the ABIs would
generate is written by hand in the crate's `global_asm!`.

**`cmse-nonsecure-entry`, for every service:**

1. **Entry in NSC memory.** Each entry point is `SG` followed by `B.W
__acle_se_<name>`, in a section linked into the NSC SAU region, which is 32-byte
   aligned. The stubs are written by hand in the one-link model. The `__acle_se_`
   names match ACLE, so LLD's `--cmse-implib` can generate the stubs if a later phase
   splits the images.
2. **Arguments in registers only.** At most four 32-bit scalars in, one `u32` out. The
   compiler would reject an entry function whose arguments spill to the stack; here
   the convention does. Because no pointer crosses, no service needs a `TT` check.
3. **Stack.** SP is banked, so after `SG` the service runs on the secure stack.
   `MSPLIM_S` makes an overflow a fault instead of a write into TCM.
4. **Clear on return.** `r1`–`r3` and `r12` are zeroed (`r0` carries the status), and
   so are the flags (`msr APSR_nzcvq`). `r4`–`r11` are restored to the caller's values.
   Secure code never uses the FPU, so `CONTROL_S.SFPA` stays clear and there is no FP
   state to clear.
5. **Return with `bxns lr`.** `SG` from non-secure state left `lr` bit 0 clear, so this
   returns to non-secure code.

The exit sequence is written once, in the macro that emits every entry point, so a new
service cannot forget a register.

**`cmse-nonsecure-call`: not used.** No service calls into non-secure code. If the
secure side ever needs to signal non-secure code, it pends an interrupt whose
`NVIC_ITNS` bit routes it to non-secure, rather than calling a function pointer. The one
transfer into non-secure code is the stage's one-way handover, which clears
`r0`–`r12` and the flags before `BXNS` because there is nothing to return to.

**Rust services, if assembly is outgrown.** A service body can become a plain
`extern "C"` Rust function, called from a hand-written `__acle_se_<name>` shim:
`push {r4, lr}`, `bl` to the Rust function, the clearing of step 4, `pop`, `bxns lr`.
The ABI's work stays in assembly, so this does not wait for the ABIs to stabilize. It
does need a secure panic path and a guarantee that the Rust code uses no FPU, so it
waits for a service that needs it.

## CMSE Checks

**Host (`just test support host`):**

- **Entry and exit encoding.** The crate is built for `thumbv8m.main-none-eabihf` into
  a fixture ELF, read with `object`. Every `__acle_se_*` stub begins with `SG`
  (`0xE97F_E97F`) followed by a `B.W` to its body. Every `bxns lr` in a body is
  preceded by the fixed clearing sequence's encoding.
- **No FPU in secure code.** No VFP or MVE encoding appears in the secure sections of
  the fixture.
- **The table logic,** over a fake register file: grant, refuse, both reference counts
  (including MU1/MU2 sharing a gate and two peripherals sharing a block), the gate and
  grant order, and the revoke-first walk, cold and warm.
- **The pad words.** The non-secure applier's encoding of every `PinFor` row matches
  the entry the generator wrote for the same manifest pad.

**ELF (`csti`, with the three layout checks below):**

- the NSC region is 32-byte aligned, lies in the stage's secure TCM blocks, and holds
  only the entry-point section; no other section overlaps it, so no stray `SG` bit
  pattern becomes an entry point;
- every entry point user code calls resolves into that section;
- the secure stack is reserved, and the `MSPLIM_S` value in the table is its base.

**Hardware (SUP-C's `HIL P<n>`, see the [plan](sup-c2-imx93.md#sup-c29-the-board-run)):**

- `__pmi_cmse_version()` answers from non-secure state with the build's table hash;
- after each entry point returns, an `asm!` probe reads `r1`–`r3` and `r12` as zero;
- a claim the table lacks returns status 1, not a fault;
- an access after `clock_disable` is a precise BusFault, caught with `CCR.BFHFNMIGN`
  under `FAULTMASK`, not a hang;
- `set_rate` returns `Unsupported`.

## STM32MP2: Reserved

The [EXP-D2 roadmap](../roadmap/expansion.md#exp-d2-stm32mp2) supersedes this reservation.

STM32MP2's M33 implements TrustZone too, and resets in secure state at the address
SYSCFG holds. In the DK's A35-TD configuration that secure side already belongs to the
boot firmware. The Linux tree reserves `tfm-code@80000000` and `tfm-data@80900000` next
to `cm33-cube-fw@80100000`, and the `m33` remoteproc node programs only
`st,syscfg-nsvtor`. So a secure image Consortium does not build hands over to our
non-secure one. That is an inference from the tree, and the M33 cannot confirm it
itself: its read of `CA35SYSCFG`'s `M33_INITSVTOR_CR` on the DK is an illegal access to
the CA35 subsystem (CA35SS: IAC ID 157, RCC ID 106), which OP-TEE turns into a panic
and a system reset (2026-12-21). Confirming it needs a read from the A35 side.

Even with a secure side of its own, the M33 is CID2, not the trusted-domain CID, so it
could not write RIFSC, RISAF, RISAB or RCC's RIF configuration. RIF already gives CID2
its resources in non-secure state. So today there is nothing for a secure M33 side to
claim.

What is reserved, so a later secure backend is a table and addresses rather than a new
protocol:

- **The API.** STM32MP2 code makes the same `claim::enable::<T>()` calls and
  `assign_pins!` through the same seam. `hal-stm32mp2`'s built-in register backend
  answers them: the RIFSC CID check, then `rcc::enable`/`disable`, and the register pad
  applier. Generated `init()` is the same sequence, minus the install, because the
  register backend is the default. This crate is not linked on STM32MP2 today.

- **The service ABI.** Entry-point names, scalar arguments, statuses, the table format
  and the CMSE checks are written chip-neutral. The secure backend, behind a reserved
  `secure` feature that is a `compile_error!` today, would add only a reset stage,
  service bodies for RCC and GPIO, and a second `ClaimBackend` impl for
  `claim::install`.
- **When it would be used:** an M33-TD configuration, or an OP-TEE configuration that
  loads Consortium's secure M33 image. Its first use would be a resource RIF gives CID2
  in _secure_ state (a secure-only peripheral the M33 must share with no one), not
  clocks or pads.

## Integration into the Build Pipeline

```text
Consortium.toml
  │ Session: owners, pins, regions (+ stage checks, CFG0811)
  ▼
access-control IR  ── i.MX 93 renderer ──► grant table + layout
  │                                            │
  ▼                                            ▼
consortium.gen.rs                          memory.x
  consortium_pmi_cmse::stage!{..}            S_CODE (`.interrupts`, NSC),
  (grant table, breadcrumbs on/off)          S_RAM (secure stack), user code moved up
  init(): claim::install(Cmse)               │
  │                                            │
  └──────────────► cargo build (one link) ◄────┘
                        │
                        ▼
                csti objcopy + ELF checks ──► dist/firmware/cm33.elf
```

**`consortium-data`.** Records what the generator needs and the prototype measured, per
TRDC instance: base, power domain, whether TF-A re-initializes it, and per MBC memory
the block count and size (`TRDC_A` AIPS1 128 × 64 KiB, code and system TCM 32 × 4 KiB;
`TRDC_N` OCRAM 40 × 16 KiB on each AXI port). Each peripheral's block follows from its
address, which the chip dump already has.

**`Session`.** With the stage on:

- every resource user code touches (TCM, the manifest's peripherals and GPIO ports, the
  `[[ipc.channel]]` and `[dbg.cm33]` windows) must map to a grantable block, and a
  resource whose block another owner uses is an error;
- a resource in a domain TF-A re-initializes gets a warning that suspend is unsupported
  (decision 3);
- a rate request on a CM33 peripheral is `CFG0811` (decision 9), as on STM32MP2.

**Lowering and codegen.** The i.MX 93 renderer turns the IR into the grant table, in two
parts:

- **reset entries**, applied by the stage;
- **claim entries**, which the services may apply: one per owned peripheral's gate and
  block, and one per owned pad.

The generated module invokes the crate's macro, which places the table in `.s2_ops`
under the symbol the routine and services read. It selects the breadcrumb variant when
`[dbg.cm33]` exists:

```rust
::consortium_pmi_cmse::stage! {
    breadcrumbs: 0x2048_4000,       // `[dbg.cm33]` base; omitted without a ring
    reset: [
        // TRDC_A MBC1 mem0 (code TCM), DID 2, blocks 2-7: user code
        [0x5428_2440, 0x8888_8800, 0x8888_8800],
        // ...
    ],
    clocks: [
        // LPIT1, keyed by its LPCG (CCM offset from the generated LPCG table, the
        // ClockKey the HAL passes), then AIPS1 block 47's TRDC word, clear mask and NSE bit
        { lpcg: LPIT1_LPCG, grant: [0x5428_0454, 0xf000_0000, 0x8000_0000] },
        // ...
    ],
    pads: [
        // peripheral.lpuart5.pin.tx (values illustrative)
        { pad: 42, mux: 0x0000_0001, daisy: 0x0000_0000, ctl: 0x0000_051e },
        // ...
    ],
}
```

The generator writes `LPIT1_LPCG` as its number. It is named here only because the
offset comes from the LPCG table, not from this note.

**Memory layout.** Secure-stage defaults move the vector and flash origins up by
two code TCM blocks and preserve the flash end. `S_CODE` holds the `.interrupts`
output section and reserves its last 32 bytes for the four CMSE veneers in
`.nsc`. The linker pads the slot with zeros. `S_RAM` keeps
system TCM block 0, below user code's RAM: the services' `.s_state` (NOLOAD) at its
base, then the secure stack, whose limit `__s_stack_base` is the state's end. The
script asserts that at least 512 bytes of stack remain. User code's `RAM` is system TCM
blocks 3–14 (48 KiB, which holds the stack) and `RAM2` blocks 20–28 (36 KiB), unless the
manifest partitions that bank itself. Block 30 keeps Linux's resource table and is
`Owner::Bsp`, not granted. `Session` refuses a custom system TCM region outside the two
ranges.

**`csti` post-processing.** The rename rule is already in place: when the firmware links
the boot-vector section itself, `.vector_table` keeps its name
(`consortium-builder` `compile/firmware.rs`). The ELF checks grow by three layout checks
and the [CMSE checks](#cmse-checks):

- `.interrupts` starts at the boot address and fits in the stage's blocks;
- `.vector_table` starts at the moved vector origin;
- no user-code segment falls in a stage block.

**The AP side.** `consortium-dbg`'s host recognizes a breadcrumb in place of the `CDBG`
magic and reports it, for example "secure stage stopped after step 3; SecureFault, SFAR
0x…", instead of "no CDBG header". The HIL harness prints it as it does today.

## Rules the Prototype Paid For

The generator, `Session` and the services enforce these:

- **TRDC through its secure alias.** Once the SAU is on, `0x4…` accesses are
  non-secure, and TF-A lets only secure privileged accesses reach TRDC's registers.
- **OCRAM in `TRDC_N` MBC3.** Grant the shared 16 KiB blocks on both AXI ports.
  `mem0` checks reads and `mem1` checks writes, so a `mem0` grant alone leaves
  the CM33's breadcrumb writes blocked.
- **A peripheral's own window.** MU1's CM33 side is side B (AIPS1 block 35). Side A
  (block 34) is Linux's.
- **Secure code touches only what it grants, and nothing whose clock gate is closed.**
  Either can stall the bus instead of faulting. Hence the gate-then-grant order of
  `enable`.
- **Read-only is a policy, not a bit.** The block word selects one of MBC0's eight
  shared `GLBAC` policies. TF-A uses 0, 6 and 7, so the stage takes a free one and must
  not change those three.
- **Three ways a denial shows up:** a precise BusFault for a peripheral, a silently
  dropped access for OCRAM, and a possible hang from inside secure code. The
  breadcrumbs exist because two of the three are silent.
- **Grants outlive the firmware.** `TRDC_A` keeps them until the SoC resets, which is
  why the stage revokes first.
- **A restart needs some TCM blocks secure, and CCM writable from secure state.**
  With the grants left in place across a `remoteproc` stop/start, granting system TCM
  block 15, 16–19, 29 or 30 to non-secure code stopped the next start (no entry, or an
  `M33_REQ` SoC reset), while blocks 3–14 and 20–28 passed one at a time and together.
  CCM's policy must also keep secure write access: `0x0044` (read-only for every world)
  reset the board on restart, `0x6644` passed, with `NSE` set either way. Why the boot
  path needs these is not known; the evidence is the
  [P7 investigation](../verification/log/dec-21-platform-runs.md#p7-warm-restart-investigation)
  (FRDM-i.MX93, 2026-12-21).

## Later Services

Each is a new entry point under the same rules, so none changes the ABI:

1. **`regrant()` after suspend.** Replays the table's `TRDC_N`/`TRDC_W` entries and the
   blocks currently claimed. User code calls it on wake. It closes decision 3's gap
   without a custom TF-A.
2. **Secure-only peripherals,** such as EdgeLock (ELE) services, if a use case appears.
3. **Rates,** only if decision 9 is revisited for every family together. It would need
   `BUSY` polling, which breaks the services' bounded masked window.

## Not Built

1. Suspend support (decision 3), and the later services.
2. The STM32MP2 secure backend (reserved).
