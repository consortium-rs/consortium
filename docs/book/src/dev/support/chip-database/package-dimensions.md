# Package Dimensions

How to fill in a package's body and ball dimensions from its datasheet. Each package has
a stub, named after its file in `coordinates/`:

```text
crates/consortium-data/database/packages/mechanical/<package>.yaml
```

Replace every `.nan` in it, and delete the optional lines the vendor gives no value for.

## Format

A filled file looks like this. The numbers are invented.

```yaml
package: VFBGA424-14x14
drawing:
  - { document: EXAMPLE, revision: Rev 1, page: '1, 2, 3-7, 9, 11-13' }
  - { document: EXAMPLE2, revision: Rev 2, page: '4' }
body:
  width_um: 14000
  length_um: 14000
  height_max_um: 1000
  standoff_um: 150 # optional
ball: { diameter_um: 300, collapsible: true }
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

Where IPC-7352 needs `ball.collapsible`, enter `true` if the balls collapse during
reflow and `false` if they do not. Otherwise omit the line. Leave the manufacturer's
recommended land pattern out of the file.

Give each drawing its own entry, even if there is only one. In `page`, quote the
PDF page numbers and separate them with commas. Use a hyphen for a range. Count
from the first page of the PDF, regardless of the printed numbers.

## Rules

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
body that contradicts the package name, and balls that don't fit the pitch. It can't tell a
plausible wrong number from the right one, so compare each file with the drawing once more.
