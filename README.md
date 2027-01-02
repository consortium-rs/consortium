# Consortium

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![host tests](https://github.com/consortium-rs/consortium/actions/workflows/host-tests.yml/badge.svg)](https://github.com/consortium-rs/consortium/actions/workflows/host-tests.yml)
[![linters](https://github.com/consortium-rs/consortium/actions/workflows/linters.yml/badge.svg)](https://github.com/consortium-rs/consortium/actions/workflows/linters.yml)
[![PAC](https://github.com/consortium-rs/consortium/actions/workflows/pac.yml/badge.svg)](https://github.com/consortium-rs/consortium/actions/workflows/pac.yml)
[![website](https://img.shields.io/badge/website-csti.dev-0b7285)](https://csti.dev)
[![book](https://img.shields.io/badge/book-book.csti.dev-0b7285)](https://book.csti.dev)

**One manifest for Linux and firmware.**

Some chips run Linux on one set of cores and real-time firmware on another. Consortium is
a Rust framework for building both sides as one project. You describe the system in
`Consortium.toml`, and the `csti` tool checks it and generates the setup code for each side.

> [!NOTE]
> Consortium is at an early stage. APIs still change between releases.

## What you can do

- **Send Rust types between Linux and firmware** over shared memory, RPMsg, UART or CAN.
  The channel code stays the same when you change the transport.
- **Check a design before you have a board.** `csti check` finds conflicts in pins, clocks,
  memory and ownership. `csti eda check` compares a KiCad netlist with the manifest.
- **Build and package both sides** with `csti build`: the Linux application, the firmware,
  device-tree changes and the files to deploy.
- **Write async firmware** on Embassy with drivers for GPIO, UART, SPI, I²C, CAN, ADC, PWM,
  timers and DMA.
- **Restart either side.** The other one notices and reconnects.
- **Read firmware logs on Linux**, including panic messages.
- **Call OP-TEE applications and connect a UI** built with WebKit or PocketJS. These are
  newer and less tested.

## What is supported

| Chip                 | Firmware core | Status                                           |
| -------------------- | ------------- | ------------------------------------------------ |
| STM32MP25            | Cortex-M33    | Runs on hardware                                 |
| i.MX 93              | Cortex-M33    | Runs on hardware                                 |
| i.MX 95              | Cortex-M7     | Runs on hardware                                 |
| STM32MP23, STM32MP21 | Cortex-M33    | Tested without a board only                      |
| i.MX 952             | Cortex-M7     | Tested without a board only                      |
| i.MX 91              | None          | Linux side only, tested without a board          |
| i.MX 937             | Cortex-M7     | Started: chip data and PAC only, no firmware yet |

Shared memory and RPMsg pass on all three chips that run on hardware. UART and CAN channels
have not been tested between two boards yet. See the
[test results](https://csti.dev/#boards) for each feature and board.

`csti` runs on Linux, macOS and Windows. A full build needs Linux and your board's kernel
source.

## Try it

You need neither a board nor a kernel tree to create a project and check its manifest:

```bash
cargo install csti
csti new my-soc --interactive
cd my-soc
csti check --emit resources
```

The last command lists what each side owns.
[Getting started](https://book.csti.dev/content/guide/getting-started.html) continues with
a full build.

## Example

Both programs use the same type and the same channel API. This is the Linux side:

```rust
#[consortium_runtime_app::main]
async fn main() -> Result<(), ConsortiumError> {
    let (_p, c) = init(Config::default())?; // generated from Consortium.toml
    let mut sensor = Transceiver::connect(c.SENSOR).await?;

    loop {
        let reading = sensor.recv().await.expect("reading");
        println!("{} m°C", reading.temperature_mdc);
    }
}
```

[`examples/`](examples/README.md) has complete projects.

## Learn more

- [Website](https://csti.dev): a tour, supported chips and test results
- [Book](https://book.csti.dev): guides and reference
- [Changelog](https://book.csti.dev/dev/changelog/index.html) and
  [roadmap](https://book.csti.dev/dev/roadmap/index.html)

## Contributing

Contributions are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md), and follow the
[Code of Conduct](CODE_OF_CONDUCT.md). Report vulnerabilities through
[SECURITY.md](SECURITY.md), not a public issue.

## License

[Apache License, Version 2.0](LICENSE). `consortium-data` also contains vendor data under
BSD-3-Clause. Unless you state otherwise, any contribution you intentionally submit is
licensed as above, with no additional terms.
