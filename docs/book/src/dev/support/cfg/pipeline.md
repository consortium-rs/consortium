# Configuration Pipeline (Design Note)

**Date:** 2026-12-05
**Status:** SUP-B1.0–B1.5 implemented (2026-12-06). SUP-B1.3 emits Linux DTS fragments and wrappers.
SUP-B1.5 is the clock and time-driver work; see the [clock](#stages) and
[time-driver](#time-driver) stages.
Vendor BSP and board boot verification remain open. Decided on 2026-12-05: a single IR
(resources and functions, owners only on grants); four phase types, `Parsed`,
`Resolved`, `Legalized` and `Frozen`; spans as manifest paths plus a `SourceMap`; stable
diagnostic codes from the start; one crate; unit plans as a backend step after
`freeze`; `Bsp` imports only the base DTS in SUP-B; overlay mode removed; structured
data for every emitted configuration file; a single `dist/README.md`; the `=m` UIO
binding; typed BitBake install steps only.
**Revised on 2026-12-06:** Consortium emits **pieces**, not whole files. On Linux that
is a `consortium.dtsi` the board `.dts` includes, plus a two-line wrapper the builder
compiles. Boot-firmware inputs (RIF, flexgen, the System Manager configuration) are
snippets with a report, pasted into the user's files. Generating complete, consolidated
trees and boot-firmware files (one resolved `/ { }`, nodes placed under the parent that
covers them, edits in place) moves to [SUP-D4](#sup-d4-complete-generated-trees).
Comparing reprinted board trees with working ones from the FRDM-i.MX93, FRDM-i.MX95
and STM32MP257F-DK showed how much that needs, mostly outside the IR.
**Scope:** the refactor and the fragment output are `SUP-B1`. `SUP-C` adds the
per-family plans and their snippets. `SUP-D4` adds complete generated trees.
**Replaces:** the `Session` → `bridge` → `components` structure of `consortium-cfg`.
**Builds on:** the [access-control IR](../hal/pin-assignment.md#access-control-ir), the
[roadmap](../../roadmap/support.md#sup-b-shared-seams) (`SUP-B1`) and the
[i.MX 93 secure stage](../pmi/secure-stage.md), whose grant table is one of the backends.

## Why change it

`consortium-cfg` grew one feature at a time, and it shows:

- **Checks are in two places.** `Session::validate` checks doorbells, memory, pins and
  peripheral reachability, and `bridge.rs` repeats part of that while lowering (a party
  without an endpoint, a steered doorbell). Ownership is in neither: there is no single
  place that knows every claim on a pad, a channel or a window.
- **Owners are copied.** `PeripheralInstance.owner`, the doorbell parties and the debug
  core each carry the core that owns them, so SUP-B's new claims (pads, GPIO pins,
  EXTI lines, chip selects) would add more copies.
- **The IR generates its own code.** `components` types hold both data and `quote!`
  logic, and about 500 lines of `bridge.rs` (`LoweredIr::initialize`,
  `controller_init`) emit Rust. The IR cannot be dumped, compared against a board's
  configuration, or read by a backend that does not emit Rust.
- **The first error ends the run.** `CfgError` is one value, so a manifest with three
  problems takes three runs, and no error can point at two places in the manifest.

- **Emitted files are strings.** Kconfig, boot fragments, the BitBake recipe and
  `.bbappend` are built with `format!`, so two contributors to one file cannot be
  merged or checked against each other, and quoting is by hand. The Linux tree has two
  forms (merge and overlay) with different capabilities, and the build copies the
  base tree's include closure beside it.

SUP-B adds the largest schema change so far and SUP-C adds three new backends. The
structure should change before they do.

## The pipeline

```text
Consortium.toml
  │ parse                      toml → Manifest (cfg-common types) + SourceMap
  ▼
Parsed
  │ resolve                    bind the Target, resolve names, desugar, collect claims
  ▼
Resolved                       IR under construction: resources + functions, unchecked
  │ legalize                   family hooks: implied claims, family legality rules
  ▼
Legalized                      every claim present
  │ freeze                     conflict analysis, verifier, deterministic order
  ▼
Frozen ── analyses ──► UioLayout, MemoryLayout, VectorTable, …   (computed once, shared)
  │
  ├─ emit::rust     per-core consortium.gen.rs, memory.x  (today's bridge + components)
  ├─ emit::linux    consortium.dtsi + wrapper .dts, Kconfig fragment
  ├─ emit::bsp      BitBake recipe, kernel .bbappend, systemd unit, README.md
  └─ emit::platform plan → artifact, per family (SUP-C)
       ├─ stm32mp2  RIF plan  → OP-TEE RIF and RCC snippets
       ├─ imx93     TRDC plan → secure-stage grant table + memory.x shift
       └─ imx95     SM plan   → imx-sm .cfg snippet
```

The phases correspond to a compiler's: parsing, name resolution with desugaring (AST to
HIR), target legalization, then a frozen mid-level IR that every backend reads. The
analogy is used where it helps (phase types, diagnostics, verifier, dumps) and dropped
where it does not: no incremental queries, no optimization beyond region merging.

## Phase types

Each phase is its own type, and each transition consumes the previous one, so code
that runs after `freeze` cannot add a claim and a backend cannot see an unchecked IR.

```rust
pub fn parse(src: &str, path: &Path, dcx: &mut DiagCtxt) -> Result<Parsed, ErrorGuaranteed>;

impl Parsed    { pub fn resolve(self, dcx: &mut DiagCtxt) -> Result<Resolved, ErrorGuaranteed>; }
impl Resolved  { pub fn legalize(self, dcx: &mut DiagCtxt) -> Result<Legalized, ErrorGuaranteed>; }
impl Legalized { pub fn freeze(self, dcx: &mut DiagCtxt) -> Result<Frozen, ErrorGuaranteed>; }

/// All four phases; what `csti check` and `csti build` call.
pub fn compile(src: &str, path: &Path, dcx: &mut DiagCtxt) -> Result<Frozen, ErrorGuaranteed>;
```

- **`Parsed`** holds the `Manifest` (the existing `consortium-data` config types,
  unchanged in shape) and a `SourceMap` from manifest paths to byte spans.
- **`Resolved`** and **`Legalized`** wrap the same `IrBuilder`. They are distinct
  types so that only `Resolved` exposes `legalize` and only `Legalized` exposes
  `freeze`; a family hook receives `&mut Legalizing`, which can add claims but cannot
  remove them.
- **`Frozen`** holds an immutable `SystemIr` plus a read-only reference to the
  `Manifest`, for build settings that are not hardware (see
  [Hardware vs build settings](#hardware-vs-build-settings)).

`ErrorGuaranteed` is rustc's pattern: a zero-sized token that only `DiagCtxt` can make,
returned when at least one error was emitted. A phase that returns `Err` has therefore
always explained why, and warnings travel in the `DiagCtxt` alongside an `Ok`.

### Recovering from errors

A phase keeps going after an error, so one run reports every problem. Two rules stop
one mistake from producing a cascade:

- **Error resources** (from SUP-B1.4). A name that fails to resolve becomes a resource whose
  `info` is `ResourceInfo::Error`. Conflict analysis and later checks skip it, as
  rustc's error type is skipped by type checking. In SUP-B1.1 the checks still run before
  `resolve` and stop the pipeline on any error, so a resolver never sees an unresolved
  name; the error resource arrives with SUP-B1.4, when checks move into the resolvers.
- **Unknown is not an error.** A chip with no bundled chip map or signal map yields
  `ResourceInfo::Unknown`. The checks that need the data are skipped, as today, but
  `freeze` emits one note per kind it could not check, rather than skipping silently.

A phase stops at its end if it emitted an error, so `legalize` never runs on a
`Resolved` with errors in it. Errors within one phase are all collected.

## The target

`Target` is the target description: the chip database, every core's chip map, the
signal map and the memory database, loaded once in `resolve` from `[profile] chip`
and the `Family` it implies. Today `Session` and `bridge` call `chipmap::load` and
`signal::load` in several places; after this change only `Target` loads them.

```rust
pub struct Target {
    pub chip: String,
    pub family: Family,                     // Stm32mp2 | Imx93 | Imx95 (952 shares it)
    pub database: ChipDatabase,
    pub chipmaps: BTreeMap<VisibleCore, Option<ChipMap>>,   // None: no map bundled
    pub signals: Option<SignalMap>,
    pub package: Option<Package>,
    pub base: Option<BaseTree>,             // the preprocessed board tree; None without --linux
}
```

`base` is the board tree, preprocessed and resolved as described in
[The Linux device tree](#the-linux-device-tree). `csti check` without `--linux` has
none, so it imports no `Bsp` claims and says so in a note.

Per-family unit data (RIFSC indexes, the TRDC block map, SM resource names) is not part
of `Target` in SUP-B. Each SUP-C plan brings what it needs from `consortium-data`.

## The IR

### Resources

```rust
pub struct SystemIr {
    pub target: Target,
    pub resources: IndexVec<ResourceId, Resource>,   // sorted by key when frozen
    pub index: BTreeMap<ResourceKey, ResourceId>,
    pub functions: Vec<Function>,                    // sorted by (kind, name) when frozen
}

pub enum ResourceKey {
    Peripheral(String),                     // "USART2", "LPI2C1"
    Pad(String),                            // "PG9", "UART1_RXD"
    GpioPin(String),                        // by pad
    GpioPort(String),                       // implied on i.MX
    ExtiLine(u8),
    DmaChannel(String),                     // "HPDMA1_CH3", "EDMA5_2_CH0"
    DoorbellChannel { block: String, chan: u8 },
    DoorbellWindow { block: String, side: Side },
    Memory(String),                         // by window name; overlap is checked by range
    Clock(String),                          // by vendor node name; see [Clocks](#clocks)
    // SUP-C: Reset(..), Power(..)
}

pub struct Resource {
    pub key: ResourceKey,
    pub info: ResourceInfo,                 // resolved facts, or Unknown / Error
    pub grants: Vec<Grant>,
    pub origins: Vec<Origin>,
}

pub struct Grant { pub owner: Owner, pub access: Access }   // Access: Rw | Ro

pub enum Owner {
    Core(VisibleCore),                      // ap, cm33, cm7, cm0p, …
    Platform(PlatformUser),                 // SecureStage, ScmiAgent, TimeDriver
    Bsp(BspSource),                         // imported from the board's base configuration
}
```

- **Owners live only on grants.** A resource is exclusive when it has one grant, and
  shared when it has more (an IPC window, a GPIO bank's RCC entry, MU windows). Roles
  that belong to one side of a shared resource, such as an IPC channel's
  primary and secondary, live on the function, not on the grant.
- **Privilege and security are not stored.** They follow from the owner and the
  family, and a plan derives them. The decisions already taken (no shared or secure
  pins, `secure = true` rejected) mean the manifest never sets them.
- **`Owner::Bsp`** is the base configuration as an imported library: resources the
  board's base tree, and later its TF-A or SM configuration, already uses enter the IR
  pre-claimed. A manifest claim on one is a conflict whose second label points at the
  base file, which replaces today's special case for board-DTS pads. What the manifest
  does not mention keeps the base configuration's owner, and `ap` when the base says
  nothing.

### Origins

```rust
pub struct Origin { pub path: ManifestPath, pub reason: Reason }

pub enum Reason {
    Declared,                               // written in the manifest at `path`
    Implied { by: ResourceKey },            // e.g. GPIOH's RCC entry, implied by PH6
    Generated { by: FunctionKind },         // the SM agent's MU, the time driver's timer
    Imported { from: PathBuf },             // a base DTS / TF-A / SM file
}
```

`ManifestPath` is the manifest key path (`gpio.PH6`, `peripheral.usart2.pin.tx`,
`ipc.channel[1].config.memory`). The `SourceMap` turns it into a span only when a
diagnostic is rendered, so the config types stay free of spans.

### Functions

```rust
pub enum Function {
    Driver     { name: String, instance: ResourceId, hw: HwConfig,
                 pins: Vec<(Signal, ResourceId)>, dma: Vec<ResourceId>,
                 devices: Vec<BusDevice> },
    Gpio       { name: Ident, pin: ResourceId, mode: GpioMode, active: Level,
                 initial: Option<Level>, interrupt: Option<Edge>, use_: Option<Use> },
    IpcChannel { name: String, memory: ResourceId, data: [ResourceId; 2],
                 ack: Option<[ResourceId; 2]>, primary: VisibleCore, secondary: VisibleCore,
                 mtu: u32, codec: Codec, cached: bool },
    DebugRing  { core: VisibleCore, memory: ResourceId, mtu: u32 },
    TimeDriver { core: VisibleCore, timer: ResourceId },
    Remoteproc { core: VisibleCore, regions: Vec<ResourceId> },
    ScmiAgent  { core: VisibleCore, mu: ResourceId, window: ResourceId },   // SUP-B2
    SecureStage { core: VisibleCore, blocks: Vec<ResourceId> },             // SUP-C2
}
```

A function says what generated code or a DT node does with resources. It names
resources by `ResourceId` and never names an owner: the core a `Driver` runs on is the
grant on its `instance`. Per-core settings that today are computed in `bridge.rs`
(whether the MPU, NVIC or data cache need setting up) are derived from the functions on
that core by an analysis, not stored.

### Invariants

`freeze` runs the verifier, and the tests run it after every pass:

1. Every `ResourceId` a function holds exists.
2. Every function's resources grant access to the function's core.
3. Memory resources do not overlap, except where a rule allows it.
4. No resource is `Error` (`freeze` is only reached without errors).
5. Resources are sorted by key and functions by kind and name, so every dump and
   artifact is deterministic.

## Passes

### `resolve`

One resolver per manifest section, each turning its section into claims and functions:

| Resolver     | Reads                                              | Produces                                                           |
| ------------ | -------------------------------------------------- | ------------------------------------------------------------------ |
| `memory`     | regions, `[dbg.*]`                                 | `Memory` resources, checked against the memory database            |
| `ipc`        | `[[ipc.channel]]`                                  | `DoorbellChannel`/`DoorbellWindow` + `Memory` claims, `IpcChannel` |
| `dbg`        | `[dbg.*]`                                          | `DebugRing`                                                        |
| `peripheral` | `[peripheral.*]`                                   | `Peripheral`/`DmaChannel` claims, `Driver` with its `HwConfig`     |
| `pin`        | `pin.<signal>` (both forms)                        | `Pad` claims with the mux row and pad config                       |
| `gpio`       | `[gpio]`, chip selects, GPIO doorbell              | `GpioPin` (+ `ExtiLine`) claims, `Gpio`                            |
| `device`     | `device.<name>`                                    | `BusDevice` entries, chip-select `GpioPin` claims                  |
| `remoteproc` | `[remoteproc.*]`                                   | `Remoteproc`, its regions                                          |
| `time`       | `[profile] time_driver` (omitted, or a timer name) | `TimeDriver`, the timer claim ([Time driver](#time-driver))        |
| `clock`      | `clock` keys, `[clock.*]`                          | `Clock` claims and expectations ([Clocks](#clocks))                |
| `bsp`        | `Target::base`                                     | `Owner::Bsp` claims                                                |

Desugaring happens here: `pin.tx = "PA4"` and `pin.tx = { pad = "PA4" }` produce the
same claim, and a GPIO pin is a `GpioPin` claim whether it comes from `[gpio]`, an SPI
chip select or the GPIO doorbell. Downstream code sees one form.

Checks that depend only on the schema and the target also run here: names exist,
identifiers are valid and unique, a pad can carry the signal and is bonded out, `use`
is `ap`-only, the bus-device rules.

### `legalize`

`Family` is a trait with one impl per family:

```rust
pub trait FamilyRules {
    /// Claims a family adds for a resource (GPIOH's RCC entry for PH6, a pin's
    /// GPIO port on i.MX, the stage's TCM blocks).
    fn implied(&self, ir: &mut Legalizing<'_>, dcx: &mut DiagCtxt);
    /// Rules that hold on this family only (pad-config fields, `swap_rx_tx`,
    /// `vendor.dse`, one EXTI owner per line number).
    fn check(&self, ir: &Legalizing<'_>, dcx: &mut DiagCtxt);
}
```

Where a rule is a table, the data comes from `consortium-data` and the impl only reads
it, as LLVM's legalizer reads TableGen output.

### `freeze`

Conflict analysis over every claim: two grants on an exclusive resource with different
owners, an overlap between memory windows, a manifest claim on a `Bsp` resource. Each
conflict is one diagnostic with a label for every origin involved. Then the verifier
runs, ids are assigned in key order, and the `SystemIr` becomes immutable.

## After `Frozen`

### Analyses

Facts that more than one backend needs, computed once from `Frozen` and passed to each:

- `UioLayout`: `uioN` ids by ascending base and `mmap_id`s, today fixed in `bridge.rs`
  so that the AP's Rust and the DTS agree. As an analysis, both backends read the same
  value instead of relying on two pieces of code agreeing.
- `MemoryLayout`: the per-core remoteproc layout and `memory.x`, including the secure
  stage's shift.
- `CoreSetup`: per core, whether the MPU, NVIC, data cache and time driver are needed.
- `VectorTable`: per core, every interrupt vector the generated code defines (doorbells,
  IRQSTEER outputs, shared eDMA lines, drivers).

### Backends

- **`emit::rust`** writes each core's `consortium.gen.rs` and `memory.x`. It is today's
  `LoweredIr::initialize`, `controller_init` and the `quote!` half of `components`,
  rewritten to read `Frozen` and the analyses. `render.rs` stays as it is.
  The IPC emitter calls the chip HAL's `bell` constructor with a peripheral singleton
  on firmware. On Linux it calls the core doorbell's `new_mapped` with the UIO address.
  Both paths use the same core doorbell types in the generated channel declarations.
- **`emit::linux`** writes `consortium.dtsi`, its wrapper `.dts` and the Kconfig fragment
  ([Emission](#emission)): today's `dts_render`, `uio`,
  `memory_to_uio` and the builder's `render_kernel_kconfig`/`render_boot`.
- **`emit::bsp`** writes the BitBake recipe, the kernel `.bbappend` and the systemd
  unit, today in `consortium-builder`. They are generated from the manifest's build
  settings plus the list of artifacts the other backends produced, so they move next to
  them; the builder keeps compiling and staging.
- **`emit::platform`** (SUP-C) runs in two steps per family. A **plan** maps logical
  resources onto the firewall's units (RIFSC indexes, TRDC blocks and MBC policies,
  SAU and RISAF regions, SM resources) and can fail: two peripherals with different
  owners in one TRDC block, or more SAU regions than the core has. Merging adjacent
  grants into fewer regions is a pass of the plan. The **artifact** step then writes
  the plan out. Plan diagnostics carry the resources' origins, so they point at the
  manifest like any other.

### Hardware vs build settings

`[endpoints]`, `[hmi]`, `[tee]`, `deploy_root`, `workspace`, `kernel_recipe` and the
like are build settings, not hardware. They stay on the `Manifest`, which `Frozen`
exposes read-only, and the builder reads them there. The rule: **hardware facts come
only from the IR; build settings only from the manifest.**

## Emission

### What is emitted

Every file Consortium writes, after this change:

| File                               | Where                      | Format                     | Representation                                                               |
| ---------------------------------- | -------------------------- | -------------------------- | ---------------------------------------------------------------------------- |
| `src/consortium.gen.rs`            | each endpoint crate        | Rust                       | `TokenStream` (as today)                                                     |
| `memory.x`                         | each firmware crate        | GNU ld `MEMORY`/`SECTIONS` | `LinkerScript` (today's typed `MEMORY` model, completed)                     |
| `dts/linux/consortium.dtsi`        | `dist/`                    | DTS include                | `consortium_cfg::dts::File`                                                  |
| `dts/linux/<board>-consortium.dts` | `dist/`                    | DTS (two `#include`s)      | `consortium_cfg::dts::File`                                                  |
| `kernel/consortium.cfg`            | `dist/`                    | Kconfig fragment           | `KconfigFragment`                                                            |
| `kernel/<recipe>_%.bbappend`       | `dist/`                    | BitBake                    | `BbFile`                                                                     |
| `systemd/consortium-app.service`   | `dist/`                    | systemd unit               | `SystemdUnit` (today's `SystemdUnitConfig`)                                  |
| `<recipe>.bb`                      | `dist/`                    | BitBake                    | `BbFile`                                                                     |
| `README.md`                        | `dist/`                    | Markdown                   | string template: prose, not configuration; the one README for the whole tree |
| `--emit` dumps                     | stdout                     | text or JSON               | `serde`                                                                      |
| RIF and RCC snippets (SUP-C)       | `dist/platform/`           | DTS entries (OP-TEE)       | `consortium_dts` cells, printed as list entries, plus a report               |
| i.MX 93 grant table (SUP-C)        | inside `consortium.gen.rs` | Rust                       | `TokenStream`                                                                |
| SM configuration snippet (SUP-C)   | `dist/platform/`           | `imx-sm` `.cfg` lines      | `SmConfig`, printed as the lines to add, plus a report                       |

Going away: the `.dtso` overlay, `dts/linux`'s copied include closure, and the boot
fragments (`boot/extlinux-uio.cfg`, `boot/boot.cmd` and their per-family READMEs); see
[UIO binding](#uio-binding-without-the-bootloader). `dist/README.md` replaces every
per-directory README: what each staged file is, and where it goes in a BSP.

**Why boot-firmware inputs are snippets, not includes.** Each firewall keeps its whole
setup in one list property (`st,protreg` on `&rifsc`, on each GPIO bank, on `&ipcc1`,
on each reserved-memory region), and flexgen in one `st,flexgen`. DTS cannot append to a
list: a later definition replaces it. An included file holding only Consortium's
entries would either replace the board's other entries or be replaced by them. The
System Manager configuration is one file per board for the same reason. So in stages
B and C, Consortium prints the entries that must be present, each with the manifest
entry that asked for it, and the user puts them in their own file. SUP-D generates
the complete files.

### Structured data first

Each format is a small typed model with one deterministic printer, in
`emit/format/`. A backend builds values; only the printer produces text, and it adds
the "generated by Consortium" header the same way for every format. The rule:
**configuration is structured; prose is a string.** Only `README.md` is a template.

What structure buys, beyond escaping that is right once:

- **Merging.** Several functions contribute to one file. The Kconfig fragment gets
  UIO from IPC, `REMOTEPROC` from `[remoteproc]`, and later driver symbols from `ap`
  peripherals; the `.bb` gets one install step per artifact. With a model, a symbol set
  to `y` by one contributor and `n` by another is a diagnostic, not a silently
  last-wins line.
- **Origins.** Every entry carries the `Origin` of the function that asked for it, so
  `--emit` can say why a line exists, and the printer can write it as a comment.
- **Tests on meaning.** A test asserts `fragment.get("UIO_PDRV_GENIRQ") == Some(Module)`
  instead of matching text; snapshots remain for the printed form.

Each model is only as deep as its consumers need:

| Model             | Holds                                                                                                                                            |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `KconfigFragment` | `BTreeMap<Symbol, (Value, Vec<Origin>)>`; `Value` is `y`/`m`/`n`, a number or a string                                                           |
| `BbFile`          | ordered assignments (`=`, `?=`, `+=`, `:append`, `:prepend`) with typed values, and `do_install` as typed install steps; see [BitBake](#bitbake) |
| `SystemdUnit`     | sections of ordered keys, values escaped by the printer                                                                                          |
| `LinkerScript`    | `MEMORY` regions, region aliases and the section placements Consortium owns                                                                      |
| `SmConfig`        | logical machines and their resources, pins, clocks and memory (SUP-C)                                                                            |

### The Linux device tree

Overlay mode is removed: `[dts] mode`, `[dts] configfs`, `render_overlay`, and
`CONFIG_OF_OVERLAY`/`CONFIG_OF_CONFIGFS` in the Kconfig fragment. Overlays could not
delete properties, which remoteproc needs, and SUP-C0.4's exclusion work would have
widened the gap.

The board tree is read, never reprinted. Consortium emits one include and a wrapper:

1. **Preprocess with the C preprocessor, as the kernel does.** `csti` runs
   `$CC -E -nostdinc -I <linux>/scripts/dtc/include-prefixes -undef -D__DTS__
-x assembler-with-cpp` on the board `.dts` (the flags of the kernel's
   `scripts/Makefile.dtbs`). That resolves `#include`, the `dt-bindings` macros and the
   pad macros, so `consortium_cfg::dts` needs no bundler and the `DT_BINDING_DEFINES` list in
   the builder goes away. Line markers (`# <line> "<file>"`) are kept, so a `Bsp`
   origin can name the vendor file and line it came from. `CONSORTIUM_DTS_CPP`
   overrides the preprocessor.
2. **Parse and resolve once, during `resolve`, for lookups only.** `consortium_cfg::dts`
   parses the preprocessed file, and a read-only resolver builds its effective tree:
   labels to nodes, `&label { … }` blocks and `/delete-*/` applied, phandles followed.
   The `bsp` resolver reads it (which pads the enabled nodes' `pinctrl-*` groups use,
   which peripherals and memory they claim), and the Linux backend asks it three
   questions:
   - which node is the remoteproc target, found by `compatible` (a label such as
     `cm33` or `m33_rproc`, or a path when the node has none);
   - which mailbox node sits at each doorbell's address. The match is by address, not
     label: mainline i.MX 93's `mu1` is at `0x44230000`, NXP's at `0x44220000`;
   - which enabled node already claims a shared window (mainline i.MX 93's
     `sram@20480000` covers the IPC and debug rings).

   A missing target is a cfg diagnostic, not a `dtc` error.

3. **Emit `consortium.dtsi`.** Every edit Consortium makes, in one file the board
   `.dts` includes last:
   - carveouts as children of `/reserved-memory`, and a UIO node per shared window;
   - the doorbell's mailbox node, edited in place through its label: `compatible =
"generic-uio"`, `/delete-property/ #mbox-cells`. It keeps its bus, `reg`,
     interrupts and clocks;
   - the remoteproc fixup: `/delete-property/ mboxes` and `mbox-names`,
     `memory-region`, `status = "okay"`;
   - later, SUP-C0.4's disabled nodes, `pinctrl`, `gpio-keys` and `gpio-leds`.

   `/delete-*/` is safe here because the file is compiled with the board, by `dtc`.
   Only runtime overlays cannot delete, which is why overlay mode went away.

4. **Emit the wrapper and build it.** `<board>-consortium.dts` is two lines,
   `#include "<board>.dts"` and `#include "consortium.dtsi"`. The builder preprocesses
   it with the kernel include paths and compiles it with `dtc`, so `dist/` has a ready
   DTB. An integrator who keeps their own board build adds the one `#include` there
   instead and ignores the wrapper.

Nodes, unlike list properties, merge across includes, so everything on the Linux side
fits in an include. The board tree keeps the vendor's structure, labels and macros, and
the Consortium delta is one short file to review.

**The mailbox properties still need a board check.** In July, a label override with
`/delete-property/` failed to remove the `mboxes` properties from the STM32MP257 `m33`
node; the cause was not investigated. The SUP-B1.3 integration test compiles a fixture with
those properties from a BSP override and checks that the compiled DTB has neither. SUP-B1.3
closes when `mboxes` and `mbox-names` are also gone from the booted DK's
`/sys/firmware/devicetree/base`.

What `consortium_cfg::dts` gains: line-marker support in the lexer and the read-only
resolver. Both are language tooling, which is the crate's job; deciding what to change
stays in `consortium-cfg`.

### UIO binding without the bootloader

The UIO device-tree nodes were already structured (`consortium_cfg::dts::Node`). The part
that was a string is how Linux is told to bind them: `uio_pdrv_genirq` has an empty
match table, filled at load time by its `of_id` parameter
(`module_param_string(of_id, …, 0)` in `drivers/uio/uio_pdrv_genirq.c`). Today that is
`uio_pdrv_genirq.of_id=generic-uio` on the kernel command line, delivered by a
per-family boot fragment: an extlinux variable on STM32MP2, a U-Boot script on i.MX.

Three options:

| Option                         | What is emitted                                                                                | Assessment                                                                                                     |
| ------------------------------ | ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| Strings (today)                | `extlinux-uio.cfg` or `boot.cmd`, plus a README each                                           | Two family branches, nothing to check or merge, and the integrator edits the bootloader for a userspace driver |
| Structured command line        | `KernelCmdline { args }`, printed per family into the same two files                           | Checkable and mergeable, but still two bootloader mechanisms                                                   |
| **Module parameter** (decided) | `CONFIG_UIO_PDRV_GENIRQ=m`, and the module's autoload and option through Yocto's own variables | One mechanism on every family, no bootloader change                                                            |

**What `=y` needs today**, in `meta-consortium` and in `csti`'s output:

1. a Kconfig fragment (`UIO`, `UIO_PDRV_GENIRQ`, `UIO_DMEM_GENIRQ`, `OF_OVERLAY`,
   `OF_CONFIGFS`), merged by a kernel `.bbappend` (`KERNEL_CONFIG_FRAGMENTS` for
   `linux-stm32mp`, a `.cfg` in `SRC_URI` for `kernel-yocto`'s `linux-imx`);
2. the command-line argument, through `UBOOT_EXTLINUX_KERNEL_ARGS` in a U-Boot
   `.bbappend` on each family, and on an i.MX that boots from its U-Boot environment,
   `boot.cmd` compiled to `boot.scr`.

**What `=m` needs instead**, all of it in the one kernel `.bbappend` plus a line in the
application recipe, with no U-Boot `.bbappend`:

```bitbake
# kernel/<kernel_recipe>_%.bbappend (generated)
SRC_URI += "file://consortium.cfg"            # CONFIG_UIO=y, CONFIG_UIO_PDRV_GENIRQ=m
KERNEL_MODULE_AUTOLOAD += "uio_pdrv_genirq"   # → /etc/modules-load.d/uio_pdrv_genirq.conf
KERNEL_MODULE_PROBECONF += "uio_pdrv_genirq"  # → /etc/modprobe.d/uio_pdrv_genirq.conf
module_conf_uio_pdrv_genirq = "options uio_pdrv_genirq of_id=generic-uio"

# <recipe>.bb (generated)
RDEPENDS:${PN} += "kernel-module-uio-pdrv-genirq"
```

- `kernel-module-split.bbclass`, which every kernel recipe inherits, packages the
  module as `kernel-module-uio-pdrv-genirq` and writes both `/etc` files into that
  package from the three variables. Consortium does not ship the files itself.
- The application's `RDEPENDS` pulls the module into any image that installs the
  application, whether or not the image installs all kernel modules.
- At boot, `systemd-modules-load.service` loads the module before `sysinit.target`,
  the option fills the match table, and the driver binds the platform devices already
  created from the tree. The application's unit, ordered after `basic.target`, starts
  after that.
- The fragment's `=m` overrides a BSP that builds the driver in, because fragments are
  merged after the defconfig.
- `CONFIG_UIO_DMEM_GENIRQ` is dropped, since nothing binds `uio_dmem_genirq`.
  `OF_OVERLAY` and `OF_CONFIGFS` go with overlay mode.
- `meta-consortium` drops both U-Boot `.bbappend`s and its static `consortium.cfg`
  once the generated `.bbappend` carries them; it keeps the vendor build fixes.
- A kernel built without module support cannot take `=m`. `dist/README.md`
  documents the command-line argument as the fallback; Consortium does not generate
  it.

The generated kernel `.bbappend` also has to name the fragment the way each kernel
recipe merges it, and since styhead `file://` sources unpack into `${UNPACKDIR}`, not
`${WORKDIR}`. `meta-consortium` already does this; `render_kernel_bbappend` and the
`.bb` (`S = "${WORKDIR}"`, `${WORKDIR}/app/…`) do not yet. The `BbFile` printer is
where that knowledge lives once.

### BitBake

Today `render_recipe` writes the `.bb` with `format!`: a `SRC_URI` list, a `do_install`
body of shell lines, `FILES`, and comment blocks for files that are not rootfs content.
`BbFile` has two layers.

**Assignments** are typed: a variable, an operator (`=`, `?=`, `+=`, `:append`,
`:prepend`, and override suffixes such as `:${PN}`) and a value that is a string or a
list. The printer does the quoting and the `\` continuations, so a path with a space
or a `"` cannot break the file.

**`do_install` is the question.** Its body is shell. Everything the recipe installs
comes from the artifact list (the application, firmware, the TA, `www/`, the systemd
unit), so every line today is one of three kinds, and these are the typed steps:

```rust
enum InstallStep {
    Dir { dest: BbPath },                                // install -d ${D}<dest>
    File { src: BbPath, dest: BbPath, mode: u32 },       // install -m <mode> <src> ${D}<dest>
    Tree { src: BbPath, dest: BbPath },                  // cp -R <src>/. ${D}<dest>/
}
```

`BbPath` keeps BitBake variables (`${nonarch_base_libdir}`, `${systemd_system_unitdir}`,
`${UNPACKDIR}`) as typed parts, so the printer can expand them consistently. Each
artifact kind maps to its steps and its `FILES` entry in one place, so a new artifact
kind adds one mapping.

`do_install` takes **typed steps only, with no raw shell step** (decided on
2026-12-05). The reasons:

- every step comes from Consortium's own artifact list, so a new need is a new step
  kind, written once and tested;
- an integrator who needs more already has BitBake's own extension point: a
  `<recipe>.bbappend` with `do_install:append() { … }` in their layer, on top of the
  generated recipe. The escape hatch exists, outside Consortium, and survives
  regeneration;
- a raw line would be the one place where quoting, paths and variables are not
  checked, and it would make the recipe impossible to compare structurally.

## Clocks

Decided on 2026-12-06 and revised on 2026-12-10. This is the manifest and IR side of
SUP-C0.1 (clock enable) and SUP-C0.2 (clock frequency) in the
[roadmap](../../roadmap/index.md). The schema and the IR are stage
B. SUP-C claims gates and checks rates. Since 2026-12-10 a controller core never sets
a rate on any family: requests are rejected (`CFG0811`), and the manifest describes the
board's tree instead ([Board clock declarations](#board-clock-declarations)).

### Who owns the clock tree

On no supported family does the controller core own the clock tree. Every family
rejects a requested rate (STM32MP2 and i.MX 93 decided 2026-12-08, i.MX 95/952
2026-12-10). The controller core gates and ungates its clocks, and `expect` checks the
rate the board runs:

| Family      | Gate (SUP-C0.1)                                  | Rate (SUP-C0.2)                                         | Where a requested rate goes                                                          |
| ----------- | ------------------------------------------------ | ------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| STM32MP2    | `RCC_xxxCFGR`, writable by the CID RIFSC assigns | flexgen channel, CID1 secure, programmed by TF-A/OP-TEE | nowhere: rejected (`CFG0811`); `expect` checks the board's flexgen rate              |
| i.MX 93     | LPCG                                             | CCM `CLOCK_ROOT` mux and divider, owned by Linux        | nowhere: rejected (`CFG0811`); `expect` checks Linux's rate, plus a Linux-side guard |
| i.MX 95/952 | System Manager (SCMI `CLOCK_CONFIG_SET`)         | System Manager board code, then Linux over SCMI         | nowhere: rejected (`CFG0811`); `expect` checks `CLOCK_RATE_GET`                      |

So the manifest says **what rate a peripheral needs** (`expect`), and may describe how
the board reaches it. It never asks the controller core to change it. The System
Manager draws the same line: `set` permission enables a clock, and only `exclusive`
changes its parent or rate (`imx-sm`'s `rpc_scmi_clock.c`).

If a controller core needs a rate the board does not run, **its firmware changes it
itself** (decided 2026-12-10). It either asks its own A-core application over one of
its IPC channels, which then changes the rate through Linux, or, on i.MX 95/952,
calls `ClockProvider::set_rate` on `consortium-pmi-scmi`'s client, which the System
Manager accepts only where the M7's logical machine holds `exclusive` on that clock.
Consortium generates neither path, and standardizes one only when a use case asks
for it. Firmware that changes a rate also passes the new rate to the drivers it
builds afterwards: the snapshot behind `frequency()` is taken at boot.

### What Embassy taught

embassy-stm32 started with hertz requests and a solver per family
(`sys_ck = Some(400.mhz())`), and replaced them with explicit, typed register values
(`Pll { prediv, mul, divp, .. }`, `mux.usart1sel`) generated from stm32-data. The
solvers were buggy, behaved differently on each family, chose things users could not
see, and users needed exact settings anyway. What stayed: `init()` computes every
rate into a `Clocks` snapshot, drivers ask `T::frequency()` instead of taking a clock
argument, shared enable bits are reference-counted, each family's order is written by
hand, and on dual-core parts the secondary core takes the primary's snapshot
(`init_secondary`) without touching the tree.

Consortium takes four things from this and changes one:

- **Hertz at peripherals, resolved by selection only.** A request picks among rates
  the board already runs, plus an integer divider. The search space is small and has
  one obvious answer. There is no PLL synthesis.
- **Explicit, typed parameters at PLLs.** A PLL the manifest claims is written with
  the family's reference-manual fields, checked against `consortium-data`.
- **A build-time snapshot that drivers query.** SUP-C0.2's `frequency()` replaces the
  `clock_hz` constructor arguments.
- **The order is written out in each family's plan.** There is no generic graph
  scheduler.
- **Changed:** our controller core is always Embassy's secondary, since the board owns
  the tree. Unlike Embassy, we check the snapshot against the hardware
  ([Checks](#checks)).

### The manifest

```toml
# AP rate request.
[peripheral.i2c1]
owner = "ap"
clock = 64_000_000

# AP request with a pinned source.
[peripheral.usart3]
owner = "ap"
clock = { rate = 100_000_000, source = "pll7" }

# Expectation: whatever the board runs must be this rate. Claims nothing.
[peripheral.usart2]
owner = "cm33"
clock = { expect = 100_000_000, tolerance = 1_000_000 }

# A controller expectation whose runtime check is switched off.
[peripheral.spi3]
owner = "cm33"
clock = { expect = 50_000_000, check = false }

# Board node: an expectation does not claim it.
[clock.pll4]
expect = 800_000_000

# Board declaration: explicit PLL parameters from board firmware.
[clock.pll7]
source = "hse"
frefdiv = 1
fbdiv = 25
postdiv1 = 1
postdiv2 = 1
```

Rules (the request forms are SUP-B schema; from SUP-C a request on a
controller-core peripheral is `CFG0811`):

- **`clock = <Hz>`** is shorthand for `clock = { rate = <Hz> }`. Leaving `clock` out
  means "whatever the board runs, read live". Only drivers that still take `clock_hz`
  require it until SUP-C0.2 lands.
- **A request** is resolved from the peripheral up to the nearest parent the board
  already runs, through muxes and integer dividers. A rate no chain reaches is an error
  that gives the closest reachable rate. Every node the request changes is claimed for
  the peripheral's owner.
- **`source`** uses the vendor's node names (`pll7`, `hsi` on STM32MP2;
  `SYS_PLL1_PFD0_DIV2` on i.MX), checked against the chip database like pads and
  signals.
- **`[clock.<node>]` with parameters** describes the board clock. PLL parameters
  use the family's fields (STM32MP2 `frefdiv`/`fbdiv`/`frac`/`postdiv1`/`postdiv2`
  and i.MX 93 `mfi`/`mfn`/`mfd`/`rdiv`/`odiv`). The resolver computes the
  resulting rate from those fields. `owner` on a board declaration is `CFG0811`.
- **Nodes the manifest does not list belong to the board.** Their rates come from the
  base configuration as `Owner::Bsp` claims and are read-only inputs to resolution.
  Claiming one the base locks or gives to another core is a conflict.
- **`expect` never creates a grant.** It works on any node the core can see, including
  board and Linux nodes, so a manifest can write down what its application depends on
  ("the baud math assumes PLL4 at 800 MHz") without taking anything. `rate` and
  `expect` on one key are rejected as redundant, because a request is always asserted.
- **`tolerance`** (Hz, either side) applies to `expect`. A request is exact
  until a plan needs rounding.
- **Shared roots must agree.** Two requests under one root with different rates
  (USART3 and UART5 share a flexgen channel on MP25) are one diagnostic labelling both.
- **`check = false`** on a `rate` or `expect` removes that entry from the runtime check.
  The check at build time is not optional.

`frequency` stays the driver's bus rate, a setting of the `Driver` function, not a
clock resource.

### Board clock declarations

Decided on 2026-12-10. On STM32MP2 the boot firmware (TF-A/OP-TEE `-rcc.dtsi`) programs
the tree, and on i.MX 93 Linux does. A `[clock.<node>]` entry with settings on these
families **describes** what that party programs. It claims nothing, the same way an
oscillator's `rate` describes the fitted crystal. No firmware file is read.

The tree is a chain of node kinds, and each family strings them together:

| Kind         | Does                                       | STM32MP2                                                | i.MX 93                                                   |
| ------------ | ------------------------------------------ | ------------------------------------------------------- | --------------------------------------------------------- |
| `Oscillator` | a fitted or fixed rate                     | HSE, HSI, MSI, LSE, LSI                                 | `osc_24m`, 32 kHz                                         |
| `Pll`        | reference → VCO → output, typed parameters | PLL4–8 (`frefdiv`/`fbdiv`/`frac`/`postdiv1`/`postdiv2`) | ARM/SYS/AUDIO/VIDEO PLL (`mfi`/`mfn`/`mfd`/`rdiv`/`odiv`) |
| `Tap`        | a fixed or fractional PLL output           | none                                                    | PFD0–2, `DIV2`                                            |
| `Root`       | select one parent, then divide             | flexgen channel: XBAR, ÷prediv, ÷findiv                 | `CLOCK_ROOT`: 4-input mux, ÷1..256                        |
| `Divider`    | a fixed chain stage, possibly ×2           | LSMCU, APBx, `TIMGxPRE`                                 | none                                                      |
| `Mux`        | select only                                | ADC `KERSEL`, RTC, PHYs                                 | rare                                                      |
| `Gate`       | on or off; the claimed node                | `PERxCFGR`                                              | LPCG                                                      |

```toml
[clock.pll4]              # OP-TEE: st,pll cfg = <30 1 1 1>, src MUXSEL_HSE
source = "hse"
frefdiv = 1
fbdiv = 30
postdiv1 = 1
postdiv2 = 1

[clock.ck_flexgen_09]     # FLEXGEN_CFG(9, XBAR_SRC_HSI_KER, 0, 0): UART5's root
source = "hsi"
div = 1

[clock.ck_ker_adc3]       # MUX_CFG(MUX_ADC3, MUX_ADC3_FLEX47)
source = "ck_flexgen_47"

[clock.lpuart1]           # i.MX 93 root, as Linux sets it
source = "osc_24m"
div = 1
```

- **`source`** is the selection on every kind that has one, checked against the node's
  parents in `consortium-data`.
- **`div`** is a root's total division. An STM32MP2 root also takes `prediv` ∈ {1, 2, 4,
  1024} and `findiv` ∈ 1..=64, as written in `FLEXGEN_CFG`. Divisors are values, not
  register codes (`FLEXGEN_CFG(ch, src, 0, 2)` is `prediv = 1, findiv = 3`).
- **Rates are `Derived`** from the oscillator down a declared chain, so `expect`, the
  node limits and recomputation under another crystal work at build time.
- **`rate = <Hz>`** on a board node is the shorthand when the chain is unknown: a
  `Stated` rate, baked and checked only at runtime.
- **Only the path from each owned gate to the first known node is needed.** The first
  node with an unknown rate is named in a note ("UART5's rate is unknown at build time:
  declare `[clock.ck_flexgen_09]`, or add `expect`"). The rate is then read live, and
  the runtime check still runs.
- **`owner` on a declared node is `CFG0811`**: no core claims a board clock.
- **Drift** between the manifest and the board is caught by the runtime check. SUP-D
  devkit presets can ship each board's declarations.
- **i.MX 95/952 can skip them.** The System Manager's `boards/*/board.c` sets the boot
  rates, and Linux changes the clocks its logical machine holds `exclusive` on, from
  its device tree (`assigned-clock-rates` on `<&scmi_clk …>`, sent as
  `CLOCK_RATE_SET`). Every rate the M7 owns is read with `CLOCK_RATE_GET` at boot, so
  declarations only move `expect` checks to build time. They describe and claim
  nothing, as on the other families.

SUP-B's explicit STM32MP2 PLL parameters claimed the node for a core or
`Platform(ClockTree)`. From SUP-C1.3b they are declarations on STM32MP2 and i.MX 93.

### Oscillators

An external oscillator is the root of the tree, and its rate is a fact about the board,
not something a compiler can request. On an oscillator node, `rate` **declares** what
is fitted:

```toml
[clock.hse]
rate = 32_000_000
mode = "crystal"          # STM32MP2: "crystal" | "bypass" | "digital-bypass"

[clock.lse]               # the RTC crystal, if fitted
rate = 32_768
mode = "crystal"
```

- **No grant.** An oscillator feeds everything and belongs to no core. Its rate is
  tagged `Fixed`.
- **The chip limits it.** `consortium-data` carries each oscillator's allowed range and
  modes, and `FamilyRules` checks them.
  - **STM32MP2, every die:** HSE takes a 16–48 MHz crystal (the DK fits 40 MHz), so
    24 or 32 MHz is accepted and 12 MHz is an error. LSE takes only a 32.768 kHz
    crystal. Sources: DS14284 Rev 5 p. 23 (MP257), DS14634 Rev 3 p. 21 (MP235),
    DS14556 Rev 1 p. 19 (MP21).
  - **Internal oscillators** are chip nodes, `Fixed` from the chip data and never
    declared: a `rate` on one is an error. The chip data carries each one's nominal
    rate and its datasheet range, the same on every STM32MP2 die (DS14284 Rev 5
    pp. 142–143, DS14634 Rev 3 pp. 118–119, DS14556 Rev 1 pp. 112–113):

    | Oscillator | Setting                       | Min        | Typ    | Max        |
    | ---------- | ----------------------------- | ---------- | ------ | ---------- |
    | HSI        |                               | 63.68 MHz  | 64 MHz | 64.32 MHz  |
    | MSI        | `FREQSEL = 0`                 | 3.956 MHz  | 4 MHz  | 4.044 MHz  |
    | MSI        | `FREQSEL = 1`                 | 15.824 MHz | 16 MHz | 16.176 MHz |
    | LSI        | T<sub>J</sub> = 30 °C         | 30.5 kHz   | 32 kHz | 33.5 kHz   |
    | LSI        | T<sub>J</sub> = −40 to 125 °C | 28.8 kHz   | 32 kHz | 33.6 kHz   |

    The checks use the full-temperature LSI range. On MP25 and MP23, MSI's `FREQSEL`
    follows the board. To describe the setting, use `[clock.msi]` with `freqsel = 0`
    or `freqsel = 1`. The nominal rate and
    bounds come from the selected row. MP21's MSI runs at 16 MHz only (DS14556 p. 19); its electrical table also lists
    `FREQSEL = 0`, copied from the MP25 datasheet, and the chip data leaves that row
    out.

  - **i.MX 93/95/952, external:** the 24 MHz crystal is the reference for all
    frequency synthesis, and the datasheets give no range, only 24 MHz (IMX93IEC Rev. 7
    p. 20, IMX95IEC Rev. 8 p. 28, IMX952IEC Rev. 4 pp. 23–24). The boot ROM, the PLL
    settings and the System Manager assume it. Leaving the node out means 24 MHz, and
    any other rate is an error that says the family takes only 24 MHz. The RTC crystal
    is 32.768 kHz only, from the same pages.
  - **i.MX 95/952, internal:** the FRO is a trimmable 200–400 MHz oscillator that some
    modules can take as their source. Its trim is a setting the System Manager owns, so
    its rate is a `Board` rate, not `Fixed`. Its accuracy is a percentage of the
    trimmed rate, open loop, at VDD<sub>CORE</sub> > 0.7 V:

    | Chip     | Typ    | Max    | Condition                 | Source                 |
    | -------- | ------ | ------ | ------------------------- | ---------------------- |
    | i.MX 95  | ± 2.0% | ± 4.0% | F<sub>CLK</sub> = 400 MHz | IMX95IEC Rev. 8 p. 30  |
    | i.MX 952 | ± 2.0% | ± 6.0% | F<sub>CLK</sub> ≈ 256 MHz | IMX952IEC Rev. 4 p. 24 |

    The checks use the maximum. Each figure holds only at its stated frequency, and
    i.MX 95's datasheet warns that accuracy at lower frequencies may be worse, so the
    chip data keeps the condition with the range. The i.MX 952 table uses the nominal
    256 MHz trim point for its approximately 256 MHz characteristic. At any other trimmed rate the range
    is unknown: an `expect` below it is always the `imprecise_clock` lint. IMX93IEC
    lists no FRO, so i.MX 93 has none.

  - **Accuracy follows the chain.** A rate derived from an internal oscillator carries
    the oscillator's range, scaled by every divider and multiplier on the way. An
    `expect` on such a node is checked against the whole range: no overlap with the
    expected range is an error, and partial overlap is the `imprecise_clock` lint, a
    warning by default whose help suggests the `tolerance` that would cover it. An
    external crystal's accuracy is a board fact the manifest does not model, so rates
    derived from one (HSE, LSE, the i.MX 24 MHz and 32.768 kHz crystals) count as exact.

- **Where the rate comes from, in order:** the manifest's `[clock.<osc>]`; the base
  board tree, whose `fixed-clock` nodes already carry it (STM32MP2 `clk_hse` with
  `clock-frequency` and `st,digbypass`, i.MX `osc_24m`), imported by the `bsp` resolver
  as a `Board` rate; the chip's fixed value. A devkit therefore needs no `[clock.hse]`.
  A manifest rate that differs from the base tree's is a conflict with both labels,
  since one of the two describes another board.
- **PLLs above a changed oscillator are recomputed.** Declare the parameters
  programmed by board firmware. If the reference, phase detector or VCO rate leaves
  the chip's limits, `CFG0812` names the PLL. For example, a 32 MHz HSE and the
  following parameters give a 1200 MHz VCO.

  ```toml
  [clock.pll4]
  source = "hse"
  frefdiv = 2
  fbdiv = 75          # 32 MHz / 2 × 75 = 1200 MHz VCO
  postdiv1 = 1
  postdiv2 = 1
  ```

- **Emission.** On STM32MP2 the oscillator is one property on one node
  (`&clk_hse { clock-frequency = <32000000>; }`, plus the mode flag). Unlike the list
  properties, a single property can be overridden from an include, so `consortium.dtsi`
  carries it for Linux and the TF-A/OP-TEE snippet carries the same override. It is the
  one clock setting that needs no pasted entry.
- **Runtime.** `init()` cannot measure a crystal. It checks that the oscillator is on
  and ready (`HSERDY`) and that the PLL settings match the snapshot's, so a wrongly
  declared crystal shows up through the rate checks of every node below it.

### In the IR

Clocks are resources keyed by vendor node name, from the gate up to the oscillator:

```rust
ResourceKey::Clock(String)          // "ck_ker_i2c1", "ck_flexgen_12", "pll4", "hse"

pub struct ClockInfo {
    pub parent: Option<ResourceId>,
    pub gate: Option<ClockGate>,    // rcc / lpcg / scmi, from the chip dump
    pub setting: ClockSetting,      // mux selection, divider, PLL parameters
    pub rate: Rate,
    pub accuracy: ClockAccuracy,   // no bound, a range, or unbounded at this setting
    pub expect: Option<Expect>,     // range, runtime check on or off, origin
    pub check: bool,                // a request's own runtime check
}

pub enum Rate {
    Fixed(u32),     // an oscillator, declared or fixed by the chip
    Derived(u32),   // computed from a chain where every input is known
    Board(u32),     // taken from the base configuration
    Stated(u32),    // only the manifest says so
    Unknown,        // no data; only a live read can tell
}
```

A peripheral's driver claims its gate node. In SUP-B a request also claimed every
node it changed; from SUP-C requests are rejected, and board declarations claim
nothing. `TimeDriver` claims TIM2's or LPIT1's clock as `Owner::Platform(TimeDriver)`.
Expectations add no grant.

`freeze` computes rates from root to leaf in one pass. A node is `Derived` only when
its parent's rate and its own setting are both known. Otherwise it takes the weakest
tag on its path. The tag decides what follows:

| Rate                          | Snapshot                 | `frequency()`                       | Build-time checks         |
| ----------------------------- | ------------------------ | ----------------------------------- | ------------------------- |
| `Fixed` / `Derived` / `Board` | baked                    | constant                            | limits, `expect`, sharing |
| `Stated`                      | baked, marked unverified | constant                            | sharing only              |
| `Unknown`                     | absent                   | live registers, or `CLOCK_RATE_GET` | none                      |

A driver whose clock is `Unknown` on a core that cannot read that clock is an error.
`<NAME>_CLOCK_HZ` and the snapshot are generated from this field, not from the
manifest.

### Checks

**At build time:**

- a `Derived` or `Board` rate outside an `expect` range is an error, labelling the
  `expect` key and the rate's origin (the manifest node or the `Bsp` source);
- a rate above the family's limit for the node is an error (the limits table comes
  from `consortium-data`);
- a request no chain reaches is an error;
- shared roots with different requests are an error;
- an `expect` on a `Stated` or `Unknown` rate is left to runtime, with a note.

**At runtime, on by default.** Generated `init()` reads the live rate of every
requested node, every `expect` and every baked `Stated` rate, and compares. This
catches a board whose flexgen differs from the imported one, an SM configuration that
overrode a default, and a wrong snapshot. The MP25 TIM2 time base running about 3×
fast (Dec 5) would have been reported at the first boot. It reads:

- **STM32MP2:** RCC registers, which the M33 reads unfiltered;
- **i.MX 93:** CCM;
- **i.MX 95/952:** `CLOCK_RATE_GET` through the SCMI agent.

An `expect` on a clock the core cannot read is an error. A request on such a clock is
the `unchecked_clock` lint, a warning by default. A mismatch logs the node, the
expected range and the measured rate through defmt.

**Opting out:**

- **Per entry:** `check = false` in the manifest. The entry is still checked at build
  time and still baked.
- **Per build:** the generated `Config` gains `clock_check: ClockCheck`, with
  `Panic | Log | Off`. `Default` is `Panic` under `debug_assertions` and `Log`
  otherwise. `Off` skips the reads entirely.

### Order and emission

The IR gives each clock its chain. Each family's plan writes its own order out, parent
before child:

| Family      | What the order becomes                                                                                             |
| ----------- | ------------------------------------------------------------------------------------------------------------------ |
| STM32MP2    | none for rates: TF-A/OP-TEE program the tree; constructors claim the `PERxCFGR` gates; `init()` checks             |
| i.MX 93     | none for rates; after the hand-over, `init()` claims each LPCG gate through the CMSE services, then checks         |
| i.MX 95/952 | none for rates; constructors claim with SCMI `CLOCK_CONFIG_SET`; `init()` reads `CLOCK_RATE_GET` into the snapshot |

Gate reference counts for gates several peripherals share on one core stay at runtime
(SUP-C0.1). Across cores, the IR's ownership rules replace them.

### Stages

**SUP-B: implemented (SUP-B1.5, 2026-12-06).** Reviewed against the IR and `--emit clocks`
snapshots; `cargo test -p consortium-cfg` passes with snapshot updates disabled.

- schema: `rate`, `source`, `expect`, `tolerance` and `check` on peripherals, and
  `[clock.*]` with oscillator `rate`/`mode`, MSI `freqsel` and explicit PLL
  parameters, all in integer hertz;
- the `clock` resolver: `ResourceKey::Clock` keyed by vendor node name, `ClockInfo`
  with `Rate` and `accuracy`, requests stored on the shared root, expectations without
  grants, and gate claims for drivers and the time driver;
- oscillators: `Fixed` chip and manifest rates, per-die ranges and modes,
  internal-oscillator accuracy ranges, `Board` rates and conflicts from the base tree's
  `fixed-clock` nodes;
- explicit STM32MP2 PLL parameters give `Derived` rates and scaled accuracy ranges,
  and are checked (`CFG0804`). This was planned for SUP-C;
- conflict checks: owners per node, non-shared gates claimed twice, different requests
  under one root;
- `CFG0801`–`CFG0810`, the `unchecked_clock` and `imprecise_clock` lints,
  `<NAME>_CLOCK_HZ` for any peripheral with a stated rate, and
  `csti check --emit clocks`, as text or as a Graphviz graph with `--format dot`
  ([Clock trees](#clock-trees));
- chain data for STM32MP21, STM32MP23, STM32MP25 (CM33 and CM0+), i.MX 93,
  and i.MX 95/952, checked by `pac-test`. STM32MP23 uses STM32MP25's RCC table.
- i.MX 95/952 SCMI nodes use lowercase System Manager root names such as `lpi2c1`.
  The LPIT1 time driver claims the shared `busaon` root (SCMI ID 43).
- gate claims carry the [origin](#origins) of their use. Peripheral gates are
  `Implied { by: Peripheral(..) }` at the peripheral table, and the time driver's
  clock is `Generated { by: TimeDriver }` at `profile.time_driver`. Explicit
  peripheral rate requests retain a `Declared` origin at the rate field.
- each clock diagnostic has a case in `tests/diag/`. The `cfg0809` case checks that
  a board clock conflict labels both the manifest and the included BSP source.

**SUP-C, per family:**

- chain resolution through muxes and dividers, so each owned peripheral's clock
  resolves to a node the snapshot and `expect` can read, with `Derived` rates from
  [board clock declarations](#board-clock-declarations). Requested rates are rejected
  on every family (`CFG0811`);
- chain data for STM32MP2 kernel clocks that pass through a mux (FDCAN, the ADCs and
  others carry a gate but no `clock_root` on every die), so each has a parent to
  resolve through;
- recomputing declared PLLs under a changed oscillator, and reference and VCO limits;
- the oscillator override in `consortium.dtsi`;
- node limits;
- the plan and its emission (RIF snippet, grant table, SM snippet with `set`-level
  clock rights);
- the runtime check and `clock_check`;
- `frequency()` replacing `clock_hz`.

Clock diagnostics use the `CFG08xx` codes.

## Time driver

Decided on 2026-12-06. Every controller core gets an Embassy time driver; the manifest
chooses which timer backs it, and cannot turn it off.

### The manifest

```toml
[profile]
# omitted               the family default: TIM2 on STM32MP2, LPIT1 on i.MX 9
time_driver = "tim2"    # explicit family default (STM32MP2)
```

- **A string names the instance.** STM32MP2's driver supports `tim2`, `tim3`, `tim4`,
  `tim5`, `tim12` and `tim15`; i.MX 9 takes an LPIT. SUP-B accepts the family
  default.
- **Booleans are rejected.** `false` is an error that says every controller core gets
  a time driver, and that `"systick"` (SUP-D) is the choice that needs no peripheral.
  `true` is rejected as redundant: omit the key. The project is pre-release, so no
  shim keeps either.

**Why there is no opt-out.** With `false`, the timer was not brought up, while the
HAL's default `time-driver-gp-tim`/`time-driver-lpit` feature still installed the
global driver, so `embassy-time` compiled and every `Timer::after` waited forever. The
manifest, the HAL feature and the generated `Config::time_driver` knob were three
switches that could disagree. With the install in generated code (SUP-C), the
manifest is the only switch, the HAL features and the `Config::time_driver` knob go
away, and firmware that wants another time base picks it here.

### Checks

In `legalize`:

- the timer is one the family's driver supports;
- the core can reach it (its chip map lists the instance);
- it has a direct NVIC line, as generated doorbells require;
- it is not also a `[peripheral.*]` entry: the timer claim's existing conflict, with
  both labels;
- a 16-bit timer is accepted, but the driver wakes on every counter overflow, so it is
  the `narrow_time_driver` lint, a warning by default;
- STM32MP2 generated `init()` uses the reserved timer's kernel clock. `CFG0901`
  accepts TIM2 and keeps the remaining STM32MP2 candidates gated on hardware validation.
  i.MX 9 still accepts only LPIT1 while its HAL bring-up uses a fixed rate.

A core whose family driver supports none of its timers (the STM32MP25 CM0+, which
cannot reach TIM2) falls back to its SysTick, with a note.

### SysTick (SUP-D5)

Done (2026-12-20). `time_driver = "systick"` backs every controller core's driver with
its own SysTick:

- it is part of the core, so it needs no peripheral, no RIF or TRDC grant and no NVIC
  line (it is an exception), and claims nothing in the IR: `TimeDriver.timer` is
  `Option<ResourceId>`, `None` for SysTick;
- it gives a time driver to cores that have no supported timer, such as the STM32MP25
  CM0+, which falls back to it even without `"systick"` (SysTick is optional on
  Cortex-M0+; the CM0+'s is assumed present until a board run);
- its counter is 24 bits at the core clock, so an idle core wakes about every 42 ms at
  400 MHz and 21 ms at 800 MHz. `consortium_hal::time::ReloadTimeDriver` extends it in
  software and turns alarms into lap lengths; the chip HAL's `systick` module is the
  register model. The rate is read live by the HAL's `systick::core_frequency()`, not
  from the clock IR, as the STM32MP2 TIM2 path reads its kernel clock;
- nothing else in Consortium uses SysTick, so the claim cannot conflict;
- on i.MX 95/952 the M7 cannot read its own clock, so generated `init()` reads the
  System Manager's `M7` root (clock id 95, the chip dump's `core_clock` record) over
  SCMI into the rate snapshot, and `systick::core_frequency()` serves it from there
  (`SUP-D5.1`);
- **a SysTick core never sleeps** (`SUP-D5.2`, decided 2026-12-22). On the FRDM-i.MX93,
  SysTick stopped, or its exception was taken late, while the CM33 slept in `WFE`, even
  in GPC RUN with `SLEEPDEEP` clear. The DWT cycle counter kept running
  ([log](../../verification/log/dec-21-platform-runs.md#run-14-the-trace-shows-systick-time-losing-to-the-cycle-counter-in-sleep)).
  Rather than rule per family, every SysTick core is kept awake:
  - `csti` sets `CONSORTIUM_NEVER_SLEEP` (`consortium_data::config::NEVER_SLEEP_ENV`) on
    that firmware's `cargo build` and `cargo check`;
  - when it is set at compile time, `#[consortium_runtime_mcu::main]` spawns a task that
    wakes itself on every poll, so the thread executor's `WFE` never sleeps;
  - `CFG0901`'s `systick_never_sleeps` lint, a warning by default, says so per core and
    points to the family timer. SysTick is a fallback, and a core that should sleep
    takes the family timer.

### Stages

- **SUP-B: implemented (2026-12-06).** `time_driver` is omitted or a timer name,
  and both booleans are rejected with the messages above (`CFG0001`). The other checks
  are `CFG0901`: an unsupported timer, no direct NVIC vector, a timer other than the
  family default (`only TIM2 can back the time driver until SUP-C …`), the
  `narrow_time_driver` lint, and the note for a core with no supported timer. The time
  driver's timer and clock claims carry `Generated { by: TimeDriver }`. The
  `Config::time_driver` knob is still generated until SUP-C.
- **SUP-C:** STM32MP2 implements clock-backed initialization and generated driver
  registration in SUP-C1.4. Other instances open as each passes board validation.
  i.MX 9 moves registration and rate resolution in its family stages.
- **SUP-D5: implemented (2026-12-20).** `"systick"`, and the CM0+ fallback
  ([roadmap](../../roadmap/support.md#sup-d-cross-cutting-runtime-and-complete-generated-trees)).
- **SUP-D5.2: Done (2026-12-22).**

## Diagnostics

```rust
pub struct Diagnostic {
    pub code: Code,                 // "CFG0301"
    pub level: Level,               // Error | Warning | Note
    pub message: String,
    pub labels: Vec<Label>,         // origin + text; one primary
    pub notes: Vec<String>,
    pub help: Option<String>,
}
```

- Rendered with `codespan-reporting` (or `annotate-snippets`) from the `SourceMap`.
  `toml` already exposes spans through its spanned deserializer, so building the source
  map needs no new parser.
- **Codes are stable.** Each has a short explanation in the book, and the UI tests
  match on them. Today's `CfgError` variants map onto the first codes.
- **Lints.** Warnings that a project may reasonably silence get a lint name and a
  default level, set by an optional `[lints]` table (`suspend_unsupported = "allow"`,
  `unchecked_clock = "allow"`, `imprecise_clock = "allow"`,
  `narrow_time_driver = "allow"`, `systick_never_sleeps = "allow"`).
  Errors are never lints.
- `consortium-builder`'s `PipelineError::Cfg` carries the rendered diagnostics instead
  of one `CfgError`.

### Diagnostic codes

| Code      | Meaning                                                                                       |
| --------- | --------------------------------------------------------------------------------------------- |
| `CFG0001` | The TOML or manifest schema is invalid, or lowering rejected a manifest setting.              |
| `CFG0002` | The chip database, chip map, or signal map could not be loaded.                               |
| `CFG0003` | The vendor device-tree source could not be parsed.                                            |
| `CFG0004` | A bundled signal or core map is unavailable, so some resources could not be checked.          |
| `CFG0101` | The peripheral owner names a core the chip does not expose.                                   |
| `CFG0102` | The owning core cannot access the peripheral.                                                 |
| `CFG0103` | The chip signal map has no route for the named peripheral signal.                             |
| `CFG0104` | The selected pad cannot carry the signal.                                                     |
| `CFG0105` | The selected pad is absent from the chip package.                                             |
| `CFG0106` | Two signals claim the same pad.                                                               |
| `CFG0107` | The target cannot apply the requested pad configuration.                                      |
| `CFG0108` | A GPIO declaration violates its pin, owner, or consumer rules.                                |
| `CFG0109` | A peripheral property is invalid for the resolved block.                                      |
| `CFG0110` | A bus device has an invalid setting or conflicts with a device on the same bus.               |
| `CFG0111` | An enabled BSP pinctrl consumer already claims the pad.                                       |
| `CFG0112` | A GPIO, bus device, or channel name is invalid or duplicated in its scope.                    |
| `CFG0113` | Suspend support is unavailable for manifest-managed AP pins.                                  |
| `CFG0201` | The named doorbell is unavailable on the chip.                                                |
| `CFG0202` | An IPC party names a core the chip does not expose.                                           |
| `CFG0203` | The selected doorbell does not serve the named party.                                         |
| `CFG0204` | The selected line is outside the doorbell's channel range.                                    |
| `CFG0205` | Two IPC declarations claim the same doorbell line.                                            |
| `CFG0206` | The controller does not support the requested cache mode.                                     |
| `CFG0207` | The IPC window cannot hold the descriptor and slot pair for the requested MTU.                |
| `CFG0208` | An acknowledged channel is missing a party's acknowledgement line.                            |
| `CFG0209` | A party provides an acknowledgement line on a channel with acknowledgement disabled.          |
| `CFG0301` | The application processor is configured as a debug logger.                                    |
| `CFG0302` | A debug logger names a core the chip does not expose.                                         |
| `CFG0401` | A required memory region is missing.                                                          |
| `CFG0402` | A core using the shared window cannot access it.                                              |
| `CFG0403` | The shared window does not fit in the chip's memory map.                                      |
| `CFG0404` | Two shared windows overlap.                                                                   |
| `CFG0405` | The shared window has zero length.                                                            |
| `CFG0406` | The shared window violates MPU size or base alignment requirements.                           |
| `CFG0407` | The cached shared window violates cache-line alignment requirements.                          |
| `CFG0501` | A UIO device exceeds Linux's mapping limit.                                                   |
| `CFG0601` | The chip has no remoteproc loader contract for the named core.                                |
| `CFG0602` | A remoteproc database entry does not name a visible core.                                     |
| `CFG0603` | The remoteproc override has no corresponding firmware endpoint.                               |
| `CFG0604` | The remoteproc linker layout is invalid.                                                      |
| `CFG0605` | Retired with device-tree overlay mode in SUP-B1.3.                                            |
| `CFG0606` | A reserved remoteproc window overlaps a shared IPC or debug window.                           |
| `CFG0701` | Multiple claims require the same exclusive hardware resource.                                 |
| `CFG0706` | No STM32MP2 RIF unit can express a grant to the named core.                                   |
| `CFG0707` | Grants with different owners need the same RIF entry, memory page or System Manager resource. |
| `CFG0708` | No i.MX 95/952 System Manager resource carries a grant to the named logical machine.          |
| `CFG0801` | A clock declaration combines incompatible fields.                                             |
| `CFG0802` | A clock node or source is unavailable for the target.                                         |
| `CFG0803` | Clock claims, shared-root requests, or source relationships conflict.                         |
| `CFG0804` | Explicit PLL parameters or their owner are invalid for the target.                            |
| `CFG0805` | The owner cannot read a clock with a peripheral expectation.                                  |
| `CFG0806` | The owner cannot check a requested clock (`unchecked_clock`).                                 |
| `CFG0807` | A clock expectation disagrees with a known rate or needs a live rate.                         |
| `CFG0808` | An oscillator rate or mode is invalid for the target.                                         |
| `CFG0809` | An oscillator declaration and its BSP source disagree.                                        |
| `CFG0810` | The clock range extends beyond its expectation or has no verified bound (`imprecise_clock`).  |
| `CFG0901` | The time-driver timer is unavailable, unsupported, or narrow (`narrow_time_driver`).          |
| `CFG1001` | An executor interrupt is unavailable or already used.                                         |
| `CFG1101` | The netlist is unreadable or the SoC reference is ambiguous or missing.                       |
| `CFG1102` | The ordering part or package balls disagree with the manifest.                                |
| `CFG1103` | An assigned ball is unconnected.                                                              |
| `CFG1104` | A selected function differs from the manifest.                                                |
| `CFG1105` | Assigned balls share a net outside `allowed_ties`.                                            |
| `CFG1106` | A direct connection swaps bus signals (`bus_swap`).                                           |
| `CFG1107` | A symbol selects a function on an unassigned pad (`unused_function`).                         |

## Dumps

`csti check --emit` inspects a manifest without building the endpoints.

| `--emit`    | Output                                                  |
| ----------- | ------------------------------------------------------- |
| `clocks`    | Clock sources, rates, settings, grants and expectations |
| `resources` | Ownership, claims and their origins                     |
| `pinout`    | Package balls, pads and assigned functions              |

All three default to text. Use `--format json` for a [schema 1 report](../../changelog/support.md#inspection-report-schema-1)
or `--format html` for a standalone interactive page. Only clocks also support
`--format dot`. The JSON contract belongs to the views in `emit::view`. The
internal `SystemIr` has no public serialization format.

For invalid manifests, `inspect` and `inspect_for_linux` return the diagnostics and
the furthest graph available. `source::Origin::Manifest` stores the structured
path, `Parse` a byte range and `External` a file and line in a board source
or KiCad netlist. Build emitters still require successful compilation.

### Clock trees

`csti check --emit clocks` prints text by default. With `--format dot`, it emits a
Graphviz graph from the same frozen IR. Add `--linux` to include fixed clocks from
the board's device tree.

```sh
csti check --manifest examples/melt-pot/stm32mp25/Consortium.toml \
  --linux /path/to/linux --emit clocks --format dot > stm32mp25-clocks.dot
dot -Tsvg stm32mp25-clocks.dot -o stm32mp25-clocks.svg
```

Arrows run from parent clocks to their children. Each node shows its rate and rate
tag, with accuracy bounds where the IR records them. Rates use Hz, kHz, MHz or GHz
without rounding, and each range shares a unit, as in `63.68–64.32 MHz`.
Blue marks core-owned clocks, orange marks the time driver, green marks board clocks, and purple marks
other platform owners or a mix of ownership types. Dashed outlines identify
clocks imported from or owned by the board. Labels mark gates and expectations.
The diagrams show the clocks present in the manifest's IR. An isolated clock has
no parent recorded there.

**STM32MP257F-DK**

![Clock tree for melt-pot on STM32MP257F-DK](clock-trees/stm32mp25.svg)

**FRDM-i.MX93**

![Clock tree for melt-pot on FRDM-i.MX93](clock-trees/imx93.svg)

**FRDM-i.MX95**

![Clock tree for melt-pot on FRDM-i.MX95](clock-trees/imx95.svg)

### Rich peripherals

Each melt-pot board also has a `Consortium.rich.toml`, which splits the chip between
Linux and the controller core and declares the board's clocks, so most kernel clocks
carry a rate. The STM32MP257F-DK's come from OP-TEE's RCC tree for the DK, with the
flexgen channels it leaves alone at their reset value (HSI, divided by one); the i.MX
roots are their reset setting, 24 MHz from the oscillator. The i.MX 95/952 roots and
their mux sources come from imx-sm (`g_clockRootMux` in `fsl_clock.c`, read by
`annotate_chips.py`), so a System Manager root takes `source` and `div` as an i.MX 93
CCM root does. `csti check --emit
resources` shows the same manifests by owner.

**STM32MP257F-DK**

![Rich clock tree on STM32MP257F-DK](clock-trees/stm32mp25-rich.svg)

**FRDM-i.MX93**

![Rich clock tree on FRDM-i.MX93](clock-trees/imx93-rich.svg)

**FRDM-i.MX95**

![Rich clock tree on FRDM-i.MX95](clock-trees/imx95-rich.svg)

## Tests

- **Diagnostic UI tests.** `tests/diag/<case>/Consortium.toml` with an expected
  `stderr`, as rustc's `compiletest` does. One case per diagnostic code; they replace
  the rejection tests in `session.rs`.
- **IR snapshots** for every example and melt-pot manifest (`--emit ir`). SUP-C's
  backend tests start from these.
- **Backend snapshots** stay where they are (`tests/snap.rs`, `tests/conf.rs`).
- **The verifier** runs after each pass under `cfg(test)` and `debug_assertions`.

## Module layout

```text
consortium-cfg/src/
  lib.rs             compile(), phase re-exports
  source.rs          SourceMap, ManifestPath, Origin
  diag/              Diagnostic, DiagCtxt, ErrorGuaranteed, codes, lints, rendering
  target.rs          Target, Family
  ir/                SystemIr, ResourceKey/Info, Grant, Owner, Function, verifier
  resolve/           Parsed → Resolved: memory, ipc, dbg, peripheral, pin, gpio, device,
                     remoteproc, time, clock, bsp
  legalize/          FamilyRules: stm32mp2, imx93, imx95
  freeze.rs          conflict analysis → Frozen
  analysis/          uio_layout, memory_layout, core_setup, vector_table
  emit/
    rust/            ap, mcu, ipc, bell, peripheral, pins, gpio, time, dbg, region, memory_x
    linux/           base (cpp, parse, resolve), dtsi, uio, kconfig, modules
    bsp/             recipe, bbappend, systemd, readme
    platform/        stm32mp2 (rif, rcc), imx93 (grant table), imx95 (sm cfg) — SUP-C snippets
    format/          KconfigFragment, BbFile, SystemdUnit, LinkerScript, SmConfig:
                     models and printers
  artifact.rs        Artifact { path, body, origins }; the list the builder stages
  render.rs          unchanged
```

`consortium-data` keeps the manifest schema and the database schema.
`consortium-builder` keeps compilation, `objcopy`, `dtc`, staging and the BitBake
hand-off; it no longer renders any configuration text itself.
`Session`, `bridge` and `components` go away. Since the project is pre-release, no
compatibility layer is kept for them.

## SUP-D4: complete generated trees

Deferred on 2026-12-06 from SUP-B1.3, and written down here so the fragment work does not
close doors. Nothing in this section is built before SUP-D. Every item replaces a
piece with the complete file it belongs in, using the same inputs, so the schema and the
IR do not change for it. (The SUP-D SysTick time driver is a runtime item, described
under [Time driver](#systick-sup-d5).)

- **One resolved Linux tree.** The board tree is resolved, Consortium's edits are
  applied to it in place, and one `/ { }` is printed: no `&label { }` blocks, no second
  root, no `/delete-*/` (properties are simply left out). This replaces the wrapper.
  The printer keeps references as `&label` and prints cells in hex.
- **Placement by address.** A new node goes under the deepest node whose `ranges` map
  its window, with `reg` in that parent's `#address-cells`/`#size-cells` and address
  space. `/reserved-memory` stays where it is.
- **A `[board]` section and devkit presets.** A custom board names its own file
  (`[board] dts`, a path beside `Consortium.toml`, plus include directories); a devkit
  is a `consortium-data` preset naming the vendor kernel's board file, the remoteproc
  target and the board's secure-world defaults. Exactly one of the two is given, which
  replaces `[dts] base`. With fragments, a custom board needs none of this: the user
  includes `consortium.dtsi` in their own build.
- **Complete boot-firmware files, as base plus edits.** The board's own file (or the
  preset's) is the base, Consortium rewrites the entries the manifest owns, and prints
  the whole file. This replaces the snippets:
  - STM32MP2: OP-TEE's `-rif.dtsi` (RIFSC, GPIO pins, IPCC channels, RISAF/RISAB
    regions), its `-resmem.dtsi` (the regions RISAF entries hang off) and its
    `-rcc.dtsi` (flexgen channels for owned peripherals, PLLs left as they are);
  - i.MX 95: the System Manager configuration (grants and clock defaults).
- **Conflicts against the base become errors.** An entry the base locks (`RIF_LOCK`),
  keeps secure (`RIF_SEC`: `I2C7` for the STPMIC2, `IWDG1`), or gives to another core,
  and that the manifest assigns differently, is reported with the owner it already has.
  This adds the A-core's secure world as an owner the IR can name.
- **Snapshots against vendor kernels.** OpenSTLinux and NXP `linux-imx`, the kernels
  the boards run. Mainline lacks STM32MP25's IPCC and `m33` nodes and FRDM-i.MX95's CM7
  node, and places i.MX 93's `mu1` elsewhere.

## Migration

All six items are `SUP-B1`. SUP-B1.1 and SUP-B1.2 are pure refactors: their evidence is that every
snapshot, and the generated `consortium.gen.rs` and DTS of every melt-pot manifest,
stays byte for byte the same. SUP-B1.3 changes output on purpose and is reviewed as a diff.

| Item     | Contents                                                                                                                                                                                                                                                                                              | Evidence                                                                                                                                                                                                    |
| -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| SUP-B1.0 | `diag`, `source`, `DiagCtxt`; `Session`'s checks report `Diagnostic`s; diagnostic UI tests                                                                                                                                                                                                            | UI tests; existing tests pass                                                                                                                                                                               |
| SUP-B1.1 | `Target`, `ir`, the resolvers and `freeze` for today's schema; `LoweredIr` built from `Frozen`                                                                                                                                                                                                        | snapshots and generated output unchanged                                                                                                                                                                    |
| SUP-B1.2 | `analysis` and `emit` replace `bridge`/`components`; `LoweredIr` and `Session` deleted                                                                                                                                                                                                                | snapshots and generated output unchanged                                                                                                                                                                    |
| SUP-B1.3 | Emission: `format/` models; overlay mode removed; cpp preprocessing, line markers and the read-only resolver in `consortium_cfg::dts`; `consortium.dtsi` and its wrapper; the `=m` UIO binding; BitBake, `.bbappend`, systemd and `README.md` rendering moved out of the builder; the `UNPACKDIR` fix | reviewed snapshot diffs; fragment snapshots; a `dtc` build of each melt-pot wrapper against the vendor kernel; one board boot per family with the new UIO binding; `mboxes` gone from the booted MP257 tree |
| SUP-B1.4 | SUP-B's schema straight into the IR: pad config, `[gpio]`, devices, properties, `function`, `[lints]`, the `bsp` resolver; `legalize`                                                                                                                                                                 | one UI test per new rule; IR snapshots                                                                                                                                                                      |
| SUP-B1.5 | Clock schema and IR ([Clocks](#clocks)): `rate`/`source`/`expect`/`tolerance`/`check`, `[clock.*]`, the `clock` resolver, `Rate`, conflict checks, chain data in `annotate_chips.py`                                                                                                                  | one UI test per new rule; IR and `--emit clocks` snapshots; `pac-test` against Linux                                                                                                                        |

SUP-B1.4 and SUP-B1.5 are the schema work; SUP-B1.0–B1.3 added an estimated two to two
and a half weeks to `SUP-B`.

## Open points

Settled since the first draft: one `dist/README.md`; the `=m` UIO binding
through `kernel-module-split`'s variables; typed `do_install` steps only, with a user
`.bbappend` as the escape hatch; on 2026-12-06, pieces rather than reprinted trees in
SUP-B and C, with complete generation in [SUP-D](#sup-d4-complete-generated-trees);
on 2026-12-06, the [clock model](#clocks): hertz requests resolved by selection, explicit
PLL parameters, `expect` without grants, and runtime checks on by default with
per-entry and per-build opt-outs. Every manifest rate and tolerance is an integer in Hz: unit
strings (`"64MHz"`) would need a parser of their own for little gain, since TOML's
`64_000_000` already reads clearly.
