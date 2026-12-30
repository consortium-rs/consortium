# Toolchain (TCH)

## TCH-A Yocto integration

Generate complete boot inputs and build them with the vendor's Yocto release. This finishes the
[plan](../toolchain/tch-a-yocto-integration.md) before editors manage board ownership.
The BSP still compiles the boot firmware.

- [ ] **A1 Linux tree** _(v0.10)_ Resolve `[board]`, development kit presets and user overrides into one Linux device tree. Trace each grant, reserved region and disabled node back to its input.
- [ ] **A2 Boot configuration** _(v0.11)_ Generate the complete STM32MP2 OP-TEE RIF, reserved-memory and RCC configuration and the i.MX 95 and 952 System Manager configuration, instead of snippets. Match the names each vendor release uses: ST's OP-TEE `4.8.0-stm32mp-r1` accepts `st,stm32mp25-dma3` for LPDMA, not the `st,stm32-dma3` we print. Check the i.MX 93 Secure stage separately.
- [ ] **A3 Layers** _(v0.11)_ Apply the generated files from `meta-consortium` with appends for OP-TEE, ST's external device trees, `imx-system-manager` and the kernel. State the supported ST and NXP releases and build each one.
- [ ] **A4 Conflicts and boot** _(v0.12)_ Reject conflicting BSP ownership. Boot each reference board from a clean `bitbake` without manual edits, then pass [SUP-F1 and SUP-F3](support.md#sup-f-remaining-driver-checks), which fail if a grant is missing.

## TCH-B Interactive configuration

Use one edit operation and one compiler for the [configurator](../toolchain/tch-b-configurator.md)
and CLI. The manifest remains authoritative.

- [ ] **B1 In-place edits** _(v0.12)_ Edit in place with `toml_edit`. Preview a minimal diff, preserve comments and order, support undo and verify a no-op round trip.
- [ ] **B2 CLI commands** _(v0.13)_ Guide `csti add i2c` through instance, DMA, pads and clock selection. Provide list, edit and remove commands and deterministic noninteractive equivalents.
- [ ] **B3 Views** _(v0.14)_ Add and manage peripherals from the pin, clock and ownership views. Apply the same edit in both interfaces and compare generated artifacts.
- [ ] **B4 Diagnostics** _(v0.13)_ Recompute diagnostics on partial inputs in the browser or native `csti ui`. Explain failed constraints before writing changes.

## TCH-C Resource assignment

- [ ] **C1 Valid choices** _(v0.12)_ Enumerate valid pad, DMA and clock choices with reasons for exclusions.
- [ ] **C2 Joint assignment** _(v0.13)_ Solve several peripherals together. Preserve pinned choices, minimize churn and offer alternatives when requests conflict.
- [ ] **C3 Determinism** _(v0.13)_ Test determinism on constrained boards. Report the conflicting requests when no assignment exists. Feed the same results to B2 and B3.

## TCH-D EDA

Follow the [KiCad plan](../toolchain/tch-d-kicad.md) and extend the existing netlist checker.

- [ ] **D1 Symbols** _(v0.15)_ Generate symbols grouped by port, peripheral or core. Keep supplies and dedicated balls separate and label assigned functions.
- [ ] **D2 Footprints** _(v0.15)_ Generate KiCad footprints from package geometry using IPC-7352 density A, B or C, default B. Check pitch, orientation, pads and missing balls.
- [ ] **D3 STEP models** _(v0.16)_ Attach a STEP model where dimensions and redistribution terms permit. Verify origin, height and pin one against the footprint.
- [ ] **D4 Schematic round trip** _(v0.16)_ Round-trip a reference schematic through the checker. Preview reconciled pin edits and require explicit resolution of conflicts.

## TCH-E Developer workflow

- [ ] **E1 Doctor and templates** _(v0.14)_ Diagnose SDK, target, board and tool mismatches with `csti doctor`. Start from tested templates and provide schema completion, contextual diagnostics and rebuild-on-change. Reuse these checks in a language server once the interface stabilizes.

## TCH-F Reproducible builds

- [ ] **F1 Build record** _(v0.17)_ Record manifest, chip data, SDK and BSP inputs with checksums. Compare clean and incremental outputs, explain invalidations and verify staged files against the build record before deployment.

## TCH-G Board migration

- [ ] **G1 Board change preview** _(unscheduled)_ Preview a board or package change with lost signals, candidate replacements and resource conflicts. Rebuild a migrated example and compare the generated trees and netlist.

## TCH-H Reference circuits

- [ ] **H1 Power reference** _(unscheduled)_ After A and D, evaluate PMIC, DDR and SoM reference designs. Start with a regulator whose schematic connection can be checked against Linux and firmware power ownership.

## TCH-I Linux-only chips

Give [partial support](index.md#chip-support) to family members with Cortex-A cores only. They need chip data and generated Linux configuration, but no firmware, PAC or HAL.

i.MX 91 comes first. No board is planned, so check the output against NXP's device trees and label it "not run on hardware".

- [ ] **I1 Chip data** _(v0.10)_ Add the i.MX 91 chip, memory, signal and package data. Accept a manifest without a real-time core and reject channels, firmware and M-core ownership with a clear diagnostic.
- [ ] **I2 Linux tree and tools** _(v0.11)_ Generate the Linux tree through TCH-A1. Cover the chip in the pin and clock views and the EDA checks.
