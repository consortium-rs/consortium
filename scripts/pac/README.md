# CMSIS Header Parsers

Python scripts to parse CMSIS C headers into chiptool IR YAML and chip descriptor JSON
files, and vendor pin-mux and DMA-request tables into per-family signal databases.

## Reproducible regeneration

Every committed PAC output is exactly what `just pac-regen` produces from the pinned
submodules, and `just pac-verify` fails when it is not. The pipeline, in order:

1. Apply vendor-header patches (`patches/<submodule>/*.diff`), stage the headers into
   `./data` (`prepare.sh`), and revert the patches.
2. Rewrite `crates/consortium-data/database/{chip,peri}/` from scratch with
   `parse_stm32.py` and `parse_nxp.py --all`.
3. Apply IR corrections (`patches/ir/*.diff`), before anything reads the chip dumps.
4. `annotate_chips.py` adds each peripheral's interrupt lines and clock gate to the
   corrected chip dumps.
5. `gen_soc.py` merges each family's dumps into one chip-wide peripheral list,
   `database/soc/<family>.json`. i.MX 91 has no dump, so its list comes from its header.
6. Rewrite `crates/consortium-data/database/signal/` with `parse_signals_stm32.py --all`
   and `parse_signals_nxp.py --all`, which match signals against that list.
7. `gen_interrupts.py` and `gen_peripherals.py` write the PAC interrupt tables and the
   HAL singleton maps; `gen_blocks.py` runs the pinned chiptool over the `BLOCKS` map.
8. Format the Rust (`rustfmt`), apply corrections to it (`patches/generated/*.diff`),
   and format the IR with `vp fmt`.

Correct the parsers where you can. Where you cannot — a register the header omits, an
API the HAL relies on that the IR folds away — add a patch whose header says why. A
patch is the diff from the raw pipeline output to the committed file, so regenerate,
edit, and capture it with `diff -u --label a/<path> --label b/<path>`.

`gen_blocks.py` refuses to run unless chiptool is the revision pinned by
`just setup-chiptool`, because chiptool stamps its revision into every file.

## Scripts

### `parse_stm32.py`

Parses STM32MP2 CMSIS headers (monolithic format).

**Usage:**

```bash
uv run --with pyyaml python scripts/pac/parse_stm32.py   # Parse every family
```

It parses every family at once because the register IR is written per layout,
not per family. MP25's CM33 header is the reference and writes `<block>_v1.yaml`.
MP23 and the CM0+ (the same die) may only omit registers and fields from it;
anything else fails the run. Each MP21 block whose layout differs, ignoring
descriptions, is written as `<block>_stm32mp21.yaml`. The generated ones are
listed in `gen_blocks.BLOCKS` as `<block>_stm32mp21` and mounted under the shared
module name behind the PAC's `stm32mp21` feature.

**Supported families:**

- `stm32mp21_cm33` → stm32mp215fxx_cm33.h
- `stm32mp23_cm33` → stm32mp235fxx_cm33.h
- `stm32mp25_cm33` → stm32mp257fxx_cm33.h
- `stm32mp25_cm0p` → stm32mp257fxx_cm0.h

**Parsing phases:**

1. Strip preprocessor conditionals (#if/#else/#endif)
2. Extract IRQ enum entries
3. Parse peripheral struct definitions
4. Parse bitfield macro definitions (\_Pos and \_Msk)
5. Extract base addresses and instance casts
6. Link structs to fieldsets
7. Emit YAML and JSON outputs

Fields that `chiptool check` would reject as overlapping are resolved while linking:

- A mask with gaps (`TIM_SMCR_TS` is bits 4-6 and 20-21) becomes a split field, whose
  `bit_offset` is a list of `{start, end}` ranges.
- Two names for exactly the same bits (an alias such as `PPSCTRL`/`PPSCMD`, or a value
  constant such as `VLC_VLANTAGREPLACE`) keep only the one the header defines first.
- A capture/compare mode register (`TIM_CCMRx`) keeps its output-compare fields, and
  its input-capture fields become a separate `<register>_INPUT` fieldset.

Errors in the header itself are fixed by a patch under `patches/STM32CubeMP2/`.

RIFSC, RISAB and RISAF use nested arrays from the CM33 headers. The parser records
their offsets and strides explicitly and links the vendor CID bitfields to their
registers, including the DMA channel's `CCIDCFGR`. `gen_peripherals.py` reads the
RIFSC indices from the pinned STM32CubeMP2 ResourcesManager headers and binds
them to the HAL singletons.

### `parse_nxp.py`

Parses NXP MCUX CMSIS headers (split format: PERI\_\*.h + COMMON.h).

**Usage:**

```bash
python scripts/parse_nxp.py --family imx93_cm33    # Parse one family
python scripts/parse_nxp.py --all                  # Parse all families
```

**Supported families:**

- `imx93_cm33` → MIMX9352_cm33 chip + MIMX9352_cm33_COMMON.h
- `imx95_cm7` → MIMX9596_cm7 chip + MIMX9596_cm7_COMMON.h
- `imx952_cm7` → MIMX9529_cm7 chip + MIMX9529_cm7_COMMON.h
- `imx937_cm7` → MIMX9375_cm7 chip + MIMX9375_cm7_COMMON.h (best effort, no public manual)

The i.MX 95 M7 header omits the ELE mailboxes. In `imx-sm/devices/MIMX95`,
`MIMX95_FSB.h` and `MIMX95_MU.h` give the FSB and MU_ELE0 addresses.
`parse_sm_nxp.py` uses these two anchors with `configtool/aonmix.cfg` to
derive the six windows. The i.MX 95 dump follows SM's `MU_Type` binding.
i.MX 952 keeps its MCUX `S3MU_Type` definitions and checks their addresses
against that device's own SM headers and slots.

`just pac-test` checks each profile listed in the memory YAML for M7
ownership of `MU_ELE5` and DDR coverage by both M7 and ELE. A chip singleton
does not grant access on the deployed board. ELE mailboxes are separate
from the MU5 doorbell used by SCMI. The two CM7 headers label IRQs 21–26
as reserved but describe Sentinel MU0–5 Side A. The parser recognizes only
those descriptions and checks the vector numbers against IMX95RM.

**Parsing phases:**

1. Parse all PERI\_\*.h files for register definitions
2. Parse bitfield macro definitions (\_MASK and \_SHIFT)
3. Parse COMMON.h for IRQ enum
4. Extract base addresses and instance mappings
5. Link chip includes to peripherals
6. Emit YAML and JSON outputs

### `parse_signals_stm32.py` and `parse_signals_nxp.py`

Read each vendor's pin-mux and DMA-request tables and write one
`crates/consortium-data/database/signal/<family>.json` per die family (`stm32mp21`,
`stm32mp23`, `stm32mp25`, `mimx91`, `mimx93`, `mimx937`, `mimx95`, `mimx952`). The two parsers differ only in what they
read; both emit the schema documented in `signal_db.py`, which also holds the shared
peripheral matching and the deterministic writer.

| Data         | STM32MP2                                                 | i.MX 9                                                           |
| ------------ | -------------------------------------------------------- | ---------------------------------------------------------------- |
| Pad → signal | `STM32_open_pin_data` MCU files (`STM32MP2*.xml`)        | `fsl_iomuxc.h`                                                   |
| Mux          | `GPIO-<version>_Modes.xml` (AF number)                   | `fsl_iomuxc.h` (mux, daisy, and pad-config registers)            |
| Packages     | MCU files (`Package=`; pads per package)                 | part numbers in `fsl_device_registers.h`; pads in the ball maps  |
| DMA requests | `stm32mp2xx_hal_dma.h`, `#if defined (LPDMA)` per family | `PERI_DMA.h`/`PERI_DMA4.h` (i.MX 93), `fsl_edma_soc.h` (i.MX 95) |

`function` is always the vendor's name; `peripheral`/`signal` are filled only when the
function belongs to a peripheral in that family's chip dumps, so A-core-only blocks
(i.MX `ENET1`, ST `FMC`) keep `null`. A duplicated request number is an error: fix it
with a vendor patch (see `patches/STM32CubeMP2/0002-*` and
`patches/mcux-devices-imx/0002-*`). `STM32_open_pin_data` is ST's BSD-3-Clause export of
the CubeMX pin database, pinned to the `STM32CubeMX-DB.*` tag it was cut from.

### `annotate_chips.py`

Adds two optional keys to every peripheral of every chip dump, in place:

- `irqs`: each NVIC line of that core the peripheral raises, as `{signal, name}`, where
  `signal` is the rest of the line's name after the peripheral's (`FDCAN1_IT1` → `IT1`,
  `DMA4_0_1` → `0_1`, `null` for a line named after the peripheral alone). Lines are
  matched by exact name, then by the longest `<peripheral>_` prefix, then by the
  family's `IrqTable` (aliases such as `FDCAN_CAL` → `FDCAN_CCU`, patterns such as
  `MU<n>_<A|B>` → `MU<n>_MU<A|B>`). Lines no peripheral of the map owns (core, debug,
  power, interconnect) are listed in the table as `unowned`. **A line that is neither
  stops the run**, so new vendor data is never dropped silently. Settle an alias from
  the vendor header's IRQ comment, not from the name alone.
- `clock`: the gate this core opens for the peripheral, by `kind`:

  | Kind   | Family      | Source                                              | Fields                                               |
  | ------ | ----------- | --------------------------------------------------- | ---------------------------------------------------- |
  | `rcc`  | STM32MP2    | each die's own CMSIS header (`RCC_TypeDef`, `_Pos`) | `register`, `offset`, `enable`, `reset`, `lp_enable` |
  | `lpcg` | i.MX 93     | MCUX `fsl_clock.h` (`clock_ip_name_t`)              | `index`, `offset` (`0x8000 + index * 0x40`)          |
  | `scmi` | i.MX 95/952 | imx-sm `devices/<SoC>/drivers/fsl_clock.h`          | `id` (`CLOCK_ROOT_<X> + CLOCK_NUM_SRC`)              |

  Every record carries `shared`: whether another peripheral of the same map uses the
  gate (STM32MP2 `ADC12`, `FDCAN`, HPDMA channels; i.MX 93's MU windows). A core whose
  map lacks the gate controller (the STM32MP25 CM0+ has no RCC) gets none. On
  i.MX 95/952 only peripherals with a clock root of their own get one; GPIO, LPIT,
  TPM1/3, WDOG, eDMA and MU run from bus roots.

The RCC layout is read per die because it differs: MP21 gates ADC1/ADC2 separately and
moves some registers relative to MP25.

### `test_output.py`

Checks every generated file (`just pac-test`, and CI's PAC job). For the signal
databases it enforces the schema `signal_db.py` declares, the same way for both
vendors: exact keys per record and per `mux` kind, unique packages/parts/pads,
every signal on a declared pad and listed once, AF and mux mode in range, register
addresses well-formed, the input-select pair set together, pad packages declared (or
`null` when the family lists none), one request number per DMA controller, and every
non-null `peripheral`/`signal` an exact split of `function` against that family's chip
dumps. Functions no dump names are reported per family, not failed.

For the chip dumps it checks `annotate_chips.py`'s output: every listed line exists and
appears once per peripheral, every unlisted line is one the `IrqTable` marks unowned,
clock records have their family's kind, every HAL-driven instance has a gate where the
core reaches the gate controller, and the i.MX 93 LPCG offsets match Linux's
`clk-imx93.c` (an independent source).

For the PAC crates it checks that every generated block with a per-die IR file
(`_mimx952`, `_mimx937`, `_stm32mp21`) has that die's module in `gen_blocks.BLOCKS` and is
mounted under the shared name in `peripherals/mod.rs`.

The clock annotator reads the extracted STM32MP21, STM32MP25, and i.MX93
topology in `scripts/pac/clock_topology.json`. STM32MP23 uses the MP25 clock table.
i.MX95 and i.MX952 get their named roots and SCMI IDs from the System Manager
headers. LPIT1 uses the shared `BUSAON` root. To refresh it from a Linux checkout after
header staging, run `python3 scripts/pac/clock_topology.py <linux>` and
`vp fmt scripts/pac/clock_topology.json`. Set `CONSORTIUM_TEST_KERNEL` to the
same checkout when running `just pac-test` to cross-check the extracted edges
with Linux and the staged MCUX header.

#### Disclaimer: `clock_topology.json`

`clock_topology.json` holds facts extracted from the Linux kernel, which is licensed
under GPL-2.0. `clock_topology.py` reads a Linux checkout supplied at regeneration time
(`drivers/clk/stm32/clk-stm32mp21.c`, `drivers/clk/stm32/clk-stm32mp25.c`, their
`include/dt-bindings/clock/` RCC headers, and `drivers/clk/imx/clk-imx93.c`) and
records only:

- clock node names, such as `ck_flexgen_12` and `bus_aon_root`;
- which root feeds each kernel clock or gate;
- the root indexes those names carry.

It copies no source code, comments, or other expression from those files, and the
repository does not bundle or vendor any Linux source.

`clock_topology.py` is Consortium's own code, written for this project and licensed,
like the rest of the repository, under Apache-2.0. It contains no Linux code: it
matches the drivers' clock-definition macros by name and keeps only the names and
edges listed above.

This is a mechanical extraction, not a clean-room one. A clean-room process keeps
whoever writes the result away from the source, and here the script reads the Linux
files directly. The project relies on the narrowness of what is extracted, not on
separation. The data describes how the
hardware is wired, and Consortium needs it to agree with the clock trees that Linux
and the boot firmware manage.

Consortium distributes this file, and the `clock_root` records `annotate_chips.py`
writes from it into `crates/consortium-data/database/chip/`, under the repository's
Apache-2.0 license. It does so on the basis that these are factual descriptions of
hardware, not copyrightable expression. This is the project's position, not legal
advice. If you redistribute Consortium and need certainty, review it yourself. If a
rights holder objects, open an issue: the data will be replaced with values taken
from the vendors' reference manuals and headers.

Clock names belong to the hardware vendors. Neither the Linux project, STMicroelectronics
nor NXP endorses this data. Check it against the reference manual before relying on it.

### `check_cubemx.py`

Local cross-check, never in CI (`just pac-check-cubemx`). Re-reads each STM32 family's
packages, pads, and pad signals from an installed STM32CubeMX database with the
pipeline's own `collect_pins`, and diffs them against the committed signal databases.
It prints both database releases, so a newer CubeMX than the pinned
`STM32CubeMX-DB.*` tag can be told apart from a parser bug. Nothing from CubeMX is
copied into the repository. Set `CUBEMX_DB` or pass `--db` for a non-default install.

### `gen_blocks.py`

Generates each PAC register-block module with chiptool from the IR file named in its
`BLOCKS` map, then runs `rustfmt`. Modules listed in `HAND_MAINTAINED` (STM32MP2
`timer`, i.MX 9 `dma`) are skipped; any other module missing from the map is an error.

### `common.py`

Shared utilities:

- Hex number parsing and evaluation
- Arithmetic expression evaluation
- Bitfield mask analysis
- YAML/JSON file writing
- C comment extraction

## Output Format

### Register YAML (`crates/consortium-data/database/peri/imx9/<periph>_<suffix>.yaml`)

Chiptool IR format with blocks and fieldsets. Shared i.MX9 blocks use `_v1`;
chip-specific blocks use `_mimx93` or `_mimx95`, and repeated numbered blocks
use `_n` in the stem:

```yaml
block/LPUART:
  description: Low Power UART
  items:
    - name: VERID
      byte_offset: '0x0'
      access: read-only
      fieldset: LPUART_VERID

    - name: DATA
      byte_offset: '0x1c'
      access: read-write
      array:
        len: 128
        stride: 4
      fieldset: LPUART_DATA

fieldset/LPUART_VERID:
  fields:
    - name: FEATURE
      bit_offset: 0
      bit_size: 16
      description: Feature Identification Number
```

### Chip Descriptors (`crates/consortium-data/database/chip/<CHIP>.json`)

Chip metadata with IRQs and peripheral mappings:

```json
{
  "name": "MIMX9352",
  "family": "imx93",
  "core": "cm33",
  "irqs": [
    { "name": "DAP", "value": 1, "description": "DAP interrupt" },
    { "name": "CAN1", "value": 8, "description": "CAN1 interrupt" }
  ],
  "peripherals": [
    {
      "name": "LPUART1",
      "base_address": "0x44380000",
      "block": "lpuart/LPUART",
      "irqs": [{ "signal": null, "name": "LPUART1" }],
      "clock": { "kind": "lpcg", "index": 52, "offset": 36096, "shared": false }
    }
  ]
}
```

`irqs` and `clock` are added by `annotate_chips.py`.

## Statistics

- **STM32MP registers:** 90 YAML files (4 families)
- **i.MX93 registers:** 72 YAML files
- **i.MX95 registers:** 227 YAML files
- **Chip descriptors:** 6 JSON files
- **Total:** 395 files

### Chip Coverage

| Chip      | Family    | Core | IRQs | Peripherals |
| --------- | --------- | ---- | ---- | ----------- |
| MIMX9352  | imx93     | cm33 | 202  | 154         |
| MIMX9596  | imx95     | cm7  | 246  | 379         |
| stm32mp21 | stm32mp21 | cm33 | 217  | 217         |
| stm32mp23 | stm32mp23 | cm33 | 245  | 233         |
| stm32mp25 | stm32mp25 | cm33 | 265  | 251         |
| stm32mp25 | stm32mp25 | cm0p | 26   | 0\*         |

\* cm0p variant in the header set doesn't define peripheral instances

## Requirements

- Python 3.14+ (matches the workspace `pyproject.toml` `requires-python`; run via
  `uv run --with pyyaml python scripts/pac/parse_stm32.py`)
- PyYAML
- Standard library: re, json, pathlib

## Development Notes

### Key Parsing Challenges Handled

1. **STM32 preprocessor conditionals**: Both Secure (\_S) and Non-Secure (\_NS) variants present; script merges both branches and prefers \_NS addresses.

2. **NXP address resolution**: Base address defines may reference other macros; script builds a symbol table for recursive evaluation.

3. **Bitfield field size calculation**: Both STM32 (\_Pos/\_Msk) and NXP (\_SHIFT/\_MASK) patterns require computing bit width from mask values.

4. **Array field handling**: Symbolic array counts (e.g., `TIMEOUT[LPUART_TIMEOUT_COUNT]`) resolved from local #define declarations.

5. **Reserved field tracking**: Gaps in register space tracked through byte_offset comments or explicit RESERVED fields.

### Edge Cases

- Registers with no bitfield macros are still emitted (fieldset references omitted)
- A few structs glue their qualifier onto `TypeDef` without an underscore (e.g.
  `FDCAN_GlobalTypeDef`); `normalize_block_name` maps the recognized ones to a canonical
  block name (`FDCAN`) so the block and its `FDCAN1..3` instances are emitted, and skips
  unrecognized variants
- Instance names with \_NS suffix normalized to canonical names in chip descriptors
- Multi-line struct definitions and comments handled via regex DOTALL mode
- Hex expressions with UL/u suffixes properly stripped and evaluated
