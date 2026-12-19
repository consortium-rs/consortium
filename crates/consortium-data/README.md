# consortium-data

Static chip data for Consortium, embedded at compile time: chip-family databases,
per-core chip dumps, and extracted peripheral register definitions.

## Place in the architecture

**Toolchain.** The manifest schema and the facts the rest of the toolchain resolves a
manifest against. It runs on the build host and links into no target, and it depends
on no workspace crate (its dev-dependency on `consortium-pmi-scmi` is a test that checks
the SCMI shared-memory records against the agent's minimum window). Its interface with the other layers is its output:
the schema users write and the tables generated code is lowered from.

See the [architecture](../../docs/book/src/dev/architecture.md) for the layers and their rules.

## Why it is embedded rather than read from disk

`csti` is installed as a binary and run from a user's project directory, which has no
`database/` in it. Chip YAML and JSON are compiled in through `include_str!`. Linux
device-tree sources are read from the checkout passed to `csti build --linux` and are
not part of this crate.

The cost is binary size and a full rebuild on every data change. For a build tool
that has to work from an arbitrary directory, that is the right trade.

## What each module resolves

| Module     | Source                   | Answers                                                                                                |
| ---------- | ------------------------ | ------------------------------------------------------------------------------------------------------ |
| `database` | `database/memory/*.yaml` | What does this chip _family_ offer — coprocessors, memory regions and aliases, peripherals, doorbells? |
| `chipmap`  | `database/chip/*.json`   | What can _one core_ reach — peripheral MMIO bases and NVIC numbers?                                    |

### The database/chipmap split matters

A family database says the chip **has** an LPUART2. A chip map says **this core** can
see it.

Because there is one JSON file per core, the set of peripherals in a core's file _is_
the set that core can reach — which is exactly the filter `consortium-cfg` applies
when validating `[peripheral.<name>] owner`. No separate allow-list is maintained.

### One source, three consumers

The same chip dumps also feed `scripts/pac/gen_interrupts.py` and
`scripts/pac/gen_peripherals.py`, which generate the PAC's interrupt tables and the
chip HAL's peripheral singleton map:

```text
database/chip/*.json
  ├─► chipmap (this crate)          → consortium-cfg validation + codegen
  ├─► gen_interrupts.py             → consortium-pac-*/src/interrupts/
  └─► gen_peripherals.py            → consortium-hal-*/src/peripherals/
```

That shared origin is what keeps a HAL singleton, a PAC interrupt number, and a
validated manifest in agreement. Diverging them by editing one output is the failure
mode this arrangement exists to prevent.

## Layout and size

| Directory          | Size   | Contents                                  |
| ------------------ | ------ | ----------------------------------------- |
| `database/memory/` | ~28 K  | Hand-maintained chip-family YAML          |
| `database/chip/`   | ~280 K | Generated per-core JSON dumps             |
| `database/peri/`   | ~14 M  | Extracted peripheral register definitions |

## Generated and imported data

**Treat everything under `database/` as generated or vendored, not authored.** Change
the generation workflow — the `just pac-*` recipes and `scripts/pac/` — rather than
editing a large data file by hand. A hand-edit to a chip dump will be silently
reverted by the next generator run, and in the meantime it desynchronizes the PAC and
HAL that read the same file.

This crate also owns the schema both inputs deserialize into: `config` (the
`Consortium.toml` manifest, re-exported by `consortium-cfg`) and `database` (what a chip
family offers). Both are types and `serde` derives only; anything with behaviour belongs
in `consortium-cfg`.

## License

Apache-2.0. See [LICENSE](../../LICENSE). The signal databases also carry
BSD-3-Clause vendor notices; see [NOTICE](NOTICE).

The `clock_root` records in the chip dumps come from
`scripts/pac/clock_topology.json`, which lists clock node names and parent edges
extracted from the Linux kernel's clock drivers. No Linux source is included. See
the [disclaimer](../../scripts/pac/README.md#disclaimer-clock_topologyjson) for the
basis on which they are distributed.
