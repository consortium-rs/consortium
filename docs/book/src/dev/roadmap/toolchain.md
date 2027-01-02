# Toolchain (TCH)

## TCH-A Yocto integration

Generate complete boot inputs and build them with the vendor's Yocto release. This finishes the
[plan](../toolchain/tch-a-yocto-integration.md) before editors manage board ownership.
The BSP still compiles the boot firmware.

- [x] **A1 Linux tree** _(v0.10)_ Resolve `[board]`, development kit presets and user overrides into one Linux device tree. Trace each grant, reserved region and disabled node back to its input. Done (2027-01-02).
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

## TCH-I Chip support

The toolchain half of every new chip: chip data, generated Linux and boot configuration, templates and EDA checks.

- A chip gets an item here when its work is given a cycle. Until then, only the [Support roadmap](support.md#targets) lists it.
- A chip with [full support](index.md#chip-support) has a row on both pages. The toolchain step comes first or in the same cycle.
- A chip with partial support has only an item here.
- Check generated files against the vendor's device trees and configuration, and label them "not run on hardware" until a board run.

STM32MP257 with its M33, i.MX 93 and i.MX 95 already work, and TCH-A to TCH-H extend them. `csti new` also has templates for STM32MP21, STM32MP23, i.MX 91 and i.MX 952, not run on hardware.

| ID       | Chip                  | Scope   | Cycle | Toolchain work                                                                                                                                        | Support row |
| -------- | --------------------- | ------- | ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| TCH-I1.1 | i.MX 91               | Partial | v0.10 | Done (2027-01-02).                                                                                                                                    | None        |
| TCH-I1.2 | i.MX 91               | Partial | v0.11 | The `csti new` template exists. Generate the Linux tree through TCH-A1, and cover the chip in the pin and clock views and the EDA checks.             | None        |
| TCH-I2.1 | i.MX 937              | Started | v0.10 | Started (2027-01-02), best effort. To finish: audit the data against the data sheet and reference manual once NXP publishes them.                     | SUP-C3.2.1  |
| TCH-I2.2 | i.MX 937              | Started | v0.11 | Generate the Linux tree and System Manager configuration. Add an example manifest, a template and EDA checks.                                         | SUP-C3.2.2  |
| TCH-I3   | i.MX 952              | Full    | v0.11 | The data and an example manifest exist. Generate the Linux tree and the complete System Manager configuration through TCH-A.                          | SUP-C3.1    |
| TCH-I4   | STM32MP235            | Full    | v0.12 | The data and an example manifest exist. Generate the Linux tree and RIF configuration through TCH-A for the MP235 image.                              | SUP-C1.1    |
| TCH-I5   | STM32MP215            | Full    | v0.13 | The data exists. Add an example manifest with its snapshots, and generate the Linux tree and RIF configuration.                                       | SUP-C1.3    |
| TCH-I6   | STM32MP257 Cortex-M0+ | Full    | v0.14 | Accept the M0+ as a core with its own firmware, memory, interrupts and debug ring where the resolver rejects it today, and generate its startup code. | SUP-C1.2    |

## TCH-J Multi-chip projects

One manifest lists every chip, program and link of a project, and `csti` builds them together. Chips that Consortium supports keep all of
today's checks, and others are only built. The [plan](../toolchain/tch-j-projects.md) has the format, written out for three systems: STM32MP257 with
STSPIN32G4 and STM32WB, i.MX 95 with i.MX 93, i.MX RT1186 and MCX N94, and i.MX 952 with STM32MP215 and ESP32-C5.

- [ ] **J1 Topology and endpoints** _(unscheduled)_ Replace `[profile] chip` with `[topology]` and list programs under each chip, with their hardware tables in a file of their own if wanted. Build and stage build-only chips, PC tools and prebuilt images. Existing examples keep the same output.
- [ ] **J2 One pipeline** _(unscheduled)_ Plan all builds together. Pass an image to the program that embeds it, such as the first core of a dual-core microcontroller.
- [ ] **J3 Flash and run** _(unscheduled)_ Call the flashing or run tool a program names, such as `probe-rs`. Only on request, never during a build.
- [ ] **J4 Matched links** _(unscheduled)_ Declare a link between two cores once and generate matching code for both ends, over a bus or over memory that they share. Chip configuration stays in the application, as in [COM-C2](communication.md#com-c-wired-links).
- [ ] **J5 Several supported chips** _(unscheduled)_ Build several AMP chips, such as an i.MX 95 and an i.MX 93, from one project and check the links between them.
- [ ] **J6 Chip packs** _(unscheduled)_ Read a community data file that describes the cores, shared memory and mailbox of a microcontroller, such as i.MX RT1180, STM32H7x5 and H7x7 or ESP32-S3, and check memory links against it. These chips get no PAC, HAL or peripheral checks from Consortium.
- [ ] **J7 Update example** _(unscheduled)_ Show how Linux updates the firmware of another chip over their link, with `embassy-boot` on the other chip. Check the signature, and roll back if the new firmware does not reconnect. Run it on an STM32G4 board.
- [ ] **J8 Update crate** _(unscheduled)_ After J7 works, turn its messages into an optional `dfu` crate with a manifest section and a receiver trait for other chips.

The first user is the planned test fixture, with a tool on the PC and Embassy firmware on the board.
