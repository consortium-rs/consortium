# TCH-J Multi-chip projects

_Tracked in the [roadmap](../roadmap/toolchain.md#tch-j-multi-chip-projects). Design only, nothing here is implemented._

One manifest describes every chip, program and link in a project, and one `csti build` builds them all. Consortium knows some of the
chips in detail. Others it only builds for.

When TCH-J is done:

- **J1:** a manifest lists its chips and the programs on each, and `csti` builds and stages them;
- **J2:** all builds go through one pipeline, and a program can embed another one's image;
- **J3:** `csti flash` and `csti run` call the tool a program names;
- **J4:** a link between two cores is declared once, and both ends get matching code;
- **J5:** a project can hold several chips that Consortium supports, each with its own hardware description;
- **J6:** a community chip pack can describe a microcontroller with several cores, so that `csti` checks the memory they share;
- **J7:** an example updates the firmware of another chip over their link;
- **J8:** a crate takes over that update, if the example proves useful.

## The format

```toml
[profile]
shared = "./shared"

[topology]
main = { chip = "stm32mp257fak3", deploy_root = "/opt/consortium", hardware = "./main/hardware.toml" }
esc  = { chip = "stspin32g4", support = "build" }

[endpoints.main]
linux = "./main/app"
cm33  = "./main/mcu"

[endpoints.esc]
cm4 = { path = "./esc", target = "thumbv7em-none-eabihf" }
```

| Section            | Holds                                                                                 |
| ------------------ | ------------------------------------------------------------------------------------- |
| `[topology]`       | Every chip, under a name the project chooses. `main.cm33` then names a core           |
| `[endpoints.main]` | The program on each core of that chip                                                 |
| `[bus.<name>]`     | A wire between chips: its kind, its speed and the controller each chip connects to it |
| `[[ipc.channel]]`  | A link between two cores, on one chip or across a bus                                 |
| `hardware.toml`    | Pins, clocks, peripherals, GPIO and debug rings of one chip                           |

### Support levels

| Entry                           | `csti` does                                                                                     |
| ------------------------------- | ----------------------------------------------------------------------------------------------- |
| A chip Consortium supports      | Everything it does today: resource checks, generated code, device trees, grants and Yocto files |
| A chip with `support = "build"` | Builds and stages its programs and generates its link code. Never checks its hardware           |
| `"host"`                        | The same as `build`, for programs on the PC that runs `csti`                                    |

An unknown chip is an error until the manifest says `support = "build"`. A typo in a part number must not turn the checks off.
On such a chip the part number is a label, and core names are free. `csti check` prints the level of each chip.

### Names

- A core is `chip.core`: `"main.cm33"` in a value and `party.main.cm33` in a key. Names use letters, digits, `-` and `_`.
- **A project with one chip leaves the chip out.** It writes `[endpoints]` with `linux` and `cm33`, and `party.cm33`. The number of
  `[topology]` entries decides which form is valid. Mixing them is an error that shows the corrected line.
- This replaces `[profile] chip`. Existing manifests move in one step, and the old form is not kept.

### What may move to another file

Only hardware. A chip's `[peripheral]`, `[gpio]`, `[clock]`, `[dbg]`, `[remoteproc]` and `[executor]` tables go into the file named by
`hardware`, without the chip's name. They can also stay in the root file as `[peripheral.main.usart6]`. Chips, endpoints, buses and links always stay in the
root, so one file shows the whole system.

### Features of a chip

Services that a chip offers are sections under its name, and every entry has a name of its own:

```toml
[tee.panel.keys]
path = "./panel/ta/keys"
uuid = "48551DD5-74B2-4D24-BF9D-A09F02F5C56F"

[hmi.panel.main]
engine  = "cog"
backend = "wayland"
source  = "./panel/website"
build   = "./panel/website/dist"

[npu.panel.gesture]
model = "./models/gesture.tflite"

[hsm.panel.signing]
core = "cm7"
```

- With one chip the chip's name goes away: `[tee.keys]`. The entry's name stays, so a second one never changes the first.
- A trusted application is listed here and no longer as the `optee` endpoint. `[endpoints]` holds only programs for cores.
- These sections need a supported chip and stay in the root file.
- The build variables `CONSORTIUM_TEE_UUID` and `CONSORTIUM_HMI_*` assume one entry each. They become one set per entry.
- `npu` belongs to [EXP-D](../roadmap/expansion.md#exp-d-npu-inference) and `hsm` to [EXP-C](../expansion/exp-c-hsm.md).

## Links join cores

Whether two cores share a chip decides only which media can carry the link. Message types, roles, codec and the connection check are
the same.

| The two cores are on | Media                | Example                               |
| -------------------- | -------------------- | ------------------------------------- |
| the same chip        | shared memory, RPMsg | Linux and Cortex-M33 on an i.MX 93    |
| different chips      | UART, CAN            | Cortex-M7 on i.MX 95 and an STM32G431 |

A bus names the controller of each supported chip. A build-only chip picks its own in code:

```toml
[bus.esc]
pattern    = "uart"
baud       = 921_600
controller = { main = "usart6" }

[[ipc.channel]]
name            = "motor"
bus             = "esc"
chan            = 1
primary         = "main.cm33"
secondary       = "esc.cm4"
mtu             = 128
party.main.cm33 = { type = "MotorCommand" }
party.esc.cm4   = { type = "MotorStatus" }
```

`party` gives the type each core sends, as it does today. Cores that run one image together, such as the two main cores of an
ESP32-S3, count as one.

## Microcontrollers with several cores

Consortium gives **first-class support only to chips that run Linux beside real-time cores**. The i.MX RT1180, STM32H7x5, STM32H7x7
and ESP32-S3 also have cores that share memory, but they stay build-only:

- Embassy, `esp-hal` and the community already provide their PACs and HALs. Another set would add little.
- There is no Linux, device tree, resource grant or Yocto image to keep in step, and that is most of what `csti` generates.
- The application can set up the doorbell and the memory itself. `SharedMemoryTransport` already accepts any `Doorbell` and any region.

What `csti` offers them is the build (J1, J2), matching code for both cores (J4) and, with a chip pack, memory checks (J6).

## Three systems

The design must cover these systems. Controller names, identifiers, addresses and speeds are examples.

### STM32MP257F, STSPIN32G4 and STM32WB

```toml
[profile]
shared = "./shared"

[topology]
main  = { chip = "stm32mp257fak3", deploy_root = "/opt/consortium", hardware = "./main/hardware.toml" }
esc   = { chip = "stspin32g4", support = "build" }
radio = { chip = "stm32wb55", support = "build" }

[endpoints.main]
linux = "./main/app"
cm33  = "./main/mcu"
cm0p  = "./main/lowpower" # needs TCH-I6

[endpoints.esc]
cm4 = { path = "./esc", target = "thumbv7em-none-eabihf" }

[endpoints.radio]
cm4  = { path = "./radio", target = "thumbv7em-none-eabihf" }
cm0p = { image = "./vendor/radio-stack.bin" }

[bus.esc]
pattern    = "uart"
baud       = 921_600
controller = { main = "usart6" }

[bus.radio]
pattern    = "uart"
baud       = 921_600
controller = { main = "usart1" }

[[ipc.channel]]
name             = "sensor"
pattern          = "memory"
doorbell         = "ipcc1"
primary          = "main.linux"
secondary        = "main.cm33"
config.memory    = { base = 0x00064000, length = 0x4000 }
mtu              = 128
party.main.linux = { chan = 0, type = "Command" }
party.main.cm33  = { chan = 1, type = "SensorReading" }

[[ipc.channel]]
name            = "motor"
bus             = "esc"
chan            = 1
primary         = "main.cm33"
secondary       = "esc.cm4"
mtu             = 128
party.main.cm33 = { type = "MotorCommand" }
party.esc.cm4   = { type = "MotorStatus" }

[[ipc.channel]]
name            = "wireless"
bus             = "radio"
chan            = 1
primary         = "main.cm33"
secondary       = "radio.cm4"
mtu             = 128
party.main.cm33 = { type = "RadioRequest" }
party.radio.cm4 = { type = "RadioEvent" }
```

ST's wireless stack runs on the STM32WB's second core. It is a prebuilt image that `csti` only stages.

### i.MX 95, i.MX 93, i.MX RT1186 and MCX N94

```toml
[profile]
shared = "./shared"

[topology]
central = { chip = "mimx9596xvt", deploy_root = "/opt/consortium", hardware = "./central/hardware.toml" }
joint   = { chip = "mimx9352xvv", deploy_root = "/opt/consortium", hardware = "./joint/hardware.toml" }
drive   = { chip = "mimxrt1186", support = "build" }
sensor  = { chip = "mcxn947", support = "build" }

[endpoints.central]
linux = "./central/app"
cm7   = "./central/mcu"

[endpoints.joint]
linux = "./joint/app"
cm33  = "./joint/mcu"

[endpoints.drive]
cm33 = { path = "./drive/boot", target = "thumbv8m.main-none-eabihf", needs = ["cm7"] }
cm7  = { path = "./drive/control", target = "thumbv7em-none-eabihf" }

[endpoints.sensor]
cm33 = { path = "./sensor", target = "thumbv8m.main-none-eabihf" }

[bus.body]
pattern      = "can"
bitrate      = 500_000
data_bitrate = 2_000_000
controller   = { central = "can2", joint = "can2" }

[[ipc.channel]]
name              = "joint"
bus               = "body"
primary           = "central.cm7"
secondary         = "joint.cm33"
mtu               = 128
party.central.cm7 = { id = 0x220, type = "JointCommand" }
party.joint.cm33  = { id = 0x221, type = "JointState" }

[[ipc.channel]]
name              = "drive"
bus               = "body"
primary           = "central.cm7"
secondary         = "drive.cm33"
mtu               = 128
party.central.cm7 = { id = 0x230, type = "DriveCommand" }
party.drive.cm33  = { id = 0x231, type = "DriveState" }

[[ipc.channel]]
name              = "sensor"
bus               = "body"
primary           = "central.cm7"
secondary         = "sensor.cm33"
mtu               = 128
party.central.cm7 = { id = 0x240, type = "SensorConfig" }
party.sensor.cm33 = { id = 0x241, type = "SensorReading" }

[[ipc.channel]] # no doorbell: the application brings its own
name             = "setpoint"
pattern          = "memory"
primary          = "drive.cm33"
secondary        = "drive.cm7"
config.memory    = { base = 0x20500000, length = 0x4000 }
mtu              = 128
party.drive.cm33 = { chan = 0, type = "Setpoint" }
party.drive.cm7  = { chan = 1, type = "Feedback" }
```

The memory channels inside the i.MX 95 and 93 look like `sensor` in the first system. Three links share one CAN controller here, which
needs [COM-C3](../roadmap/communication.md#com-c-wired-links). The RT1186 has no Embassy HAL yet, see the [HAL adapters](../communication/com-c-hal-adapters.md).

### i.MX 952, STM32MP215F and ESP32-C5

```toml
[profile]
shared = "./shared"

[topology]
panel   = { chip = "mimx95294avzxn", deploy_root = "/opt/consortium", hardware = "./panel/hardware.toml" }
control = { chip = "stm32mp215fan3", deploy_root = "/opt/consortium", hardware = "./control/hardware.toml" }
wifi    = { chip = "esp32c5", support = "build" }

[endpoints.panel]
linux = "./panel/app"
cm7   = "./panel/mcu"

[endpoints.control]
linux = "./control/app"
cm33  = "./control/mcu"

[endpoints.wifi]
hp = { path = "./wifi", target = "riscv32imac-unknown-none-elf" }

[bus.field]
pattern    = "can"
bitrate    = 500_000
controller = { panel = "can1", control = "fdcan1" }

[bus.wifi]
pattern    = "uart"
baud       = 921_600
controller = { panel = "lpuart3" }

[[ipc.channel]]
name               = "control"
bus                = "field"
primary            = "panel.cm7"
secondary          = "control.cm33"
mtu                = 128
party.panel.cm7    = { id = 0x220, type = "Request" }
party.control.cm33 = { id = 0x221, type = "Status" }

[[ipc.channel]]
name            = "network"
bus             = "wifi"
chan            = 1
primary         = "panel.cm7"
secondary       = "wifi.hp"
mtu             = 128
party.panel.cm7 = { type = "NetRequest" }
party.wifi.hp   = { type = "NetEvent" }
```

The ESP32-C5 carries the application's own messages, not Linux network traffic. Neither AMP chip has run on hardware yet.

## Decisions

1. **The support level is explicit.** See [above](#support-levels).
2. **Only supported chips own hardware.** A `[peripheral]` or other hardware table for a build-only chip is an error.
3. **A memory link stays on one chip.** Both cores are under the same `[topology]` entry. A memory channel from `main.linux` to
   `esc.cm4` is an error.
4. **A crate for a build-only chip builds as it would by hand.** Cargo runs in the crate's directory, so its `.cargo/config.toml`,
   toolchain file and linker script apply. `csti` adds no Rust flags and removes the variables that a Yocto SDK sets.
5. **The manifest names no HAL.** Each crate picks its HAL and chip feature in its own `Cargo.toml`.
6. **Cargo crates and prebuilt images only at first.** See the [open questions](#open-questions) for C firmware.

### Reserved for later

These forms are errors that say they are not supported yet, so that adding them later changes no manifest:

- **Several Linux programs.** For now one `linux` program per chip owns every link. Later, `linux` can be a table of programs, and a
  party names one with `program = "gateway"`.
- **Linux on a bus.** Only real-time cores own a UART or CAN controller today. `primary = "main.linux"` on a bus channel already has a clear meaning.

## J1 Topology and endpoints

A program on a build-only chip or the host is a table:

| Key        | Required | Meaning                                                           |
| ---------- | -------- | ----------------------------------------------------------------- |
| `path`     | yes      | Crate directory, relative to the manifest                         |
| `target`   | yes      | Rust target. Not used on the host                                 |
| `profile`  | no       | Cargo profile. Defaults to the one the command selects            |
| `features` | no       | Cargo features                                                    |
| `bin`      | no       | Binary to build. Required if the crate has more than one          |
| `needs`    | no       | Programs of the same chip to build first ([J2](#j2-one-pipeline)) |
| `image`    | no       | A prebuilt file to stage, in place of `path` and `target`         |

A supported chip takes only a path, since chip data gives the target.

| Command                  | Supported chips                            | Build-only chips and the host       |
| ------------------------ | ------------------------------------------ | ----------------------------------- |
| `csti build`             | As today, for each chip                    | Built and staged                    |
| `csti build --only main` | Only the named chips                       | Only the named chips                |
| `csti check`             | As today                                   | `cargo check` with the same target  |
| `csti fetch`             | As today                                   | Dependencies fetched                |
| `csti generate`, `eda`   | As today. Without such a chip, they say so | Ignored until J4                    |
| `csti new`               | As today                                   | A template without a supported chip |

`--linux <DIR>` is required only when a supported chip is built. Output goes to `dist/<chip>/`, and a project with one chip keeps today's layout.

### Implementation

Every stage after parsing starts from one chip, and `Frozen` always has one. Keep it that way. A new type in front of it splits
the project:

```text
Consortium.toml -> Project -+-> supported:  one Frozen per chip -> today's pipeline
   + hardware.toml          +-> build-only: cargo build         -> stage
                            +-> links:      checks across chips
```

- `Project` merges each `hardware.toml`, resolves the names and hands one complete description per chip to today's compiler.
- No type in the compiler gets an optional chip, so the checks cannot be skipped by accident.
- Error messages must point to the file and line the value came from, in either file.
- Take the path of a built binary from Cargo's JSON messages. A crate can move its target directory.

_Evidence:_ every existing example, moved to the new format, generates and stages the same files as before. An error snapshot covers each
rule above. A project with a real STM32G431 crate builds in CI.

## J2 One pipeline

J1 builds the chips one after another. J2 merges them into one plan:

- one list of steps, with one progress display and one summary in `dist/README.md`;
- independent builds run in parallel where they do not share a target directory;
- a Linux application receives the path of each image it embeds, as it does for its own firmware today.

On a microcontroller with two cores, the first core's image often contains the second one's. `needs` builds that one first and passes its path to the crate that embeds it. A cycle is an error.

_Evidence:_ the contents of `dist/` are unchanged for every existing example. An embedded image has the same checksum as the staged one.

## J3 Flash and run

```toml
[endpoints.esc.cm4]
path   = "./esc"
target = "thumbv7em-none-eabihf"
flash  = ["probe-rs", "download", "--chip", "STM32G431VB", "{bin}"]
run    = ["probe-rs", "run", "--chip", "STM32G431VB", "{bin}"]
```

- `csti flash esc.cm4` builds the program and runs the command. `csti run esc.cm4` does the same with `run`. A host program without `run` starts directly.
- The command is a list, not a shell line. `{bin}` is the only placeholder.
- **`csti build` never runs these commands.** They run only when the user names the program.
- Programs on supported chips have no `flash` key. Linux loads their firmware, and the Yocto image installs it.

_Evidence:_ tests use a fake tool that records its arguments. One run flashes a real board.

## J4 Matched links

One `[[ipc.channel]]` table gives both ends their types, role, MTU, codec and channel. It replaces today's `[[ipc.wired]]`.

- On a build-only chip the generated function takes the UART or CAN halves as arguments. The application configures the
  hardware, as in [COM-C2](../roadmap/communication.md#com-c-wired-links). The speeds of the bus are generated as constants.
- For a memory link without a `doorbell` key, the function takes a region and a `Doorbell`, which can come from a
  [HAL adapter](../communication/com-c-hal-adapters.md). It is `unsafe`: the caller promises that the region is mapped, uncached or coherent, and not
  used for anything else.
- `csti` checks that CAN identifiers are unique on a bus, that every supported chip on a bus names a controller its core owns, and that memory regions of
  one chip do not overlap.
- Both ends use the `shared` crate, which must build for both targets.
- Nothing checks the wires, or the pins of a build-only chip.

_Evidence:_ the two generated ends of a UART link connect over the in-memory serial link used by the transport tests. Changing a type
at one end fails the connection. A run between two chips is recorded separately.

## J5 Several supported chips

Each supported chip keeps its own Linux, device tree, grants and Yocto image. The project joins them:

- `csti build` builds all of them. `--only central` builds one and still checks its links.
- `--linux` takes one tree for all chips, or `--linux central=<DIR>` for one, since vendors ship different kernels.
- The link runs between the real-time cores. Linux on one board reaches the other through its own core, or over Ethernet with
  the application's own protocol. [COM-D](../roadmap/communication.md#com-d-zenoh-bridge) plans a Zenoh bridge for that.
- A service of another chip, such as its NPU, is reached the same way. The firmware between them forwards the request.
- Boards are updated at different times. The connection already refuses a peer with different message types, so an old board
  fails clearly instead of misreading data.

_Evidence:_ a project with an i.MX 95 and an i.MX 93 builds in CI. A snapshot covers each error. A CAN run between the two boards is recorded separately.

## J6 Chip packs

A chip pack is a data file about one microcontroller, written and maintained by the community:

```toml
[topology]
drive = { chip = "mimxrt1186", support = "build", pack = "./packs/imxrt1186.toml" }
```

The pack holds only what the checks need:

| Pack content                                     | Check it allows                                                   |
| ------------------------------------------------ | ----------------------------------------------------------------- |
| Cores and their Rust targets                     | The core exists and `target` fits it                              |
| Memory each core can reach, and at which address | Both cores reach the region. Each end gets its own address for it |
| Mailbox channels                                 | `chan` exists and no two links share it                           |
| Which core starts which                          | `needs` matches the boot order                                    |

- **Data only.** `csti` never runs code from a pack. It ships no pins, clocks, interrupts, PAC or HAL.
- **Community owned.** Packs live outside this repository. An error that comes from a pack names it, and Consortium does not vouch for its data.
- **Versioned format.** A pack states its format version. The format stays unstable until two chips from different vendors use it.

_Evidence:_ packs for an i.MX RT1180 part and an STM32H7x5 or H7x7 part, kept as test data, with an error snapshot for each
check. A channel between the two cores of one of them runs on hardware, recorded with COM-B1.

## J7 Update example

A chip that starts from its own flash, such as a motor controller, needs a way to get new firmware in the field. The central board sends it
over the link they already share. This starts as an example, with no new crate or manifest section, because an update is only messages on a channel.

1. Linux sends the length and the signature, then the image in pieces. The node answers each piece with the next offset it expects.
2. The node writes the pieces with [`embassy-boot`](https://github.com/embassy-rs/embassy/tree/main/embassy-boot), checks the signature and restarts.
3. The bootloader swaps the two copies. The node confirms the new one only after it has reconnected to the central board. Otherwise
   the next restart brings the old one back.

The example must follow these rules:

- **The update has its own connection,** whose message types never change. A link refuses a peer with other types, so new motor messages would
  otherwise lock Linux out of the old firmware that it has to update.
- **The signature is checked before the swap.** The example does not replace secure boot.
- **The node refuses an update while its motor runs.** Erasing flash can pause code that runs from the same flash.
- **Two copies must fit.** On a chip with 128 KB of flash, about 50 to 58 KB remain for the firmware.

The project owns its copy: the bootloader, the flash layout and the key. Supported chips do not need this, since Linux loads their firmware
and the Yocto image carries it.

_Evidence:_ a run between a supported board and an STM32G4 board over UART. It covers a good update, a wrong signature, power lost during the transfer and
during the swap, firmware that never reconnects, and an update from a release with different motor messages.

## J8 Update crate

Once the example works, its messages become the first version of a `dfu` crate, an optional Expansion. The project names the image, the
link and the public key in the manifest and calls one function at each end. The crate adds:

- resuming, timeouts and a protocol version, which must keep working with boards already in the field;
- a receiver trait with an `embassy-boot` adapter, so that other chips, such as the ESP32-C5, can use their own mechanism;
- `csti` support for the flash layout, the bootloader build and signing.

The manifest section and the names are decided then.

_Evidence:_ the J7 runs repeated through the crate, and an update from the crate's previous protocol version.

## Order

| Item | Needs                                    | Useful alone because                          |
| ---- | ---------------------------------------- | --------------------------------------------- |
| J1   | nothing                                  | One command builds every program of a project |
| J2   | J1                                       | One image can embed another                   |
| J3   | J1                                       | No separate flashing script                   |
| J4   | J1. CAN also needs COM-C2, memory COM-B1 | The two ends cannot disagree                  |
| J5   | J1, and J4 for links between the chips   | One build for all boards                      |
| J6   | J4 and COM-B1                            | Wrong shared memory fails the build           |
| J7   | J1 and a UART link between two chips     | Projects have working update code to copy     |
| J8   | J4 and a passing J7 run                  | Projects no longer maintain their own copy    |

## Open questions

1. **Several identical nodes.** Four equal boards on one CAN bus need four pairs of identifiers, but one image has one
   pair. Either the manifest lists the instances, or the node reads its number at boot. Decide with COM-C3.
2. **C firmware.** STSPIN32G4 projects often start from ST's C motor control code. A `build` command with a declared output
   file could cover it, next to the C peers of [COM-A3](../roadmap/communication.md#com-a-c-interoperability). Decide after J1.
3. **Other buses.** SPI needs [COM-F1](../roadmap/communication.md#com-f-spi-transport) first. Nothing is planned for PCIe.
