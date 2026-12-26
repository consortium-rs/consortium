# Getting Started

This chapter has two paths: a fast host-side contributor check, and a complete SoC
build. Use the first to explore the framework without hardware.

## Requirements

The workspace requires Rust 1.87 or newer and `just`. The setup recipe installs the
additional Rust targets and development tools used by the repository:

```bash
just init
just setup
```

Run `just` at any time to list the current recipes. On Linux, the main host check is:

```bash
just check
```

Run `just test <area> host` to check one part of the workspace. Omitting
`host` selects the same suite.

| Area            | Coverage                                                             |
| --------------- | -------------------------------------------------------------------- |
| `kernel`        | Core contracts, doorbells, codecs, IPC derives and shared HAL traits |
| `toolchain`     | Data, configuration, builder and CLI                                 |
| `support`       | Chip HALs, SCMI and CMSE                                             |
| `communication` | Memory, UART, CAN and debug logging                                  |
| `expansion`     | TEE and HMI, including Cog/WPE                                       |
| `composition`   | Runtime entry macros, app and MCU runtimes, shared example messages  |
| `maintenance`   | Python release, publishing and Rust update scripts                   |

Use `just test expansion tee` or `just test expansion hmi` to run one subset.
NPU and CRY are planned and have no host suites yet. Cross-target commands
retain their subsystem names, for example `just test ipc m7`.

On macOS run Rust suites in the full Linux image and Python tests directly
on the host.

```bash
just linux-image-full
just linux-full 'just test kernel host'
just linux-full 'just test communication host'
just test maintenance host
```

## Tour the reference project

`examples/melt-pot/` contains equivalent systems for STM32MP25, i.MX95, and i.MX93.
Each has:

```text
Consortium.toml   whole-system configuration
app/              Linux application endpoint
mcu/              real-time firmware endpoint
ta/               optional OP-TEE trusted application
../shared/        message types shared by both processors
website/          optional Cog/WPE frontend
```

Start with `examples/melt-pot/stm32mp25/Consortium.toml` or
`examples/melt-pot/imx95/Consortium.toml`. These manifests track the current builder and
chip databases.

The app and firmware build scripts [generate endpoint modules automatically](build-and-deploy.md#endpoint-generation-and-editor-setup).
Install `csti` on the editor host and keep Cargo build scripts enabled.
Use `csti check` to check both processors together. The shared crate remains
an ordinary workspace member and can be checked independently.

## Build the complete example

The complete pipeline needs a Linux environment and the target-facing dependencies
used by the selected HMI and TEE configuration. From a prepared Linux host:

```bash
cargo run -p csti -- build \
  --linux /path/to/linux \
  --manifest examples/melt-pot/imx95/Consortium.toml \
  --dist dist/imx95 \
  --release \
  --skip-tee-sign
```

On macOS, the repository's full Linux image supplies the Linux-only dependencies:

```bash
just linux-image-full
just linux-full 'cargo run -p csti -- build --linux /root/linux --manifest examples/melt-pot/imx95/Consortium.toml --dist dist/imx95 --release --skip-tee-sign'
```

`--linux` is required: it points at a kernel checkout that supplies the board DTS and
dt-bindings. The Linux container mounts one at `/root/linux`.

`--skip-tee-sign` is useful on development machines without OP-TEE signing keys. It
still builds the trusted application and stages its unsigned ELF.

The command creates a local staging tree; it does **not** copy files to a board or
modify a live target. Continue with [Project Manifest](manifest.md) before adapting the
example, then read [Build and Deployment](build-and-deploy.md) for the output layout.

## Read the book locally

```bash
mdbook serve docs/book/
```

The development server prints the local URL and rebuilds the book when Markdown files
change.
