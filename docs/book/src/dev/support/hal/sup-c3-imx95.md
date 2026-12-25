# SUP-C3 i.MX 95/952: Implementation Plan

_Written 2026-12-07, before implementation, against `9d5bdd9`. Item SUP-C3 of the
[roadmap](../../roadmap/support.md#sup-c-one-family-at-a-time). Estimate:
about 1–1.5 weeks. Follows the [STM32MP2](sup-c1-stm32mp2.md) and
[i.MX 93](../../stale/sup-c2-imx93.md) plans, and builds on SUP-B2's
[System Manager binding](../../stale/sup-b2-imx95-binding.md)._

On i.MX 95/952 the System Manager owns clocks, pins and power, and the M7 asks over
SCMI. So this step adds no register writes. It adds a generated SCMI agent that carries
out SUP-C0.1–SUP-C0.3, plus the emitter of the System Manager configuration that would grant
those resources (SUP-C3.5).

When this step is done:

- generated `init()` builds the SCMI agent from the chip database's `platform.scmi`
  record and installs `consortium-pmi-scmi`'s claim backend in the HAL's claim seam
  (SUP-C1.3), before any driver is built;
- each owned peripheral's clock is turned on (`CLOCK_CONFIG_SET`) by its claim, and
  nothing else: generated code never sets a rate or a parent, as on every family (STM32MP2
  decision 4). Its rate is read into the snapshot (`CLOCK_RATE_GET`) that
  `T::frequency()` returns, and the runtime check compares it with each `expect`;
- `assign_pins!` is the same call as on STM32MP2, applied through
  `PINCTRL_SETTINGS_CONFIGURE`, split to the 104-byte window;
- the LPIT1 time driver takes `busaon`'s rate from `CLOCK_RATE_GET`, not `LPIT1_RATE`;
- `csti build` stages `dist/platform/imx95-sm.cfg.snippet` and a report: the `imx-sm`
  lines that give the M7's logical machine its resources;
- after `init()`, the agent is handed to user code as a `consortium_hal::pmi`
  provider. It shares the client with the claim backend, and is how user code changes
  a rate it needs (`ClockProvider::set_rate`).

## Where things stand

Checked against `9d5bdd9`:

- **The agent.** `consortium-pmi-scmi` implements BASE, CLOCK, PINCTRL, POWER and RESET
  over SMT with the System Manager's CRC32. It has `Client::call` (async) and
  `Client::blocking_call` (`client/mod.rs:129`). The `consortium_hal::pmi` provider traits are
  async only. BASE passed polled and doorbell-completed, and the M7's rights matched
  `mx95frdmrpmsg.cfg` (`HIL S1`/`S2`, Dec 7). All of that was hand-written firmware
  (`mcu-scmi`). Nothing generated constructs the agent.
- **The record.** `platform.scmi` names MU5 window A, lines 0–2, SMT buffers at
  canonical `0x04611000` + 0x80 × _n_ (`0x44611000` from the M7), `check: crc32`, and the
  completion line. `consortium-cfg` reserves them (`CFG0702`).
- **Clock data.** Chip-dump peripherals carry `clock.scmi` System Manager root ids. The
  clock IR names i.MX 95/952 nodes by lowercase root (`lpuart3`, `busaon` = 43). All
  rates are `Stated` or `Unknown`.
- **HAL.** `hal-imx9::clock` is inert on i.MX 95. Drivers take `clock_hz`. After SUP-C1,
  `MuDoorbell` is built by `hal-imx9::bell::mu` (SUP-C1.0), and constructors claim through
  `consortium-hal::claim` (SUP-C1.3), which has no default backend on i.MX.
  `LPIT1_RATE` = 400/3 MHz was measured on the FRDM, and is assumed, not measured, on
  i.MX 952.
- **The board's rights.** The FRDM boots `mx95frdmrpmsg.cfg`. Its `LM1` (`M7`) owns
  `CAN_FD1`, `LPTPM1`, `LPUART3` and pads `GPIO_IO14`/`GPIO_IO15` (LPUART3's). No LPI2C:
  LPI2C1 belongs to the System Manager, and LPI2C2/3 to the AP.

## Constraints

- **SUP-R comes after SUP-C** (decided 2026-12-07). Board runs start from a power-on
  reset.
- **The board image does not change.** The FRDM keeps `mx95frdmrpmsg.cfg`. The emitted
  `.cfg` snippet is checked on the host against that file, and the board run uses only
  what `LM1` already owns.
- **Generated MCU `init()` is synchronous.** It uses `blocking_call` with
  `Completion::Poll` and a deadline, as the binding plan says. After `init()`,
  application code may use the async form with `Completion::Doorbell`.
- **i.MX 952** is host-tested only: the record, the snippet and the generated calls get
  snapshots, and there is no board run.

## Decisions to confirm

1. **The SUP-A4 I2C check carried from `SUP-A`** _(decided 2026-12-07: substitute)._ It
   needs an LPI2C the System Manager grants the M7, and `mx95frdmrpmsg.cfg` grants none.
   SUP-A4's item is closed with the same check on a driver the configuration does grant:
   async LPUART3 from the generated `Irqs`, with internal loopback, and a reborrow round
   trip with `SetConfig` to a second baud rate (`HIL P4`). The I2C variant waits for a
   board whose System Manager configuration grants the M7 an LPI2C
   ([Granting resources on the board](#granting-resources-on-the-board) says how), at the
   latest in SUP-D.
2. **Blocking provider forms.** `init()` needs blocking clock and pin calls. Proposal:
   generated code calls typed blocking helpers on `consortium-pmi-scmi`'s protocol modules
   (`clock::config_set_blocking(&mut client, id, …)`), and the provider traits stay
   async. A `Blocking*Provider` set in `consortium_hal::pmi` would be its first use and can
   wait for a second backend.
3. **When the System Manager refuses.** Generated `init()` is infallible today. Proposal,
   from the pin-assignment note: panic with the SCMI status and the manifest entry
   (`peripheral.lpi2c1.clock: Denied`). A refusal is a configuration error, because the
   board's System Manager does not grant what the manifest assigns. This covers what
   `init()` itself issues: pins (no rate requests are issued; see SUP-C3.3). Clocks are claimed by driver
   constructors (STM32MP2 decision 5), which return `ConfigError::NotGranted` carrying
   `ClaimError::Denied(status)` instead.
4. **One SCMI channel, two users** _(proposed 2026-12-08)_. The claim backend and user
   code's `PLATFORM` provider both need the client. Proposal: the client goes into a
   `consortium-pmi-scmi::SharedClient`, a critical-section mutex. The claim backend
   (`ScmiClaims`) and the `PLATFORM` provider are handles to it. A request made while
   the other user holds the channel is `ChannelBusy` (`ClaimError::Busy` through the
   seam), never a corrupted exchange.

## Steps

| Step      | Contents                                                                                                | Evidence                                                              | Estimate     |
| --------- | ------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- | ------------ |
| SUP-C3.1  | **Done (2026-12-14).** Agent construction in generated `init()` from the record; hand-over to user code | generated-module snapshots; `tests/fake_server.rs` cases              | 1 day        |
| SUP-C3.2  | **Done (2026-12-14).** SCMI `PadApplier`; `PINCTRL_SETTINGS_CONFIGURE` split to the window; OEM types   | fake-server cases at 104/108 bytes; types checked vs `scmi_pinctrl.h` | 1–1.5 days   |
| SUP-C3.3  | **Done (2026-12-15).** Clock calls: enable/disable, `CLOCK_RATE_GET` snapshot, runtime check            | IR snapshots; fake-server clock script                                | 1–1.5 days   |
| SUP-C3.4  | **Done (2026-12-15).** `frequency()` and the LPIT1 time driver from the snapshot; `clock.rs` cleaned up | `just test support host` for `mimx95`/`mimx952`                       | 0.5 day      |
| SUP-C3.5  | **Done (2026-12-15).** `emit::platform::imx95`: the `.cfg` snippet and report                           | snapshots; subset test against `mx95frdmrpmsg.cfg`/`mx952*.cfg`       | 1.5–2 days   |
| SUP-C3.6  | **Done (2026-12-21).** Board run on the FRDM-i.MX95 (`HIL P<n>`)                                        | dated log entry                                                       | 1 day        |
| SUP-C3.8  | `IRQSTEER_M7 OWNER` in the snippet when an M7 peripheral takes a steered line                           | snippet snapshot for an i.MX 952 LPSPI9 manifest                      | 0.5 day      |
| **Total** |                                                                                                         |                                                                       | **~1.5 wks** |

SUP-C3.1 comes first. SUP-C3.2 and SUP-C3.3 are independent of each other. SUP-C3.5 depends only on
the IR and can land in parallel.

### SUP-C3.1: the agent in `init()`

Done (2026-12-14).

- `emit/rust` gains a `scmi` component for cores with a `ScmiAgent` function. It builds
  a `MuDoorbell` on the MU5 window-A singleton with `hal_imx9::bell::mu(p.MU5_MUA)`.
  MU5 is `Owner::Platform(ScmiAgent)` and needs no claim: SCMI cannot claim its own
  channel. It then builds an `UncachedRegion` over the
  record's channel-0 buffer at its peripheral alias, `Smt::with_check(region,
SmtCheck::Crc32)`, and a `Client`. No address is written by hand: the window comes from
  the record and `peripheral.aliases`, as doorbell windows already do.
- The `ScmiAgent` grants move from "reserved" to "used": the MU5 singleton is consumed
  here, so nothing else can build a doorbell over it.
- Before the first request, one BASE `PROTOCOL_VERSION` call. If it fails, `init()`
  panics with "System Manager did not answer on MU5", which is the most likely board
  misconfiguration.
- The client goes into a `SharedClient` (decision 4). `ScmiClaims` is installed with
  `claim::install` before the doorbell for IPC, the time driver and any driver is built.
  After the rate and pin calls, `Peripherals` gains a `PLATFORM` field: a second handle
  to the shared client, typed as the PMI providers, for runtime use with doorbell
  completion.

### SUP-C3.2: pins over SCMI

- `ScmiClaims`' `PadApplier` impl (the supertrait of `ClaimBackend`), in
  `consortium-pmi-scmi`. `assign_pins!` uses the installed backend, so generated
  `init()` emits it exactly as on STM32MP2. The backend stays installed after `init()`.
  `PadError::NoApplier` becomes `ClaimError::NoBackend` through the seam.
- `PinFor`'s i.MX rows carry the mux offset, the daisy register and value, and pad
  config. They become `PINCTRL_SETTINGS_CONFIGURE` with pin id = mux offset / 4 and NXP's
  OEM types MUX, DAISY_ID, DAISY_CFG and CONFIG. Confirm the numbering (192–195 per
  Linux's binding) against the System Manager's `scmi_pinctrl.h` and record the source in
  the code.
- Requests longer than the record's window (104 bytes) are split per pin. The splitter
  is a pure function with tests at the boundary.

### SUP-C3.3: clocks over SCMI

Done (2026-12-15).

- `ScmiClaims::clock_enable(key)`/`clock_disable(key)` send `CLOCK_CONFIG_SET` with
  `key` = the instance's System Manager clock id. `gen_peripherals.py` generates that id
  as each i.MX 95/952 instance's `Claimable::CLOCK`, from the chip dump's `clock.scmi`.
  The seam's per-key counts enable a shared root once and disable it on its last
  release. Calls are blocking, with `Completion::Poll` and a deadline (decision 2). A
  timeout is `ClaimError::TimedOut`.
- No rate or parent is set (decided 2026-12-10). A `clock = <Hz>` or pinned `source` on
  an M7 peripheral is `CFG0811`, as on STM32MP2 and i.MX 93, so the controller core
  behaves the same on every family. The System Manager agrees with the split: in
  `imx-sm`'s `rpc_scmi_clock.c`, enabling a clock needs the `set` permission, while a
  parent, rate or extended-config change needs `exclusive`. The rates come from the
  System Manager's board code, from Linux, and from user code that calls `set_rate`
  itself. `.cfg` has no rate syntax (rates are set
  in `boards/*/board.c`, such as the ADC root), so a configuration snippet cannot set
  one either.
- Every owned node's rate is read with `CLOCK_RATE_GET` into the snapshot, and the
  runtime check compares it with each `expect`. On this family the read is
  the check, so `Unknown` rates become known at boot. `clock_check = Off` skips only the
  comparison, not the read, because `frequency()` needs the value.
- Board declarations are optional on this family, since every rate is known at boot.
  `[clock.<node>]` settings on a System Manager node describe `board.c` or Linux and
  claim nothing, as on the other families.

### SUP-C3.4: `frequency()` and LPIT1

Done (2026-12-15).

- On i.MX 95/952, `T::frequency()` returns the snapshot. There is no live register to
  read, and a runtime SCMI call per query would block.
- The time driver takes `busaon`'s snapshot rate, so `LPIT1_RATE` is deleted on every
  family once SUP-C2.5 has replaced it on i.MX 93. The i.MX 952 rate becomes a measured
  value at its first boot instead of an assumption.
- `hal-imx9::clock`'s inert i.MX 95 paths are removed, and drivers lose `clock_hz` as on
  the other families.

### SUP-C3.5: the System Manager snippet (SUP-C3.5)

Done (2026-12-15).

- `SmConfig` in `emit/format/`: logical machines with their `OWNER`/`ACCESS` resources,
  `PIN_<pad>` entries, clock and peripheral-LPI entries, and memory windows. Its printer
  follows `configtool.pl`'s syntax.
- The plan maps each M7 grant to its `imx-sm` resource name (from a table in
  `consortium-data`, checked by `pac-test` against the names in the supported `.cfg`
  files). A grant with no name is a plan diagnostic.
- `dist/platform/imx95-sm.cfg.snippet` holds the lines to add under `LM1`, each
  commented with its manifest key. A report says where they go and that `IMXBOOT_VARIANT`
  and the build stay with the BSP.
- **Subset test:** for every i.MX 95 melt-pot manifest, every emitted line is already
  present under `LM1` in `mx95frdmrpmsg.cfg`. This is the host-side proof that the fixed
  board grants what the manifest asks for. A manifest asking for LPI2C1 fails the test,
  and the report names the missing line.
- SUP-C3.5's open point is answered in `imx-sm`: owning a device resource carries its clock,
  power-domain, daisy and LPI rights. `LPUART3` expands to `PD_WAKEUP, CLK_LPUART3,
MBC_W0=…, DAISY_LPUART3_*, PERLPI_LPUART3` (`devices/MIMX95/configtool/wakeupmix.cfg`)
  at the `api=` level of the logical machine's `OWNER:` default. The FRDM's `LM1` has
  `api=all`, which gives the M7 `exclusive` on LPUART3's clock. The snippet keeps that:
  user code may change a rate itself with `ClockProvider::set_rate` (decided
  2026-12-10), and generated code never does. (Narrowing was considered: a later
  `CLK_<root> SET` line would win, since `configtool.pl`'s `get_perms` keeps the last
  line that names a resource, but it would also refuse the user's own call.) Whether assigning a
  resource ungates its LPCG is still to be read before building.

### SUP-C3.6: the board run

`examples/melt-pot/imx95/Consortium.platform.toml`, built to `dist-platform`, owning
LPUART3 with `pin.tx = "GPIO_IO14"`, `pin.rx = "GPIO_IO15"` and `clock = { expect = <Hz> }`, and
CAN1. The firmware is the regular `mcu` crate, not `mcu-scmi`, because generated `init()`
now does what `mcu-scmi` did by hand. It prints `HIL P<n>`, and `run.sh` grades them.

- **`HIL P1` agent.** Generated `init()` reached its first driver. BASE answered, and
  the agent was handed to user code. A runtime `CLOCK_RATE_GET` through the async,
  doorbell-completed provider matches the snapshot.
- **`HIL P2` clocks.** LPUART3's root is on, read back and checked against its
  `expect`. The runtime check passes. LPIT1's snapshot rate is 400/3 MHz, and the sensor
  interval on Linux's clock is 1.00 s ± 2%.
- **`HIL P3` pins.** `assign_pins!` applied GPIO_IO14/15 over SCMI (a `PINCTRL_REQUEST`
  answer is not enough: the settings call must succeed). LPUART3 transmits 64 bytes, and
  with internal loopback receives them.
- **`HIL P4` async driver (decision 1).** LPUART3 built async from the generated
  `Irqs`. The line is masked before construction, enabled by it, and masked again on
  drop. A reborrow round trip with `SetConfig` to a second baud rate. Expect
  `done pass=true`.
- **`HIL P5` refusal (separate build).** A manifest that also claims LPI2C1 must be
  refused: building the LPI2C1 driver returns `ConfigError::NotGranted` with `Denied`,
  which the firmware logs. If the manifest also assigns LPI2C1's pads, `init()` stops
  first with `peripheral.lpi2c1.pin.<signal>: Denied`. The host subset test must have
  warned at build time.

Done when P1–P4 pass in `dist-platform`, P5 stops as described, and the run is logged.
`mcu-scmi` stays as the `HIL S1`/`S2` fixture until the post-stage-C examples
reorganization decides its fate.

### SUP-C3.8: the IRQSTEER grant for steered lines

Needed for i.MX 952 support, before its board run (SUP-C3.7). Raised in review of
SUP-C3.5 (PR #113) on 2026-12-16.

The snippet grants only resources the manifest names. A peripheral whose interrupt
reaches the M7 through IRQSTEER (`Line::Steered`) also needs the steering block: its
async constructor calls `irqsteer::enable`, and the generated vector reads
`irqsteer::pending`, both on `IRQSTEER_M7`, which the System Manager protects
separately (`IRQSTEER_M7 OWNER`). NXP's FRDM i.MX 95 configuration already grants it, and
no melt-pot manifest owns a steered peripheral, so nothing staged today is affected. On
i.MX 952, ordinary peripherals such as LPSPI9 and GPT2–5 reach the M7 only this way.

- When an M7-owned peripheral has a steered line in its `LINES`, `emit::platform::imx95`
  adds `IRQSTEER_M7 OWNER` to LM `"M7"`, citing that peripheral's manifest key.
- Evidence: a snippet snapshot for an i.MX 952 manifest owning LPSPI9, and the
  `tests/sm.rs` subset check still passing for the melt-pot manifests.

## Granting resources on the board

The board image is fixed for SUP-C, but this is how a resource the M7 does not own
today (an LPI2C for the I2C check, a DMA5_3 channel, more pads) is given to it. On this
family the grant lives in the System Manager's configuration, which is compiled into the
System Manager image inside `imx-boot`. SUP-C3.5's snippet holds the lines; these steps put
them on the board.

**1. Edit the configuration.** The FRDM boots `configs/other/mx95frdmrpmsg.cfg` from
`imx-sm` (the i.MX 952 boards use `mx952frdmrpmsg.cfg`/`mx952evkrpmsg.cfg`). Rather than
edit NXP's file, copy it to `configs/<name>.cfg` (for example `mx95frdmconsortium.cfg`).
The M7 is the `LM1 name="M7"` section, and Linux is `LM2 name="AP"`. Every resource has
exactly one `OWNER`, so a grant _moves_ a line from `LM2` to `LM1`; adding it to `LM1`
alone leaves two owners. For an LPI2C, move all of these:

```text
# under LM1 (M7), after the existing "# Resources" lines
LPI2C2              OWNER
# under LM1, "# Pins"
PIN_I2C2_SCL        OWNER
PIN_I2C2_SDA        OWNER
```

and delete the same three lines from `LM2`. Check the pad names in the file's own
`PIN_*` list and against SUP-C3.5's snippet; they follow the pad, not the signal. Memory
grants are `DATA`/`EXEC` lines with `begin`/`end` (the M7's DDR window
`0x80000000..0x89FFFFFF` is one). No `CLK_*` line is needed for an owned peripheral:
`LM1` lists none, yet `HIL S2` measured all rights on LPUART3's and CAN1's clocks and
none on LPI2C1's, so owning a resource carries its clock rights. SUP-C3.5 records this as
the answer to SUP-C3.5's open point, with that run as evidence.

**2. Regenerate and build the System Manager.** The `.cfg` is not read at run time:
`configtool.pl` turns it into `configs/<name>/config_*.h`, and those are compiled in.

```bash
make config=mx95frdmconsortium cfg
```

```bash
make config=mx95frdmconsortium all
```

The first command runs `configs/configtool.pl -i configs/<name>.cfg -o configs/<name>`
(`sm/makefiles/configtool.mak`; `SMCT=` selects NXP's alternative tool instead). The
second leaves `build/<name>/m33_image.bin`. It needs the Arm GNU `arm-none-eabi`
toolchain in `TOOLS`, as `imx-sm`'s README describes. `make config=<name> info` prints
an overview of the configuration, which is the quickest check that the M7 got the
resource.

**3. Put it in `imx-boot`.** In Yocto the System Manager is the `imx-system-manager`
recipe (meta-imx, fetched from `nxp-imx/imx-sm`), and `imx-boot` packs its
`m33_image.bin` with `imx-mkimage`. The FRDM uses `IMXBOOT_VARIANT = "rpmsg"`. In your
own layer, add an `imx-system-manager_%.bbappend` that adds the edited configuration
(`SRC_URI += "file://0001-consortium-m7-grants.patch"`, a patch against
`configs/other/mx95frdmrpmsg.cfg`). Before relying on it, read the recipe's
`do_compile` in your meta-imx checkout: if it builds only the pre-generated
`configs/<name>/` headers and does not run `make … cfg`, the patch must also carry the
headers step 2 regenerated. Then rebuild:

```bash
bitbake imx-system-manager imx-boot
```

Outside Yocto, copy `m33_image.bin` into `imx-mkimage`'s `iMX95/` directory and build
the same target your BSP's `imx-boot` uses (`IMXBOOT_TARGETS` in the machine
configuration).

**4. Flash and boot.** Write the new `imx-boot` image to the boot medium with `uuu`, or
rebuild the `.wic` image that contains it. The System Manager prints a debug monitor on
the M33 debug UART at boot. A configuration it cannot accept fails there, before Linux.

**5. Keep Linux off it.** The System Manager refuses Linux's accesses once the resource
belongs to `LM1`, but Linux's driver will still probe and fail noisily. Disable the
node (`&lpi2c2 { status = "disabled"; };`) in the board tree, which for HIL is
`references/dts/imx95-15x15-frdm.rpmsg.dts`, and drop any `pinctrl` that uses the pads.
SUP-C1.7's generated `consortium.dtsi` does the same for boards that boot it. LPI2C2 is a convenient first
grant on the FRDM: that tree has only an `i2c1` alias for it (`0x44350000`) and no
device node, so Linux uses nothing on it.

**6. Check from the M7.** `HIL S2`'s probes (`CLOCK_GET_PERMISSIONS`,
`PINCTRL_REQUEST`, a `VERID` read with bus faults ignored) work for any resource. Add
the new one to `mcu-scmi`'s expectations and re-run `dist-scmi` before trusting a
`dist-platform` run on the rebuilt image.

## Out of scope

- Rebuilding `imx-boot` with the snippet as part of a HIL run, and a complete `.cfg`:
  SUP-D4.
- System Manager notifications and delayed responses, NXP vendor protocols, and a
  platform/server role.
- A steered source driving a real driver: still blocked, because `LM1` owns no DMA5_3
  channel.
- i.MX 952 hardware.
