# TCH-D KiCad

_Tracked in the [roadmap](../roadmap/toolchain.md#tch-d-eda). Continues `2026/SUP-G1` and `G2`. The netlist check is done.
Its design and the KiCad 10.0.8 measurements are in the [2026 plan](../stale/sup-g-kicad.md)._

Consortium generates KiCad parts from the same data the manifest is checked against. `csti` never runs KiCad and never edits a
schematic. It reads a netlist and writes library files.

When TCH-D is done:

- `csti eda symbol` writes a KiCad symbol for the chip and package in the manifest;
- `csti eda footprint` writes an IPC-7352 footprint for any supported package, with a STEP model where the terms permit;
- a changed schematic can be reconciled with the manifest through a previewed edit.

## Decisions

1. **Three unit layouts, for general pads only** _(decided 2026-12-19)_. The user picks how
   general-purpose pads are split into units: by GPIO port, by peripheral function, or by
   core. Special pads never join them. DDR, high-speed lanes, dedicated analog, boot,
   reset, debug, supplies and grounds have their own fixed units, the same in every layout.

   | `--units`    | One unit per                  | A pin changes unit when       |
   | ------------ | ----------------------------- | ----------------------------- |
   | `port`       | GPIO port, or NXP pad group   | never                         |
   | `peripheral` | peripheral the manifest names | its function moves to another |
   | `core`       | owner, including Linux        | its owner changes             |

   The default is `port`, because only there does a pin-mux change never detach a wire. In
   the other two a moved pin leaves its wires behind
   ([D1.3](#d13-the-peripheral-and-core-layouts)).

2. **Symbols come before footprints.** The netlist check came first and is done. It also works on a
   schematic drawn with someone else's symbol.
3. **Symbols and footprints are export-only.** `csti` neither imports nor synchronizes
   them and does not check their geometry. We generate footprints for every package.
   We do not bundle, look up or maintain existing KiCad footprints. Users can assign
   their own in KiCad.
4. **The netlist is the interface.** Reading `.kicad_sch` would mean reimplementing
   hierarchy, buses and net naming. `kicad-cli` already resolves them.
5. **KiCad 10 formats only.** It is the only version these facts were checked on.
6. **No new crate.** The code is `consortium_cfg::eda`, since it needs `Frozen` and the
   diagnostics.

## D1 Symbols

Both the generic and the project symbol go in a `.kicad_sym` file. The footprint field
is empty. Neither symbol needs footprint data.

### D1.1 The generic symbol

_Files:_ `consortium-cfg/src/eda/symbol.rs`.

One symbol per family and package:

- Pin number is the ball and pin name is the pad. Every function in the signal map is an
  alternate, up to 24 on one pad (`PC11`).
- Electrical type is bidirectional for I/O, power input for supplies and grounds, and
  no-connect for the 66 unused balls of MP21's VFBGA361. Supply pins stay visible, since
  hidden ones connect silently.
- General pads use the `port` layout. On ST that is ports A to K and Z in TFBGA436, and A
  to I and Z elsewhere. NXP groups pads by the prefix of their name.
- A pad is general when the signal map gives it a GPIO function. Every other pad is
  special, and a table per family names its unit. A pad in neither group fails the
  database test, so a new package cannot drop one silently.
- Order is natural pad order and depends only on the database, so regenerating for a new
  manifest moves nothing. Fields hold the part number and the package.

### D1.2 The project symbol

`csti eda symbol --manifest Consortium.toml` writes the `port` layout with each assigned
pin named `PAD/FUNCTION`, for example `PA2/I2C1_SDA`, or `PD3/GPIO_<name>` for a GPIO.
Geometry, units and ball numbers are identical to the generic symbol (`--generic`). After
a pin-mux change the user regenerates the file and runs KiCad's _Update Symbols from
Library_.

If they forget, the schematic still has the old name and `CFG1104` reports it.

_Evidence:_ snapshots of one small unit per family. A test generates the symbol from two
manifests with different pins and owners, and requires them to differ only in pin names.
`kicad-cli sym export svg` accepts every generated library, run locally at first. By hand:
place the symbol, wire it, change the manifest, update the symbol, and confirm that every
wire is still attached.

### D1.3 The peripheral and core layouts

`--units peripheral` and `--units core` need a manifest, since the generic symbol has no
assignments to group by.

- **Peripheral:** a unit per peripheral that has assigned pads, such as `I2C1`, and one
  `GPIO` unit for pads in `[gpio]`.
- **Core:** a unit per owner, such as `Linux` and `CM33`. Inside it, pins are ordered by
  peripheral, with a gap between groups. An owner with more than 64 pins gets several units,
  split between peripherals.
- **Unassigned general pads** go to `Unassigned` units, one per port. They stay on the
  symbol, because every ball must be somewhere.
- Pin names and special units are those of D1.2.

KiCad stores the unit _number_ on each placed part. Adding a peripheral can renumber
later units, and a change of owner can move a pin to another unit. The export uses
only the current manifest and database. After updating either layout in KiCad, check
the wires on the affected units.

The netlist check does not depend on the layout, because it works by ball and function.

_Evidence:_ for every package and layout, each ball appears exactly once, and the special
units are identical across the three layouts. Moving `PA2` from I2C1 to USART2 changes
its unit in the `peripheral` layout only. Moving I2C1 from Linux to the CM33 changes
its pins' unit in the `core` layout only.

## D2 Footprints

### D2.1 IPC land pattern generation

_Files:_ `consortium-cfg/src/eda/land_pattern.rs` and `consortium-cfg/src/eda/ipc7352.rs`.

[IPC-7352](https://www.electronics.org/TOC/IPC-7352-TOC.pdf) names land patterns and
padstacks but leaves the file format open. `land_pattern.rs` holds our own representation,
independent of the EDA tool. `ipc7352.rs` gives the land pattern and padstacks their
IPC names and calculates the land dimensions and courtyard for density A, B or C.
The default is B. Neither file needs to know about KiCad.

- The [package geometry](../support/chip-database/package-dimensions.md) gives each ball's name and centre. Keep the `f64` micrometre coordinates
  from `xy_um` even on a staggered array such as FCBGA716-19x19. Rebuilding the grid
  from the pitch would move balls.
- Keep the drawing reference, body dimensions and ball diameter in
  [PackageMechanical](../support/chip-database/package-dimensions.md). Record whether the balls
  collapse in `ball.collapsible` where the calculation needs it. We do not collect,
  generate or redistribute manufacturers' recommended land patterns.

_Evidence:_ reference cases for all three densities give the expected land dimensions
and courtyard. Every land keeps its ball's name and centre, including on FCBGA716-19x19.

### D2.2 KiCad backend

_Files:_ `consortium-cfg/src/eda/kicad/footprint.rs`.

```sh
csti eda footprint --manifest Consortium.toml --density A
csti eda footprint --manifest Consortium.toml --density B
csti eda footprint --manifest Consortium.toml --density C
```

The command writes the manifest's package as a KiCad 10 `.kicad_mod`. The writer takes
the land pattern from D2.1 and follows KiCad's conventions for the fabrication
outline, silkscreen and A1 mark.

_Evidence:_ snapshot the generated files for every supported package and density.
Omitting `--density` gives the same file as `--density B`. `kicad-cli fp export svg`
accepts every file.

### D2.3 Other tools

The command's help and the user guide link to SamacSys and Ultra Librarian for other
formats. We do not download or convert their files.

## D3 STEP models

Attach a STEP model where the dimensions are known and the vendor's terms permit redistribution. Otherwise leave the field empty.

_Evidence:_ origin, height and pin one match the D2 footprint for each attached model.

## D4 Schematic round trip

Run a reference schematic through the netlist check. Where a pin differs, preview the manifest edit through
[TCH-B1](tch-b-configurator.md#b1-manifest-edits). A conflict needs an explicit choice. Nothing is applied silently.

_Evidence:_ a pin changed in the schematic becomes a one-line manifest diff, and the check then passes.

## Order and size

| Item | Needs                     | Size   |
| ---- | ------------------------- | ------ |
| D1.1 | —                         | Medium |
| D1.2 | D1.1                      | Small  |
| D1.3 | D1.2                      | Medium |
| D2.1 | —                         | Medium |
| D2.2 | D2.1                      | Medium |
| D2.3 | —                         | Small  |
| D3   | D2.2                      | Medium |
| D4   | TCH-B1, a reference board | Medium |

## Risks

- **A wrong footprint costs a board spin.** Reference cases check the calculation,
  but cannot catch a misread dimension. Give each record a second read against the
  package drawing.
- **KiCad changes `pinfunction`.** The `_<ball>` suffix is not documented behaviour that
  we know of. The parser accepts names with and without it, and the fixture is exported
  again for each KiCad major version.
- **No real schematic yet.** Until a user's board is checked, the evidence is a schematic
  we drew ourselves. The first real one is likely to show conventions the fixture lacks,
  so the check should run on one before the lint levels are fixed.

## Open questions

- Is `port` the right default layout? It is the stable one, not necessarily the most
  readable one.
- Should functions the A-core uses through the board device tree, but that the manifest
  does not mention, count for `CFG1107`? Without them, most Linux-owned pins on a full
  board are "not assigned", and the warning may have to be off by default.
