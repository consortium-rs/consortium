# Configuration pipeline

The [toolchain reference](../../content/reference/toolchain/index.md) describes the command-line
results. The compiler in `consortium-cfg` represents progress with four phase
types. The transition between phases is the boundary at which a fact becomes
available to consumers.

| Phase       | Source                                                | Representation                                                               |
| ----------- | ----------------------------------------------------- | ---------------------------------------------------------------------------- |
| `Parsed`    | `pipeline.rs`, `source.rs`, `consortium-data::config` | Typed manifest, its path and the source map used by diagnostics              |
| `Resolved`  | `target.rs`, `resolve.rs` and `resolve/`              | Hardware identities, resources, functions and grants for the selected target |
| `Legalized` | `legalize.rs`                                         | A system whose assignments have passed consistency checks                    |
| `Frozen`    | `freeze.rs`                                           | A stable input to shared analyses, Rust and Linux emitters, and the builder  |

## Ownership and visibility

A resource identifies hardware. A grant associates its use with an owner.
A peripheral and its pads can therefore participate in the same conflict
analysis as GPIO, chip selects and reservations from the imported board tree.
When a controller moves to firmware, BSP import and Linux emission use
the same translated register addresses to identify the disabled node.
Only that consumer releases its pinctrl groups. A second enabled consumer
on the same pads still produces `CFG0111`.

A memory window also has a set of cores that can address it. Visibility
depends on grants as well as numerical address ranges.

For example, the canonical MU5 SMT offset on i.MX 95 is `0x04611000`.
Adding the non-secure peripheral alias gives `0x44611000` on the M7.
DRAM addresses are already physical. Applying the peripheral translation to
both kinds of memory would make the two views disagree.

## Compilation and inspection

`compile_with_diagnostics` returns a frozen system or rendered diagnostics.
`inspect_for_linux` returns the stage reached, available intermediate data
and diagnostics. The CLI uses that distinction to render useful views from
a partial result while still returning failure on errors. The KiCad checker
takes a frozen system and a netlist.

## Downstream consumers

Shared analyses compute UIO layout, memory contracts, controller resources
and vectors. Rust emission generates endpoint initialization and firmware
linker inputs. Linux emission produces a DTS fragment and a resolved board DTS. Platform
emitters produce grant and boot-configuration snippets. The builder reads
`Frozen::manifest()`, compiles endpoints and stages outputs.

A generation regression can show up in the diagnostic fixtures, intermediate
representation tests or per-configuration `artifacts.snap` files. The
[toolchain test notes](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/toolchain/assistance.md#validation) describe those harnesses.
The [TCH-A plan](tch-a-yocto-integration.md)
replaces these fragments with complete board files.
