# TCH-B Configurator

_Tracked in the [roadmap](../roadmap/toolchain.md#tch-b-interactive-configuration). Continues `2026/SUP-F2`. The views it builds on
(clock tree, pinout and ownership grid) are done. Their design is in the [2026 plan](../stale/sup-f-configurator.md)._

The configurator edits a manifest from the CLI and from a web page. It is a view over the
[configuration pipeline](pipeline.md): the manifest text is the only state, and every picture is recomputed from it.

When TCH-B is done:

- `csti add`, `edit` and `remove` change a manifest without disturbing comments or order;
- a static web page opens a `Consortium.toml`, edits owners and pins, and saves the same bytes the CLI would write.
  The file never leaves the browser.

## Decisions

1. **Chip databases are not loaded per chip.** All families stay embedded, as in `csti`. See the [measurements](#measured-wasm).
2. **JSON comes from view types, not from `Serialize` on the IR.** A view is a small
   struct built from `&SystemIr`. The text, DOT and JSON renderers share it. The IR can
   then change without breaking consumers.
3. **Editing is Rust code.** The page sends an edit and receives new manifest text. The
   edit rules are then tested with `cargo test`, and `csti` can reuse them.
4. **An edit may produce an invalid manifest.** The result is recompiled and its
   diagnostics are shown. The configurator never changes a second entry to repair the
   first.
5. **The chip database project stays separate.** Its
   [PRD](../support/chip-database/prd.md) covers browsing chips. The configurator shows one manifest.

## B1 Manifest edits

_Files:_ `consortium-cfg/src/edit.rs`.

```rust
pub enum Edit {
    SetOwner { entry: ManifestPath, owner: VisibleCore },
    AssignPin { peripheral: String, signal: String, pad: String },
    SetPad { pin: ManifestPath, config: PadConfig },
    SetExpect { peripheral: String, expect: Option<u32> },
    AddEntry { table: OwnedTable, name: String, owner: VisibleCore },
    Remove { entry: ManifestPath },
}
pub fn apply(src: &str, edits: &[Edit]) -> Result<String, EditError>;
```

- Uses `toml_edit::DocumentMut`, which needs the crate's `display` feature.
- An existing key keeps its spacing and comment. A new key copies the spacing of its
  neighbours.
- `pin.sda = "PA2"`, `[peripheral.i2c1.pin]`, `pin = { sda = "PA2" }` and the table form
  with pad settings are all valid today, so each must be edited in the form it is in.
- Edits take the path from the grant's origin. Resource names are uppercase and manifest
  keys are usually not.

_Evidence:_ a test per edit and spelling. For every melt-pot manifest, an empty edit list
returns the same bytes, and setting an owner changes only that line.

## B2 CLI commands

`csti add i2c` guides the user through instance, DMA, pads and clock selection. `list`, `edit` and `remove` complete the set.
Each prompt has a flag, so a script can give the same answers and get the same bytes. The commands call B1 and never write TOML themselves.
Choices come from [TCH-C](../roadmap/toolchain.md#tch-c-resource-assignment) once C1 lands.

_Evidence:_ interactive and noninteractive runs with the same answers write identical manifests. Adding and then removing a peripheral
returns the original bytes.

## B3 The page

Needs B1 and B4.

`docs/configurator/`, a Vite+ package beside `docs/landing/`, deployed as a static site.

- It has the manifest text on one side and the clock, pinout and ownership views on the
  other. Every change to the text runs `inspect`. At 1.7–2.6 ms, no worker is needed.
- A click in a view selects the text that declared it, through the label's byte range.
- Editing covers owners, pin assignment, pad settings and clock expectations. IPC
  channels, memory windows and the chip are edited as text.
- Undo is a history of manifest texts.
- It opens and saves with the File System Access API where the browser has it, and with a
  file input and download elsewhere. Nothing is uploaded, and there is no analytics.

The page cannot read a kernel tree or run the preprocessor, so it lacks what `--linux`
adds: the board's own clocks, `CFG0111` and `CFG0809`. It states this beside the result
and gives the `csti check --linux` command.

_Evidence:_ `vp check` and `vp test`; then, in a browser, move a peripheral between cores
in each rich manifest, save, and confirm that `csti check` agrees and the diff is one
line.

## B4 Diagnostics in the browser

### Keep the WASM build working

Add `wasm32-unknown-unknown` to `rust-toolchain.toml` and a
`just check-cfg-wasm` recipe to CI. Check the library first, then the
binary below. Keep default features disabled on the memory
transport dependency so native UIO dependencies stay out of the browser.

### The WASM binary

The browser adapter is a binary target of `consortium-cfg`. It adds no workspace member.

Declare `consortium-cfg-wasm` as a `[[bin]]` target in
`crates/consortium-cfg/Cargo.toml`, with `path = "src/bin/wasm.rs"` and
`required-features = ["wasm"]`. Keep `wasm-bindgen` optional and scoped to
the WASM target. Gate browser-specific imports and exports by target and
provide a native entry point for host `--all-features --all-targets` checks.

The binary calls the existing compiler library and exports `inspect(source)`,
`apply(source, edits)` and `chips()` through `wasm-bindgen`. Use JSON strings
and keep no state between calls. On a panic the page recreates the module
and displays the error, retaining the user's manifest text.

Define a size-oriented `wasm` profile in the workspace root inheriting
`release`. Build the binary explicitly and run the matching `wasm-bindgen`
CLI with `--target web` on the resulting module for the static page.

```sh
cargo build -p consortium-cfg --bin consortium-cfg-wasm --features wasm \
  --target wasm32-unknown-unknown --profile wasm
```

_Evidence:_ compare the three rich manifests against native JSON snapshots
in Node, exercise all three exports in the browser and enforce the 1 MB
compressed module budget. Check that normal library builds omit the adapter
and native CLI builds do not require the WASM toolchain.

### `csti ui` (only if needed)

The native fallback provides the board data unavailable in the browser. Build it only if users need that while editing. It would serve the same page
on the loopback address, with `inspect` answered by the native pipeline.

### Measured: WASM

The original probe built `consortium-cfg` for `wasm32-unknown-unknown` after
disabling the memory transport's default features. That dependency setting
is now in the manifest. These measurements come from the probe that
compiled a manifest and rendered both text views. Recheck them against
the proposed browser binary.

| Measure                                    | Result                      |
| ------------------------------------------ | --------------------------- |
| Module size, with all six chip families    | 4.2 MB (470 KB with Brotli) |
| Imports from JavaScript                    | none                        |
| First compile (STM32MP25 rich manifest)    | 29.5 ms                     |
| Later compiles, median of 30, three boards | 1.7–2.6 ms                  |

Measured with `opt-level = "s"` and fat LTO, in Node on the development Mac. It does not
include the ball maps, JSON views or edit support this plan adds.

## Order and size

| Item | Needs  | Size   |
| ---- | ------ | ------ |
| B1   | —      | Medium |
| B2   | B1     | Medium |
| B4   | B1     | Small  |
| B3   | B1, B4 | Large  |

## Risks

- **Views that grow rules.** A check written in TypeScript would become a second source of
  truth. Any rule the page needs goes into `consortium-cfg` as a diagnostic.
- **JSON as a contract.** Once others read it, changes cost more. Until B3 ships, the
  output is documented as unstable.

## Open questions

- Should the pinout show A-core functions the manifest does not assign, read from the
  board tree with `--linux`? The BSP resolver already reads some of that data.
