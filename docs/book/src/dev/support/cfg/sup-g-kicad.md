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
- `csti eda footprint` writes an IPC-7352 footprint for any supported package.

`csti` never runs KiCad and never edits a schematic. It reads a netlist and writes
library files.

## Where things stand

- The signal maps give every pad's functions, and a frozen manifest gives each assigned
  pad, its function and its owner. The ball maps give each pad's ball for the package.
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
   ([SUP-G1.3](#sup-g13-the-peripheral-and-core-layouts)).

2. **The netlist check comes first,** then symbols, then footprints. The check is the most
   valuable, and it also works on a schematic drawn with someone else's symbol.
3. **Symbols and footprints are export-only.** `csti` neither imports nor synchronizes
   them and does not check their geometry. We generate footprints for every package.
   We do not bundle, look up or maintain existing KiCad footprints. Users can assign
   their own in KiCad.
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

Both the generic and the project symbol go in a `.kicad_sym` file. The footprint field
is empty. Neither symbol needs footprint data.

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
  manifest moves nothing. Fields hold the part number and the package.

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

KiCad stores the unit _number_ on each placed part. Adding a peripheral can renumber
later units, and a change of owner can move a pin to another unit. The export uses
only the current manifest and database. After updating either layout in KiCad, check
the wires on the affected units.

The netlist check does not depend on the layout, because it works by ball and function.

_Evidence:_ for every package and layout, each ball appears exactly once, and the special
units are identical across the three layouts. Moving `PA2` from I2C1 to USART2 changes
its unit in the `peripheral` layout only. Moving I2C1 from Linux to the CM33 changes
its pins' unit in the `core` layout only.

## SUP-G2: footprints

### SUP-G2.1 IPC land pattern generation

_Files:_ `consortium-cfg/src/eda/land_pattern.rs` and `consortium-cfg/src/eda/ipc7352.rs`.

[IPC-7352](https://www.electronics.org/TOC/IPC-7352-TOC.pdf) names land patterns and
padstacks but leaves the file format open. `land_pattern.rs` holds our own representation,
independent of the EDA tool. `ipc7352.rs` gives the land pattern and padstacks their
IPC names and calculates the land dimensions and courtyard for density A, B or C.
The default is B. Neither file needs to know about KiCad.

- `SUP-F1.2` gives each ball's name and centre. Keep the `f64` micrometre coordinates
  from `xy_um` even on a staggered array such as FCBGA716-19x19. Rebuilding the grid
  from the pitch would move balls.
- Keep the drawing reference, body dimensions and ball diameter in
  [PackageMechanical](../chip-database/package-dimensions.md). Record whether the balls
  collapse in `ball.collapsible` where the calculation needs it. We do not collect,
  generate or redistribute manufacturers' recommended land patterns.

_Evidence:_ reference cases for all three densities give the expected land dimensions
and courtyard. Every land keeps its ball's name and centre, including on FCBGA716-19x19.

### SUP-G2.2 KiCad backend

_Files:_ `consortium-cfg/src/eda/kicad/footprint.rs`.

```sh
csti eda footprint --manifest Consortium.toml --density A
csti eda footprint --manifest Consortium.toml --density B
csti eda footprint --manifest Consortium.toml --density C
```

The command writes the manifest's package as a KiCad 10 `.kicad_mod`. The writer takes
the land pattern from `SUP-G2.1` and follows KiCad's conventions for the fabrication
outline, silkscreen and A1 mark.

_Evidence:_ snapshot the generated files for every supported package and density.
Omitting `--density` gives the same file as `--density B`. `kicad-cli fp export svg`
accepts every file.

### SUP-G2.3 Other tools

The command's help and the user guide link to SamacSys and Ultra Librarian for other
formats. We do not download or convert their files.

## Order and size

| Item       | Needs                       | Size   |
| ---------- | --------------------------- | ------ |
| `SUP-G3.1` | —                           | Small  |
| `SUP-G3.2` | G3.1, `SUP-F1.1`            | Small  |
| `SUP-G3.3` | G3.2                        | Medium |
| `SUP-G3.4` | G3.3; JSON needs `SUP-F1.4` | Small  |
| `SUP-G1.1` | G3.1, `SUP-F1.1`            | Medium |
| `SUP-G1.2` | G1.1                        | Small  |
| `SUP-G1.3` | G1.2                        | Medium |
| `SUP-G2.1` | `SUP-F1.2`                  | Medium |
| `SUP-G2.2` | G3.1, G2.1                  | Medium |
| `SUP-G2.3` | —                           | Small  |

The shortest useful path is `SUP-F1.1`, then `SUP-G3`: a netlist check for STM32MP2 with
no geometry, no frontend and no NXP tables. The ball maps it needs, for i.MX too, are in
`database/packages/` since 2026-12-21. The whole stage is in horizon 3.

## Risks

- **A wrong footprint costs a board spin.** Reference cases check the calculation,
  but cannot catch a misread dimension. Give each record a second read against the
  package drawing.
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
