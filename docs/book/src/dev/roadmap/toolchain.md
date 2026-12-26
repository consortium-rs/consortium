# Toolchain (TCH)

## TCH-A Complete platform generation

Finish the [generated trees plan](../support/cfg/sup-d4-complete-generated-trees.md)
before asking editors to manage board ownership.

- [ ] **A1** Resolve `[board]`, development kit presets and user overrides into one Linux device tree. Trace each grant, reserved region and disabled node back to its input.
- [ ] **A2** Generate the complete STM32MP2 OP-TEE RIF, reserved-memory and RCC configuration and the i.MX System Manager configuration where applicable. Check the i.MX 93 Secure stage separately.
- [ ] **A3** Reject conflicting BSP ownership. Build outputs with vendor tools and boot each reference board without manual edits. The BSP retains boot firmware compilation.

## TCH-B Interactive configuration

Use one edit operation and one compiler for the [configurator](../support/cfg/sup-f-configurator.md)
and CLI. The manifest remains authoritative.

- [ ] **B1** Edit in place with `toml_edit`. Preview a minimal diff, preserve comments and order, support undo and verify a no-op round trip.
- [ ] **B2** Guide `csti add i2c` through instance, DMA, pads and clock selection. Provide list, edit and remove commands and deterministic noninteractive equivalents.
- [ ] **B3** Add and manage peripherals from the pin, clock and ownership views. Apply the same edit in both interfaces and compare generated artifacts.
- [ ] **B4** Recompute diagnostics on partial inputs with per-chip WASM data or native `csti ui`. Explain failed constraints before writing changes.

## TCH-C Resource assignment

- [ ] **C1** Enumerate valid pad, DMA and clock choices with reasons for exclusions.
- [ ] **C2** Solve several peripherals together. Preserve pinned choices, minimize churn and offer alternatives when requests conflict.
- [ ] **C3** Test determinism on constrained boards. Report the conflicting requests when no assignment exists. Feed the same results to B2 and B3.

## TCH-D EDA

Extend the [KiCad plan](../support/cfg/sup-g-kicad.md) and existing netlist checker.

- [ ] **D1** Generate symbols grouped by port, peripheral or core. Keep supplies and dedicated balls separate and label assigned functions.
- [ ] **D2** Generate KiCad footprints from package geometry using IPC-7352 density A, B or C, default B. Check pitch, orientation, pads and missing balls.
- [ ] **D3** Attach a STEP model where dimensions and redistribution terms permit. Verify origin, height and pin one against the footprint.
- [ ] **D4** Round-trip a reference schematic through the checker. Preview reconciled pin edits and require explicit resolution of conflicts.

## TCH-E Developer workflow

- [ ] Diagnose SDK, target, board and tool mismatches with `csti doctor`. Start from tested templates and provide schema completion, contextual diagnostics and rebuild-on-change. Reuse these checks in a language server once the interface stabilizes.

## TCH-F Reproducible builds

- [ ] Record manifest, chip data, SDK and BSP inputs with checksums. Compare clean and incremental outputs, explain invalidations and verify staged files against the build record before deployment.

## TCH-G Board migration

- [ ] Preview a board or package change with lost signals, candidate replacements and resource conflicts. Rebuild a migrated example and compare the generated trees and netlist.

## TCH-H Reference circuits

- [ ] After A and D, evaluate PMIC, DDR and SoM reference designs. Start with a regulator whose schematic connection can be checked against Linux and firmware power ownership.
