# Configuration Pipeline (Design Note)

**Date:** 2026-12-05
**Status:** M0–M2 implemented (2026-12-05). M3 and M4 remain planned. Decided on 2026-12-05: a single IR (resources and functions, owners
only on grants); four phase types, `Parsed`, `Resolved`, `Legalized` and `Frozen`;
spans as manifest paths plus a `SourceMap`; stable diagnostic codes from the start; one
crate; unit plans as a backend step after `freeze`; `Bsp` imports only the base DTS in
stage B; overlay mode removed, the Linux tree emitted as one flattened, edited `.dts`;
structured data for every emitted configuration file; a single `dist/README.md`; the
`=m` UIO binding; typed BitBake install steps only. One question is left to the M3
attempt: whether DTS changes stay as appended overrides.
**Scope:** all of it, refactor included, is stage B (step 7 of the implementation
order). Stage C adds only the per-family plans and their artifacts.
**Replaces:** the `Session` → `bridge` → `components` structure of `consortium-cfg`.
**Builds on:** the [access-control IR](../hal/pin-assignment.md#access-control-ir), the
[implementation order](../hal/implementation-order.md) (stage B, step 7) and the
[i.MX 93 secure stage](../pmi/secure-stage.md), whose op table is one of the backends.

## Why change it

`consortium-cfg` grew one feature at a time, and it shows:

- **Checks are in two places.** `Session::validate` checks doorbells, memory, pins and
  peripheral reachability, and `bridge.rs` repeats part of that while lowering (a party
  without an endpoint, a steered doorbell). Ownership is in neither: there is no single
  place that knows every claim on a pad, a channel or a window.
- **Owners are copied.** `PeripheralInstance.owner`, the doorbell parties and the debug
  core each carry the core that owns them, so stage B's new claims (pads, GPIO pins,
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

Stage B adds the largest schema change so far and stage C adds three new backends. The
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
  ├─ emit::linux    flattened board .dts, Kconfig fragment
  ├─ emit::bsp      BitBake recipe, kernel .bbappend, systemd unit, README.md
  └─ emit::platform plan → artifact, per family (stage C)
       ├─ stm32mp2  RIF plan  → OP-TEE/TF-A dtsi
       ├─ imx93     TRDC plan → secure-stage op table + memory.x shift
       └─ imx95     SM plan   → imx-sm configs/*.cfg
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

- **`Parsed`** holds the `Manifest` (the existing `consortium-cfg-common` config types,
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

- **Error resources** (from M4). A name that fails to resolve becomes a resource whose
  `info` is `ResourceInfo::Error`. Conflict analysis and later checks skip it, as
  rustc's error type is skipped by type checking. In M1 the checks still run before
  `resolve` and stop the pipeline on any error, so a resolver never sees an unresolved
  name; the error resource arrives with M4, when checks move into the resolvers.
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
    pub base: Option<BaseTree>,             // the flattened board tree; None without --linux
}
```

`base` is the board tree, flattened and resolved as described in
[The Linux device tree](#the-linux-device-tree). `csti check` without `--linux` has
none, so it imports no `Bsp` claims and says so in a note.

Per-family unit data (RIFSC indexes, the TRDC block map, SM resource names) is not part
of `Target` in stage B. Each stage C plan brings what it needs from `consortium-data`.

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
    // stage C: Clock(..), Reset(..), Power(..)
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
    ScmiAgent  { core: VisibleCore, mu: ResourceId, window: ResourceId },   // P6.1
    SecureStage { core: VisibleCore, blocks: Vec<ResourceId> },             // P6.3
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

| Resolver     | Reads                                 | Produces                                                           |
| ------------ | ------------------------------------- | ------------------------------------------------------------------ |
| `memory`     | regions, `[dbg.*]`                    | `Memory` resources, checked against the memory database            |
| `ipc`        | `[[ipc.channel]]`                     | `DoorbellChannel`/`DoorbellWindow` + `Memory` claims, `IpcChannel` |
| `dbg`        | `[dbg.*]`                             | `DebugRing`                                                        |
| `peripheral` | `[peripheral.*]`                      | `Peripheral`/`DmaChannel` claims, `Driver` with its `HwConfig`     |
| `pin`        | `pin.<signal>` (both forms)           | `Pad` claims with the mux row and pad config                       |
| `gpio`       | `[gpio]`, chip selects, GPIO doorbell | `GpioPin` (+ `ExtiLine`) claims, `Gpio`                            |
| `device`     | `device.<name>`                       | `BusDevice` entries, chip-select `GpioPin` claims                  |
| `remoteproc` | `[remoteproc.*]`                      | `Remoteproc`, its regions                                          |
| `time`       | `[profile] time_driver`               | `TimeDriver`, the reserved timer claim                             |
| `bsp`        | `Target::base`                        | `Owner::Bsp` claims                                                |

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
- **`emit::linux`** writes the board's flattened `.dts` and the Kconfig fragment
  ([Emission](#emission)): today's `dts_render`, `uio`,
  `memory_to_uio` and the builder's `render_kernel_kconfig`/`render_boot`.
- **`emit::bsp`** writes the BitBake recipe, the kernel `.bbappend` and the systemd
  unit, today in `consortium-builder`. They are generated from the manifest's build
  settings plus the list of artifacts the other backends produced, so they move next to
  them; the builder keeps compiling and staging.
- **`emit::platform`** (stage C) runs in two steps per family. A **plan** maps logical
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
| `dts/linux/<board>-consortium.dts` | `dist/`                    | DTS                        | `consortium_dts::File`                                                       |
| `kernel/consortium.cfg`            | `dist/`                    | Kconfig fragment           | `KconfigFragment`                                                            |
| `kernel/<recipe>_%.bbappend`       | `dist/`                    | BitBake                    | `BbFile`                                                                     |
| `systemd/consortium-app.service`   | `dist/`                    | systemd unit               | `SystemdUnit` (today's `SystemdUnitConfig`)                                  |
| `<recipe>.bb`                      | `dist/`                    | BitBake                    | `BbFile`                                                                     |
| `README.md`                        | `dist/`                    | Markdown                   | string template: prose, not configuration; the one README for the whole tree |
| `--emit` dumps                     | stdout                     | text or JSON               | `serde`                                                                      |
| RIF fragment (stage C)             | `dist/platform/`           | DTS (TF-A/OP-TEE)          | `consortium_dts::File`                                                       |
| i.MX 93 op table (stage C)         | inside `consortium.gen.rs` | Rust                       | `TokenStream`                                                                |
| SM configuration (stage C)         | `dist/platform/`           | `imx-sm` `.cfg`            | `SmConfig`                                                                   |

Going away: the `.dtso` overlay, `dts/linux`'s copied include closure, and the boot
fragments (`boot/extlinux-uio.cfg`, `boot/boot.cmd` and their per-family READMEs); see
[UIO binding](#uio-binding-without-the-bootloader). `dist/README.md` replaces every
per-directory README: what each staged file is, and where it goes in a BSP.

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
| `SmConfig`        | logical machines and their resources, pins, clocks and memory (stage C)                                                                          |

### The Linux device tree

Overlay mode is removed: `[dts] mode`, `[dts] configfs`, `render_overlay`, and
`CONFIG_OF_OVERLAY`/`CONFIG_OF_CONFIGFS` in the Kconfig fragment. Overlays could not
delete properties, which remoteproc needs, and P6.5's exclusion work would have
widened the gap.

The board tree is handled in three steps:

1. **Flatten with the C preprocessor, as the kernel does.** `csti` runs
   `$CC -E -nostdinc -I <linux>/scripts/dtc/include-prefixes -undef -D__DTS__
-x assembler-with-cpp` on the board `.dts` (the flags of the kernel's
   `scripts/Makefile.dtbs`). That resolves `#include`, the `dt-bindings` macros and the
   pad macros, so `consortium-dts` needs no bundler and the `DT_BINDING_DEFINES` list in
   the builder goes away. Line markers (`# <line> "<file>"`) are kept, so a `Bsp`
   origin can name the vendor file and line it came from. `CONSORTIUM_DTS_CPP`
   overrides the preprocessor.
2. **Parse and resolve once, during `resolve`.** `consortium-dts` parses the
   flattened file, and a read-only resolver builds its effective tree: labels to nodes,
   `&label { … }` blocks and `/delete-*/` applied, phandles followed. The `bsp`
   resolver reads it (which pads the enabled nodes' `pinctrl-*` groups use, which
   peripherals and memory they claim), and `Frozen` keeps it for the Linux backend.
3. **Edit and print.** The Linux backend changes the parsed `File`: new nodes (UIO,
   `reserved-memory`, later pinctrl groups, `gpio-keys`, bus children), disabled nodes
   and removed mailbox properties. Then it prints one self-contained `.dts`. `dtc`
   builds it with no include paths.

**How step 3 changes existing nodes is decided by an attempt in M3.** In July, a label
override with `/delete-property/` failed to remove the `mboxes` properties from the
STM32MP257 `m33` node; the cause was not investigated. M3 tries the override again on
the flattened tree, where it is the last thing `dtc` reads:

- if `mboxes` and `mbox-names` are gone from the booted tree
  (`/sys/firmware/devicetree/base`), changes stay as appended label overrides, so the
  delta is visible at the end of the file;
- if not, the backend edits nodes in place: the resolver becomes writable, removes
  the properties from the node that defines them, and the printed tree has no
  override for them.

Either way the result is checked on the booted DK, not only in the `.dts`.

What `consortium-dts` gains: line-marker support in the lexer, the resolver (read-only,
or writable if the attempt calls for it). Both are language tooling, which is the
crate's job; deciding what to change in the tree stays in `consortium-cfg`.

### UIO binding without the bootloader

The UIO device-tree nodes were already structured (`consortium_dts::Node`). The part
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
  default level, set by an optional `[lints]` table (`suspend_unsupported = "allow"`).
  Errors are never lints.
- `consortium-builder`'s `PipelineError::Cfg` carries the rendered diagnostics instead
  of one `CfgError`.

### Diagnostic codes

| Code      | Meaning                                                                              |
| --------- | ------------------------------------------------------------------------------------ |
| `CFG0001` | The TOML or manifest schema is invalid, or lowering rejected a manifest setting.     |
| `CFG0002` | The chip database, chip map, or signal map could not be loaded.                      |
| `CFG0003` | The vendor device-tree source could not be parsed.                                   |
| `CFG0004` | A bundled signal or core map is unavailable, so some resources could not be checked. |
| `CFG0101` | The peripheral owner names a core the chip does not expose.                          |
| `CFG0102` | The owning core cannot access the peripheral.                                        |
| `CFG0103` | The chip signal map has no route for the named peripheral signal.                    |
| `CFG0104` | The selected pad cannot carry the signal.                                            |
| `CFG0105` | The selected pad is absent from the chip package.                                    |
| `CFG0106` | Two signals claim the same pad.                                                      |
| `CFG0201` | The named doorbell is unavailable on the chip.                                       |
| `CFG0202` | An IPC party names a core the chip does not expose.                                  |
| `CFG0203` | The selected doorbell does not serve the named party.                                |
| `CFG0204` | The selected line is outside the doorbell's channel range.                           |
| `CFG0205` | Two IPC declarations claim the same doorbell line.                                   |
| `CFG0206` | The controller does not support the requested cache mode.                            |
| `CFG0207` | The IPC window cannot hold the descriptor and slot pair for the requested MTU.       |
| `CFG0208` | An acknowledged channel is missing a party's acknowledgement line.                   |
| `CFG0209` | A party provides an acknowledgement line on a channel with acknowledgement disabled. |
| `CFG0301` | The application processor is configured as a debug logger.                           |
| `CFG0302` | A debug logger names a core the chip does not expose.                                |
| `CFG0401` | A required memory region is missing.                                                 |
| `CFG0402` | A core using the shared window cannot access it.                                     |
| `CFG0403` | The shared window does not fit in the chip's memory map.                             |
| `CFG0404` | Two shared windows overlap.                                                          |
| `CFG0405` | The shared window has zero length.                                                   |
| `CFG0406` | The shared window violates MPU size or base alignment requirements.                  |
| `CFG0407` | The cached shared window violates cache-line alignment requirements.                 |
| `CFG0501` | A UIO device exceeds Linux's mapping limit.                                          |
| `CFG0601` | The chip has no remoteproc loader contract for the named core.                       |
| `CFG0602` | A remoteproc database entry does not name a visible core.                            |
| `CFG0603` | The remoteproc override has no corresponding firmware endpoint.                      |
| `CFG0604` | The remoteproc linker layout is invalid.                                             |
| `CFG0605` | Remoteproc deployment requires merge mode for the device tree.                       |
| `CFG0606` | A reserved remoteproc window overlaps a shared IPC or debug window.                  |
| `CFG0701` | Multiple claims require the same exclusive hardware resource.                        |

## Dumps

`csti check --emit <stage>` prints any stage, for debugging and for review:

| `--emit`             | Prints                                                      |
| -------------------- | ----------------------------------------------------------- |
| `parsed`             | the manifest after desugaring                               |
| `ir`                 | `Frozen`: resources with grants and origins, then functions |
| `analysis`           | `UioLayout`, `MemoryLayout`, `CoreSetup`, `VectorTable`     |
| `plan`               | the family's unit plan (stage C)                            |
| `rust:<core>`, `dts` | the generated file, without writing it                      |

The IR is `serde::Serialize`, so `--emit ir --format json` is the input a check against
an existing board configuration reads.

## Tests

- **Diagnostic UI tests.** `tests/diag/<case>/Consortium.toml` with an expected
  `stderr`, as rustc's `compiletest` does. One case per diagnostic code; they replace
  the rejection tests in `session.rs`.
- **IR snapshots** for every example and melt-pot manifest (`--emit ir`). Stage C's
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
                     remoteproc, time, bsp
  legalize/          FamilyRules: stm32mp2, imx93, imx95
  freeze.rs          conflict analysis → Frozen
  analysis/          uio_layout, memory_layout, core_setup, vector_table
  emit/
    rust/            ap, mcu, ipc, bell, peripheral, pins, gpio, time, dbg, region, memory_x
    linux/           base (cpp flatten, parse, resolve), dts, uio, kconfig, modules
    bsp/             recipe, bbappend, systemd, readme
    platform/        stm32mp2 (rif), imx93 (stage ops), imx95 (sm cfg)   — stage C
    format/          KconfigFragment, BbFile, SystemdUnit, LinkerScript, SmConfig:
                     models and printers
  artifact.rs        Artifact { path, body, origins }; the list the builder stages
  render.rs          unchanged
```

`consortium-cfg-common` keeps the manifest schema and the database schema.
`consortium-builder` keeps compilation, `objcopy`, `dtc`, staging and the BitBake
hand-off; it no longer renders any configuration text itself.
`Session`, `bridge` and `components` go away. Since the project is pre-release, no
compatibility layer is kept for them.

## Migration

All five steps are stage B. M1 and M2 are pure refactors: their evidence is that every
snapshot, and the generated `consortium.gen.rs` and DTS of every melt-pot manifest,
stays byte for byte the same. M3 changes output on purpose and is reviewed as a diff.

| Step | Contents                                                                                                                                                                                                                                         | Evidence                                                                                                                                               |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| M0   | `diag`, `source`, `DiagCtxt`; `Session`'s checks report `Diagnostic`s; diagnostic UI tests                                                                                                                                                       | UI tests; existing tests pass                                                                                                                          |
| M1   | `Target`, `ir`, the resolvers and `freeze` for today's schema; `LoweredIr` built from `Frozen`                                                                                                                                                   | snapshots and generated output unchanged                                                                                                               |
| M2   | `analysis` and `emit` replace `bridge`/`components`; `LoweredIr` and `Session` deleted                                                                                                                                                           | snapshots and generated output unchanged                                                                                                               |
| M3   | Emission: `format/` models; overlay mode removed; cpp flattening, line markers and the resolver in `consortium-dts`; the `=m` UIO binding; BitBake, `.bbappend`, systemd and `README.md` rendering moved out of the builder; the `UNPACKDIR` fix | reviewed snapshot diffs; a `dtc` build of each flattened melt-pot tree; one board boot per family with the new UIO binding; the MP257 `mboxes` attempt |
| M4   | Stage B's schema straight into the IR: pad config, `[gpio]`, devices, properties, `function`, `[lints]`, the `bsp` resolver; `legalize`                                                                                                          | one UI test per new rule; IR snapshots                                                                                                                 |

M4 is the schema work step 7 of the implementation order already described. M0–M3 add
an estimated two to two and a half weeks to stage B.

## Open points

None. Settled since the first draft: one `dist/README.md`; the `=m` UIO binding
through `kernel-module-split`'s variables; append versus in-place edits decided by the
M3 attempt on the MP257 `m33` node; typed `do_install` steps only, with a user
`.bbappend` as the escape hatch.
