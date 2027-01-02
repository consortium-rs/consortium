# Toolchain

`csti` turns one `Consortium.toml` into coordinated Linux and firmware builds.
The manifest describes ownership and resource requirements. The shared Rust
crate defines the messages. A board's kernel tree supplies the Linux hardware
description.

## Configuration pipeline

| Stage               | What becomes known                                                   | What a failure means                                             |
| ------------------- | -------------------------------------------------------------------- | ---------------------------------------------------------------- |
| Parse               | Manifest fields and their source locations                           | A value has the wrong form or a field is unknown.                |
| Resolve             | The selected chip, cores, clocks, pads, peripherals and channels     | A name is unavailable for this chip or package.                  |
| Validate            | Ownership, visibility, routing, address ranges and clock constraints | Two valid requests conflict, or the hardware cannot satisfy one. |
| Freeze and generate | A common resource assignment for the Rust and Linux outputs          | A required target input or output representation is missing.     |

A pin can carry a signal on the die yet be absent from the selected package.
A shared window can fit its messages yet be inaccessible from one core. These
are system checks. Compiling an endpoint crate alone cannot establish them.

## Inspection, checking and building

```bash
csti check --emit resources --format json
csti check --emit clocks --format html > clocks.html
csti check --emit pinout --format html > pinout.html
```

The views expose the same resource model at different levels. A partial report
can accompany a nonzero exit status. A package-specific chip name enables ball
mapping. `csti eda check --netlist board.net` compares the assignment with a
KiCad 10 exported netlist.

Plain `csti check` writes generated modules and type-checks the selected
projects. It can skip the trusted application when the TA development kit is
absent. A check can also use a placeholder for an unbuilt debug ELF. A
successful check therefore says less than a linked build.

## Which files reach the board?

`csti build` stages files locally under `dist/`. The board still needs the
matching Linux configuration, access grants and firmware. The generated
`consortium.dtsi` contains Linux changes. The generated board DTS contains the
resolved tree with those changes applied. Platform snippets describe edits for board firmware such
as OP-TEE or the i.MX System Manager. The board's own files remain inputs.

The generated `dist/README.md` describes the selected outputs. See
[Project Manifest](../../guide/manifest.md) for the schema,
[Build and Deployment](../../guide/build-and-deploy.md) for staging and
[Composition](../composition/index.md) for runtime effects.
