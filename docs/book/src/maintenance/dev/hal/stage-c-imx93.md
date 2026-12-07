# Stage C, i.MX 93: Implementation Plan

_Written 2026-12-07, before implementation, against `9d5bdd9`. Stage C, step 10 of the
[implementation order](implementation-order.md#stage-c-one-family-at-a-time). Estimate:
about 2–3 weeks. Follows the [STM32MP2 plan](stage-c-stm32mp2.md), whose shared parts
(clock snapshot and check, `frequency()`, the time-driver install, `init()` pin lowering
and the P6.5 device-tree side) it reuses._

On i.MX 93 nobody grants the CM33 its resources, so Consortium does it at reset: the
generated [secure stage](../pmi/secure-stage.md) (P6.3). Clock gates and pads are ops in
that stage, not register writes in `init()` (P2.2, P2.4). That is why this step does not
repeat the STM32MP2 lowering.

When this step is done:

- every i.MX 93 CM33 build links the stage from `consortium-pmi-trustzone`, with an op
  table rendered from the IR, and user code runs non-secure;
- the stage applies the manifest's pads, LPCG gates and requested `CLOCK_ROOT` settings,
  grants CCM read-only, and grants user code its TCM, peripherals, GPIO ports and shared
  windows in TRDC. The HAL's runtime `clock::ungate` calls are gone;
- drivers read their clock with `T::frequency()` from CCM (P2.3), the LPIT1 time driver
  takes its live rate instead of `LPIT1_RATE`, and the runtime clock check reads CCM;
- the stage revokes its previous grants before it reads user code's vectors, so a
  `remoteproc` stop/start does not need a SoC reset;
- `csti` checks the three new ELF properties, and the AP decodes breadcrumbs into a
  sentence;
- the hand-written prototype (`examples/melt-pot/imx93/mcu/src/secure.{s,rs}`) is
  deleted.

## Where things stand

Checked against `9d5bdd9`:

- **The prototype.** `secure.s` (251 lines) is the routine, and `secure.rs` (105 lines)
  builds the DMA build's extra TRDC grants (eDMA3, TPM1, LPI2C2) under
  `cfg(dma_check)`. `Consortium.dma.toml` writes the moved layout and the `S_CODE` region
  by hand under `[remoteproc.cm33]`. The routine, the read-only CCM policy and every rule
  in [What the Stage Does](../pmi/secure-stage.md#what-the-stage-does) were measured on
  the FRDM-i.MX93 ([Dec 2 log](../../log/dec-2-imx93-trustzone.md)). None of it is
  generated.
- **Gates.** `hal-imx9::clock::ungate(T::LPCG)` runs in every constructor
  (`clock.rs:72`), from the generated `LPCG` table. `i2c_check.rs` writes LPI2C2's
  `CLOCK_ROOT` itself because Linux turns unclaimed roots off.
- **Rates.** `LPIT1_RATE` is the constant 400/3 MHz (`timer_driver.rs`). Drivers take
  `clock_hz`. There is no CCM reader. The PAC has `ccm`, but no TRDC block.
- **Pins.** The i.MX 93 register `PadApplier` writes IOMUXC from the CM33 and clears
  `PCNS`. That was correct for a secure CM33, but not once user code is non-secure and
  IOMUXC stays secure-only.
- **Configuration.** `PlatformUser::SecureStage` and `Function::SecureStage` exist in the
  IR sketch. Nothing resolves them.

## Constraints

- **Track R comes after stage C** (decided 2026-12-07). Board runs start from a power-on
  reset. The revoke-first step is _not_ Track R: it is part of the stage, and its board
  check (C10.8, `HIL P6`) grades the stage's handover on a second start, not the IPC
  link. Without Track R's session nonce, IPC on a restarted firmware may complete on the
  previous run's descriptor, so that run does not grade `HIL M<n>`.
- **The board image does not change.** The stage is part of the firmware ELF, so it
  needs no boot-firmware rebuild. The Linux-side clock guard (C10.6) would change the
  board image, so it is decided on hardware and documented, not installed, in this step.
- **TF-A re-initializes `TRDC_N` and `TRDC_W` on resume**, so suspend stays unsupported
  (secure-stage decision 3). `Session` warns for a resource in those domains.

## Decisions to confirm

1. **The opt-out spelling.** The secure-stage note proposes
   `[remoteproc.cm33] secure_stage = false`. With it off, the CM33 runs all-secure as
   today, and pads and gates fall back to the register applier and `ungate` in `init()`.
   That keeps two paths. Proposal: keep the opt-out but make it debugging-only. It emits
   no pads or gates and logs that user code owns them. One lowering, then, not two.
2. **Requested rates on a Linux-owned CCM.** A `clock = <Hz>` request becomes a stage op
   that writes the root's mux and divider. Linux still owns CCM and may rewrite the root
   later. Proposal: accept requests only for roots that no Linux node consumes in the
   resolved base tree (otherwise a `CFG0803` conflict naming that node), and rely on the
   runtime check to report a later change.
3. **The Linux guard.** It matters only when Linux's `clk_disable_unused` runs _after_
   the stage, that is, when U-Boot or an early `remoteproc` starts the CM33. `run.sh` loads
   the firmware after boot, so the HIL path never exercises it. Proposal: measure both
   orders in C10.8. If the early start loses gates, emit the guard as a clock-holding node
   in `consortium.dtsi`, because a node, unlike `mcore_booted`, is scoped to the CM33's
   clocks. Then document that boards booting from `references/dts` need it added by hand
   until stage D.

## Steps

| Step      | Contents                                                                           | Evidence                                                    | Estimate     |
| --------- | ---------------------------------------------------------------------------------- | ----------------------------------------------------------- | ------------ |
| C10.1     | `consortium-pmi-trustzone`: routine, op type, `stage!`, boot section, revoke-first | build for `thumbv8m.main-none-eabihf`; op-walker host tests | 2–3 days     |
| C10.2     | TRDC geometry in `consortium-data`; the TRDC PAC model                             | `consortium-data` rule tests; `pac-test` against `imx-atf`  | 1.5–2 days   |
| C10.3     | `SecureStage` resolver and `Session` checks; automatic layout shift                | `tests/diag/` cases; `memory.x` snapshots                   | 2 days       |
| C10.4     | `emit::platform::imx93`: plan and op table (TRDC, SAU, NVIC_ITNS, pads, gates)     | op-table snapshots; plan diagnostics                        | 3 days       |
| C10.5     | CCM reader, `frequency()`, LPIT1 from CCM; `ungate` and the CM33 applier removed   | fake-MMIO tests against `clk-imx93.c`; `just test hal host` | 2 days       |
| C10.6     | Clock check over CCM; the Linux guard rendered (decision 3); `MX93_PAD_*` encoding | generated snapshots; `dtc` in `just linux-full`             | 1 day        |
| C10.7     | `csti` ELF checks; breadcrumb decoding in `consortium-dbg`                         | fixture ELFs in `consortium-builder`; `just test dbg host`  | 1–1.5 days   |
| C10.8     | Board run on the FRDM-i.MX93 (`HIL P<n>`); prototype deleted                       | dated log entry                                             | 1.5–2 days   |
| **Total** |                                                                                    |                                                             | **~2.5 wks** |

C10.1 and C10.2 are independent. C10.4 needs both, plus C10.3. C10.5 depends only on the
HAL and can land first.

### C10.1: `consortium-pmi-trustzone`

- Move `secure.s` into the crate as `global_asm!`, unchanged except for the parts the
  generator now supplies. The op table moves into `.s2_ops` under the symbol the routine
  reads, and breadcrumbs become a variant selected by the macro.
- `Op { addr: u32, clear: u32, set: u32 }` (read-modify-write), plus the few op kinds the
  routine needs beyond it, if any: a `wait_set` poll for a root's `BUSY` bit, bounded,
  with a breadcrumb on timeout.
- **Revoke-first.** Before step 1 of the stage, walk the table and apply each grant op's
  `clear` only, which clears `NSE` for DID 2 on every block the table grants. Then read
  user code's vectors. On a cold boot it is a no-op. On a `remoteproc` restart it takes
  back the previous run's grants, so the secure reads of TCM succeed. Host test: the
  walker over a fake register file, cold and warm.
- `stage! { breadcrumbs: <addr>?, ops: [...] }`. The crate is `no_std` with no
  dependencies beyond `core`.

### C10.2: TRDC geometry

The secure-stage note's `consortium-data` record, per TRDC instance: base, power domain,
whether TF-A re-initializes it, and for each MBC memory its block count, size and which
DID it checks (`TRDC_A` AIPS1 128 × 64 KiB; code and system TCM 32 × 4 KiB; `TRDC_N`
OCRAM 40 × 16 KiB with the CM33 in `mem1`). Also the `GLBAC` slots TF-A uses (0, 6, 7).
A PAC block for TRDC MBC/MRC from the MCUX header lets the routine's addresses be
checked by `pac-test` rather than written as literals. `pac-test` also checks the
geometry against `imx-atf`'s `plat/imx/imx93/trdc_config.h`.

### C10.3: resolver and `Session` checks

- A `secure_stage` resolver adds `Function::SecureStage` for the CM33 (unless opted out)
  and grants the stage's TCM blocks and the boot section to
  `Owner::Platform(SecureStage)`.
- With the stage on, every resource user code touches (TCM, owned peripherals and GPIO
  ports, the IPC and `[dbg.cm33]` windows) must map to a grantable block, and a block
  holding another owner's resource is an error naming both. Two peripherals in one 64 KiB
  AIPS block with different owners are the common case. Resources in a domain TF-A
  re-initializes get the suspend warning.
- `MemoryLayout` moves the vector and flash windows up by the stage's size and adds
  `S_CODE` with the `.interrupts` section. That is what `Consortium.dma.toml` writes by
  hand today, and the hand-written `[remoteproc.cm33]` block is removed from the melt-pot
  manifests.

### C10.4: the op table

`emit::platform::imx93`. Its plan maps grants onto units and can fail. Its artifact is a
`TokenStream` inside `consortium.gen.rs`. The order is the one the prototype measured:

1. pads: `SW_MUX_CTL_PAD_*`, `SELECT_INPUT`, `SW_PAD_CTL_PAD_*`, computed at build time
   from the same `database/signal` rows that generate `PinFor`, so a manifest pad and the
   HAL's impl cannot disagree. GPIO pins also get `PCNS` cleared on their port;
2. clocks: for each owned peripheral, its LPCG gate, and for a requested rate its root's
   mux and divider (decision 2), parent before child, with `BUSY` waits;
3. the read-only `GLBAC` policy, then CCM's block under it with `NSE`;
4. TRDC grants for TCM, peripherals and GPIO ports, through TRDC's secure alias, merging
   adjacent blocks;
5. SAU regions (a plan error past the core's region count), `NSACR`,
   `SHCSR.SECUREFAULTENA`;
6. `NVIC_ITNS` for every line in the core's `VectorTable`;
7. OCRAM grants for shared windows, last.

Generated `init()` then emits no `assign_pins!` for this family: pads are already
applied. It still builds the `Assigned` fields and named GPIO handles from C9.5.

### C10.5: reading CCM

- `hal-imx9::clock` gains a `Clocks` reader for i.MX 93: `CLOCK_ROOT` mux and divider
  over the PLL and PFD outputs. User code can read CCM through the read-only grant. The
  formulas and offsets are checked against Linux's `clk-imx93.c` by `just pac-test`, as
  the LPCG table already is.
- `frequency()` on i.MX 93 instances returns the snapshot when one is installed, and the
  live read otherwise. `LPIT1_RATE` becomes the i.MX 95/952 fallback only, until the
  [i.MX 95 plan](stage-c-imx95.md) replaces it there.
- `clock::ungate` and every constructor's call to it are removed for i.MX 93, as is the
  CM33 register `PadApplier`. A pad is applied by the stage, so `assign_with` remains as
  the test seam only.
- `i2c_check.rs` loses its root write.

### C10.6: checks and the device tree

- The runtime clock check from C9.3, reading through C10.5.
- The `ap` backend encodes pad config into `MX93_PAD_*` words for `pinctrl` groups.
  Disabled nodes, GPIO names and `dma-channel-mask` on eDMA come from C9.7 unchanged.
- The Linux guard, as decision 3 settles.

### C10.7: ELF checks and breadcrumbs

- `consortium-builder` checks that `.interrupts` starts at the boot address and fits in
  the stage's blocks, that `.vector_table` starts at the moved vector origin, and that no
  user-code segment falls in a stage block. Fixture ELFs cover each failure and the
  existing rename rule.
- `consortium-dbg`'s host recognizes a breadcrumb in place of the `CDBG` magic and
  reports "secure stage stopped after step _n_; SecureFault, SFAR 0x…". `run.sh` prints
  it as it prints a stalled stage today.

### C10.8: the board run

`examples/melt-pot/imx93/Consortium.platform.toml`, built to `dist-platform`, owning an
LPUART and a GPIO pin that Linux's device tree leaves alone. The firmware prints `HIL P<n>`
after `init()`, and `run.sh` grades them.

- **`HIL P1` handover.** A generated `trace!` of `SCB_NS.CPUID`, non-zero only from
  non-secure state, and the AP's breadcrumb decoder reports "stage complete".
- **`HIL P2` ownership.** Each owned block reads back (`VERID`). A block the table did
  not grant (LPI2C1, Linux's) is read with `CCR.BFHFNMIGN` under `FAULTMASK`, as the
  i.MX 95 `HIL S2` does, and must bus-fault. A write to CCM must be ignored (read-only),
  and a write to IOMUXC must fault.
- **`HIL P3` clocks.** The runtime check passes. The LPUART root and LPIT1's live rate
  are logged, and the LPIT1 rate must equal 400/3 MHz on the FRDM's Linux settings.
- **`HIL P4` pins.** The LPUART's pads read back the stage's mux values (read-only
  through IOMUXC's non-secure alias, if TRDC allows reads; otherwise the check is a TX
  completion only). The LPUART's internal loopback (`CTRL.LOOPS`) round-trips 64 bytes.
- **`HIL P5` GPIO.** A named output toggled through its non-secure port grant reads back
  in `PDOR`, and a named input with a pull-up reads `high`.
- **`HIL P6` restart.** `run.sh` stops and restarts the firmware through `remoteproc`
  without a reset. The breadcrumbs must report a completed handover the second time.
  Without revoke-first, the stage's secure read of TCM is refused (the Dec 2 failure). IPC
  is not graded on the restart (see Constraints).
- **Carried from stage A:** the I2C check on LPI2C2, now with the gate, the root and the
  TRDC grant all coming from the stage instead of `secure.rs` and `i2c_check.rs`. Also the
  pad and GPIO-mode physical run.
- Decision 3's measurement: start the CM33 before Linux's late cleanup (from U-Boot) once,
  and record whether the LPUART's gate survives.

Done when P1–P6 pass, the prototype files are deleted, and the run is logged.

## Granting resources on the board

On this family nothing outside the firmware needs rebuilding: the grant is TRDC, and the
secure stage writes it at reset. This section is the register model the C10.4 op table
follows, so a grant can be added by hand to the prototype today and read back on the
board. It is taken from the prototype (`examples/melt-pot/imx93/mcu/src/secure.rs`) and
the [Dec 2 log](../../log/dec-2-imx93-trustzone.md), all measured on the FRDM-i.MX93.

**Who may write TRDC.** TF-A lets only secure, privileged accesses reach TRDC's
registers. So it is written by the CM33's secure stage, before the hand-over, through
TRDC's _secure alias_ (`0x5…`). Once the SAU is enabled, `0x4…` addresses are non-secure
and the same write fails. Linux cannot read or write it. A debugger can read it, but it
reads as the debug domain, so what it shows says nothing about what the CM33 may access.

**The instances the stage uses:**

| Instance | Non-secure base | Secure alias  | Covers (MBC, memory)                                                        | TF-A re-initializes it |
| -------- | --------------- | ------------- | --------------------------------------------------------------------------- | ---------------------- |
| `TRDC_A` | `0x4427_0000`   | `0x5427_0000` | MBC0 mem0: AIPS1, 128 × 64 KiB; MBC1 mem0/mem1: code/system TCM, 32 × 4 KiB | no (AONMIX)            |
| `TRDC_N` | `0x4901_0000`   | `0x5901_0000` | MBC3 mem0/mem1: OCRAM, 40 × 16 KiB; the CM33 is checked in **mem1**         | yes, on NICMIX resume  |

`TRDC_W` (GPIO2–4, AIPS2/3) is also re-initialized on resume. C10.2 puts its geometry in
`consortium-data` from `imx-atf`'s `plat/imx/imx93/trdc_config.h`.

**A block's word.** Each block has four bits per domain:

```text
word  = TRDC_secure + 0x1_0000 + 0x2000·mbc + 0x200·DID + mem + 4·(block / 8)
nibble = 4·(block % 8):  bit 3 = NSE, bits 2..0 = policy index (GLBAC0–7)
mem   = 0x40 for mem0, 0x180 for mem1        (the CM33 is DID 2)
```

For AIPS1, `block = (address − 0x4400_0000) / 0x1_0000`. Examples from the prototype:

| Grant                   | Word          | Clear/set            |
| ----------------------- | ------------- | -------------------- |
| MU1 side B (block 35)   | `0x5428_0450` | `0x0000_8000`        |
| LPIT1 (block 47)        | `0x5428_0454` | `0x8000_0000`        |
| LPI2C2 (block 53)       | `0x5428_0458` | `0x0080_0000`        |
| system TCM blocks 1–7   | `0x5428_2580` | `0x8888_8880`        |
| OCRAM blocks 0–7 (mem1) | `0x5902_6580` | all eight `NSE` bits |

Setting `NSE` with policy 0 (`0x8` in the nibble) gives non-secure user code TF-A's
policy 0 (`GLBAC0 = 0x6666`, read-write) and refuses secure accesses from then on.

**Read-only.** The policies are MBC0's eight `GLBAC` registers at
`TRDC_secure + 0x1_0020 + 4·n`, shared by every domain. TF-A uses 0, 6 and 7 and locks
only those, so 1–5 are free. The Dec 3 check wrote `GLBAC1 = 0x44` (`NP(R) | NU(R)`)
and set a block's nibble to `0x9` (`NSE`, policy 1): user code could read it, and a
write was a precise BusFault. CCM goes under that policy in C10.4.

**Rules that cost a debugging session each** (also in the secure-stage note):

- Grant a peripheral's own window: MU1's CM33 side is block 35 (side B), and side A,
  block 34, is Linux's.
- A 64 KiB block is the unit, so two peripherals in one block go to one owner. C10.3
  rejects a manifest that splits them.
- Never touch a block whose clock gate is closed, or one the table does not grant: the
  stage can hang rather than fault.
- OCRAM grants go last, because a denied OCRAM write is silently dropped, and the
  breadcrumbs live there.
- Grants last until the SoC resets. An all-secure firmware loaded after a granting one
  cannot start until the board reboots, which C10.1's revoke-first step fixes for
  restarts of the generated stage.

**Adding a grant by hand today.** Append an op `[word, clear, set]` to `S_OPS` in
`secure.rs`, before the SAU entries, as the `cfg(dma_check)` entries do. Then disable
the peripheral's node in `references/dts/imx93-11x11-frdm.dts`, so Linux neither probes
it nor, through `clk_disable_unused`, gates its clock. Check it from user code with a
`VERID` read; a missing grant is a precise BusFault with `BFAR` at the register. After
C10.4, the manifest's `owner = "cm33"` produces the same op, and the hand-written table
is gone.

**The alternative not taken:** granting in TF-A's own table (`trdc_config.h`) and
rebuilding `imx-boot`. That would grant from boot, but per board image rather than per
manifest, and it gives secure-only grants unless `NSE` is changed there too. Only the
suspend case (TF-A re-initializing `TRDC_N`/`TRDC_W` on resume) may need it later.

## Out of scope

- CMSE, runtime clock and pad changes, and re-granting on resume: the secure-stage note's
  [Expanding to CMSE](../pmi/secure-stage.md#expanding-to-cmse), stage D or later.
- Track R's handshake session and peer-restart detection: after stage C.
