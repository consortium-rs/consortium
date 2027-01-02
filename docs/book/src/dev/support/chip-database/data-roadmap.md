# Data Roadmap

This review compares the [catalog requirements](prd.md) with
`crates/consortium-data` on 2026-12-25. The DB identifiers are local to
the catalog. A check marks a completed deliverable. **Partial** means
some required data exists but coverage or the model is incomplete.
**Missing** means the requested capability is absent.

No DB item has a cycle in the [2027 roadmap](../../roadmap/index.md). Fill a gap when a scheduled item needs it.
DB-4 is the likely first, for the clock choices in [TCH-C1](../../roadmap/toolchain.md#tch-c-resource-assignment).

## Delivery status

- [ ] **DB-1 · Missing** — No vendored SVD importer merges register semantics
      into the layouts. Five explicit read annotations in the i.MX 93 TRDC file
      are the only access overrides. Vendor licensing remains a prerequisite.
- [ ] **DB-2 · Missing** — All eight chip maps target controller cores.
      `database/soc/` gives the AP its instances and addresses, but not its GIC routes.
- [ ] **DB-3 · Partial** — Package sources, drawing revisions and pages,
      generator inputs and manual checks exist. Individual facts still lack
      uniform provenance, confidence and competing claims.
- [ ] **DB-4 · Partial** — Gate and mux data includes named PFD inputs.
      Root ceilings, PFD/DFS calculations, disconnected roots and rules still
      held in code prevent complete data-driven clock charts. Manual values depend on DB-3.
- [ ] **DB-5 · Partial** — Layout variants are shared across chips. Stable
      revision IDs, hardware versions and compatibility classes need the Phase 0 identity rules.
- [ ] **DB-6 · Partial** — Gate reset bits, TRDC domains and DMA requests exist.
      Standalone reset relationships, complete domain coverage and DMA capability
      records remain open. Manual claims depend on DB-3.
- [ ] **DB-7 · Partial** — Remoteproc records include Linux compatible strings
      and loader constraints. General peripheral bindings and reusable device-tree
      templates still depend on DB-2.
- [x] **DB-8** Done (2026-12-22). NXP package coordinates landed on 2026-12-22
      ([SUP-F1](../../stale/sup-f-configurator.md)). The 13 ST and NXP coordinate maps
      have matching [mechanical records](package-dimensions.md).
      `tests/packages.rs` checks bonding, ball counts, orientation, dimensions
      and the i.MX 95 FRDM board. KiCad footprint generation belongs to [TCH-D2](../../toolchain/tch-d-kicad.md#d2-footprints).

## What exists

| Database                                         | Content                                                                                                                                           | Source                                                                |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| `database/peri/` (322 i.MX 9, 107 STM32MP files) | Register blocks, offsets, fields and arrays, deduplicated by layout (`_v1`, then a per-family file only when the layout differs)                  | CMSIS headers (ST), MCUX headers (NXP), through `scripts/pac`         |
| `database/chip/` (8 dumps)                       | Per controller core: instances, bases, interrupt lines with their signals (including IRQSTEER), clock gates and roots, RIFSC entries, clock nodes | Same headers, annotated by `annotate_chips.py`                        |
| `database/soc/`                                  | Per chip: every instance once, with its base and block                                                                                            | The chip dumps, merged by `gen_soc.py`; the device header for i.MX 91 |
| `database/memory/`                               | Cores, memory regions with `visible` lists, security aliases, TRDC blocks, doorbell windows, `platform.scmi`                                      | Reference manuals and BSP sources, written by hand                    |
| `database/signal/`                               | Pads, signals, mux, packages and bonding, DMA requests                                                                                            | ST `open_pin_data`, MCUX `fsl_iomuxc.h` and eDMA headers              |
| `database/packages/`                             | Ball coordinates and mechanical dimensions                                                                                                        | Vendor workbooks, datasheets and package drawings                     |
| `database/platform/`                             | i.MX 937/95/952 System Manager resource names and slots                                                                                           | imx-sm, through `parse_sm_nxp.py`                                     |
| `scripts/pac/clock_topology.json`, code tables   | Clock root mux sources, STM32 flexgen and PLL rules, STM32 frequency ceilings                                                                     | Linux clock drivers, MCUX, imx-sm, RM0457                             |

Generated PAC inputs are rebuilt by `just pac-regen` from pinned submodules and checked by
`just pac-verify`; corrections are patches headed with their reason.

## Gaps

### Register behaviour (largest gap)

Register files primarily describe layouts.

| PRD needs                                              | Status                                                    | Source to fill it                                                    |
| ------------------------------------------------------ | --------------------------------------------------------- | -------------------------------------------------------------------- |
| Reset value and reset mask                             | Missing                                                   | Vendor SVD; the reference manual (RM) where SVDs are wrong or silent |
| Access (read-only, write-only, read-write)             | Partial (five explicit TRDC read annotations)             | SVD                                                                  |
| Side effects (write-1-to-clear, clear-on-read, toggle) | Missing                                                   | SVD `modifiedWriteValues`/`readAction`, often incomplete; RM text    |
| Enumerated field values                                | Missing (no enum blocks)                                  | SVD `enumeratedValues`; some CMSIS defines                           |
| Secure or privileged restrictions per register         | Missing (instance level only, from RIFSC/TRDC)            | RM                                                                   |
| `SET`/`CLR`/`TOG` aliases, overlapping registers       | Missing as relationships, flattened as ordinary registers | RM (e.g. i.MX `CLOCK_ROOTn_CONTROL` at +4h, +8h, +Ch)                |

No SVD is vendored in `submodules/` today.

### Chip topology

| Object                                              | Status  | Note                                                                                                                           |
| --------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Chip, family, cores, TRM link                       | Present | `memory/*.yaml`                                                                                                                |
| Die, package, marketed part number                  | Partial | Bonding is in `signal/` and geometry in `packages/`. Part-number rules are partly in code. The PRD lists this boundary as open |
| Instances, bases and interrupts per controller core | Present | Chip dumps                                                                                                                     |
| A-core instances, addresses, GIC interrupts         | Partial | `database/soc/` has the instances and addresses, no GIC interrupts                                                             |
| Address spaces and security aliases                 | Partial | `peripheral.aliases` and `visible` lists; no per-address-space mapping objects                                                 |
| Interrupt routes                                    | Partial | Controller cores, including IRQSTEER; no GIC side                                                                              |
| Bus topology                                        | Missing | Only TRDC memory blocks                                                                                                        |

### Pins

| Object                                     | Status  | Note                                         |
| ------------------------------------------ | ------- | -------------------------------------------- |
| Pads, signals, mux, DMA requests           | Present |                                              |
| Package bonding                            | Present |                                              |
| Ball coordinates                           | Present | ST and NXP in `packages/coordinates/` (DB-8) |
| Pad electrical options (drive, pull, slew) | Partial | Encoders in HAL code, not data               |

### Typed connections

| Connection                            | Status  | Note                                                                                                          |
| ------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------- |
| Clock gates per instance              | Present | RCC, LPCG and System Manager clock ids                                                                        |
| Clock topology                        | Partial | Root mux sources from Linux, MCUX and imx-sm; STM32 flexgen, PLL and timer-group rules in code                |
| Clock frequency ceilings              | Partial | STM32MP2 in code; i.MX 95/952 importable from imx-sm `ES_MAX_HZ_*`; i.MX 93 only in the RM's clock root table |
| PLL fractional outputs (PFD/DFS)      | Missing | Formula known (IMX93RM: VCO / (MFI + MFN / 5), each with a ÷ 2 output); not modelled                          |
| Unconnected clocks                    | Partial | WDOG3 (known from the RM, not in the data), WDOG5, EDMA5_2                                                    |
| Resets                                | Partial | STM32 reset bits appear inside gate records                                                                   |
| Power domains                         | Partial | i.MX 93 TRDC `power_domain`; the WAKEUPMIX/NICMIX rules behind `CFG0113` are in code                          |
| DMA                                   | Partial | Request lines present; controller and channel capabilities in HAL code                                        |
| Security controllers                  | Partial | RIFSC, TRDC and System Manager resources; no IOMMU                                                            |
| Linux bindings, device-tree templates | Partial | Remoteproc bindings in `memory/`, peripheral lookups in `consortium-cfg`                                      |

### Provenance and confidence

Outside the package records, provenance is mostly per file: the generator, the pinned submodule and each patch's
reason. The PRD wants a source location and a confidence value (`exact`, `derived`,
`inferred`, `conflicting`, `unverified`) for each property, and conflicting claims
kept rather than resolved silently (`consolidate_identical_imx9_peripherals`, for
example, ignores descriptions when it merges layouts).

The [clock checklist](../../verification/clock-rm-checks.md) already records this for
about twenty facts (source, RM section, confirmed or still open) and is the first
candidate to convert.

### Peripheral revisions

Revisions are deduplicated by layout, but have no stable identity, no version
string as data (the i.MX 952 MU's `VER` `0x0406_000F` is a code comment), no
compatibility class (documentation-only, codegen-compatible, breaking layout) and no
record of which chip uses which revision beyond the file-name convention.
