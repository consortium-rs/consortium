# Toolchain Layer

The toolchain turns a `Consortium.toml` into checked, generated code and boot inputs, then builds and stages the endpoints.
It owns the manifest schema, the chip data, the compiler in `consortium-cfg`, the builder and the `csti` CLI.
See the [toolchain reference](../../content/reference/toolchain/index.md) for its use and [Architecture](../architecture.md) for its boundaries.

## Implementation

- [Configuration pipeline](pipeline.md) describes the compiler phases and emitted artifacts.
- [Chip data](../support/chip-database/index.md) describes the inputs shared with the HALs.

See [Toolchain assistance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/toolchain/assistance.md) for development checks.

## Active plans

The [Toolchain roadmap](../roadmap/toolchain.md) tracks the order.

- [TCH-A Yocto integration](tch-a-yocto-integration.md): complete Linux trees and boot files, built with the vendor's Yocto release.
- [TCH-B Configurator](tch-b-configurator.md): manifest edits from the CLI and a web page.
- [TCH-D KiCad](tch-d-kicad.md): symbols, footprints and schematic round trips.
- [TCH-J Multi-chip projects](tch-j-projects.md): one manifest and one build for every chip, program and link of a project.
