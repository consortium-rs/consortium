# SUP-C2 i.MX 93: Implementation Plan

_Written 2026-12-07, before implementation, against `9d5bdd9`. Revised 2026-12-08: the
crate becomes `consortium-pmi-cmse`, clock and pad claims become CMSE services that
generated `init()` calls, and clock rates are never changed. Item SUP-C2 of the
[roadmap](../../roadmap/support.md#sup-c-one-family-at-a-time). Estimate:
about 3–3.5 weeks. Follows the [STM32MP2 plan](sup-c1-stm32mp2.md), whose shared parts
it reuses: the clock snapshot and check, `frequency()`, the time-driver install,
`init()` pin lowering, the SUP-C0.4 device-tree side, the doorbell split (SUP-C1.0) and the
`consortium-hal::claim` seam (SUP-C1.3), to which this step adds a CMSE backend._

On i.MX 93 nobody grants the CM33 its resources, so Consortium does, in the firmware:
the [secure stage and its CMSE services](../pmi/secure-stage.md) (SUP-C2). The reset stage
grants user code what it needs to start and hands over in non-secure state. Generated
`init()` then claims each owned peripheral's clock and pads through secure entry points,
as it does on STM32MP2 through registers and on i.MX 95 through SCMI. That makes
`init()` the same sequence on all three families, including `assign_pins!`.

When this step is done:

- every i.MX 93 CM33 build links `consortium-pmi-cmse`, with a grant table rendered from
  the IR, and user code runs non-secure;
- the reset stage grants TCM, read-only CCM and ANATOP, and the shared windows in
  TRDC, sets up the SAU with an NSC region, and hands over. It revokes its previous
  grants first, so a `remoteproc` stop/start needs no SoC reset;
- every owned peripheral's clock (LPCG gate plus TRDC block) and pads are claimed
  through the HAL's claim seam. Its installed backend, from `consortium-pmi-cmse`, calls
  the services, which check each request against the table. The HAL's `clock::ungate`
  calls in constructors are gone;
- clocks are enabled and disabled only. A rate request on a CM33 peripheral is rejected
  at build time, and no claim backend changes a rate;
- drivers read their clock with `T::frequency()` from CCM (SUP-C0.2), the LPIT1 time driver
  takes its live rate instead of `LPIT1_RATE`, and the runtime clock check reads CCM;
- `csti` checks the boot layout and the CMSE entry points, and the AP decodes
  breadcrumbs into a sentence;
- the hand-written prototype (`examples/melt-pot/imx93/mcu/src/secure.{s,rs}`) is
  deleted.

## Where things stand

Checked against `9d5bdd9`:

- **The prototype.** `secure.s` (251 lines) is the routine. `secure.rs` (105 lines)
  builds the DMA build's extra TRDC grants (eDMA3, TPM1, LPI2C2) under
  `cfg(dma_check)`. `Consortium.dma.toml` writes the moved layout and the `S_CODE` region
  by hand under `[remoteproc.cm33]`. The routine, the read-only CCM policy and every rule
  in [Rules the Prototype Paid For](../pmi/secure-stage.md#rules-the-prototype-paid-for)
  were measured on the FRDM-i.MX93 ([Dec 2 log](../../verification/log/dec-2-imx93-trustzone.md)).
  None of it is generated, and it has no CMSE entry points.
- **Gates.** `hal-imx9::clock::ungate(T::LPCG)` runs in every constructor
  (`clock.rs:72`), from the generated `LPCG` table. `i2c_check.rs` writes LPI2C2's
  `CLOCK_ROOT` itself because Linux turns unclaimed roots off.
- **Rates.** `LPIT1_RATE` is the constant 400/3 MHz (`timer_driver.rs`). Drivers take
  `clock_hz`. There is no CCM reader. The PAC has `ccm`, but no TRDC block.
- **Pins.** The i.MX 93 register `PadApplier` writes IOMUXC from the CM33 and clears
  `PCNS`. That was correct for a secure CM33, but not once user code is non-secure and
  IOMUXC stays secure-only. SUP-C1.3 replaced
  `hal-imx9::pinctrl`'s `install_applier`/`take_applier` with `claim::install`/`take`.
  With nothing installed, i.MX 93 pads still go through the secure IOMUXC alias.
- **Configuration.** `PlatformUser::SecureStage` and `Function::SecureStage` exist in the
  IR sketch. Nothing resolves them.
- **Shared parts from SUP-C1:**
  - SUP-C1.0 moved `MuDoorbell`'s constructor to `hal-imx9::bell::mu`, so its gate becomes
    a claim;
  - SUP-C1.3 added `consortium-hal::claim`: the `ClaimBackend` trait and the
    `Claims<N>` slot with per-key reference counts, held by each chip HAL. SUP-C1.5a
    generates i.MX 93's per-instance keys (the LPCG offsets) and claims GPIO banks
    through the seam; this step moves the drivers to `claim::enable::<T>()`.

  This step adds `consortium-pmi-cmse`: the secure side and its claim backend.

## Constraints

- **SUP-R comes after SUP-C** (decided 2026-12-07). Board runs start from a power-on
  reset. The revoke-first step is _not_ SUP-R: it is part of the stage, and its board
  check (SUP-C2.9, `HIL P7`) grades the stage's handover on a second start, not the IPC
  link. Without SUP-R's session nonce, IPC on a restarted firmware may complete on the
  previous run's descriptor, so that run does not grade `HIL M<n>`.
- **The board image does not change.** The stage and the services are part of the
  firmware ELF, so they need no boot-firmware rebuild. The Linux-side clock guard
  (SUP-C2.7) would change the board image, so it is decided on hardware and documented, not
  installed, in this step.
- **TF-A re-initializes `TRDC_N` and `TRDC_W` on resume**, so suspend stays unsupported
  (secure-stage decision 3). `Session` warns for a resource in those domains.
- **Stable Rust.** The CMSE ABIs are written by hand in assembly
  ([CMSE on Stable Rust](../pmi/secure-stage.md#cmse-on-stable-rust)). The non-secure
  side calls the entry points as plain `extern "C"` functions.

## Decisions

1. **The opt-out** _(proposed)_. `[remoteproc.cm33] secure_stage = false` is for
   debugging only. The CM33 runs all-secure, and generated `init()` installs
   `hal-imx9`'s built-in register backend instead of the CMSE one. That backend is
   today's `ungate` and IOMUXC applier, moved behind the seam, and valid only in secure
   state. Claims are the same calls either way, so there is still one lowering, with two
   backends.
2. **Clock rates** _(decided 2026-12-08: rejected)_. A `clock = <Hz>` request or a
   pinned `source` on a CM33 peripheral is `CFG0811`, with a hint to use `expect`. CCM's
   roots keep the rates Linux set, and the runtime check reports a change.
   No claim backend changes a rate, and the CMSE crate's `ClockProvider::set_rate`
   returns `Unsupported`. See secure-stage decision 9. As on STM32MP2 (decision 1
   there), a `[clock.<root>]` entry with `source` and `div` describes the root Linux
   sets, claims nothing, and gives the snapshot a `Derived` rate.
3. **The Linux guard** _(proposed)_. It matters only when Linux's `clk_disable_unused`
   runs _after_ the gates were claimed, that is, when U-Boot or an early
   `remoteproc` starts the CM33. `run.sh` loads the firmware after boot, so the HIL path
   never exercises it. Proposal: measure both orders in SUP-C2.9. If the early start loses
   gates, emit the guard as a clock-holding node in `consortium.dtsi`. A node, unlike
   `mcore_booted`, is scoped to the CM33's clocks. Then document that boards booting
   from `references/dts` need it added by hand until SUP-D.
4. **Peripherals are claimed, not granted at reset** _(decided 2026-12-08)_. The reset
   stage grants only TCM, CCM (read-only) and OCRAM. The MU window, LPIT1 and every
   owned peripheral are claimed after the handover, by their constructors (STM32MP2
   decision 5). A refused claim is then a `ClaimError` naming the resource, not a
   breadcrumb or a hang.

## Steps

| Step      | Contents                                                                                                          | Evidence                                                       | Estimate     |
| --------- | ----------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- | ------------ |
| SUP-C2.1  | **Done (2026-12-09).** Reset routine in `consortium-pmi-cmse`: table format, `stage!`, boot section, revoke-first | build for `thumbv8m.main-none-eabihf`; table-walker host tests | 2–3 days     |
| SUP-C2.2  | **Done (2026-12-09).** TRDC geometry in `consortium-data`; the TRDC PAC model                                     | `consortium-data` rule tests; `pac-test` against `imx-atf`     | 1.5–2 days   |
| SUP-C2.3  | **Done (2026-12-11).** `SecureStage` resolver and `Session` checks, `CFG0811`; automatic layout shift             | `tests/diag/` cases; `memory.x` snapshots                      | 2 days       |
| SUP-C2.4  | **Done (2026-12-11).** `emit::platform::imx93`: plan and grant table (reset, clock and pad entries)               | table snapshots; plan diagnostics                              | 2–3 days     |
| SUP-C2.5  | **Done (2026-12-11).** CMSE services and the CMSE claim backend                                                   | fake-register host tests; entry/exit encoding tests            | 3 days       |
| SUP-C2.6  | **Done (2026-12-11).** CCM reader, `frequency()`, LPIT1 from CCM; opt-out register backend; `init()` installs     | fake-MMIO tests against `clk-imx93.c`; generated snapshots     | 2 days       |
| SUP-C2.7  | **Done (2026-12-12).** Clock check over CCM and `MX93_PAD_*` encoding                                             | generated snapshots; `dtc` in `just linux-full`                | 1 day        |
| SUP-C2.8  | **Done (2026-12-12).** `csti` layout and CMSE ELF checks; breadcrumb decoding in `consortium-dbg`                 | fixture ELFs in `consortium-builder`; `just test dbg host`     | 1.5 days     |
| SUP-C2.9  | Board run on the FRDM-i.MX93 (`HIL P<n>`); prototype deleted                                                      | dated log entry                                                | 2 days       |
| **Total** |                                                                                                                   |                                                                | **~3.5 wks** |

SUP-C2.1 and SUP-C2.2 are independent. SUP-C2.4 needs both, plus SUP-C2.3. SUP-C2.5 needs SUP-C2.1's table
format and SUP-C1.3's claim seam. SUP-C2.6 depends only on the HAL and SUP-C2.5's applier, and its
reader can land first.

### SUP-C2.1: the reset routine

**Done (2026-12-09);** see the [changelog](../../changelog/support.md#dec-9-2026).

- Move `secure.s` into `consortium-pmi-cmse` as `global_asm!`, unchanged except for the
  parts the generator now supplies. The table moves into `.s2_ops` under the symbol the
  routine reads, and breadcrumbs become a variant selected by the macro.
- An entry is `{ addr: u32, clear: u32, set: u32 }` (read-modify-write). The reset part
  needs no other kind: with no rate changes, there is no `BUSY` poll.
- **Revoke-first.** Before reading user code's vectors, walk every grant entry (reset
  and claim) and apply its `clear` only. That clears `NSE` for DID 2 on every block the
  table can grant. On a cold boot it is a no-op. On a `remoteproc` restart it takes back
  the previous run's grants, including blocks claimed at runtime. Host test: the walker
  over a fake register file, cold and warm.
- The reset order is the one in
  [What the Stage Does](../pmi/secure-stage.md#what-the-stage-does):
  1. revoke;
  2. read vectors;
  3. read-only `GLBAC` policy and CCM's block;
  4. TCM grants;
  5. SAU regions, including the NSC region, then `SAU_CTRL.ENABLE`;
  6. `MSPLIM_S`, `NSACR`, `SHCSR.SECUREFAULTENA`;
  7. `NVIC_ITNS`;
  8. OCRAM last;
  9. the handover, which clears `r0`–`r12` and the flags before `BXNS`.
- `stage! { breadcrumbs: <addr>?, reset: [...], clocks: [...], pads: [...] }`. The crate's
  secure side is `no_std` with no dependencies beyond `core`.

### SUP-C2.2: TRDC geometry

**Done (2026-12-09);** see the [changelog](../../changelog/support.md#dec-9-2026).

The secure-stage note's `consortium-data` record, per TRDC instance: base, power domain,
whether TF-A re-initializes it, and for each MBC memory its block count, size and which
DID it checks (`TRDC_A` AIPS1 128 × 64 KiB; code and system TCM 32 × 4 KiB; `TRDC_N`
OCRAM 40 × 16 KiB on both AXI ports, `mem0` for reads and `mem1` for writes).
Record the GLBAC slots used by TF-A per MBC, including its CM33 boot policy, and
reserve slots 6 and 7. The PAC's MBC/MRC layout comes from the MCUX headers.
With `CONSORTIUM_TEST_IMX_ATF` set to the NXP TF-A checkout, `pac-test` checks the
recorded policies against `plat/imx/imx93/trdc_config.h`.

### SUP-C2.3: resolver and `Session` checks

**Done (2026-12-11);** see the [changelog](../../changelog/support.md#dec-11-2026).

- A `secure_stage` resolver adds `Function::SecureStage` for the CM33 (unless opted out)
  and grants the stage's TCM blocks and the boot section to
  `Owner::Platform(SecureStage)`.
- With the stage on, every resource user code touches (TCM, owned peripherals and GPIO
  ports, the IPC and `[dbg.cm33]` windows) must map to a grantable block, and a block
  holding another owner's resource is an error naming both. Two peripherals in one 64 KiB
  AIPS block with different owners are the common case. Resources in a domain TF-A
  re-initializes get the suspend warning.
- `CFG0811`: a `clock = <Hz>` or pinned `source` on a CM33 peripheral (decision 2). The
  check itself lands for every family in STM32MP2's SUP-C1.3b; this step adds its i.MX 93
  case to `tests/diag/`.
- `MemoryLayout` moves the default vector and flash origins up by two code TCM
  blocks and preserves the flash end. `S_CODE` holds `.interrupts` and the 32-byte
  aligned NSC section. `S_RAM` reserves system TCM block 0 for the secure stack.
  The melt-pot manifests use these defaults. SUP-C2.6 links the generated reset
  stage with the CMSE claim backend.

### SUP-C2.4: the grant table

**Done (2026-12-11);** see the [changelog](../../changelog/support.md#dec-11-2026).

`emit::platform::imx93`. Its plan maps grants onto units and can fail. Its artifact is
the `stage!` invocation inside `consortium.gen.rs`, which the generated CM33 module
links (SUP-C2.6).
The table has three parts:

1. **reset entries**, in the order of SUP-C2.1: the read-only policy and CCM, TCM, SAU
   regions, `MSPLIM_S`, `NSACR`, `SHCSR`, `NVIC_ITNS` for every line in the core's
   `VectorTable`, then OCRAM grants for the shared windows, merging adjacent blocks;
2. **clock entries**, one per owned peripheral and GPIO port: its LPCG offset (from the
   generated `LPCG` table) and its TRDC block word, clear mask and `NSE` bit, through
   TRDC's secure alias. An entry is keyed by its LPCG offset, which is the `ClockKey`
   the HAL passes for that instance (`T::LPCG`), so no table index crosses into secure
   state. Peripherals sharing a gate or a block point at the same one, so the services'
   reference counts can find them. A key can have multiple rows when its grant spans TRDC words;
3. **pad entries**, one per owned pad: `SW_MUX_CTL_PAD_*`, `SELECT_INPUT` and
   `SW_PAD_CTL_PAD_*` words, computed at build time from the same `database/signal` rows
   that generate `PinFor`, so a manifest pad and the HAL's impl cannot disagree. GPIO
   pins also carry their port's `PCNS` bit.

### SUP-C2.5: the services and the CMSE backend

**Done (2026-12-11);** see the [changelog](../../changelog/support.md#dec-11-2026).

As [The Services](../pmi/secure-stage.md#the-services) and
[CMSE on Stable Rust](../pmi/secure-stage.md#cmse-on-stable-rust) describe:

- **Entry points:** `__pmi_cmse_version`, `__pmi_cmse_clock_enable`,
  `__pmi_cmse_clock_disable`, `__pmi_cmse_pad_claim`. Each is an `SG; B.W
__acle_se_<name>` stub in the NSC section, emitted by one macro that also writes the
  fixed exit sequence: zero `r1`–`r3`, `r12` and the flags, restore `r4`–`r11`,
  `bxns lr`. Arguments are at most four scalars. No pointer crosses, and no secure code
  uses the FPU.
- **Behaviour:**
  - `enable` opens the gate, then grants the block. `disable` revokes, then closes.
  - There are reference counts per gate and per block. The gate count restores the
    gate's original state on the last release.
  - The LPCG write picks `LPM_CUR` or `DIRECT.ON` from `AUTHEN.CPULPM_EN`, as today's
    `ungate` does.
  - A pad claim must match a table entry exactly.
  - `PRIMASK_S` is raised around each read-modify-write.
  - Secure state lives in system TCM block 0.
- **The CMSE claim backend** (`consortium_pmi_cmse::Cmse`, a zero-sized handle,
  `mimx93` feature):
  - it implements `consortium_hal::claim::ClaimBackend`. `clock_enable(key)` and
    `clock_disable(key)` call the entry points with the LPCG offset;
  - its `PadApplier` encodes the `PinFor` row and `PinConfig`s into the three IOMUXC
    words and calls `pad_claim`;
  - statuses map to `ClaimError::NotGranted` and `ClaimError::Denied(status)`;
  - it also implements `consortium_hal::pmi::ClockProvider` for runtime use: `set_rate`
    returns `Unsupported`, and `rate` reads SUP-C2.6's CCM reader.

  Because the seam counts references per key, the backend sees only the first enable
  and the last disable. The secure side still counts per gate and per block, because it
  cannot trust its caller.

- **Host tests:**
  - the table logic over a fake register file: grant, refuse, MU1/MU2 sharing a gate,
    two peripherals sharing a block, order, and revoke-first;
  - the entry/exit encoding and no-FPU checks on a fixture ELF read with `object`;
  - the applier's encoding of every i.MX 93 `PinFor` row against the generator's pad
    entry for the same manifest pad.

### SUP-C2.6: reading CCM, and the backends in `init()`

**Done (2026-12-11);** see the [changelog](../../changelog/support.md#dec-11-2026).

- `hal-imx9::clock` gains a `Clocks` reader for i.MX 93: `CLOCK_ROOT` mux and divider
  over the PLL and PFD outputs. User code can read CCM through the read-only grant. The
  formulas and offsets are checked against Linux's `clk-imx93.c` by `just pac-test`, as
  the LPCG table already is.
- `frequency()` on i.MX 93 instances returns the snapshot when one is installed, and the
  live read otherwise. `LPIT1_RATE` becomes the i.MX 95/952 fallback only, until the
  [i.MX 95 plan](sup-c3-imx95.md) replaces it there.
- Every constructor's `clock::ungate` call is replaced by `claim::enable::<T>()`
  (STM32MP2 decision 5), including `hal-imx9::bell::mu`. `ungate` and the CM33 register
  `PadApplier` become `hal-imx9`'s built-in register backend, used only for the opt-out
  (decision 1). With no backend installed, i.MX claims return `ClaimError::NoBackend`:
  i.MX has no safe default, unlike STM32MP2.
- **Generated `init()`**, the same sequence as STM32MP2:
  1. check `__pmi_cmse_version()` against the generated table hash;
  2. `claim::install(Cmse)` before the first driver, the doorbell and the time driver;
  3. one `assign_pins!` per owned driver, as SUP-C1.5b emits it, through the installed
     backend;
  4. install the clock snapshot and start the time driver;
  5. `Cmse` handed to user code as `Peripherals::PLATFORM`, for its `ClockProvider`.

  `init()` emits no per-peripheral enables: the doorbell, the time driver and user
  code's drivers claim as they are built. A refused pad claim from step 3 panics with
  the manifest entry.

- `i2c_check.rs` loses its root write and its hand-written gate.

### SUP-C2.7: checks and the device tree

**Done (2026-12-12).** See the [changelog](../../changelog/support.md#dec-12-2026).

- Generated CM33 `init()` checks manifest expectations and board rates before starting
  the time driver. It uses the sampled CCM roots and reads supported PLL sources
  through the read-only grant. `Config::clock_check` uses the STM32MP2 panic, log
  and off policy. Set `check = false` for a nominal rate on an unreadable clock.
- The AP device tree emits six-cell `fsl,pins` rows for peripheral and GPIO consumers.
  The rows use the same offsets and mux values as `MX93_PAD_*` plus the manifest's
  electrical settings. Disabled nodes, GPIO names and eDMA masks come from SUP-C1.7.
- Measure whether Linux gates CM33 clocks during early boot in SUP-C2.9 before
  deciding whether to add the Linux guard in decision 3.

### SUP-C2.8: ELF checks and breadcrumbs

**Done (2026-12-12).** See the [changelog](../../changelog/support.md#dec-12-2026).

- `consortium-builder` checks the boot layout:
  - `.interrupts` starts at the boot address and fits in the stage's blocks;
  - `.vector_table` starts at the moved vector origin;
  - no user-code segment falls in a stage block.
- It also runs the [CMSE checks](../pmi/secure-stage.md#cmse-checks):
  - the NSC region is 32-byte aligned, inside the stage's blocks, and holds only the
    entry-point section;
  - every entry point user code calls resolves into it;
  - `MSPLIM_S` equals the secure stack's base.

  Fixture ELFs cover each failure and the existing rename rule.

- `consortium-dbg`'s host recognizes a breadcrumb in place of the `CDBG` magic and
  reports "secure stage stopped after step _n_; SecureFault, SFAR 0x…". `run.sh` prints
  it as it prints a stalled stage today.

### SUP-C2.9: the board run

`examples/melt-pot/imx93/Consortium.platform.toml`, built to `dist-platform`, owning an
LPUART and a GPIO pin that Linux's device tree leaves alone. The firmware prints `HIL P<n>`
after `init()`, and `run.sh` grades them.

- **`HIL P1` handover.** A generated `trace!` of `SCB_NS.CPUID`, non-zero only from
  non-secure state. The AP's breadcrumb decoder reports "stage complete", and
  `__pmi_cmse_version()` answers with the build's table hash.
- **`HIL P2` ownership.**
  - Each claimed block reads back (`VERID`).
  - A block the table lacks (LPI2C1, Linux's) is read with `CCR.BFHFNMIGN` under
    `FAULTMASK`, as the i.MX 95 `HIL S2` does, and must bus-fault.
  - A `*_raw` constructor on LPI2C1 returns `ConfigError::NotGranted` from its claim
    (the secure side finds no entry), not a fault.
  - A write to CCM must be ignored (read-only), and a write to IOMUXC must fault.
- **`HIL P3` CMSE.**
  - After each entry point returns, an `asm!` probe reads `r1`–`r3` and `r12` as zero.
  - After the LPUART's claim is released (its driver dropped), a `VERID` read is a
    precise BusFault, not a hang. After a new claim, it reads back again.
  - `Cmse`'s `set_rate` returns `Unsupported`.
- **`HIL P4` clocks.** The runtime check passes. The LPUART root and LPIT1's live rate
  are logged, and the LPIT1 rate must equal 400/3 MHz on the FRDM's Linux settings.
- **`HIL P5` pins.** The LPUART's pads were claimed through `assign_pins!`. They read
  back the claimed mux values, read-only through IOMUXC's non-secure alias if TRDC
  allows reads; otherwise the check is a TX completion only. The LPUART's internal
  loopback (`CTRL.LOOPS`) round-trips 64 bytes.
- **`HIL P6` GPIO.** A named output toggled through its claimed port reads back in
  `PDOR`, and a named input with a pull-up reads `high`.
- **`HIL P7` restart.** `run.sh` stops and restarts the firmware through `remoteproc`
  without a reset. The breadcrumbs must report a completed handover the second time,
  and every claim must succeed again. Without revoke-first, the stage's secure read of
  TCM is refused (the Dec 2 failure). IPC is not graded on the restart (see
  Constraints).
- **Carried from SUP-A:** the I2C check on LPI2C2. Its gate and TRDC grant now come
  from a claim instead of `secure.rs`, and it has no root write. Also the pad and
  GPIO-mode physical run.
- Decision 3's measurement: start the CM33 before Linux's late cleanup (from U-Boot) once,
  and record whether the LPUART's gate survives.

Done when P1–P7 pass, the prototype files are deleted, and the run is logged.

## Granting resources on the board

On this family nothing outside the firmware needs rebuilding: the grant is TRDC, and the
secure side writes it, at reset or in a claim. This section is the register model the
SUP-C2.4 table follows, so a grant can be added by hand to the prototype today and read back
on the board. It is taken from the prototype (`examples/melt-pot/imx93/mcu/src/secure.rs`)
and the [Dec 2 log](../../verification/log/dec-2-imx93-trustzone.md), all measured on the
FRDM-i.MX93.

**Who may write TRDC.** TF-A lets only secure, privileged accesses reach TRDC's
registers. So it is written by the CM33's secure side, through TRDC's _secure alias_
(`0x5…`): the reset stage before the handover, and the services after it. Once the SAU
is enabled, `0x4…` addresses are non-secure and the same write fails. Linux cannot read
or write it. A debugger can read it, but it reads as the debug domain, so what it shows
says nothing about what the CM33 may access.

**The instances the stage uses:**

| Instance | Non-secure base | Secure alias  | Covers (MBC, memory)                                                        | TF-A re-initializes it |
| -------- | --------------- | ------------- | --------------------------------------------------------------------------- | ---------------------- |
| `TRDC_A` | `0x4427_0000`   | `0x5427_0000` | MBC0 mem0: AIPS1, 128 × 64 KiB; MBC1 mem0/mem1: code/system TCM, 32 × 4 KiB | no (AONMIX)            |
| `TRDC_N` | `0x4901_0000`   | `0x5901_0000` | MBC3 mem0/mem1: OCRAM, 40 × 16 KiB; **mem1** covers writes                  | yes, on NICMIX resume  |

`TRDC_W` (GPIO2–4, AIPS2/3) is also re-initialized on resume. Its block geometry
comes from the reference manual, and its CM33 policies come from TF-A.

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
write was a precise BusFault. CCM goes under that policy at reset.

**Rules that cost a debugging session each** (also in the secure-stage note):

- Grant a peripheral's own window: MU1's CM33 side is block 35 (side B), and side A,
  block 34, is Linux's.
- A 64 KiB block is the unit, so two peripherals in one block go to one owner. SUP-C2.3
  rejects a manifest that splits them.
- Never touch a block whose clock gate is closed, or one the table does not grant: the
  secure side can hang rather than fault. Hence `enable`'s gate-then-grant order.
- OCRAM grants go last, because a denied OCRAM write is silently dropped, and the
  breadcrumbs live there.
- Grants last until the SoC resets. An all-secure firmware loaded after a granting one
  cannot start until the board reboots. SUP-C2.1's revoke-first step fixes this for
  restarts of the generated stage.

**Adding a grant by hand today.** Append an op `[word, clear, set]` to `S_OPS` in
`secure.rs`, before the SAU entries, as the `cfg(dma_check)` entries do. Then disable
the peripheral's node in `references/dts/imx93-11x11-frdm.dts`, so Linux neither probes
it nor, through `clk_disable_unused`, gates its clock. Check it from user code with a
`VERID` read; a missing grant is a precise BusFault with `BFAR` at the register. After
SUP-C2.4, the manifest's `owner = "cm33"` produces a clock entry instead, and the driver's
claim applies it.

**The alternative not taken:** granting in TF-A's own table (`trdc_config.h`) and
rebuilding `imx-boot`. That would grant from boot, but per board image rather than per
manifest, and it gives secure-only grants unless `NSE` is changed there too. Only the
suspend case (TF-A re-initializing `TRDC_N`/`TRDC_W` on resume) may need it later.

## Out of scope

- Rate, parent and divider changes on any CM33 clock (decision 2).
- `regrant()` after suspend and the other
  [later services](../pmi/secure-stage.md#later-services): SUP-D or later.
- The STM32MP2 secure backend: reserved, see
  [STM32MP2: Reserved](../pmi/secure-stage.md#stm32mp2-reserved).
- SUP-R's handshake session and peer-restart detection: after SUP-C.
