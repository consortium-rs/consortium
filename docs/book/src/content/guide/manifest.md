# Project Manifest

`Consortium.toml` is the source of truth for the complete system. Paths are resolved
relative to the manifest, while hardware names and address ranges are checked against
the selected chip database.

## A minimal shared-memory system

This i.MX95 fragment follows the current melt-pot reference layout:

```toml
[profile]
chip        = "mimx9596xvt"
shared      = "../shared"
deploy_root = "/opt/consortium"

[board]
devkit = "imx95-19x19-evk"

[endpoints]
linux = "./app"
cm7   = "./mcu"

[[ipc.channel]]
name          = "sensor"
doorbell      = "mu7"
pattern       = "memory"
primary       = "linux"
secondary     = "cm7"
party.linux   = { chan = 6, type = "Command" }
party.cm7     = { chan = 7, type = "SensorReading" }
config.memory = { base = 0x00480000, length = 0x4000 }
mtu           = 128
```

The `type` under each `party` is the message **sent by that party**. Generated Linux
code therefore exposes `sensor` as a transceiver that sends `Command` and receives
`SensorReading`; the CM7 sees the inverse. Its `chan` is the doorbell line used for that
party's outgoing direction.

`primary` and `secondary` select the shared-memory protocol roles. Current systems use
the Linux/A-core as primary and the firmware core as secondary.

## Sections

### `[profile]`

| Field           | Required | Meaning                                                                                    |
| --------------- | -------- | ------------------------------------------------------------------------------------------ |
| `chip`          | yes      | Full part number resolved through the chip database                                        |
| `shared`        | yes      | Crate containing IPC and other cross-boundary types                                        |
| `deploy_root`   | yes      | On-target installation prefix used when generating paths; the builder does not write there |
| `sysroot`       | no       | Linux target sysroot; overrides SDK environment variables                                  |
| `kernel_recipe` | no       | Yocto kernel recipe name used to generate a `.bbappend`                                    |
| `time_driver`   | no       | Timer instance, or `systick`, for the firmware Embassy time driver                         |
| `workspace`     | no       | `nested` (default): each endpoint has its own `target/`; `unified`: one Cargo workspace    |

Omit `time_driver` to use the family default (TIM2 on STM32MP2 or LPIT1 on i.MX9).
The current implementation also accepts the default by name, such as
`time_driver = "tim2"`. Other timers require clock-derived rates.
`time_driver = "systick"` backs every controller core's driver with its own SysTick,
which needs no peripheral (not yet on i.MX 95/952). A controller core with no supported
timer, such as the STM32MP25 CM0+, uses its SysTick and emits a note. `true` and
`false` are rejected: every controller core gets a time driver.

For SysTick, **use optimization level 2 even in debug builds** when the image
fits. The driver accounts for elapsed cycles and programs the next reload in
software. Compiler optimization affects how long that work takes and how soon
the executor can poll a woken task. On the STM32MP257F-DK, enabling level 2
reduced the measured 1 s period from 1.039068 s to 1.006701 s with the same
driver. Measure latency on the target before relying on a deadline.

Set this in the firmware's Cargo workspace root. Debug information and debug
assertions remain enabled by default.

```toml
[profile.dev]
opt-level = 2
```

With `workspace = "unified"`, every endpoint crate is a member of one Cargo workspace
rooted beside `Consortium.toml`, which must then hold a root `Cargo.toml` with a
`[workspace]` table. The melt-pot examples use `nested`.

### `[endpoints]`

This table maps runtime endpoint names to crate roots. Names must be visible on the
selected chip. Every IPC party needs a matching endpoint unless it is a foreign
[RPMsg](#rpmsg) peer.
The conventional application name is `linux`; controller names include `cm33` and
`cm7` according to the chip.

### `[[ipc.channel]]`

Choose `pattern = "memory"` for shared memory or [RPMsg](#rpmsg) for a Linux-hosted virtio bus.
The fields below describe the memory pattern. For a dedicated UART or CAN controller,
see [wired endpoints](#wired-endpoints).

| Field                   | Meaning                                                       |
| ----------------------- | ------------------------------------------------------------- |
| `name`                  | Uppercase singleton field under the generated `Channels`      |
| `doorbell`              | Chip database doorbell, such as `ipcc1` or `mu7`              |
| `primary`, `secondary`  | Endpoints participating in the descriptor handshake           |
| `party.<name>`          | This party's outgoing doorbell channel and Rust message type  |
| `config.memory`         | Physical shared region containing the descriptor and slots    |
| `config.cache`          | Cache the controller-side mapping; defaults to `false`        |
| `config.ack`            | Wire acknowledgement doorbell lines; defaults to `false`      |
| `party.<name>.ack_chan` | This party's acknowledgement line; required with `config.ack` |
| `mtu`                   | Maximum encoded payload size in bytes                         |
| `codec`                 | `postcard` by default; `prost` and `rkyv` are also supported  |

Message types must exist in the `[profile].shared` crate and satisfy the selected
codec. The region must be large enough for the descriptor and both directional slots.

#### RPMsg

Linux hosts the bus. The controller runs the remote firmware. Use a dedicated
mailbox block and a BSP that assigns both vrings and the buffer pool to the
remoteproc node. The supported combinations are STM32MP25 CM33 with `ipcc1`,
i.MX 93 CM33 with `mu1` and i.MX 95 CM7 with `mu7`.

```toml
[[ipc.channel]]
name = "sensor"
pattern = "rpmsg"
primary = "linux"
secondary = "cm33"
doorbell = "ipcc1"
party.linux = { type = "Command" }
party.cm33 = { type = "SensorReading" }
mtu = 256
```

Each party declares the type it **sends**. Set `foreign = true` inside at
most one party declaration to exchange untagged payloads with external
software. Keep its type and omit its path from `[endpoints]`. For example,
use `party.cm33 = { type = "SensorReading", foreign = true }` and set
`config.service = "vendor-echo"` for an external echo service. The MTU
limit is 495 bytes between Consortium endpoints or 496 with a foreign peer.

- `config.service` defaults to `"rpmsg-raw"` for generated firmware and
  is required for foreign firmware. Use 1–31 bytes without NUL.
- `config.address` selects a unique remote address below 1024 other than 53.
  Generated firmware assigns omitted addresses in channel name order from
  `0x100`, skipping explicit addresses. With foreign firmware, omit the
  address only if the service name is unique on that remote.
- `[remoteproc.cm33]` (or `[remoteproc.cm7]`) accepts `index = 0` for
  Linux's `remoteproc0`. Change the index to match the board.
- Omit `chan`, `ack_chan`, `config.memory`, `config.buffers`, `config.cache`
  and `config.ack`. Linux manages the rings and buffers. Run `csti check`
  with `--linux` to check the selected board's reservations.

See [connecting the generated channel](../reference/communication/index.md#rpmsg).

### Wired endpoints

Use one `[[ipc.wired]]` per dedicated MCU peripheral. Declare its clock, owner
and pins under the usual clock and peripheral tables. The peer can live on
another board. Enable `ipc-uart` or `ipc-can` on `consortium-runtime-mcu` and
keep the `consortium-ipc-memory` endpoint dependency. Generated `init()` binds
interrupts, allocates static buffers and consumes the driver and any RX DMA
channel. The returned `Peripherals` omits those resources.

```toml
[[ipc.wired]]
name = "serial"
peripheral = "lpuart2"
role = "secondary"
tx = "SensorReading"
rx = "Command"
mtu = 128
config = { pattern = "uart", chan = 7, baud = 115_200 }

[[ipc.wired]]
name = "bus"
peripheral = "can1"
role = "primary"
tx = "Command"
rx = "SensorReading"
mtu = 128
config = { pattern = "can", tx_id = 0x220, rx_id = 0x221, bitrate = 500_000 }
```

Use opposite roles and swap the local `tx` and `rx` message types at the peer.
Match the codec (default `postcard`) and payload MTU (16–65,535 bytes).
The role orders the types in the hello fingerprint. Connect each endpoint
independently with [the channel token](../reference/communication/index.md#wired-links).

- UART uses 8N1 and a shared byte-sized `chan`. Set `rts_cts = true` only
  with both pins routed. Omit `dma` for interrupt-driven reception. For
  continuous RX, add `dma = { channel = "dma3_ch19", memory = { base = 0x00488000, length = 1024 } }`
  inside the UART config on i.MX 93. Assign the DMA channel to the same
  core. Select DMA-accessible SRAM and reserve an aligned power-of-two
  window of 64–16,384 bytes. Keep the uncached MPU mapping in effect.
  STM32 reserves the first 32 bytes for a link node. Check the board's
  DMA request route and memory permissions before use.
- CAN uses different TX and RX identifiers. Reverse them at the peer.
  The default is classic CAN with standard 11-bit identifiers. Set
  `extended = true` for 29-bit identifiers. Supplying `data_bitrate`
  selects CAN FD. Match both rates at the peer. The controller filters
  the RX identifier into its FIFO and the transport checks it again.

Complete compile examples are in
[i.MX 93](https://github.com/consortium-rs/consortium/blob/main/examples/imx93/ipc-wired/Consortium.toml)
and [STM32MP25](https://github.com/consortium-rs/consortium/blob/main/examples/stm32mp25/ipc-wired/Consortium.toml).
Check pin availability, transceivers and termination on your board.

### `[dbg]` and `[dbg.<core>]`

Linux hosts decoding. Each controller selects one backend. Omitting
`backend` selects the coherent memory ring.

```toml
[dbg]
mode = "auto"

[dbg.cm7]
memory = { base = 0x00484000, length = 0x2000 }
mtu    = 64
```

`auto` generates background readers that forward decoded `defmt` frames to `tracing`.
`interface` exposes the readers for application-managed polling and decoding.

For `backend = "rpmsg"`, replace `memory` with `link` naming an existing
Consortium RPMsg channel on the same core. An optional `address` reserves
a distinct endpoint below 1024, excluding 53. Set `mtu` to 1–255 encoded
bytes. See [debug output and migration](../reference/communication/index.md#debug-output).

### `[board]`

Choose one source. For a development kit, select a registered preset matching
`profile.chip`. The preset selects the source in the vendor kernel checkout
passed to `csti build --linux <DIR>`, the preferred remoteproc label and the
boot configuration for that board.

```toml
[board]
devkit = "imx95-15x15-frdm"
```

| Chip                  | Registered presets                                                 |
| --------------------- | ------------------------------------------------------------------ |
| STM32MP21, MP23, MP25 | `stm32mp215f-dk`, `stm32mp235f-dk`, `stm32mp257f-dk`, respectively |
| i.MX 91               | `imx91-11x11-frdm`                                                 |
| i.MX 93               | `imx93-11x11-frdm`                                                 |
| i.MX 95               | `imx95-15x15-frdm`, `imx95-15x15-frdm-rpmsg`, `imx95-19x19-evk`    |
| i.MX 952              | `imx952-evk`                                                       |

For a custom board, including an unregistered vendor board, specify the DTS file and optional include directories.
Relative paths start beside `Consortium.toml`. The preprocessor searches
`include_dirs` in order before the kernel include directories.

```toml
[board]
dts = "hardware/controller.dts"
include_dirs = ["hardware/include"]
```

When migrating `[profile] devkit` or `[dts] base`, use `[board] devkit` for
a listed preset and `[board] dts` with a file path for all other boards.
Remove the old keys and the entire `[dts]` table. Omit `[board]` to use the
generic SoC source.

The build emits `consortium.dtsi`, which holds Consortium's
reserved memory, UIO nodes, doorbell and remoteproc edits, and a complete
`<board>-consortium.dts` with those edits applied to the resolved board tree.
The build compiles this source into a DTB. To keep your own board build instead, add
`#include "consortium.dtsi"` at the end of your board `.dts`.

### `[peripheral.<name>]`

```toml
[peripheral.lpi2c1]
owner     = "cm7"
secure    = false
frequency = 100000
pin.sda   = { pad = "I2C1_SDA", bias = "pull-up", drive = "open-drain" }
pin.scl   = "I2C1_SCL"

[clock.lpi2c1]
rate = 24_000_000
```

Controller-owned peripherals become uppercase singleton fields under the generated
`Peripherals` value (`p`). The
current generated singleton path supports non-secure peripherals; `secure = true` is
rejected. Required clocks, frequencies, pins, and interrupt metadata depend on the
driver and chip database.

`pin.<signal> = "<pad>"` uses the vendor's names on both sides: the signal as the
datasheet's alternate-function table spells it after the instance (`sda`, `tx`; i.MX
LPSPI has `sin`/`sout`, not `miso`/`mosi`), and the pad as the vendor names it
(`PA2` on STM32MP2, `I2C1_SDA` or `UART1_RXD` on i.MX). Validation checks that the
pad can carry `<INSTANCE>_<SIGNAL>`, that it is bonded out in the package your
`[profile] chip` part number implies (`stm32mp257fak3` is the VFBGA424 part; a shorter
chip name skips this check), and that no pad is assigned twice. The error for a pad
that cannot carry the signal lists the pads that can.

I2C and LPI2C `scl` and `sda` pads default to `drive = "open-drain"` for both
bare pad names and pin tables. An explicit `drive` takes precedence. Pull-ups
depend on the board. Set `bias = "pull-up"` on each line that needs an internal
pull-up.

A pin table can also select `speed` (`low`, `medium`, `high`, or `very-high`),
`schmitt`, and family-specific `vendor.dse`. The resolver checks which settings
the chip supports. With `--linux`, enabled BSP pinctrl consumers also reserve
their pads and appear in conflict diagnostics. When the generated device tree
disables a controller assigned to firmware, its Linux pinctrl states release
their pads. Any other enabled consumer of those pads still causes a conflict.
Check the devices attached to a bus before transferring it to firmware.

Bus devices belong under `[peripheral.<bus>.device.<name>]`. An SPI device uses
`cs = { pin = "PA1" }` or `cs = { hw = 0 }` and can specify `mode`, `bit_order`,
`frequency`, and `cs_active`. An I2C device uses `address`, and an I3C device uses
`static_address` and/or `pid` with an optional `assigned_address`. A UART can
have one device with optional `baud` and `max_baud`. Linux devices can specify
`compatible`. Timers can declare `function`, and ADCs and DACs can name indices
with `channel.<name> = <index>`.

### Clock expectations and board inputs

Use `clock = { expect = 64_000_000, tolerance = 640_000 }` to check the board's
kernel clock for a controller-owned peripheral. A rate request or pinned source
on a controller peripheral is `CFG0811`. `frequency` sets the driver's bus rate.
Rates, frequencies, and tolerances use integer hertz.

Use `[clock.<node>]` to describe a board clock. For example, a STM32MP2 board
that runs flexgen channel 9 from the 64 MHz HSI with a divide-by-two uses

```toml
[clock.ck_flexgen_09]
source = "hsi"
div = 2
```

A board node with `rate = 32_000_000` records a stated rate for use when the
clock chain is unknown. STM32MP2 generated `init()` installs the clock snapshot
and checks live RCC rates. Use `check = false` to skip an entry's runtime check
or set the generated `Config::clock_check` to `ClockCheck::Off`.

Declare an external STM32MP2 oscillator under `[clock.hse]` or `[clock.lse]`.
For example, `rate = 32_000_000` and `mode = "crystal"` describe an HSE crystal.
A declaration must agree with the selected BSP. The i.MX `OSC24M` input defaults
to 24 MHz. Use `[clock.msi]` with `freqsel = 0` (4 MHz) or `freqsel = 1`
(16 MHz) to record the board's MSI setting on STM32MP23 or STM32MP25.
STM32MP21 uses 16 MHz MSI.

Use `csti check --emit clocks` to inspect rates and accuracy ranges. Add
`--format dot` for a Graphviz graph of the same tree, and render it with
`dot -Tsvg`. A known
range outside the expected range is an error when they do not overlap. Partial
overlap or an unbounded internal clock raises `[lints].imprecise_clock`, which
defaults to `warn` and accepts `allow` or `deny`.

### `[gpio]`

Declare each GPIO by pad. On i.MX, GPIO uses in the same port must have the
same owner. On STM32MP2, pins on a port can have different owners and each
EXTI line can serve one interrupt-enabled pad.

```toml
[gpio]
PA1 = { owner = "cm33", name = "status", mode = "output", initial = "inactive" }
PC2 = { owner = "ap", name = "stop", active = "low", use.key = { code = "KEY_ESC", debounce = 20 } }
PH5 = { owner = "ap", name = "ready", mode = "output", initial = "inactive", use.led = {} }
```

A controller pin can use `input`, `output`, `flex`, or `analog` mode. An AP pin
with no consumer contributes its name to Linux’s `gpio-line-names`. On STM32MP2,
`use.key` creates a Linux GPIO key with an implicit interrupt and an optional
debounce interval in milliseconds. `use.led = {}` creates a GPIO LED using the
pin’s name and polarity. Set `mode = "output"` and `initial = "active"` to
turn it on at probe. The default is off.

### `[executor.<name>]`

Each entry runs an Embassy `InterruptExecutor` on a controller core. Its tasks run
from the vector of `interrupt`, which the executor pends in software, so they preempt
the thread-mode executor and every vector of lower priority.

```toml
[executor.fast]
core      = "cm33"
interrupt = "SPI8"
priority  = 0x40
```

| Field       | Meaning                                                                 |
| ----------- | ----------------------------------------------------------------------- |
| `core`      | Controller core that runs the executor                                  |
| `interrupt` | The core's interrupt, named as the chip HAL's `Interrupt` enum names it |
| `priority`  | NVIC priority byte; lower is more urgent. Generated vectors use `0x80`  |

Pick the line of a peripheral that no core, doorbell, GPIO edge or the time driver
uses, and that is not steered through IRQSTEER; anything else is `CFG1001`. Generated
code owns the vector and sets the priority in `init()`. The firmware starts the
executor and spawns onto the returned `SendSpawner`:

```rust
let spawner = executors::fast();
spawner.spawn(control_loop().unwrap());
```

The firmware crate enables `embassy-executor`'s `executor-interrupt` feature. Tasks
spawned on it must be `Send`.

### `[lints]`

Set `suspend_unsupported` to `allow`, `warn` (the default), or `deny` to control
the diagnostic for AP pin assignments that need generated suspend support.

For `csti eda check`, `bus_swap` warns about direct SCL/SDA or MOSI/MISO
connections and `unused_function` warns when the symbol selects a function
on an unassigned pad. Both accept `allow`, `warn` (default) and `deny`.
To permit an intentional tie, list the exact exported net name, including
its sheet prefix. The default list is empty.

```toml
[lints]
bus_swap = "warn"
unused_function = "deny"
allowed_ties = ["/TEST_LOOPBACK"]
```

### Optional `[tee]` and `[hmi]`

`[tee]` contains the OP-TEE trusted application's UUID. `[hmi]` selects `cog` or
`pocket`, its display backend, source directory, and build output. Pocket additionally
requires an `app` entry name; it supports `wayland` and `headless` today, not `drm`.
The logical viewport defaults to 480 × 272 and can be set under `[hmi.logical]`.

## Validation

The configuration pipeline validates the following constraints.

- chip-visible processors, peripherals, and doorbells;
- doorbell channel bounds and duplicate use;
- shared and debug region bounds, overlap, and MPU alignment;
- endpoint presence and peripheral ownership;
- peripheral pin assignments against the chip's pin-mux data; and
- HMI engine/backend combinations.

Treat validation failures as contract errors. Fix the manifest or chip data instead of
bypassing the generated types with raw addresses.
