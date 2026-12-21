# SUP-F Configurator: Implementation Plan

_Written 2026-12-19, before implementation, against `518f423e`. Item SUP-F of the
[roadmap](../../roadmap/support.md#sup-f-configurator). Builds on the
[configuration pipeline](pipeline.md) and shares its package data with
[SUP-G](sup-g-kicad.md)._

The configurator shows what a manifest means: its clock tree, its pins on the package, and
which core owns what. Later it also edits the manifest. It is a view over the
configuration pipeline, so it holds no model of its own: the manifest text is the only
state, and every picture is recomputed from it.

When SUP-F is done:

- `csti check --emit clocks|resources|pinout` prints JSON or a self-contained HTML page
  as well as text;
- the pinout draws the real package, with each ball's pad, possible functions, assigned
  function and owner;
- an ownership grid shows resources against cores, with CFG diagnostics in the cells that
  caused them, even when the manifest does not compile;
- a static web page opens a `Consortium.toml`, edits owners and pins, and saves it with
  comments and layout intact. The file never leaves the browser.

## Where things stand

Checked against `518f423e`:

- **Text views exist.** `emit::clocks` renders text and Graphviz DOT, and
  `emit::resources` renders text. Both walk `SystemIr` directly. Nothing emits JSON, and
  `SystemIr` does not implement `Serialize`, although the
  [pipeline note](pipeline.md#dumps) says it does.
- **The clock tree is a forest.** `ClockInfo::parent` is one optional resource. The
  largest tree today, the STM32MP25 rich manifest, has 41 nodes and 36 edges.
- **Errors discard the IR.** A phase that reports an error returns `Err`, and the
  `SystemIr` goes with it. `freeze::freeze` does return its graph after reporting a
  conflict, but `pipeline::collect` drops it. A grid that shows errors needs that graph.
- **The IR holds only what is claimed.** Unclaimed peripherals and pads are in the chip
  maps and signal maps, not in the IR.
- **Package data stops at pad names.** `parse_signals_stm32.py` reads each part's XML but
  keeps no ball positions and skips balls that are not GPIO pads. NXP families have an
  empty `packages` list, so `package_of` returns nothing and `CFG0105` never fires there.
- **No edit support.** `toml_edit` is built with `parse` only. `SourceMap` already maps
  manifest paths to byte spans.

### Measured: ball maps

All 148 STM32MP2 part files were read. Every part in a given family and package has the
same ball map, so one map per family and package is enough: 11 maps, 3,876 balls.

`Position` is a ball **name**, not a coordinate. Row and column give the place on a plain
grid, but two packages have a second, offset grid whose balls are named `1A1`, `1F10` and
so on: 72 of VFBGA424's balls and 32 of VFBGA273's. Coordinates therefore need a small
geometry record for each package.

### Measured: WASM

`consortium-cfg` fails to build for `wasm32-unknown-unknown` for one reason: it takes
`consortium-ipc-transport-memory` with default features, whose `std` feature pulls in
`uio` and then `fs2`. With `default-features = false` on that dependency, an otherwise
unchanged copy builds. A probe module that compiles a manifest and renders both text
views gave:

| Measure                                    | Result                      |
| ------------------------------------------ | --------------------------- |
| Module size, with all six chip families    | 4.2 MB (470 KB with Brotli) |
| Imports from JavaScript                    | none                        |
| First compile (STM32MP25 rich manifest)    | 29.5 ms                     |
| Later compiles, median of 30, three boards | 1.7–2.6 ms                  |

Measured with `opt-level = "s"` and fat LTO, in Node on the development Mac. It does not
include the ball maps, JSON views or edit support this plan adds.

## Decisions

Proposed here; the first two change the roadmap's wording.

1. **Chip databases are not loaded per chip.** The roadmap has the page fetch them one
   chip at a time. At 470 KB for everything, that adds a loader and a version-mismatch
   failure to save little. All families stay embedded, as in `csti`.
2. **The geometry file belongs to SUP-F1, not SUP-G2.** The pinout needs it first. SUP-G2
   reads it, and adds the physical fields a footprint needs to the same record.
3. **JSON comes from view types, not from `Serialize` on the IR.** A view is a small
   struct built from `&SystemIr`. The text, DOT and JSON renderers share it. The IR can
   then change without breaking consumers.
4. **Editing is Rust code.** The page sends an edit and receives new manifest text. The
   edit rules are then tested with `cargo test`, and `csti` can reuse them.
5. **An edit may produce an invalid manifest.** The result is recompiled and its
   diagnostics are shown. The configurator never changes a second entry to repair the
   first.
6. **The chip database project stays separate.** Its
   [PRD](../chip-database/prd.md) covers browsing chips. SUP-F shows one manifest.

## SUP-F0: clock tree as JSON and a chart

Horizon 1: it adds no crate and no frontend package.

### SUP-F0.1 Clock view and JSON

_Files:_ `consortium-cfg/src/emit/view/{mod,clocks}.rs`, `emit/clocks.rs`,
`consortium-cli/src/check.rs`.

- `ClockView::new(&SystemIr)` collects each node's name, parent, rate and rate tag,
  accuracy, gate, setting, grants, requests, expectations and board origin.
- The text and DOT renderers move onto it. Their output must not change.
- `--format json` prints it in an envelope with `schema: 1`, the chip and the view name.
  `schema` goes up when a field is removed or changes meaning.
- Manifest paths are arrays (`["clock", "pll7", "fbdiv"]`). The dotted form loses keys
  that contain a dot, and SUP-F2 needs the exact path.
- Board origins are relative to the `--linux` directory, so output holds no build-host
  path.

_Evidence:_ the text and DOT snapshots are byte-identical. New JSON snapshots cover the
three rich manifests, and a test checks that every `parent` names a node in the output.

### SUP-F0.2 Read-only chart

_Files:_ `consortium-cfg/assets/clock-tree.js`, `emit/html.rs`.

- `--format html` prints one page with the JSON, the script and the styles inline. It
  opens from disk and makes no network request.
- The script is one plain ES module with no build step, embedded with `include_str!`.
  SUP-F2 imports the same file.
- Since each clock has one parent, layout is a column per depth with children stacked
  beside their parent. It needs no layout library.
- It offers search, the path from a node to its root, and a details panel with the
  manifest path of each grant. Colours match the DOT output, and each owner is also
  written as text.
- Embedded JSON escapes `<`, so a string in a manifest cannot close the script element.

_Evidence:_ a test for the escaping, a snapshot of the page without its script, and a look
at the three rich manifests in a browser. DOT stays, because the book's SVGs use it.

## SUP-F1: pinout and ownership grid

### Package data as it landed (2026-12-21)

The ball maps and coordinates arrived before the parsers this plan describes, and in a
different shape. `consortium-data/database/packages/` holds, for every ST and NXP
package (not only the two boards in use):

- `coordinates/<package>.json`: 13 packages. Each lists its parts and gives every
  populated ball's centre as `xy_um`, in micrometres from the package centre, X right,
  Y up, A1 upper left. Depopulated balls are absent.
- `ball-maps/<part>.json`: 20 parts (`STM32MP25xxAK`, `MIMX93xxxVT`, …). Each maps every
  ball to the vendor's pad or net name.

Body, ball and land dimensions go in a third directory, `mechanical/<package>.yaml`,
filled in by hand from the datasheets ([how](../chip-database/package-dimensions.md)).

The schema is `consortium_data::package` (`PackageGeometry`, `BallMap`,
`PackageMechanical`), and
`consortium-data/tests/packages.rs` checks each file against it. The test also checks
that:

- each ball map has exactly its package's balls;
- each part is listed by its package;
- the ball count matches the package name;
- A1 is upper left;
- every ball lies inside the nominal body.

Differences from the plan:

- **Coordinates are explicit, not grids.** The ST and i.MX 93 files were calculated from
  the pitch and a centred grid. The source records the pitch, the grid sizes per name
  prefix (VFBGA424's and VFBGA273's `1…` inner grids) and, for i.MX 93, the datasheet
  page. The i.MX 95/952 files are read from NXP's ball-map workbooks, named with sheet
  and SHA-256 (the workbooks are not redistributed).
- **Coordinates are fractional.** FCBGA716-19x19 is a staggered array, with columns
  350 µm apart and rows 606.218 µm apart (a 700 µm pitch at 60°). A position computed
  from a ball's name alone could not describe it.
- **A ball carries a name, not a `kind` or `pad`.** A name that the family's signal
  database lists is a general pad. Everything else is special (supplies, DDR, PHYs,
  boot pins). That join replaces the planned `kind` field. It holds on every family:
  for example, the i.MX 95 15×15 map lacks exactly `GPIO_IO35`–`37`.
- **No generator in `scripts/pac` yet.** The files were produced outside the
  repository, so `just pac-verify` does not cover them. The ST calculation can move into
  `parse_signals_stm32.py` beside the CubeMX read it depends on.
- **MIMX937** maps (i.MX 952's two packages and balls) are present, though no workspace
  feature names that family.

What is still missing, in order of who needs it:

| Field                                                           | Needed by                      | State                                         |
| --------------------------------------------------------------- | ------------------------------ | --------------------------------------------- |
| `body` width, length, max height                                | `SUP-F1.5` outline, `SUP-G2.2` | Absent; the name gives only whole millimetres |
| `land` diameter (pad radius), NSMD/SMD, mask and paste openings | `SUP-G2.2`                     | Absent; a footprint must fail without it      |
| `ball` diameter                                                 | `SUP-G2.2` check, 3D           | Absent                                        |
| `drawing` and `land.source` references                          | every physical field           | Required in each `mechanical/` file           |
| Calculated grids checked against a drawing                      | `SUP-G2`                       | i.MX 93's "centred square grid" is assumed    |
| NXP pads' `packages` in the signal database                     | `CFG0105` on NXP               | Still empty; derivable from the ball maps now |
| Part-letter → package for NXP (`package_of`)                    | `SUP-F1.5`                     | Not started                                   |

The schema for the physical fields is `PackageMechanical`, so filling them is data work
alone. A missing file or `land` means unknown, never a default.

### SUP-F1.1 Ball maps

The data is present for every family (above). What remains:

- generate the ST maps in `scripts/pac` so that `just pac-verify` covers them;
- add a `pac-test` check that every pad bonded out in the signal map appears exactly
  once.

### SUP-F1.2 Package geometry

The coordinates are present. What remains:

- the physical fields in the table above, one `mechanical/<package>.yaml` each
  ([Package Dimensions](../chip-database/package-dimensions.md));
- a local script that compares positions with KiCad's footprints where one exists.
  KiCad's coordinates are a cross-check only and are never copied, because the library
  has its own licence.

### SUP-F1.3 NXP packages

`DB-8` of the [data roadmap](../chip-database/data-roadmap.md). The ball maps no longer
need transcribing. They came from NXP's workbooks and datasheet tables. What remains:

1. Map the package letters in a full part number to a package (`VT`, `VV`, `VZ`), so
   `package_of` works for NXP. A short name such as `mimx9352` still skips the check.
2. Fill each NXP pad's `packages` from the ball maps. This turns `CFG0105` on for NXP.

_Evidence:_ the FRDM-i.MX95 pin configuration's balls give `T28`/`T29` `GPIO_IO14`/`15`,
`H28`/`H29` `PDM_BIT_STREAM0`/`PDM_CLK` and `Y29` `GPIO_IO27`; compare them with the board
files when step 2 lands.

### SUP-F1.4 Inspecting a manifest with errors

_Files:_ `consortium-cfg/src/pipeline.rs`, `diag.rs`.

```rust
pub struct Inspection {
    /// The furthest graph the pipeline reached, if it reached one.
    pub ir: Option<SystemIr>,
    pub stage: Stage, // Parsed, Resolved or Frozen
    pub diagnostics: Vec<Diagnostic>,
}
pub fn inspect(src: &str, path: &Path) -> Inspection;
```

- `compile` and the phase rules stay as they are. Emitters that write build output still
  take `Frozen`. Only views accept an `Inspection`.
- A conflict found by `freeze` keeps the full graph. An error in `resolve` keeps what was
  resolved, without the platform claims `legalize` adds. The view says which stage it
  shows.
- Diagnostics get a JSON form: code, level, message, notes, help, and labels with both the
  manifest path and the byte range.

The risk is a panic on a half-built graph, since the resolvers and views contain
`unreachable!` arms that assume a checked one.

_Evidence:_ every case in `tests/diag/` goes through `inspect` and all views without a
panic, and reports the same diagnostics as `compile`.

### SUP-F1.5 Pinout view

`--emit pinout` joins the package, the signal map and the IR. Each ball has its position,
pad, possible functions, assigned function or GPIO name, owner, the manifest path that
assigned it, and any diagnostics. It needs a full part number, and without one the error
lists the packages to choose from. The HTML page draws the package from the top with A1
marked and can filter by peripheral or owner.

_Evidence:_ JSON snapshots for the three rich manifests, where each pad the manifest
assigns appears once. The i.MX 93 one needs a part number with package letters first.
Until SUP-F1.3 lands, `--emit pinout` reports i.MX packages as unavailable.

### SUP-F1.6 Ownership grid

`--emit resources` gains `--format json` and `html`. Rows are resources and columns are
the cores, then platform and board.

| Cell        | Meaning                                                       |
| ----------- | ------------------------------------------------------------- |
| owner       | granted, with the manifest path                               |
| available   | unclaimed, and the core can reach it                          |
| unreachable | absent from that core's chip map (`CFG0102` if claimed)       |
| unknown     | no chip map to say; always the case for the A-core (`DB-2`)   |
| reserved    | held by the platform, such as the SCMI agent's doorbell lines |
| error       | one or more diagnostics point at this claim                   |

- Rows come from the chip maps as well as the IR. Those list 253 peripherals for the
  STM32MP25 CM33 and 520 for the i.MX 952 CM7, so the page shows claimed rows first and
  the rest behind a filter.
- Only rows with an `owner =` in the schema (peripherals, DMA channels, GPIOs) can become
  editable. Memory windows and doorbell lines follow from `[[ipc.channel]]` and `[dbg]`
  and stay read-only.
- A diagnostic belongs to a cell when one of its labels has the manifest path of that
  cell's grant, or a path below it.

_Evidence:_ JSON snapshots for the rich manifests, and one fixture with a pad conflict,
whose two claims must both be marked.

## SUP-F2: editing

Horizon 3. It adds a crate, so it starts after the clean-out.

### SUP-F2.1 Keep the WASM build working

Set `default-features = false` on `consortium-ipc-transport-memory`, add
`wasm32-unknown-unknown` to `rust-toolchain.toml`, and add a `just check-cfg-wasm` recipe
to CI. `consortium-cfg` uses that crate only for slot and region sizes.

This one is small enough to do at any time, and doing it early stops new dependencies
from breaking the target.

### SUP-F2.2 Manifest edits

_Files:_ `consortium-cfg/src/edit.rs`.

```rust
pub enum Edit {
    SetOwner { entry: ManifestPath, owner: VisibleCore },
    AssignPin { peripheral: String, signal: String, pad: String },
    SetPad { pin: ManifestPath, config: PadConfig },
    SetExpect { peripheral: String, expect: Option<u32> },
    AddEntry { table: OwnedTable, name: String, owner: VisibleCore },
    Remove { entry: ManifestPath },
}
pub fn apply(src: &str, edits: &[Edit]) -> Result<String, EditError>;
```

- Uses `toml_edit::DocumentMut`, which needs the crate's `display` feature.
- An existing key keeps its spacing and comment. A new key copies the spacing of its
  neighbours.
- `pin.sda = "PA2"`, `[peripheral.i2c1.pin]`, `pin = { sda = "PA2" }` and the table form
  with pad settings are all valid today, so each must be edited in the form it is in.
- Edits take the path from the grant's origin. Resource names are uppercase and manifest
  keys are usually not.

_Evidence:_ a test per edit and spelling. For every melt-pot manifest, an empty edit list
returns the same bytes, and setting an owner changes only that line.

### SUP-F2.3 The WASM crate

`crates/consortium-cfg-wasm`, a `publish = false` `cdylib` using `wasm-bindgen`. It exports
`inspect(source)`, `apply(source, edits)` and `chips()`, with JSON strings in and out, and
keeps no state between calls. A panic aborts the module. The page then creates a new
instance and shows the error, and loses nothing because it holds the text. The workspace's
release profile uses `opt-level = 1`, so this crate needs its own profile.

_Evidence:_ a Node test runs the three rich manifests and compares the JSON with the
snapshots from `cargo test`. CI fails if the compressed module exceeds 1 MB.

### SUP-F2.4 The page

`docs/configurator/`, a Vite+ package beside `docs/landing/`, deployed as a static site.

- It has the manifest text on one side and the clock, pinout and ownership views on the
  other. Every change to the text runs `inspect`. At 1.7–2.6 ms, no worker is needed.
- A click in a view selects the text that declared it, through the label's byte range.
- Editing covers owners, pin assignment, pad settings and clock expectations. IPC
  channels, memory windows and the chip are edited as text.
- Undo is a history of manifest texts.
- It opens and saves with the File System Access API where the browser has it, and with a
  file input and download elsewhere. Nothing is uploaded, and there is no analytics.

The page cannot read a kernel tree or run the preprocessor, so it lacks what `--linux`
adds: the board's own clocks, `CFG0111` and `CFG0809`. It states this beside the result
and gives the `csti check --linux` command.

_Evidence:_ `vp check` and `vp test`; then, in a browser, move a peripheral between cores
in each rich manifest, save, and confirm that `csti check` agrees and the diff is one
line.

### SUP-F2.5 `csti ui` (only if needed)

The roadmap's fallback. Since the WASM build works, its one remaining use is the board
data above. Build it only if users need that while editing. It would serve the same page
on the loopback address, with `inspect` answered by the native pipeline.

## Order and size

| Item               | Needs            | Size   |
| ------------------ | ---------------- | ------ |
| `SUP-F0.1`, `F0.2` | —                | Small  |
| `SUP-F2.1`         | —                | Small  |
| `SUP-F1.1`         | —                | Small  |
| `SUP-F1.2`         | F1.1             | Medium |
| `SUP-F1.3`         | F1.1, F1.2       | Large  |
| `SUP-F1.4`         | F0.1             | Medium |
| `SUP-F1.5`         | F1.2, F1.4       | Medium |
| `SUP-F1.6`         | F1.4             | Medium |
| `SUP-F2.2`         | —                | Medium |
| `SUP-F2.3`         | F1.4, F2.1, F2.2 | Small  |
| `SUP-F2.4`         | F1.5, F1.6, F2.3 | Large  |

`SUP-F1.1` is also the only part of SUP-F that the netlist check (`SUP-G3`) waits for.

## Risks

- **Hand transcription.** A wrong ball in an NXP table becomes a wrong board through
  SUP-G. The count, uniqueness and pad checks do not catch two swapped supply balls, so
  each table gets a second read against the datasheet.
- **Views that grow rules.** A check written in TypeScript would become a second source of
  truth. Any rule the page needs goes into `consortium-cfg` as a diagnostic.
- **JSON as a contract.** Once others read it, changes cost more. Until SUP-F2 ships, the
  output is documented as unstable.

## Open questions

- Should the pinout show A-core functions the manifest does not assign, read from the
  board tree with `--linux`? The BSP resolver already reads some of that data.
- May the MCUXpresso Config Tools data be used to check the NXP tables? Its licence has to
  be read first. The tables themselves come from the datasheets either way.
