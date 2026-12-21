# SUP-G KiCad: Implementation Plan

_Written 2026-12-19, before implementation, against `518f423e` and KiCad 10.0.8. Item
SUP-G of the [roadmap](../../roadmap/support.md#sup-g-eda-kicad). Uses the ball maps and
package geometry of [SUP-F1](sup-f-configurator.md#sup-f1-pinout-and-ownership-grid)._

A board's schematic and its `Consortium.toml` both say which ball carries which signal.
Nothing compares them today, so a mismatch shows up as a board that does not work. SUP-G
generates KiCad parts from the same data the manifest is checked against, and then checks
the schematic's netlist against the manifest.

When SUP-G is done:

- `csti eda check --netlist board.net` fails, with a CFG code and both locations, when the
  schematic and the manifest disagree about a ball;
- `csti eda symbol` writes a KiCad symbol for the chip and package in the manifest;
- every supported package has a footprint, either KiCad's own or a generated one.

`csti` never runs KiCad and never edits a schematic. It reads a netlist and writes
library files.

## Where things stand

- The signal maps give every pad's functions, and a frozen manifest gives each assigned
  pad, its function and its owner. Ball names are not in the database yet. `SUP-F1.1`
  adds them for ST and `SUP-F1.3` for NXP.
- There is no S-expression reader or writer in the workspace. KiCad's symbols,
  footprints and netlists all use that syntax.
- No KiCad schematic of a supported board is in the repository.

### Measured: KiCad

Checked with the KiCad 10.0.8 application, its bundled libraries and `kicad-cli`.

**Symbols.** The bundled libraries have no STM32MP2 and no i.MX 9 symbol. The bundled
`STM32MP157FACx` shows the usual form: 361 pins in one unit, with 1,291 `(alternate ...)`
entries for pin functions.

**Alternates reach the netlist.** A test schematic had a pin named `PA2` on ball `B5`,
with the alternate `I2C1_SDA` selected. `kicad-cli sch export netlist` wrote:

```text
(net (name "/SENSOR_SDA")
  (node (ref "U1") (pin "B5") (pinfunction "I2C1_SDA_B5") (pintype "bidirectional")))
(net (name "/SENSOR_SCL")
  (node (ref "U1") (pin "1F10") (pinfunction "PA3_1F10") (pintype "bidirectional")))
```

So the netlist carries the chosen function and the ball. KiCad 10 appends `_<ball>` to
`pinfunction`, and a pin with no alternate selected reports its own name. An unconnected
pin gets a net of its own named `unconnected-(...)`, and a no-connect flag adds
`+no_connect` to `pintype`.

**Footprints.** KiCad already has footprints whose ball names equal ST's for 7 of the 11
STM32MP2 packages:

| Package, by part letters | MP25 | MP23 | MP21 | KiCad 10 footprint                          |
| ------------------------ | ---- | ---- | ---- | ------------------------------------------- |
| `AI` TFBGA436 18×18      | yes  | —    | —    | `ST_TFBGA-436_18x18mm_Layout22x22_P0.8mm`   |
| `AJ` TFBGA361 16×16      | yes  | yes  | —    | none                                        |
| `AK` VFBGA424 14×14      | yes  | yes  | —    | `ST_VFBGA-424_14x14mm_Layout27x27_…Stagger` |
| `AL` VFBGA361 10×10      | yes  | yes  | yes  | `ST_VFBGA-361_10x10mm_Layout19x19_P0.5mm`   |
| `AM` TFBGA289 14×14      | —    | —    | yes  | `LFBGA-289_14x14mm_Layout17x17_P0.8mm`      |
| `AN` VFBGA273 11×11      | —    | —    | yes  | none                                        |
| `AO` VFBGA225 8×8        | —    | —    | yes  | none                                        |

`ST_TFBGA-361_12x12mm` is a different package with different ball names, so a match on
package name and ball count is not enough. The `AM` row is a generic footprint: its ball
names match, but its pads still have to be compared with the ST drawing. The bundled BGA
library has nothing for the four i.MX packages we support.

## Decisions

The first was decided on 2026-12-19. The rest are proposed here.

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
   the other two a moved pin leaves its wires behind, so the tool reports every move
   ([SUP-G1.3](#sup-g13-the-peripheral-and-core-layouts)).

2. **The netlist check comes first,** then symbols, then footprints. The check is the most
   valuable, and it also works on a schematic drawn with someone else's symbol.
3. **Use KiCad's footprints where the balls and pads match.** Generate only the rest.
4. **The netlist is the interface.** Reading `.kicad_sch` would mean reimplementing
   hierarchy, buses and net naming. `kicad-cli` already resolves them.
5. **KiCad 10 formats only.** It is the only version these facts were checked on.
6. **No new crate.** The code is `consortium_cfg::eda`, since it needs `Frozen` and the
   diagnostics.

## SUP-G3: the netlist check

### SUP-G3.1 S-expressions

_Files:_ `consortium-cfg/src/eda/sexpr.rs`.

One small tree type with a reader and a writer: atoms, quoted strings with escapes, lists,
and the line of each node for diagnostics. `SUP-G1` and `SUP-G2` use the writer. Evaluate
`lexpr` first; write our own only if it cannot keep line numbers or KiCad's quoting.

_Evidence:_ KiCad's netlist of the fixture below survives a read, write and read
unchanged. Truncated input and unbalanced brackets give an error with a line, not a panic.

### SUP-G3.2 Find the SoC and read its pins

- The SoC is the component given by `--ref`, or the only one whose pin numbers are exactly
  the ball names of the manifest's package. Several matches, or none, is an error that
  lists the candidates.
- A part number in the component's `MPN` field or value is compared with
  `[profile] chip`. The check needs a full part number in the manifest, because the ball
  map depends on the package.
- Each node gives a ball, a net and a function. Remove the exact suffix `_<ball>` if it is
  there, then accept a pad name, `PAD/FUNCTION` (our project symbol) or a vendor function
  name. Anything else counts as "function not stated", not as a mismatch. No vendor pad
  or function name contains `/`; a database test keeps it so.

### SUP-G3.3 The checks

For every pad the manifest assigns, through `pin.<signal>` or `[gpio]`, for Linux and
controller cores alike:

| Code      | Level   | Reported when                                                                   |
| --------- | ------- | ------------------------------------------------------------------------------- |
| `CFG1001` | error   | The netlist cannot be read, or the SoC cannot be identified in it               |
| `CFG1002` | error   | The SoC's part number or balls are not those of the manifest's chip and package |
| `CFG1003` | error   | An assigned pad's ball is unconnected                                           |
| `CFG1004` | error   | The symbol states a function for the ball that differs from the manifest's      |
| `CFG1005` | error   | Two balls the manifest assigns to different functions are on one net            |
| `CFG1006` | warning | The net joins opposite bus signals, such as our `SCL` to a pin named `SDA`      |
| `CFG1007` | warning | The symbol selects a function on a ball the manifest does not assign            |

- `CFG1006` and `CFG1007` are lints, silenced in `[lints]`. A series resistor or level
  shifter ends a net, so `CFG1006` sees only direct connections, and it skips UART
  `TX`/`RX`, where naming conventions differ.
- `CFG1005` allows a deliberate tie only through a lint entry that names the net. Two
  supply balls on one net are normal and never considered.
- Net names are not interpreted. `SENSOR_SDA` proves nothing about the pad it reaches.

What this catches depends on the symbol. With pad names only, it finds wrong packages,
unconnected balls, shorts and direct bus swaps. With functions stated, `CFG1004` also
finds every pin whose function was changed on one side only. The report's last line says
how many assigned pads had a stated function, so a pass is not read as more than it is.

### SUP-G3.4 Command and diagnostics

```sh
kicad-cli sch export netlist -o board.net board.kicad_sch
csti eda check --manifest Consortium.toml --netlist board.net
```

- Each diagnostic labels the manifest entry and the netlist line. `source::Origin::Bsp`
  already means "a file and a line", so rename it to `External` and reuse it.
- `--format json` uses the diagnostic form from `SUP-F1.4`. Passing a `.kicad_sch` prints
  the `kicad-cli` command to run.
- The check is separate from `csti check`, because a manifest is often written before a
  schematic exists.

_Evidence for SUP-G3:_ a fixture schematic for the STM32MP25 rich manifest, committed with
its exported netlist, passes. One changed copy of the netlist per code fails with that
code alone, as in `tests/diag/`. The tests read the committed netlists, so CI does not
need KiCad.

## SUP-G1: symbols

### SUP-G1.1 The generic symbol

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
  manifest moves nothing. Fields hold the part number, the package and the footprint from
  `SUP-G2.1`.

### SUP-G1.2 The project symbol

`csti eda symbol --manifest Consortium.toml` writes the `port` layout with each assigned
pin named `PAD/FUNCTION`, for example `PA2/I2C1_SDA`, or `PD3/GPIO_<name>` for a GPIO.
Geometry, units and ball numbers are identical to the generic symbol (`--generic`). After
a pin-mux change the user regenerates the file and runs KiCad's _Update Symbols from
Library_.

If they forget, the schematic still has the old name and `CFG1004` reports it.

_Evidence:_ snapshots of one small unit per family. A test generates the symbol from two
manifests with different pins and owners, and requires them to differ only in pin names.
`kicad-cli sym export svg` accepts every generated library, run locally at first. By hand:
place the symbol, wire it, change the manifest, update the symbol, and confirm that every
wire is still attached.

### SUP-G1.3 The peripheral and core layouts

`--units peripheral` and `--units core` need a manifest, since the generic symbol has no
assignments to group by.

- **Peripheral:** a unit per peripheral that has assigned pads, such as `I2C1`, and one
  `GPIO` unit for pads in `[gpio]`.
- **Core:** a unit per owner, such as `Linux` and `CM33`. Inside it, pins are ordered by
  peripheral, with a gap between groups. An owner with more than 64 pins gets several units,
  split between peripherals.
- **Unassigned general pads** go to `Unassigned` units, one per port. They stay on the
  symbol, because every ball must be somewhere.
- Pin names and special units are those of `SUP-G1.2`.

KiCad stores the unit _number_ on each placed part. If units were numbered by sorted name,
adding `I2C1` would renumber every unit after it. So the command first reads the library
file it is about to replace: known units keep their number, known pins keep their position,
new ones are appended, and an emptied unit keeps its number as an empty unit. Deleting the
file starts again.

It then lists each pin that changed unit, with the old and new unit, so the user knows
which wires to redraw. `--check` prints the list and writes nothing.

The netlist check does not depend on the layout, because it works by ball and function.

_Evidence:_ for every package and layout, each ball appears exactly once, and the special
units are identical across the three layouts. Adding a peripheral leaves the other units'
numbers and positions unchanged. Moving `PA2` from I2C1 to USART2 reports that one pin in
the `peripheral` layout, and nothing in the other two. Moving I2C1 from Linux to the CM33
reports its pins in the `core` layout only.

## SUP-G2: footprints

### SUP-G2.1 Link KiCad's footprints

A table maps each package to a footprint name for the matching rows above, and the symbol
uses it. A local script checks that the ball names match the installed library and that
positions match `SUP-F1.2`'s geometry. The `AM` row is added only after its pads are
compared with ST's drawing.

### SUP-G2.2 Generate the rest

_Files:_ `consortium-cfg/src/eda/footprint.rs`.

`csti eda footprint` writes a `.kicad_mod` for the packages with no match: `AJ`, `AN` and
`AO` on ST, then every NXP package, whose ball maps and coordinates are now present.

- Ball positions come from `SUP-F1.2`. Land diameter, solder-mask and paste openings go
  in the same record as `consortium_data::package::Land`, from the datasheet or the
  vendor's assembly note. The body outline is `Body`, the ball is `Ball`, and the
  drawing is `mechanical`. No file has them yet
  ([what is missing](sup-f-configurator.md#package-data-as-it-landed-2026-12-21)). A
  record without them produces an error, never a default.
- Coordinates are `f64` micrometres: FCBGA716-19x19 is a staggered array, so pads are
  placed from `xy_um` and never recomputed from a pitch.
- Body outline, A1 mark and courtyard follow the KiCad library conventions.
- KiCad's footprints are not copied or adapted into this repository. Their licence (CC
  BY-SA 4.0 with an exception for board designs) differs from ours.

_Evidence:_ generate a footprint for VFBGA361 and VFBGA424, which KiCad also has, and
compare every pad's name, position and size. VFBGA424 covers the second grid. Then
`kicad-cli fp export svg` accepts every file. A 1:1 print against the datasheet drawing
comes before anyone orders a board.

### SUP-G2.3 Other tools

The command's help and the user guide link to SamacSys and Ultra Librarian for other
formats. We do not download or convert their files.

## Order and size

| Item       | Needs                           | Size   |
| ---------- | ------------------------------- | ------ |
| `SUP-G3.1` | —                               | Small  |
| `SUP-G3.2` | G3.1, `SUP-F1.1`                | Small  |
| `SUP-G3.3` | G3.2                            | Medium |
| `SUP-G3.4` | G3.3; JSON needs `SUP-F1.4`     | Small  |
| `SUP-G1.1` | G3.1, `SUP-F1.1`                | Medium |
| `SUP-G1.2` | G1.1                            | Small  |
| `SUP-G1.3` | G1.2                            | Medium |
| `SUP-G2.1` | G1.1; position check `SUP-F1.2` | Small  |
| `SUP-G2.2` | G3.1, `SUP-F1.2`                | Medium |
| `SUP-G2.3` | —                               | Small  |

The shortest useful path is `SUP-F1.1`, then `SUP-G3`: a netlist check for STM32MP2 with
no geometry, no frontend and no NXP tables. The ball maps it needs, for i.MX too, are in
`database/packages/` since 2026-12-21. The whole stage is in horizon 3.

## Risks

- **A wrong footprint costs a board spin.** Tests compare our output with our own data,
  so they cannot find a misread datasheet. The comparison with KiCad's footprints, the
  second read of each record and the 1:1 print are what can.
- **KiCad changes `pinfunction`.** The `_<ball>` suffix is not documented behaviour that
  we know of. The parser accepts names with and without it, and the fixture is exported
  again for each KiCad major version.
- **No real schematic yet.** Until a user's board is checked, the evidence is a schematic
  we drew ourselves. The first real one is likely to show conventions the fixture lacks,
  so `SUP-G3` should run on one before the lint levels are fixed.

## Open questions

- Is `port` the right default layout? It is the stable one, not necessarily the most
  readable one.
- Should functions the A-core uses through the board device tree, but that the manifest
  does not mention, count for `CFG1007`? Without them, most Linux-owned pins on a full
  board are "not assigned", and the warning may have to be off by default.
