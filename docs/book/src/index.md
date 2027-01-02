# Introduction

Some chips run Linux on one set of cores and real-time firmware on another. NXP's i.MX 9
and ST's STM32MP2 are examples. Linux handles the network, storage and screen. The
firmware reads sensors and drives motors on time. Both share the same memory, pins and
clocks.

Usually the two sides are separate projects. The message layout, the shared addresses, the
pin assignments and the device tree are written by hand in several places, and nothing
checks that they agree. A mistake often shows up only on the board.

**Consortium is a Rust framework for building both sides as one project.** You describe the
system once, and the `csti` tool checks it and generates the code that connects the parts.

## How a project works

A project has three parts:

- **`Consortium.toml`** names the chip and says which side owns each pin, peripheral and
  block of memory.
- **A shared crate** holds the Rust types that Linux and the firmware send to each other.
- **One crate for each side** holds your application and your firmware.

```text
Consortium.toml + shared types + your crates
                     |
             csti checks the system
                     |
      generated setup code and device tree
                     |
       Linux application + firmware in dist/
```

On each side, the generated `init` returns the peripherals and channels which that side
owns. Your code connects a channel and sends a value. It does not handle addresses,
interrupts or byte layouts.

## What you can do with it

- **Send typed messages** over shared memory, RPMsg, UART or CAN.
  See [Communication](content/reference/communication/index.md).
- **Find conflicts before you have a board**, in pins, clocks, memory and ownership.
  See [Toolchain](content/reference/toolchain/index.md).
- **Write async firmware** with drivers for the chip's peripherals.
  See [Support](content/reference/support/index.md).
- **Read firmware logs on Linux**, including panic messages.
  See [Debug output](content/reference/communication/index.md#debug-output).
- **Call a trusted application or add a user interface.**
  See [Expansion](content/reference/expansion/index.md).

## Is it a good fit?

Consortium fits a product that needs Linux and real-time control on one chip, with both
sides written in Rust. RPMsg also lets either side be a C program.

It fits less well if you only need a microcontroller, or if your chip is not in the list
below. It does not replace your board's Linux image. It adds an application, firmware and
device-tree changes to that image.

## Supported chips

| Chip      | Firmware core | Status                                           |
| --------- | ------------- | ------------------------------------------------ |
| STM32MP25 | Cortex-M33    | Runs on hardware                                 |
| i.MX 93   | Cortex-M33    | Runs on hardware                                 |
| i.MX 95   | Cortex-M7     | Runs on hardware                                 |
| STM32MP23 | Cortex-M33    | Tested without a board only                      |
| STM32MP21 | Cortex-M33    | Tested without a board only                      |
| i.MX 952  | Cortex-M7     | Tested without a board only                      |
| i.MX 91   | None          | Linux side only, tested without a board          |
| i.MX 937  | Cortex-M7     | Started: chip data and PAC only, no firmware yet |

Consortium is at an early stage, and its APIs still change between releases. The
[board results](dev/verification/index.md) list what has run on each board.

## Where to go next

- [Getting Started](content/guide/getting-started.md) creates a project and checks it.
- The [User Guide](content/guide/index.md) covers the manifest, the generated code and the build.
- The [Reference](content/reference/index.md) describes how each part behaves.
- The [Glossary](content/glossary/index.md) explains the terms.
