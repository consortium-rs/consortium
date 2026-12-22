# Package Dimensions

How to fill in a package's body, ball and PCB land from its datasheet. Each package has
a stub, named after its file in `coordinates/`:

```text
crates/consortium-data/database/packages/mechanical/<package>.yaml
```

Replace every `.nan` in it, and delete the optional lines the vendor gives no value for.

## Format

A filled file looks like this. The numbers are invented.

```yaml
package: VFBGA424-14x14
drawing: { document: EXAMPLE, revision: Rev 1, page: 1 }
body:
  width_um: 14000
  length_um: 14000
  height_max_um: 1000
  standoff_um: 150 # optional
ball: { diameter_um: 300 }
land: # optional: leave the whole block out if the vendor publishes none
  diameter_um: 250
  definition: nsmd
  mask_diameter_um: 350 # optional
  paste_diameter_um: 250 # optional
  source: { document: EXAMPLE, revision: Rev 1, page: 2 }
```

Every length is a whole number of micrometres: the drawing's millimetres × 1000.

## What to read

From the **package outline drawing** and its dimension table, in the datasheet's
package information chapter:

| Field                | Symbol | Column                                                     |
| -------------------- | ------ | ---------------------------------------------------------- |
| `body.width_um`      | `D`    | Nominal. The side along X, with A1 at the upper left       |
| `body.length_um`     | `E`    | Nominal. The side along Y                                  |
| `body.height_max_um` | `A`    | **Maximum**                                                |
| `body.standoff_um`   | `A1`   | Minimum                                                    |
| `ball.diameter_um`   | `b`    | Nominal; if only min and max are given, the middle of them |

Symbols can differ between vendors, so go by the drawing if it disagrees with this table.

From the **recommended land pattern**, which may be in the same chapter, a separate
package document or an assembly note:

| Field                    | Look for                                                                     |
| ------------------------ | ---------------------------------------------------------------------------- |
| `land.diameter_um`       | Copper pad **diameter**, not radius (ST: `Dpad`)                             |
| `land.mask_diameter_um`  | Solder-mask opening (ST: `Dsm`)                                              |
| `land.paste_diameter_um` | Stencil opening                                                              |
| `land.definition`        | `nsmd` if the mask opening is larger than the copper, `smd` if it is smaller |
| `land.source`            | The document that gives the land, even when it is the same one as `drawing`  |

`page` is the PDF's page, not the printed number.

## Rules

- **Never estimate.** If the vendor gives no land, leave `land` out. Don't work one out
  from the ball or pitch.
- **Use inch values only if there are no millimetres.**
- **Check every part that shares the package.** The file in `coordinates/` lists them in
  `parts`. `FCBGA716-19x19`, for example, covers i.MX 95, 952 and 937. If their
  datasheets disagree, stop: the package needs splitting into two.

## Check

```bash
cargo test -p consortium-data --test packages -- --nocapture
```

On macOS, run it through `just linux-full '…'`. It lists what each stub still needs. The
values of a file are checked only once no `.nan` is left in it. The test refuses unknown or missing fields, a
body that contradicts the package name, balls or pads that don't fit the pitch, a land
that looks like a radius, and an `nsmd`/`smd` that contradicts the mask opening. It
can't tell a plausible wrong number from the right one, so compare each file with the
drawing once more.
