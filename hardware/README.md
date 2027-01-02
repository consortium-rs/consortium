# Hardware

KiCad designs for boards that support Consortium development, such as test fixtures.
Files about vendor boards live in `references/`, and the scripts that run board tests live
in `scripts/hil/`.

## Layout

Each board has its own kebab-case directory, named after its KiCad project. Symbols,
footprints and 3D models that several boards use go in `lib/`.

```text
hardware/
  lib/
  <board>/
    <board>.kicad_pro
    <board>.kicad_sch
    <board>.kicad_pcb
    sym-lib-table
    fp-lib-table
    README.md
```

The board's README gives its purpose, supported targets, revisions and what has been
tested on hardware.

## Rules

- Use KiCad 10 and refer to project files through `${KIPRJMOD}`, so a board opens from any
  checkout.
- Write Gerbers, drill, placement and BOM files to `<board>/fabrication/`. Git ignores it.
  Attach them to a GitHub release for each ordered revision.
- Check the license before adding a downloaded symbol, footprint or 3D model. This
  repository is public, and some vendor models may not be redistributed.
- Take wiring from the [suite
  jumpers](../docs/book/src/dev/verification/index.md#expansion-header-jumpers) and the
  [board pin reference](../docs/book/src/dev/verification/board-pins.md). When a board
  changes how a suite is wired, update those pages in the same pull request.
